//! Change history: recording writes, versioning records, and restoring them.
//!
//! Every write to a tree records a [`Change`] on the same transaction as the
//! write, so the audit log can never disagree with the data: a write that
//! rolls back leaves no entry, and an entry never describes a write that did
//! not happen.
//!
//! The history stores the states writes replace, never the live one: a
//! record's current state is its live rows. A change names what the write
//! will touch — a person, a family, an event, a place, a source, the tree's
//! settings — and is recorded in two steps around the write:
//!
//! ```text
//! let pending = Change::update(viewer, tree_id, AuditEntity::Person, id)
//!     .person(id)
//!     .prepare(&txn)
//!     .await?;
//! // … the write …
//! pending.record(&txn).await?;
//! ```
//!
//! [`Change::prepare`] reads the named records as they are before the write —
//! families resolved to their spouses and events to their owners while the
//! links are still the old ones. [`PendingChange::record`] writes the audit
//! entry, reads the records again, and stores the state of each one the
//! write changed. A record the write left as it was stores nothing, so
//! services can name generously; a record the write created had no prior
//! state and stores nothing either; a record the write deleted stores the
//! state it had, always, so that the history alone holds a deleted record's
//! last state; a record a restore brought back stores its deleted state.
//!
//! Writes that touch no versioned record — media, imports, exports — record
//! their entry alone with [`Change::record_unversioned`].
//!
//! A change names its author, the viewer the write acts for: the user and
//! the client the request came through, or the local owner
//! (docs/authorization.md §9.1). A job's changes name the actor recorded
//! when it was submitted.
//!
//! See `docs/data-model.md` §5 and the audit and history routes of
//! `docs/api.md`.

use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::Utc;
use futures_util::future::BoxFuture;
use oxidgene_contract::dictionary::{FamilyNameParticleUpdate, FamilyNameRename, OccupationRename};
use oxidgene_core::access::{Author, Permission, ViewerContext};
use oxidgene_core::collections::sorted_unique;
use oxidgene_core::error::OxidGeneError;
use oxidgene_core::history::{
    Attachments, AuditAction, AuditCategory, AuditDetails, AuditEntity, AuditEntry, AuditSubject,
    PersonSnapshot, RecordLabel, RecordSnapshot, RecordType, SkippedLink,
};
use oxidgene_core::projection::SearchEntry;
use oxidgene_core::types::Note;
use oxidgene_db::entities::{
    event, family_child, family_spouse, media, place, repository, source, tree,
};
use oxidgene_db::repo::{
    AttachmentRepo, BuiltSnapshot, HistoryRepo, NewRecordVersion, SnapshotRepo, TreeRepo, db_err,
    display_names,
};
use oxidgene_db::sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter, QuerySelect,
};
use uuid::Uuid;

use crate::profile::{ProfileService, invalidation};
use crate::service::scope::{begin_tree_write, commit_tx};
pub use oxidgene_contract::tree::TreeRecentPersons;

/// The versioned record types, in the order a change stores them.
const RECORD_TYPES: [RecordType; 5] = [
    RecordType::Person,
    RecordType::Place,
    RecordType::Source,
    RecordType::Repository,
    RecordType::Tree,
];

/// One write to a tree, as the audit log will record it.
#[derive(Debug, Clone)]
#[must_use = "a change is only recorded by `prepare` then `record`, or `record_unversioned`"]
pub struct Change {
    author: Author,
    tree_id: Uuid,
    action: AuditAction,
    entity: AuditEntity,
    entity_id: Option<Uuid>,
    category: Option<AuditCategory>,
    subject: Option<(AuditSubject, Uuid)>,
    label: Option<String>,
    details: AuditDetails,
    persons: BTreeSet<Uuid>,
    families: BTreeSet<Uuid>,
    events: BTreeSet<Uuid>,
    places: BTreeSet<Uuid>,
    sources: BTreeSet<Uuid>,
    repositories: BTreeSet<Uuid>,
    tree: bool,
}

impl Change {
    /// A write of `action` on a row of kind `entity`, by `viewer`.
    pub fn new(
        viewer: &ViewerContext,
        tree_id: Uuid,
        action: AuditAction,
        entity: AuditEntity,
        entity_id: impl Into<Option<Uuid>>,
    ) -> Self {
        Self {
            author: viewer.author(),
            tree_id,
            action,
            entity,
            entity_id: entity_id.into(),
            category: None,
            subject: None,
            label: None,
            details: AuditDetails::default(),
            persons: BTreeSet::new(),
            families: BTreeSet::new(),
            events: BTreeSet::new(),
            places: BTreeSet::new(),
            sources: BTreeSet::new(),
            repositories: BTreeSet::new(),
            tree: false,
        }
    }

    pub fn create(viewer: &ViewerContext, tree_id: Uuid, entity: AuditEntity, id: Uuid) -> Self {
        Self::new(viewer, tree_id, AuditAction::Create, entity, id)
    }

    pub fn update(viewer: &ViewerContext, tree_id: Uuid, entity: AuditEntity, id: Uuid) -> Self {
        Self::new(viewer, tree_id, AuditAction::Update, entity, id)
    }

    pub fn delete(viewer: &ViewerContext, tree_id: Uuid, entity: AuditEntity, id: Uuid) -> Self {
        Self::new(viewer, tree_id, AuditAction::Delete, entity, id)
    }

