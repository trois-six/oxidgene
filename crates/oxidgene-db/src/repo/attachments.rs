//! What hangs off a versioned record besides its snapshot, read beside each
//! state a write replaces and written back by a restore (docs/data-model.md
//! §5.2, §5.3).
//!
//! A record's attachments are its tags, media links, portrait,
//! identification boxes, distinct-person confirmations and kept GEDCOM, and
//! those of every record its snapshot holds: a person's events, notes,
//! citations and unions, a source's or a repository's notes. They are read
//! from the snapshot itself, which already lists what the record holds.
//!
//! A restore only adds: a link the record has now stays, whatever the state
//! restored, since writing any of these versions nobody and a version cannot
//! tell when they changed. A link whose other end is gone — a tag, a medium,
//! a box or a person deleted since — is skipped and reported.

use std::collections::{HashMap, HashSet};

use chrono::Utc;
use oxidgene_core::error::OxidGeneError;
use oxidgene_core::history::{
    Attachments, EventSnapshot, IdentificationAttachment, KeptGedcomAttachment,
    MediaLinkAttachment, PortraitAttachment, RecordSnapshot, RecordType, SkippedLink,
    SkippedLinkKind, TagAttachment,
};
use oxidgene_core::types::{KeptEntityKind, RecordKind};
use sea_orm::entity::prelude::*;
use sea_orm::{ConnectionTrait, IntoActiveModel, QueryFilter, QuerySelect, Set};
use uuid::Uuid;

use super::batch::in_chunks;
use super::{BuiltSnapshot, PersonDistinctRepo, RecordTagRepo, db_err};
use crate::entities::{gedcom_kept, media, media_link, person, person_distinct, tag, vignette};

/// Reading and restoring attachments.
pub struct AttachmentRepo;

/// The records one snapshot holds, by kind, the record itself included.
#[derive(Default)]
struct Owned {
    by_kind: HashMap<RecordKind, Vec<Uuid>>,
}

impl Owned {
    fn of(record_id: Uuid, snapshot: &RecordSnapshot) -> Self {
        let mut owned = Self::default();
        match snapshot {
            RecordSnapshot::Person(person) => {
                owned.add(RecordKind::Person, record_id);
                owned.notes_and_citations(&person.notes, &person.citations);
                owned.events(&person.events);
                for union in &person.unions {
                    owned.add(RecordKind::Family, union.family_id);
                    owned.notes_and_citations(&union.notes, &union.citations);
                    owned.events(&union.events);
                }
            }
            RecordSnapshot::Place(_) => owned.add(RecordKind::Place, record_id),
            RecordSnapshot::Source(source) => {
                owned.add(RecordKind::Source, record_id);
                owned.notes_and_citations(&source.notes, &[]);
            }
            RecordSnapshot::Repository(repository) => {
                owned.add(RecordKind::Repository, record_id);
                owned.notes_and_citations(&repository.notes, &[]);
            }
            RecordSnapshot::Tree(_) => {}
        }
        owned
    }

    fn add(&mut self, kind: RecordKind, id: Uuid) {
        self.by_kind.entry(kind).or_default().push(id);
    }

    fn notes_and_citations(
        &mut self,
        notes: &[oxidgene_core::history::NoteSnapshot],
        citations: &[oxidgene_core::history::CitationSnapshot],
    ) {
        for note in notes {
            self.add(RecordKind::Note, note.id);
        }
        for citation in citations {
            self.add(RecordKind::Citation, citation.id);
        }
    }

    fn events(&mut self, events: &[EventSnapshot]) {
        for event in events {
            self.add(RecordKind::Event, event.id);
            self.notes_and_citations(&event.notes, &event.citations);
        }
    }
}

/// The records of several snapshots, and which snapshot each belongs to: a
/// family belongs to the snapshot of each of its spouses.
struct Batch {
    roots: HashMap<(RecordKind, Uuid), Vec<usize>>,
    by_kind: HashMap<RecordKind, Vec<Uuid>>,
}