    /// Version a person, and make them the subject if none is set yet.
    pub fn person(mut self, person_id: Uuid) -> Self {
        self.persons.insert(person_id);
        self.default_subject(AuditSubject::Person, person_id)
    }

    /// [`Self::person`], when there is one.
    pub fn person_if(self, person_id: Option<Uuid>) -> Self {
        match person_id {
            Some(id) => self.person(id),
            None => self,
        }
    }

    /// Version persons without making any of them the subject — the relatives
    /// a write reaches.
    pub fn persons(mut self, person_ids: impl IntoIterator<Item = Uuid>) -> Self {
        self.persons.extend(person_ids);
        self
    }

    /// Version the spouses of a family, and make it the subject if none is
    /// set yet.
    pub fn family(mut self, family_id: Uuid) -> Self {
        self.families.insert(family_id);
        self.default_subject(AuditSubject::Family, family_id)
    }

    /// Version whoever owns an event — its person, or its family's spouses —
    /// make the owner the subject if none is set yet, and note the event type.
    ///
    /// The owner is read before the write: an event the write creates has
    /// none yet, so its owner is named with [`Self::owner`] as well.
    pub fn event(mut self, event_id: Uuid) -> Self {
        self.events.insert(event_id);
        self
    }

    /// Version whatever a note, citation or event hangs off: a person, an
    /// event, a family, or a source.
    pub fn owner(
        mut self,
        person_id: Option<Uuid>,
        event_id: Option<Uuid>,
        family_id: Option<Uuid>,
        source_id: Option<Uuid>,
    ) -> Self {
        if let Some(id) = person_id {
            self = self.person(id);
        }
        if let Some(id) = event_id {
            self = self.event(id);
        }
        if let Some(id) = family_id {
            self = self.family(id);
        }
        if let Some(id) = source_id {
            self = self.source(id);
        }
        self
    }

    pub fn place(mut self, place_id: Uuid) -> Self {
        self.places.insert(place_id);
        self.default_subject(AuditSubject::Place, place_id)
    }

    pub fn source(mut self, source_id: Uuid) -> Self {
        self.sources.insert(source_id);
        self.default_subject(AuditSubject::Source, source_id)
    }

    pub fn repository(mut self, repository_id: Uuid) -> Self {
        self.repositories.insert(repository_id);
        self.default_subject(AuditSubject::Repository, repository_id)
    }

    /// Version the tree's settings, and make the tree the subject if none is
    /// set yet.
    pub fn tree_settings(mut self) -> Self {
        self.tree = true;
        self.about_tree()
    }

    /// The tree is the subject, nothing is versioned: imports and exports.
    pub fn about_tree(self) -> Self {
        let tree_id = self.tree_id;
        self.default_subject(AuditSubject::Tree, tree_id)
    }

    /// A media is the subject. Media are audited, never versioned.
    pub fn media(self, media_id: Uuid) -> Self {
        self.default_subject(AuditSubject::Media, media_id)
    }

    /// Name the record a write is about, without versioning it: a tag put on
    /// a record changes that record's tags, not its version.
    pub fn about(self, subject: AuditSubject, id: Uuid) -> Self {
        self.default_subject(subject, id)
    }

    /// File the write under another category than its action and entity
    /// imply — a note about a media is media work, not genealogy.
    pub fn category(mut self, category: AuditCategory) -> Self {
        self.category = Some(category);
        self
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn details(mut self, details: AuditDetails) -> Self {
        self.details = details;
        self
    }

    fn default_subject(mut self, subject: AuditSubject, id: Uuid) -> Self {
        self.subject.get_or_insert((subject, id));
        self
    }

    /// Whether the change names any versioned record.
    fn versions_anything(&self) -> bool {
        self.tree
            || !self.persons.is_empty()
            || !self.families.is_empty()
            || !self.events.is_empty()
            || !self.places.is_empty()
            || !self.sources.is_empty()
            || !self.repositories.is_empty()
    }

    /// Read the named records as they are before the write.
    ///
    /// Call it on the write's own transaction, before the write; it writes
    /// nothing. Boxed: snapshotting is a deep chain of queries, and every
    /// GraphQL mutation awaiting it inline made the mutation root's future
    /// large enough to overflow a thread's stack in debug builds.
    pub fn prepare<'a, C>(self, db: &'a C) -> BoxFuture<'a, Result<PendingChange, OxidGeneError>>
    where
        C: ConnectionTrait,
    {
        Box::pin(self.prepare_inner(db))
    }

    async fn prepare_inner(
        mut self,
        db: &impl ConnectionTrait,
    ) -> Result<PendingChange, OxidGeneError> {
        self.resolve_events(db).await?;
        // Families resolve to their spouses, whose unions hold the family.
        let family_ids: Vec<Uuid> = self.families.iter().copied().collect();
        if !family_ids.is_empty() {
            let spouses: Vec<Uuid> = family_spouse::Entity::find()
                .select_only()
                .column(family_spouse::Column::PersonId)
                .filter(family_spouse::Column::FamilyId.is_in(family_ids))
                .into_tuple()
                .all(db)
                .await
                .map_err(db_err)?;
            self.persons.extend(spouses);
        }
        let mut before = Vec::with_capacity(RECORD_TYPES.len());
        for record_type in RECORD_TYPES {
            let ids = self.ids(record_type);
            let mut built = SnapshotRepo::build(db, self.tree_id, record_type, &ids).await?;
            // What hangs off each record goes with the state it may store:
            // read now, while a deletion has not taken it yet.
            AttachmentRepo::fill(db, record_type, &mut built).await?;
            let built = built.into_iter().map(|b| (b.record_id, b)).collect();
            before.push((record_type, ids, built));
        }
        Ok(PendingChange {
            change: self,
            before,
        })
    }

    /// Resolve the named events to their owners, as they are now. An event
    /// not found yet is kept, so that recording can still read its type.
    async fn resolve_events(&mut self, db: &impl ConnectionTrait) -> Result<(), OxidGeneError> {
        let mut unresolved = BTreeSet::new();
        for event_id in std::mem::take(&mut self.events) {
            let Some(row) = event::Entity::find_by_id(event_id)
                .one(db)
                .await
                .map_err(db_err)?
            else {
                unresolved.insert(event_id);
                continue;
            };
            self.details.event_type.get_or_insert(row.event_type.into());
            if let Some(person_id) = row.person_id {
                self.persons.insert(person_id);
                self.subject
                    .get_or_insert((AuditSubject::Person, person_id));
            } else if let Some(family_id) = row.family_id {
                self.families.insert(family_id);
                self.subject
                    .get_or_insert((AuditSubject::Family, family_id));
            }
        }
        self.events = unresolved;
        Ok(())
    }

    /// The IDs of the records of one type the change names.
    fn ids(&self, record_type: RecordType) -> Vec<Uuid> {
        match record_type {
            RecordType::Person => self.persons.iter().copied().collect(),
            RecordType::Place => self.places.iter().copied().collect(),
            RecordType::Source => self.sources.iter().copied().collect(),
            RecordType::Repository => self.repositories.iter().copied().collect(),
            RecordType::Tree if self.tree => vec![self.tree_id],
            RecordType::Tree => Vec::new(),
        }
    }

    /// Write the audit entry of a change that versions nothing: media work,
    /// imports, exports.
    ///
    /// A change naming a versioned record is refused: its prior states would
    /// be lost. Such a change goes through [`Self::prepare`].
    pub fn record_unversioned<'a, C>(
        self,
        db: &'a C,
    ) -> BoxFuture<'a, Result<AuditEntry, OxidGeneError>>
    where
        C: ConnectionTrait,
    {
        Box::pin(async move {
            if self.versions_anything() {
                return Err(OxidGeneError::Internal(
                    "a change naming versioned records must be prepared before its write"
                        .to_string(),
                ));
            }
            self.insert_entry(db).await
        })
    }

    /// Write the audit entry, labelled as the subject reads now.
    async fn insert_entry(
        mut self,
        db: &impl ConnectionTrait,
    ) -> Result<AuditEntry, OxidGeneError> {
        let label = match self.label.take() {
            Some(label) => Some(label),
            None => self.subject_label(db).await?,
        };
        let entry = AuditEntry {
            id: Uuid::now_v7(),
            tree_id: self.tree_id,
            occurred_at: Utc::now(),
            category: self
                .category
                .unwrap_or_else(|| AuditCategory::of(self.action, self.entity)),
            action: self.action,
            entity: self.entity,
            entity_id: self.entity_id,
            subject: self.subject.map(|(kind, _)| kind),
            subject_id: self.subject.map(|(_, id)| id),
            label,
            details: self.details,
            version_count: 0,
            author: self.author.into(),
        };
        HistoryRepo::insert_entry(db, &entry).await?;
        Ok(entry)
    }

    /// The subject's display name as it reads now.
    async fn subject_label(
        &self,
        db: &impl ConnectionTrait,
    ) -> Result<Option<String>, OxidGeneError> {
        let Some((kind, id)) = self.subject else {
            return Ok(None);
        };
        Ok(match kind {
            AuditSubject::Person => display_names(db, &[id]).await?.remove(&id),
            AuditSubject::Family => family_label(db, id).await?,
            AuditSubject::Place => place::Entity::find_by_id(id)
                .one(db)
                .await
                .map_err(db_err)?
                .map(|row| row.name),
            AuditSubject::Source => source::Entity::find_by_id(id)
                .one(db)
                .await
                .map_err(db_err)?
                .map(|row| row.title),
            AuditSubject::Repository => repository::Entity::find_by_id(id)
                .one(db)
                .await
                .map_err(db_err)?
                .map(|row| row.name),
            AuditSubject::Tree => tree::Entity::find_by_id(id)
                .one(db)
                .await
                .map_err(db_err)?
                .map(|row| row.name),
            AuditSubject::Media => media::Entity::find_by_id(id)
                .one(db)
                .await
                .map_err(db_err)?
                .map(|row| {
                    row.title
                        .filter(|title| !title.trim().is_empty())
                        .unwrap_or(row.file_name)
                }),
        })
    }
}

/// A change whose records were read before the write, waiting for the write
/// to be done to be recorded.
#[derive(Debug)]
#[must_use = "a prepared change is only recorded by calling `record`"]
pub struct PendingChange {
    change: Change,
    /// Per record type: the IDs named, and the state of those that existed.
    before: Vec<(RecordType, Vec<Uuid>, HashMap<Uuid, BuiltSnapshot>)>,
}

impl PendingChange {
    /// Facts only the write could tell — how many names a repair rewrote.
    pub fn details(mut self, details: AuditDetails) -> Self {
        self.change.details = details;
        self
    }