impl Batch {
    fn of(built: &[BuiltSnapshot]) -> Self {
        let mut roots: HashMap<(RecordKind, Uuid), Vec<usize>> = HashMap::new();
        for (index, snapshot) in built.iter().enumerate() {
            let owned = Owned::of(snapshot.record_id, &snapshot.snapshot);
            for (kind, ids) in owned.by_kind {
                for id in ids {
                    let entry = roots.entry((kind, id)).or_default();
                    if !entry.contains(&index) {
                        entry.push(index);
                    }
                }
            }
        }
        let mut by_kind: HashMap<RecordKind, Vec<Uuid>> = HashMap::new();
        for (kind, id) in roots.keys() {
            by_kind.entry(*kind).or_default().push(*id);
        }
        for ids in by_kind.values_mut() {
            ids.sort();
        }
        Self { roots, by_kind }
    }

    fn ids(&self, kind: RecordKind) -> &[Uuid] {
        self.by_kind.get(&kind).map_or(&[], Vec::as_slice)
    }

    /// The snapshots record `id` of `kind` belongs to.
    fn roots(&self, kind: RecordKind, id: Uuid) -> &[usize] {
        self.roots.get(&(kind, id)).map_or(&[], Vec::as_slice)
    }
}

/// The kinds a medium is linked to, with their column.
const MEDIA_LINK_KINDS: [(RecordKind, media_link::Column); 4] = [
    (RecordKind::Person, media_link::Column::PersonId),
    (RecordKind::Event, media_link::Column::EventId),
    (RecordKind::Family, media_link::Column::FamilyId),
    (RecordKind::Source, media_link::Column::SourceId),
];

/// The kinds GEDCOM is kept for, among those a snapshot holds.
const KEPT_KINDS: [(RecordKind, KeptEntityKind); 4] = [
    (RecordKind::Person, KeptEntityKind::Person),
    (RecordKind::Family, KeptEntityKind::Family),
    (RecordKind::Source, KeptEntityKind::Source),
    (RecordKind::Repository, KeptEntityKind::Repository),
];

impl AttachmentRepo {
    /// Read what hangs off each snapshot's record now into its
    /// `attachments`. The snapshots are of one record type.
    pub async fn fill(
        db: &impl ConnectionTrait,
        record_type: RecordType,
        built: &mut [BuiltSnapshot],
    ) -> Result<(), OxidGeneError> {
        if built.is_empty() || record_type == RecordType::Tree {
            return Ok(());
        }
        let batch = Batch::of(built);
        tags(db, &batch, built).await?;
        media_links(db, &batch, built).await?;
        let persons = batch.ids(RecordKind::Person);
        if !persons.is_empty() {
            portraits(db, &batch, built).await?;
            distinct(db, &batch, built).await?;
        }
        identifications(db, &batch, built).await?;
        kept_gedcom(db, &batch, built).await?;
        for snapshot in built.iter_mut() {
            sort(&mut snapshot.attachments);
        }
        Ok(())
    }

    /// Bring back what `attachments` holds and the tree lacks, once the
    /// records they hang off are restored — `person_id` when they are a
    /// person's; return the links skipped, their other end gone.
    pub async fn restore(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        person_id: Option<Uuid>,
        attachments: &Attachments,
    ) -> Result<Vec<SkippedLink>, OxidGeneError> {
        let mut skipped = Vec::new();
        for link in &attachments.tags {
            restore_tag(db, tree_id, link, &mut skipped).await?;
        }
        for link in &attachments.media_links {
            restore_media_link(db, tree_id, link, &mut skipped).await?;
        }
        for identification in &attachments.identifications {
            restore_identification(db, tree_id, identification, &mut skipped).await?;
        }
        if let Some(person_id) = person_id {
            restore_distinct(
                db,
                tree_id,
                person_id,
                &attachments.distinct_from,
                &mut skipped,
            )
            .await?;
            if let Some(portrait) = &attachments.portrait {
                restore_portrait(db, tree_id, person_id, portrait).await?;
            }
        }
        for kept in &attachments.kept_gedcom {
            restore_kept(db, tree_id, kept).await?;
        }
        skipped.sort_by_key(|s| (s.kind, s.id));
        skipped.dedup();
        Ok(skipped)
    }
}