    /// Names records of `record_type` the write is about to delete that
    /// only its own first writes could tell, reading their state now, before
    /// the deletion: the sources and places a sync left unused
    /// (docs/geneanet-sync.md §7.4).
    ///
    /// Only for records the write has not changed yet, whose state now is
    /// the one they had before it.
    pub async fn name_deleted(
        mut self,
        db: &impl ConnectionTrait,
        record_type: RecordType,
        ids: &[Uuid],
    ) -> Result<Self, OxidGeneError> {
        let named = match record_type {
            RecordType::Person => &mut self.change.persons,
            RecordType::Place => &mut self.change.places,
            RecordType::Source => &mut self.change.sources,
            RecordType::Repository => &mut self.change.repositories,
            RecordType::Tree => return Ok(self),
        };
        let new: Vec<Uuid> = ids.iter().copied().filter(|id| named.insert(*id)).collect();
        if new.is_empty() {
            return Ok(self);
        }
        let mut built = SnapshotRepo::build(db, self.change.tree_id, record_type, &new).await?;
        AttachmentRepo::fill(db, record_type, &mut built).await?;
        let built = built.into_iter().map(|b| (b.record_id, b));
        match self
            .before
            .iter_mut()
            .find(|(kind, ..)| *kind == record_type)
        {
            Some((_, named, before)) => {
                named.extend(new);
                before.extend(built);
            }
            None => self.before.push((record_type, new, built.collect())),
        }
        Ok(self)
    }

    /// The links a restore could not bring back.
    fn skipped(mut self, skipped: Vec<SkippedLink>) -> Self {
        self.change.details.skipped = skipped;
        self
    }

    /// Write the audit entry, and store the state each named record had
    /// before the write when the write changed it.
    ///
    /// Call it on the write's own transaction, after the write. Boxed, as
    /// [`Change::prepare`] is.
    pub fn record<'a, C>(self, db: &'a C) -> BoxFuture<'a, Result<AuditEntry, OxidGeneError>>
    where
        C: ConnectionTrait,
    {
        Box::pin(self.record_inner(db))
    }

    async fn record_inner(self, db: &impl ConnectionTrait) -> Result<AuditEntry, OxidGeneError> {
        let Self { mut change, before } = self;
        // An event the write created: its type, and its owner as subject.
        change.resolve_events(db).await?;
        change.events.clear();
        let mut entry = change.insert_entry(db).await?;
        for (record_type, ids, before) in before {
            entry.version_count += store_replaced(db, &entry, record_type, &ids, &before).await?;
        }
        Ok(entry)
    }
}

/// What a write did to one record, judged from its state before and after.
#[derive(Debug, PartialEq)]
enum Outcome {
    /// Nothing to store: unchanged, created by the write, or absent before
    /// and after it.
    Nothing,
    /// Changed: store the state it had, unless the latest stored state is
    /// that one already.
    Replaced(RecordSnapshot, Vec<RecordLabel>, Attachments),
    /// Deleted: store the state it had, whatever was stored before, so that
    /// a deletion always ends on the record's last state.
    Deleted(RecordSnapshot, Vec<RecordLabel>, Attachments),
    /// Brought back by a restore after a deletion: store its deleted state.
    Restored,
}

/// Judge one record. `before` and `after` are its rows' states, absent when
/// it had none; `has_history` whether a state of it was ever stored. Only
/// the snapshots are compared: what hangs off a record versions nobody.
fn outcome(
    before: Option<&BuiltSnapshot>,
    after: Option<&BuiltSnapshot>,
    has_history: bool,
) -> Outcome {
    match (before, after) {
        // Re-created after a deletion, or created by the write.
        (None, Some(_)) if has_history => Outcome::Restored,
        (None, _) => Outcome::Nothing,
        (Some(before), None) => Outcome::Deleted(
            before.snapshot.clone(),
            before.labels.clone(),
            before.attachments.clone(),
        ),
        (Some(before), Some(after)) if after.snapshot == before.snapshot => Outcome::Nothing,
        (Some(before), Some(_)) => Outcome::Replaced(
            before.snapshot.clone(),
            before.labels.clone(),
            before.attachments.clone(),
        ),
    }
}

/// Store the states the write replaced among `ids`, given their states
/// `before` it, and return how many were stored.
async fn store_replaced(
    db: &impl ConnectionTrait,
    entry: &AuditEntry,
    record_type: RecordType,
    ids: &[Uuid],
    before: &HashMap<Uuid, BuiltSnapshot>,
) -> Result<i64, OxidGeneError> {
    if ids.is_empty() {
        return Ok(0);
    }
    let heads = HistoryRepo::latest_heads(db, record_type, ids).await?;
    // A record that had no rows and no history was created by the write:
    // there is nothing to read again.
    let reread: Vec<Uuid> = ids
        .iter()
        .copied()
        .filter(|id| before.contains_key(id) || heads.contains_key(id))
        .collect();
    let after: HashMap<Uuid, BuiltSnapshot> =
        SnapshotRepo::build(db, entry.tree_id, record_type, &reread)
            .await?
            .into_iter()
            .map(|b| (b.record_id, b))
            .collect();
    let outcomes: Vec<(Uuid, Outcome)> = reread
        .iter()
        .map(|id| {
            let outcome = outcome(before.get(id), after.get(id), heads.contains_key(id));
            (*id, outcome)
        })
        .filter(|(_, outcome)| *outcome != Outcome::Nothing)
        .collect();

    // A state equal to the latest stored one is not stored twice.
    let compared: Vec<Uuid> = outcomes
        .iter()
        .filter(|(_, outcome)| matches!(outcome, Outcome::Replaced(..)))
        .filter_map(|(id, _)| heads.get(id))
        .filter(|head| !head.deleted)
        .map(|head| head.id)
        .collect();
    let stored = HistoryRepo::stored_snapshots(db, &compared).await?;

    let mut versions = Vec::new();
    for (record_id, outcome) in outcomes {
        let head = heads.get(&record_id);
        let next = head.map_or(1, |head| head.version + 1);
        let new = |deleted, content, attachments| NewRecordVersion {
            record_id,
            version: next,
            deleted,
            content,
            attachments,
        };
        match outcome {
            Outcome::Nothing => {}
            Outcome::Replaced(snapshot, labels, attachments) => {
                let repeated = head.and_then(|h| stored.get(&h.id)) == Some(&snapshot);
                if !repeated {
                    versions.push(new(false, Some((snapshot, labels)), attachments));
                }
            }
            Outcome::Deleted(snapshot, labels, attachments) => {
                versions.push(new(false, Some((snapshot, labels)), attachments));
            }
            Outcome::Restored => versions.push(new(true, None, Attachments::default())),
        }
    }
    let count = versions.len() as i64;
    if count > 0 {
        HistoryRepo::insert_versions(db, entry, record_type, versions).await?;
    }
    Ok(count)
}

/// What a note hangs off.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoteTarget {
    pub person_id: Option<Uuid>,
    pub event_id: Option<Uuid>,
    pub family_id: Option<Uuid>,
    pub source_id: Option<Uuid>,
    pub media_id: Option<Uuid>,
    pub repository_id: Option<Uuid>,
}

impl From<&Note> for NoteTarget {
    fn from(note: &Note) -> Self {
        Self {
            person_id: note.person_id,
            event_id: note.event_id,
            family_id: note.family_id,
            source_id: note.source_id,
            media_id: note.media_id,
            repository_id: note.repository_id,
        }
    }
}

/// The change a note write makes: it versions what the note hangs off, and a
/// note about a media — a page's transcript — is media work.
pub fn note_change(
    viewer: &ViewerContext,
    tree_id: Uuid,
    action: AuditAction,
    note_id: Uuid,
    target: NoteTarget,
) -> Change {
    let mut change = Change::new(viewer, tree_id, action, AuditEntity::Note, note_id).owner(
        target.person_id,
        target.event_id,
        target.family_id,
        target.source_id,
    );
    if let Some(repository_id) = target.repository_id {
        change = change.repository(repository_id);
    }
    match target.media_id {
        Some(media_id) => change.media(media_id).category(AuditCategory::Media),
        None => change,
    }
}

/// The change a surname re-cut makes: every person bearing the name, filed
/// under the name itself. The count is the write's, given once it is done.
pub fn family_name_change(
    viewer: &ViewerContext,
    tree_id: Uuid,
    value: &str,
    person_ids: &[Uuid],
) -> Change {
    Change::new(
        viewer,
        tree_id,
        AuditAction::Update,
        AuditEntity::FamilyName,
        None,
    )
    .persons(person_ids.iter().copied())
    .label(value)
}

/// What a surname re-cut tells its audit entry.
pub fn family_name_details(update: &FamilyNameParticleUpdate) -> AuditDetails {
    AuditDetails {
        count: Some(update.persons_updated as u64),
        ..AuditDetails::default()
    }
}

/// What a family-name rename tells its audit entry: how many persons, and the
/// new name beside the old one, which labels the entry.
pub fn family_name_rename_details(rename: &FamilyNameRename) -> AuditDetails {
    AuditDetails {
        count: Some(rename.persons_updated as u64),
        new_label: Some(rename.new_value.clone()),
        ..AuditDetails::default()
    }
}

/// The change an occupation rename makes: every person holding the label,
/// filed under the label itself. The count is the write's, given once it is
/// done.
pub fn occupation_change(
    viewer: &ViewerContext,
    tree_id: Uuid,
    value: &str,
    person_ids: &[Uuid],
) -> Change {
    Change::new(
        viewer,
        tree_id,
        AuditAction::Update,
        AuditEntity::Occupation,
        None,
    )
    .persons(person_ids.iter().copied())
    .label(value)
}

/// What an occupation rename tells its audit entry: how many persons, and
/// the new label beside the old one.
pub fn occupation_rename_details(rename: &OccupationRename) -> AuditDetails {
    AuditDetails {
        count: Some(rename.persons_updated as u64),
        new_label: Some(rename.new_value.clone()),
        ..AuditDetails::default()
    }
}

/// A family's label: its spouses' names.
async fn family_label(
    db: &impl ConnectionTrait,
    family_id: Uuid,
) -> Result<Option<String>, OxidGeneError> {
    let spouses: Vec<Uuid> = family_spouse::Entity::find()
        .select_only()
        .column(family_spouse::Column::PersonId)
        .filter(family_spouse::Column::FamilyId.eq(family_id))
        .into_tuple()
        .all(db)
        .await
        .map_err(db_err)?;
    let names = display_names(db, &spouses).await?;
    let label: Vec<&str> = spouses
        .iter()
        .filter_map(|id| names.get(id).map(String::as_str))
        .collect();
    Ok((!label.is_empty()).then(|| label.join(" & ")))
}

/// The import and export format recorded for a tree duplication.
pub const DUPLICATE_FORMAT: &str = "duplicate";