// ── Reading ─────────────────────────────────────────────────────────────

async fn tags(
    db: &impl ConnectionTrait,
    batch: &Batch,
    built: &mut [BuiltSnapshot],
) -> Result<(), OxidGeneError> {
    for kind in RecordKind::ALL {
        let ids = batch.ids(kind);
        if ids.is_empty() {
            continue;
        }
        for (record_id, tags) in RecordTagRepo::tags_of(db, kind, ids).await? {
            for &root in batch.roots(kind, record_id) {
                built[root]
                    .attachments
                    .tags
                    .extend(tags.iter().map(|tag| TagAttachment {
                        tag_id: tag.id,
                        kind,
                        record_id,
                    }));
            }
        }
    }
    Ok(())
}

async fn media_links(
    db: &impl ConnectionTrait,
    batch: &Batch,
    built: &mut [BuiltSnapshot],
) -> Result<(), OxidGeneError> {
    for (kind, column) in MEDIA_LINK_KINDS {
        let rows = in_chunks(batch.ids(kind), |chunk| async move {
            media_link::Entity::find()
                .filter(column.is_in(chunk))
                .all(db)
                .await
                .map_err(db_err)
        })
        .await?;
        for row in rows {
            let Some(record_id) = [row.person_id, row.event_id, row.family_id, row.source_id]
                .into_iter()
                .flatten()
                .next()
            else {
                continue;
            };
            for &root in batch.roots(kind, record_id) {
                built[root]
                    .attachments
                    .media_links
                    .push(MediaLinkAttachment {
                        id: row.id,
                        media_id: row.media_id,
                        kind,
                        record_id,
                        sort_order: row.sort_order,
                    });
            }
        }
    }
    Ok(())
}

async fn portraits(
    db: &impl ConnectionTrait,
    batch: &Batch,
    built: &mut [BuiltSnapshot],
) -> Result<(), OxidGeneError> {
    let rows: Vec<(Uuid, Option<Uuid>, Option<Uuid>)> =
        in_chunks(batch.ids(RecordKind::Person), |chunk| async move {
            person::Entity::find()
                .select_only()
                .column(person::Column::Id)
                .column(person::Column::PortraitMediaId)
                .column(person::Column::PortraitVignetteId)
                .filter(person::Column::Id.is_in(chunk))
                .into_tuple()
                .all(db)
                .await
                .map_err(db_err)
        })
        .await?;
    for (person_id, media_id, vignette_id) in rows {
        for &root in batch.roots(RecordKind::Person, person_id) {
            if media_id.is_some() || vignette_id.is_some() {
                built[root].attachments.portrait = Some(PortraitAttachment {
                    media_id,
                    vignette_id,
                });
            }
        }
    }
    Ok(())
}

async fn distinct(
    db: &impl ConnectionTrait,
    batch: &Batch,
    built: &mut [BuiltSnapshot],
) -> Result<(), OxidGeneError> {
    let persons = batch.ids(RecordKind::Person);
    let mut pairs: Vec<(Uuid, Uuid)> = Vec::new();
    for column in [
        person_distinct::Column::PersonId,
        person_distinct::Column::OtherPersonId,
    ] {
        pairs.extend(
            in_chunks(persons, |chunk| async move {
                person_distinct::Entity::find()
                    .select_only()
                    .column(person_distinct::Column::PersonId)
                    .column(person_distinct::Column::OtherPersonId)
                    .filter(column.is_in(chunk))
                    .into_tuple::<(Uuid, Uuid)>()
                    .all(db)
                    .await
                    .map_err(db_err)
            })
            .await?,
        );
    }
    for (low, high) in pairs {
        for (person_id, other) in [(low, high), (high, low)] {
            for &root in batch.roots(RecordKind::Person, person_id) {
                let others = &mut built[root].attachments.distinct_from;
                if !others.contains(&other) {
                    others.push(other);
                }
            }
        }
    }
    Ok(())
}