/// Record a completed import.
///
/// An import job records it on its own transaction, so that the entry
/// exists exactly when the import committed. It stores no version: what the
/// import brought is live, and a record nobody changed since has no past
/// state.
/// `file_name` is the imported file's, or the other tree's name for a
/// duplication.
pub async fn record_import(
    viewer: &ViewerContext,
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    format: &str,
    file_name: Option<String>,
    persons: usize,
) -> Result<AuditEntry, OxidGeneError> {
    Change::new(
        viewer,
        tree_id,
        AuditAction::Import,
        AuditEntity::Tree,
        tree_id,
    )
    .about_tree()
    .details(AuditDetails {
        format: Some(format.to_string()),
        file_name,
        count: Some(persons as u64),
        ..AuditDetails::default()
    })
    .record_unversioned(db)
    .await
}

/// Record a completed export. An export writes nothing to the tree, but what
/// left it, and when, belongs in its audit log.
pub async fn record_export(
    viewer: &ViewerContext,
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    format: &str,
    file_name: Option<String>,
    scope: Option<String>,
    privacy: Vec<oxidgene_core::history::ExportPrivacyOption>,
) -> Result<AuditEntry, OxidGeneError> {
    Change::new(
        viewer,
        tree_id,
        AuditAction::Export,
        AuditEntity::Tree,
        tree_id,
    )
    .about_tree()
    .details(AuditDetails {
        format: Some(format.to_string()),
        file_name,
        scope,
        privacy,
        ..AuditDetails::default()
    })
    .record_unversioned(db)
    .await
}

/// How many recently modified persons a read returns when not told.
pub const RECENT_PERSONS_DEFAULT_LIMIT: usize = 5;

/// The most recently modified persons a single read may return.
pub const RECENT_PERSONS_MAX_LIMIT: usize = 50;

/// The persons of a tree modified most recently, newest first, as search rows.
///
/// "Modified" is what the audit log says: a person is modified when a write
/// about them was recorded. Imports are about the tree and are left out, and
/// so are persons deleted since; see [`HistoryRepo::recently_modified_persons`].
/// `limit` is capped at [`RECENT_PERSONS_MAX_LIMIT`].
pub async fn recently_modified_persons(
    db: &impl ConnectionTrait,
    profiles: &ProfileService,
    redaction: &oxidgene_core::redaction::Redaction,
    tree_id: Uuid,
    limit: usize,
) -> Result<Vec<SearchEntry>, OxidGeneError> {
    TreeRepo::get(db, tree_id).await?;
    let limit = limit.min(RECENT_PERSONS_MAX_LIMIT);
    // A hidden person modified lately takes a place the viewer does not
    // see: read past them, up to a bound.
    let hidden = redaction
        .hidden_persons()
        .count()
        .min(RECENT_PERSONS_HIDDEN_SLACK);
    let person_ids =
        HistoryRepo::recently_modified_persons(db, tree_id, (limit + hidden) as u64).await?;
    let mut entries = profiles
        .search_entries_as(redaction, tree_id, &person_ids)
        .await?;
    entries.truncate(limit);
    Ok(entries)
}

/// How many hidden persons a restricted viewer's recent persons read past
/// at most.
const RECENT_PERSONS_HIDDEN_SLACK: usize = 200;