async fn identifications(
    db: &impl ConnectionTrait,
    batch: &Batch,
    built: &mut [BuiltSnapshot],
) -> Result<(), OxidGeneError> {
    for (kind, column) in [
        (RecordKind::Person, vignette::Column::PersonId),
        (RecordKind::Event, vignette::Column::EventId),
    ] {
        let rows: Vec<(Uuid, Option<Uuid>, Option<Uuid>)> =
            in_chunks(batch.ids(kind), |chunk| async move {
                vignette::Entity::find()
                    .select_only()
                    .column(vignette::Column::Id)
                    .column(vignette::Column::PersonId)
                    .column(vignette::Column::EventId)
                    .filter(column.is_in(chunk))
                    .into_tuple()
                    .all(db)
                    .await
                    .map_err(db_err)
            })
            .await?;
        for (vignette_id, person_id, event_id) in rows {
            let (record_id, attribution) = match kind {
                RecordKind::Person => (person_id, (person_id, None)),
                _ => (event_id, (None, event_id)),
            };
            let Some(record_id) = record_id else { continue };
            for &root in batch.roots(kind, record_id) {
                let boxes = &mut built[root].attachments.identifications;
                match boxes.iter_mut().find(|b| b.vignette_id == vignette_id) {
                    Some(existing) => {
                        existing.person_id = existing.person_id.or(attribution.0);
                        existing.event_id = existing.event_id.or(attribution.1);
                    }
                    None => boxes.push(IdentificationAttachment {
                        vignette_id,
                        person_id: attribution.0,
                        event_id: attribution.1,
                    }),
                }
            }
        }
    }
    Ok(())
}

async fn kept_gedcom(
    db: &impl ConnectionTrait,
    batch: &Batch,
    built: &mut [BuiltSnapshot],
) -> Result<(), OxidGeneError> {
    for (kind, kept_kind) in KEPT_KINDS {
        let rows = in_chunks(batch.ids(kind), |chunk| async move {
            gedcom_kept::Entity::find()
                .filter(gedcom_kept::Column::EntityKind.eq(kept_kind.as_str()))
                .filter(gedcom_kept::Column::EntityId.is_in(chunk))
                .all(db)
                .await
                .map_err(db_err)
        })
        .await?;
        for row in rows {
            for &root in batch.roots(kind, row.entity_id) {
                built[root]
                    .attachments
                    .kept_gedcom
                    .push(KeptGedcomAttachment {
                        id: row.id,
                        entity_kind: row.entity_kind.clone(),
                        entity_id: row.entity_id,
                        nodes: row.nodes.clone(),
                    });
            }
        }
    }
    Ok(())
}

/// Put every collection in a fixed order, so that one state always reads
/// the same.
fn sort(attachments: &mut Attachments) {
    attachments
        .tags
        .sort_by_key(|t| (t.kind.as_str(), t.record_id, t.tag_id));
    attachments
        .media_links
        .sort_by_key(|l| (l.kind.as_str(), l.record_id, l.sort_order, l.id));
    attachments.identifications.sort_by_key(|b| b.vignette_id);
    attachments.distinct_from.sort();
    attachments.kept_gedcom.sort_by_key(|k| k.id);
}

// ── Restoring ───────────────────────────────────────────────────────────

async fn restore_tag(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    link: &TagAttachment,
    skipped: &mut Vec<SkippedLink>,
) -> Result<(), OxidGeneError> {
    let tag_exists = tag::Entity::find_by_id(link.tag_id)
        .filter(tag::Column::TreeId.eq(tree_id))
        .one(db)
        .await
        .map_err(db_err)?
        .is_some();
    if !tag_exists {
        skipped.push(SkippedLink {
            kind: SkippedLinkKind::Tag,
            id: link.tag_id,
        });
        return Ok(());
    }
    match RecordTagRepo::add(db, tree_id, link.tag_id, link.kind, link.record_id).await {
        // A record the restore did not bring back — a citation of a source
        // it could not re-create — has no tags to take back.
        Ok(_) | Err(OxidGeneError::NotFound { .. }) => Ok(()),
        Err(error) => Err(error),
    }
}

async fn restore_media_link(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    link: &MediaLinkAttachment,
    skipped: &mut Vec<SkippedLink>,
) -> Result<(), OxidGeneError> {
    let Some(column) = MEDIA_LINK_KINDS
        .iter()
        .find(|(kind, _)| *kind == link.kind)
        .map(|(_, column)| *column)
    else {
        return Ok(());
    };
    let media_exists = media::Entity::find_by_id(link.media_id)
        .filter(media::Column::TreeId.eq(tree_id))
        .one(db)
        .await
        .map_err(db_err)?
        .is_some();
    let skip = SkippedLink {
        kind: SkippedLinkKind::Media,
        id: link.media_id,
    };
    if !media_exists {
        skipped.push(skip);
        return Ok(());
    }
    let links = media_link::Entity::find()
        .filter(media_link::Column::MediaId.eq(link.media_id))
        .all(db)
        .await
        .map_err(db_err)?;
    if links.iter().any(|l| target_of(l) == Some(link.record_id)) {
        return Ok(());
    }
    // A medium documents one event.
    if link.kind == RecordKind::Event && links.iter().any(|l| l.event_id.is_some()) {
        skipped.push(skip);
        return Ok(());
    }
    if !record_exists(db, tree_id, link.kind, link.record_id).await? {
        return Ok(());
    }
    let id = if media_link::Entity::find_by_id(link.id)
        .one(db)
        .await
        .map_err(db_err)?
        .is_some()
    {
        Uuid::now_v7()
    } else {
        link.id
    };
    let mut row = media_link::ActiveModel {
        id: Set(id),
        tree_id: Set(tree_id),
        media_id: Set(link.media_id),
        person_id: Set(None),
        event_id: Set(None),
        source_id: Set(None),
        family_id: Set(None),
        sort_order: Set(link.sort_order),
    };
    row.set(column, Some(link.record_id).into());
    row.insert(db).await.map_err(db_err)?;
    Ok(())
}

fn target_of(link: &media_link::Model) -> Option<Uuid> {
    [
        link.person_id,
        link.event_id,
        link.family_id,
        link.source_id,
    ]
    .into_iter()
    .flatten()
    .next()
}

/// Whether the record a media link names is in the tree: the restore may
/// not have brought back an event whose owner it could not restore.
async fn record_exists(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    kind: RecordKind,
    id: Uuid,
) -> Result<bool, OxidGeneError> {
    use crate::entities::{event, family, source};
    let found = match kind {
        RecordKind::Person => person::Entity::find_by_id(id)
            .filter(person::Column::TreeId.eq(tree_id))
            .count(db)
            .await
            .map_err(db_err)?,
        RecordKind::Event => event::Entity::find_by_id(id)
            .filter(event::Column::TreeId.eq(tree_id))
            .count(db)
            .await
            .map_err(db_err)?,
        RecordKind::Family => family::Entity::find_by_id(id)
            .filter(family::Column::TreeId.eq(tree_id))
            .count(db)
            .await
            .map_err(db_err)?,
        RecordKind::Source => source::Entity::find_by_id(id)
            .filter(source::Column::TreeId.eq(tree_id))
            .count(db)
            .await
            .map_err(db_err)?,
        _ => 0,
    };
    Ok(found > 0)
}

async fn restore_identification(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    identification: &IdentificationAttachment,
    skipped: &mut Vec<SkippedLink>,
) -> Result<(), OxidGeneError> {
    let skip = SkippedLink {
        kind: SkippedLinkKind::Identification,
        id: identification.vignette_id,
    };
    let Some(existing) = vignette::Entity::find_by_id(identification.vignette_id)
        .filter(vignette::Column::TreeId.eq(tree_id))
        .one(db)
        .await
        .map_err(db_err)?
    else {
        skipped.push(skip);
        return Ok(());
    };
    // Another attribution made since is the live one: it stays.
    let person_id = match (existing.person_id, identification.person_id) {
        (Some(now), Some(then)) if now != then => {
            skipped.push(skip);
            Some(now)
        }
        (now, then) => now.or(then),
    };
    let event_id = match (existing.event_id, identification.event_id) {
        (Some(now), Some(then)) if now != then => {
            skipped.push(skip);
            Some(now)
        }
        (now, then) => now.or(then),
    };
    if person_id == existing.person_id && event_id == existing.event_id {
        return Ok(());
    }
    let mut active = existing.into_active_model();
    active.person_id = Set(person_id);
    active.event_id = Set(event_id);
    active.updated_at = Set(Utc::now());
    active.update(db).await.map_err(db_err)?;
    Ok(())
}