/// [`recently_modified_persons`] for several trees in one operation, for a
/// page that shows each tree's latest persons — the home page's cards. Order
/// is kept; a tree that is missing or deleted is left out rather than
/// failing the batch.
pub async fn recently_modified_persons_of_trees(
    db: &impl ConnectionTrait,
    profiles: &ProfileService,
    viewer: &ViewerContext,
    tree_ids: &[Uuid],
    limit: usize,
) -> Result<Vec<TreeRecentPersons>, OxidGeneError> {
    if tree_ids.len() > oxidgene_core::history::MAX_RECENT_PERSON_TREES {
        return Err(OxidGeneError::Validation(format!(
            "at most {} trees can be read at once",
            oxidgene_core::history::MAX_RECENT_PERSON_TREES
        )));
    }
    let mut out = Vec::with_capacity(tree_ids.len());
    for &tree_id in tree_ids {
        let redaction =
            match crate::authz::redaction::redaction(profiles.reader(), profiles, viewer, tree_id)
                .await
            {
                Ok(redaction) => redaction,
                Err(OxidGeneError::NotFound { .. }) => continue,
                Err(error) => return Err(error),
            };
        match recently_modified_persons(db, profiles, &redaction, tree_id, limit).await {
            Ok(persons) => out.push(TreeRecentPersons { tree_id, persons }),
            Err(OxidGeneError::NotFound { .. }) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(out)
}

/// [`revert`] in a transaction of its own: what the REST and GraphQL restore
/// operations run.
pub async fn restore(
    viewer: &ViewerContext,
    db: &DatabaseConnection,
    profiles: &ProfileService,
    tree_id: Uuid,
    record_type: RecordType,
    record_id: Uuid,
    version: i32,
) -> Result<AuditEntry, OxidGeneError> {
    let txn = begin_tree_write(db, tree_id).await?;
    let entry = revert(
        viewer,
        &txn,
        profiles,
        tree_id,
        record_type,
        record_id,
        version,
    )
    .await?;
    commit_tx(txn).await?;
    Ok(entry)
}

/// Put a record back as one of its versions had it.
///
/// Runs on the caller's transaction, refreshes the projections it reaches,
/// and records the restore as a change of its own: the state it replaces is
/// stored, so a restore can be undone like any other write. Restoring the
/// state a deletion took re-creates the record under its ID.
pub fn revert<'a, C>(
    viewer: &'a ViewerContext,
    db: &'a C,
    profiles: &'a ProfileService,
    tree_id: Uuid,
    record_type: RecordType,
    record_id: Uuid,
    version: i32,
) -> BoxFuture<'a, Result<AuditEntry, OxidGeneError>>
where
    C: ConnectionTrait,
{
    Box::pin(revert_inner(
        viewer,
        db,
        profiles,
        tree_id,
        record_type,
        record_id,
        version,
    ))
}

async fn revert_inner(
    viewer: &ViewerContext,
    db: &impl ConnectionTrait,
    profiles: &ProfileService,
    tree_id: Uuid,
    record_type: RecordType,
    record_id: Uuid,
    version: i32,
) -> Result<AuditEntry, OxidGeneError> {
    let target = HistoryRepo::get_version(db, tree_id, record_type, record_id, version).await?;
    // The live state's attachments are the live rows: nothing to bring back.
    let attachments = if target.current {
        Attachments::default()
    } else {
        HistoryRepo::stored_attachments(db, target.id).await?
    };
    let Some(snapshot) = target.snapshot.filter(|_| !target.deleted) else {
        return Err(OxidGeneError::Validation(
            "a deleted state cannot be restored; restore the version before it".to_string(),
        ));
    };
    // The tree's settings — its privacy among them — are the owner's
    // (`settings_manage`): restoring a version of them takes what changing
    // them does, more than `history_restore`.
    if matches!(snapshot, RecordSnapshot::Tree(_)) {
        crate::authz::authorize(db, viewer, tree_id, Permission::SettingsManage).await?;
    }
    let change = Change::new(
        viewer,
        tree_id,
        AuditAction::Revert,
        entity_of(record_type),
        record_id,
    )
    .details(AuditDetails {
        version: Some(version),
        ..AuditDetails::default()
    });
    let restored = Restored {
        record_id,
        attachments: &attachments,
        change,
    };
    match &snapshot {
        RecordSnapshot::Person(snapshot) => {
            revert_person(db, profiles, tree_id, snapshot, &target.labels, restored).await
        }
        other => revert_record(db, profiles, tree_id, other, restored).await,
    }
}

/// The record a restore writes back, what hung off it in the state
/// restored, and the restore's own change.
struct Restored<'a> {
    record_id: Uuid,
    attachments: &'a Attachments,
    change: Change,
}

/// Puts a place, a source, a repository or the tree's settings back as
/// `snapshot` had it, and records the restore's change for it.
async fn revert_record(
    db: &impl ConnectionTrait,
    profiles: &ProfileService,
    tree_id: Uuid,
    snapshot: &RecordSnapshot,
    restored: Restored<'_>,
) -> Result<AuditEntry, OxidGeneError> {
    let Restored {
        record_id,
        attachments,
        change,
    } = restored;
    match snapshot {
        RecordSnapshot::Person(_) => Err(OxidGeneError::Internal(
            "a person is restored by revert_person".to_string(),
        )),
        RecordSnapshot::Place(snapshot) => {
            let restored = Restored {
                record_id,
                attachments,
                change,
            };
            revert_place(db, profiles, tree_id, snapshot, restored).await
        }
        RecordSnapshot::Source(snapshot) => {
            let pending = change.source(record_id).prepare(db).await?;
            let skipped =
                SnapshotRepo::restore_source(db, tree_id, record_id, snapshot, attachments).await?;
            pending.skipped(skipped).record(db).await
        }
        RecordSnapshot::Repository(snapshot) => {
            let pending = change.repository(record_id).prepare(db).await?;
            let skipped =
                SnapshotRepo::restore_repository(db, tree_id, record_id, snapshot, attachments)
                    .await?;
            pending.skipped(skipped).record(db).await
        }
        RecordSnapshot::Tree(snapshot) => {
            if record_id != tree_id {
                return Err(OxidGeneError::NotFound {
                    entity: "Tree",
                    id: record_id,
                });
            }
            let pending = change.tree_settings().prepare(db).await?;
            SnapshotRepo::restore_tree(db, tree_id, snapshot).await?;
            pending.record(db).await
        }
    }
}

/// Puts a place back as `snapshot` had it, refreshes the persons whose
/// events name it, and records the restore's change for it.
async fn revert_place(
    db: &impl ConnectionTrait,
    profiles: &ProfileService,
    tree_id: Uuid,
    snapshot: &oxidgene_core::history::PlaceSnapshot,
    restored: Restored<'_>,
) -> Result<AuditEntry, OxidGeneError> {
    let place_id = restored.record_id;
    let pending = restored.change.place(place_id).prepare(db).await?;
    let skipped =
        SnapshotRepo::restore_place(db, tree_id, place_id, snapshot, restored.attachments).await?;
    let affected = invalidation::affected_persons_for_place(db, place_id).await?;
    profiles
        .invalidate_for_mutation(db, tree_id, &affected)
        .await?;
    pending.skipped(skipped).record(db).await
}

/// Puts a person back as `snapshot` had them, refreshes everyone linked to
/// them before or after the restore, and records `change` for them.
///
/// Everyone the restore can change is named before it: the person's
/// relatives now, the relatives the snapshot links them to, the members of
/// every family it names — a family it re-creates changes all of them — and
/// the places and sources it may bring back.
async fn revert_person(
    db: &impl ConnectionTrait,
    profiles: &ProfileService,
    tree_id: Uuid,
    snapshot: &PersonSnapshot,
    labels: &[RecordLabel],
    restored: Restored<'_>,
) -> Result<AuditEntry, OxidGeneError> {
    let Restored {
        record_id: person_id,
        attachments,
        change,
    } = restored;
    let reached = Reached::of(snapshot);
    let before = invalidation::affected_persons(db, person_id).await?;
    let members = family_members(db, &reached.families).await?;
    let mut change = change
        .person(person_id)
        .persons(before.iter().copied())
        .persons(reached.persons)
        .persons(members);
    change.places.extend(reached.places);
    change.sources.extend(reached.sources);
    let pending = change.prepare(db).await?;

    let restored =
        SnapshotRepo::restore_person(db, tree_id, person_id, snapshot, labels, attachments).await?;
    let after = invalidation::affected_persons(db, person_id).await?;
    let affected: Vec<Uuid> = before
        .into_iter()
        .chain(after)
        .chain(restored.touched)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    profiles
        .invalidate_for_mutation(db, tree_id, &affected)
        .await?;
    pending.skipped(restored.skipped).record(db).await
}

/// The records a person snapshot names, which restoring it can write.
struct Reached {
    persons: Vec<Uuid>,
    families: Vec<Uuid>,
    places: Vec<Uuid>,
    sources: Vec<Uuid>,
}

impl Reached {
    fn of(snapshot: &PersonSnapshot) -> Self {
        let events = snapshot
            .events
            .iter()
            .chain(snapshot.unions.iter().flat_map(|u| u.events.iter()));
        let citations = snapshot
            .citations
            .iter()
            .chain(snapshot.unions.iter().flat_map(|u| u.citations.iter()))
            .chain(events.clone().flat_map(|e| e.citations.iter()));
        Self {
            persons: sorted_unique(snapshot.unions.iter().flat_map(|u| {
                u.spouses
                    .iter()
                    .map(|s| s.person_id)
                    .chain(u.children.iter().map(|c| c.person_id))
            })),
            families: sorted_unique(
                snapshot
                    .parents
                    .iter()
                    .map(|p| p.family_id)
                    .chain(snapshot.unions.iter().map(|u| u.family_id)),
            ),
            places: sorted_unique(events.filter_map(|e| e.place_id)),
            sources: sorted_unique(citations.map(|c| c.source_id)),
        }
    }
}

/// Every spouse and child of these families, as the links stand now.
async fn family_members(
    db: &impl ConnectionTrait,
    family_ids: &[Uuid],
) -> Result<Vec<Uuid>, OxidGeneError> {
    if family_ids.is_empty() {
        return Ok(Vec::new());
    }
    let spouses: Vec<Uuid> = family_spouse::Entity::find()
        .select_only()
        .column(family_spouse::Column::PersonId)
        .filter(family_spouse::Column::FamilyId.is_in(family_ids.iter().copied()))
        .into_tuple()
        .all(db)
        .await
        .map_err(db_err)?;
    let children: Vec<Uuid> = family_child::Entity::find()
        .select_only()
        .column(family_child::Column::PersonId)
        .filter(family_child::Column::FamilyId.is_in(family_ids.iter().copied()))
        .into_tuple()
        .all(db)
        .await
        .map_err(db_err)?;
    Ok(sorted_unique(spouses.into_iter().chain(children)))
}

/// The audit entity a record type's restore is filed under.
fn entity_of(record_type: RecordType) -> AuditEntity {
    match record_type {
        RecordType::Person => AuditEntity::Person,
        RecordType::Place => AuditEntity::Place,
        RecordType::Source => AuditEntity::Source,
        RecordType::Repository => AuditEntity::Repository,
        RecordType::Tree => AuditEntity::Tree,
    }
}

#[cfg(test)]
mod tests {
    use oxidgene_core::history::PlaceSnapshot;

    use super::*;

    fn built(name: &str) -> BuiltSnapshot {
        BuiltSnapshot {
            record_id: Uuid::from_u128(1),
            snapshot: RecordSnapshot::Place(PlaceSnapshot {
                name: name.to_string(),
                latitude: None,
                longitude: None,
            }),
            labels: Vec::new(),
            attachments: Attachments::default(),
        }
    }

    #[test]
    fn a_record_the_write_created_or_left_alone_stores_nothing() {
        let alpha = built("Alpha");
        assert_eq!(outcome(None, Some(&alpha), false), Outcome::Nothing);
        assert_eq!(outcome(Some(&alpha), Some(&alpha), true), Outcome::Nothing);
        // Absent before and after: a write naming a record already deleted.
        assert_eq!(outcome(None, None, true), Outcome::Nothing);
    }

    #[test]
    fn a_changed_record_stores_its_prior_state() {
        let alpha = built("Alpha");
        let beta = built("Beta");
        let b = built("Alpha");
        assert_eq!(
            outcome(Some(&alpha), Some(&beta), false),
            Outcome::Replaced(b.snapshot, b.labels, b.attachments)
        );
    }

    #[test]
    fn a_deletion_stores_the_last_state() {
        let alpha = built("Alpha");
        let b = built("Alpha");
        assert_eq!(
            outcome(Some(&alpha), None, true),
            Outcome::Deleted(b.snapshot, b.labels, b.attachments)
        );
    }

    #[test]
    fn bringing_a_record_back_stores_its_deleted_state() {
        let alpha = built("Alpha");
        assert_eq!(outcome(None, Some(&alpha), true), Outcome::Restored);
    }
}