async fn restore_distinct(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    person_id: Uuid,
    others: &[Uuid],
    skipped: &mut Vec<SkippedLink>,
) -> Result<(), OxidGeneError> {
    if others.is_empty() {
        return Ok(());
    }
    let live: HashSet<Uuid> = person::Entity::find()
        .select_only()
        .column(person::Column::Id)
        .filter(person::Column::TreeId.eq(tree_id))
        .filter(person::Column::Id.is_in(others.iter().copied()))
        .into_tuple::<Uuid>()
        .all(db)
        .await
        .map_err(db_err)?
        .into_iter()
        .collect();
    let (present, gone): (Vec<Uuid>, Vec<Uuid>) =
        others.iter().copied().partition(|id| live.contains(id));
    skipped.extend(gone.into_iter().map(|id| SkippedLink {
        kind: SkippedLinkKind::DistinctPerson,
        id,
    }));
    if !present.is_empty() {
        PersonDistinctRepo::mark(db, tree_id, person_id, &present).await?;
    }
    Ok(())
}

/// Give the person their portrait back, unless they chose another since or
/// the picture is gone, in which case their other pictures stand in.
async fn restore_portrait(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    person_id: Uuid,
    portrait: &PortraitAttachment,
) -> Result<(), OxidGeneError> {
    let Some(row) = person::Entity::find_by_id(person_id)
        .filter(person::Column::TreeId.eq(tree_id))
        .one(db)
        .await
        .map_err(db_err)?
    else {
        return Ok(());
    };
    if row.portrait_media_id.is_some() || row.portrait_vignette_id.is_some() {
        return Ok(());
    }
    let present = match (portrait.media_id, portrait.vignette_id) {
        (Some(media_id), None) => media::Entity::find_by_id(media_id)
            .filter(media::Column::TreeId.eq(tree_id))
            .count(db)
            .await
            .map_err(db_err)?,
        (None, Some(vignette_id)) => vignette::Entity::find_by_id(vignette_id)
            .filter(vignette::Column::TreeId.eq(tree_id))
            .count(db)
            .await
            .map_err(db_err)?,
        _ => 0,
    };
    if present == 0 {
        return Ok(());
    }
    let mut active = row.into_active_model();
    active.portrait_media_id = Set(portrait.media_id);
    active.portrait_vignette_id = Set(portrait.vignette_id);
    active.update(db).await.map_err(db_err)?;
    Ok(())
}

/// Put a kept GEDCOM row back under its ID; a copy under a new one when a
/// merge moved the row onto the person kept.
async fn restore_kept(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    kept: &KeptGedcomAttachment,
) -> Result<(), OxidGeneError> {
    let id = match gedcom_kept::Entity::find_by_id(kept.id)
        .one(db)
        .await
        .map_err(db_err)?
    {
        Some(row) if row.entity_id == kept.entity_id => return Ok(()),
        Some(_) => Uuid::now_v7(),
        None => kept.id,
    };
    gedcom_kept::ActiveModel {
        id: Set(id),
        tree_id: Set(tree_id),
        entity_kind: Set(kept.entity_kind.clone()),
        entity_id: Set(kept.entity_id),
        nodes: Set(kept.nodes.clone()),
        created_at: Set(super::minted_at(kept.id).unwrap_or_else(Utc::now)),
    }
    .insert(db)
    .await
    .map_err(db_err)?;
    Ok(())
}
