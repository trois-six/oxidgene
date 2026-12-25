//! A sync's merge, review and application (docs/geneanet-sync.md §6.1
//! steps 3 to 6, §8).
//!
//! Every record either side names is merged from its base, OxidGene's
//! state and Geneanet's: a person or family Geneanet's history names is
//! read; one it does not name is Geneanet's as the base has it. OxidGene's
//! records are those its change history names since the last sync (every
//! linked record at the first sync after a link, whose differences then
//! show as OxidGene's), those whose changes wait to be sent, and those
//! created since.
//!
//! Applying writes the agreed state of every record OxidGene is to take,
//! in one transaction with the change history's entry and the projections;
//! what is for Geneanet waits (phase 1 sends nothing): the base then keeps
//! Geneanet's state, marked waiting, so that the next sync finds the
//! difference again.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Utc};
use oxidgene_contract::geneanet_sync::{
    GeneanetApply, GeneanetChangeKind, GeneanetEventLabel, GeneanetEventOf, GeneanetRead,
    GeneanetReceipt, GeneanetRecordChange, GeneanetRecordKind, GeneanetResolution, GeneanetReview,
    GeneanetReviewLine, GeneanetReviewRecord, GeneanetSide,
};
use oxidgene_core::access::ViewerContext;
use oxidgene_core::error::OxidGeneError;
use oxidgene_core::history::{AuditAction, AuditEntity};
use oxidgene_core::id::Id;
use oxidgene_db::entities::sea_enums::GeneanetBaseKind;
use oxidgene_db::repo::{
    GeneanetBase, GeneanetIdentity, GeneanetLink, GeneanetRecord, GeneanetRepo, HistoryCursor,
};
use oxidgene_db::sea_orm::{ConnectionTrait, DatabaseConnection};
use oxidgene_geneanet::key::RemoteKey;
use oxidgene_geneanet::sync::canonical::{self, Canonical, GwFamily, GwPerson, GwRef};
use oxidgene_geneanet::sync::history::{self, Cursor};
use oxidgene_geneanet::sync::local;
use oxidgene_geneanet::sync::merge::{
    self, ChangeKind, FieldChange, Outcome, RecordMerge, Resolution, Side,
};
use oxidgene_geneanet::sync::rename::{self, Candidate, Neighbours, Renamed};
use serde_json::Value;
use uuid::Uuid;

use super::apply::{Refs, Writer};
use super::known::ReadUntil;
use super::records::{Index, TreeRecords, remote_family, remote_person, years_label};
use super::sync::Read;
use super::{SYNC_CATEGORY, SyncContext, sync_details};
use crate::profile::invalidation;
use crate::service::history::{Change, PendingChange};
use crate::service::scope::{begin_tree_write, commit_tx};

/// The three states of a record and their merge.
#[derive(Clone)]
struct Three<T: Canonical> {
    merge: RecordMerge<T>,
    remote: Option<T>,
}

#[derive(Clone)]
enum Merged {
    Person(Box<Three<GwPerson>>),
    Family(Box<Three<GwFamily>>),
}

impl Merged {
    fn outcome(&self) -> Outcome {
        match self {
            Self::Person(three) => three.merge.outcome,
            Self::Family(three) => three.merge.outcome,
        }
    }

    fn changes(&self) -> &[FieldChange] {
        match self {
            Self::Person(three) => &three.merge.changes,
            Self::Family(three) => &three.merge.changes,
        }
    }
}

/// One record of the review.
#[derive(Clone)]
struct Item {
    id: String,
    /// The local person or family, when it exists.
    entity: Option<Uuid>,
    /// A person's key on Geneanet, the new one after a rename.
    key: Option<String>,
    /// A person's or family's index in the base.
    index: Option<i32>,
    /// The `digest` read with a person.
    digest: Option<String>,
    base: Option<GeneanetBase>,
    merged: Merged,
    change: GeneanetRecordChange,
    /// The local person a remote merge merged this one into.
    merged_into: Option<Uuid>,
    label: String,
    editor: Option<String>,
    edited_at: Option<DateTime<Utc>>,
    /// The positions in the edit history of the entries naming it.
    entries: Vec<usize>,
    marked: bool,
    /// The user chose, at an earlier review, to send it to Geneanet.
    chosen: bool,
}

impl Item {
    fn conflict(&self) -> bool {
        self.merged.outcome() == Outcome::Conflict
    }

    fn has(&self, kind: ChangeKind) -> bool {
        self.changes_shown().any(|change| change.kind == kind)
    }

    /// Whether Geneanet changed something since the base.
    fn changed_there(&self) -> bool {
        self.has(ChangeKind::TakeRemote) || self.conflict()
    }

    /// Whether the base says already all that was read on Geneanet.
    fn settled_there(&self) -> bool {
        self.shown()
            && !self.changed_there()
            && self
                .base
                .as_ref()
                .is_some_and(|base| base.digest == self.digest)
    }

    /// Whether the record can go to `side`'s other side: something there
    /// would change.
    fn can_go(&self, from: GeneanetSide) -> bool {
        match (self.change, from) {
            (GeneanetRecordChange::Changed, GeneanetSide::Geneanet) => self.changed_there(),
            (GeneanetRecordChange::Changed, GeneanetSide::Oxidgene) => {
                self.has(ChangeKind::TakeLocal) || self.conflict()
            }
            (GeneanetRecordChange::CreatedInOxidgene, GeneanetSide::Geneanet)
            | (GeneanetRecordChange::CreatedOnGeneanet, GeneanetSide::Oxidgene) => false,
            _ => true,
        }
    }

    /// How the merge settles under the reader's `choice`; `None` when it
    /// gives no direction, which leaves the record alone.
    ///
    /// A record both sides hold is merged: the direction settles its
    /// conflicts, and what the other side alone changed is kept. One a side
    /// lacks goes whole.
    fn direction(&self, choice: &GeneanetResolution) -> Result<Option<Resolution>, OxidGeneError> {
        if choice.side.is_none() && choice.fields.is_empty() {
            return Ok(None);
        }
        let refused = |why: &str| {
            Err(OxidGeneError::Validation(format!(
                "record {}: {why}",
                self.id
            )))
        };
        if choice.side.is_some_and(|side| !self.can_go(side)) {
            return refused("it has nothing to send in this direction");
        }
        let side = |side: GeneanetSide| match side {
            GeneanetSide::Oxidgene => Side::Local,
            GeneanetSide::Geneanet => Side::Remote,
        };
        if self.change != GeneanetRecordChange::Changed {
            return match choice.side {
                Some(whole) => Ok(Some(Resolution::whole(side(whole)))),
                None => refused("it goes whole, in one direction"),
            };
        }
        let mut fields: BTreeMap<String, Side> = BTreeMap::new();
        if let Some(from) = choice.side {
            let conflicts = self
                .changes_shown()
                .filter(|change| change.kind == ChangeKind::Conflict);
            fields.extend(conflicts.map(|change| (change.path.clone(), side(from))));
        }
        for field in &choice.fields {
            fields.insert(field.path.clone(), side(field.side));
        }
        Ok(Some(Resolution {
            whole: None,
            fields,
        }))
    }

    /// What names it in the tree: `entity`, of the item's kind.
    fn record(&self, entity: Uuid) -> GeneanetRecord {
        match self.merged {
            Merged::Person(_) => GeneanetRecord::Person(entity),
            Merged::Family(_) => GeneanetRecord::Family(entity),
        }
    }

    fn shown(&self) -> bool {
        self.changes_shown().next().is_some()
    }

    fn changes_shown(&self) -> impl Iterator<Item = &FieldChange> {
        self.merged
            .changes()
            .iter()
            .filter(|change| change.kind != ChangeKind::BothSame)
    }

    fn view(&self, people: &People) -> GeneanetReviewRecord {
        GeneanetReviewRecord {
            id: self.id.clone(),
            kind: match self.merged {
                Merged::Person(_) => GeneanetRecordKind::Person,
                Merged::Family(_) => GeneanetRecordKind::Family,
            },
            change: self.change,
            label: self.label.clone(),
            entity_id: self.entity.map(Id),
            conflict: self.conflict(),
            to_oxidgene: self.can_go(GeneanetSide::Geneanet),
            to_geneanet: self.can_go(GeneanetSide::Oxidgene),
            // Chosen before Geneanet changed it too, it is asked again.
            chosen: self.chosen && !self.changed_there(),
            marked: self.marked,
            editor: self.editor.clone(),
            edited_at: self.edited_at,
            lines: self
                .changes_shown()
                .map(|change| line(change, people))
                .collect(),
        }
    }
}

/// What the sync read from Geneanet, as the review shows it.
fn read_summary(link: &GeneanetLink, read: &Read) -> GeneanetRead {
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let mut not_found: Vec<String> = read.not_found.iter().map(ToString::to_string).collect();
    not_found.sort();
    not_found.dedup();
    GeneanetRead {
        since: link.editing_cursor.map(|cursor| cursor.at.and_utc()),
        edit_entries: count(read.edits.len() - read.known_edits.len()),
        media_entries: count(read.media_entries.len()),
        persons: count(read.persons.len()),
        families: count(read.families.len()),
        not_found,
    }
}

/// A sync's review, and what applying it needs.
pub(super) struct Review {
    items: Vec<Item>,
    /// The persons the changes refer to.
    people: People,
    /// Renamed persons: the local person and their new key.
    renames: Vec<(Uuid, String)>,
    /// The newest change history entry the review read.
    local_newest: Option<Uuid>,
    /// The media changes from Geneanet.
    pub(super) media: Vec<oxidgene_contract::geneanet_sync::GeneanetMediaChange>,
    /// The media the user may send to Geneanet, and the deposits they may
    /// delete there (§10.3).
    unsent_media: Vec<oxidgene_contract::geneanet_sync::GeneanetUnsentMedium>,
    changed_media: Vec<oxidgene_contract::geneanet_sync::GeneanetChangedMedium>,
    orphan_deposits: Vec<oxidgene_contract::geneanet_sync::GeneanetOrphanDeposit>,
    /// The media history's links to indexed records (§10.4).
    pub(super) indexed_records: u32,
    /// What the sync read.
    read: GeneanetRead,
}

impl Review {
    pub(super) fn view(&self) -> GeneanetReview {
        let mut records: Vec<GeneanetReviewRecord> = self
            .items
            .iter()
            .filter(|item| item.shown())
            .map(|item| item.view(&self.people))
            .collect();
        records.sort_by_key(|record| !record.conflict);
        GeneanetReview {
            records,
            media: self.media.clone(),
            unsent_media: self.unsent_media.clone(),
            changed_media: self.changed_media.clone(),
            orphan_deposits: self.orphan_deposits.clone(),
            indexed_records: self.indexed_records,
            read: self.read.clone(),
        }
    }

    /// The persons read who are, with their families, as their bases say:
    /// nothing is left to apply of them (§6.2.2).
    pub(super) fn known(&self, read: &Read) -> ReadUntil {
        let left: Vec<usize> = self
            .items
            .iter()
            .filter(|item| !item.settled_there())
            .flat_map(|item| item.entries.iter().copied())
            .collect();
        known_but(read, &left)
    }

    /// Whether the review lists nothing for OxidGene: no record changed on
    /// Geneanet, no rename and no media change — what a
    /// replacement of the Geneanet tree would otherwise lose
    /// (docs/geneanet-sync.md §9.2).
    pub(super) fn leaves_nothing_for_oxidgene(&self) -> bool {
        self.media.is_empty()
            && self.renames.is_empty()
            && self.read.not_found.is_empty()
            && !self.items.iter().any(Item::changed_there)
    }

    /// Merges every record either side names.
    pub(super) async fn build(
        db: &DatabaseConnection,
        link: &GeneanetLink,
        read: &Read,
    ) -> Result<Self, OxidGeneError> {
        let tree_id = link.tree_id;
        let identities = GeneanetRepo::identities_in_tree(db, tree_id).await?;
        let bases = GeneanetRepo::base_of_tree(db, tree_id).await?;
        let tree = TreeRecords::load(db, tree_id).await?;
        let index = Index::new(&tree);
        let local_newest = GeneanetRepo::newest_audit_entry(db, tree_id).await?;
        let (changed_persons, changed_families) = match link.local_cursor {
            Some(cursor) => {
                let changes = GeneanetRepo::changed_since(db, tree_id, cursor).await?;
                (changes.persons, changes.families)
            }
            // The first sync compares every record: the tree's, and those
            // of a base OxidGene deleted since the link.
            None => {
                let based = |kind| {
                    let of_kind = bases.iter().filter(move |base| base.kind == kind);
                    of_kind.map(|base| base.entity_id)
                };
                let persons = tree.persons.iter().map(|p| p.id);
                let families = index.family_ids().into_iter();
                (
                    persons.chain(based(GeneanetBaseKind::Person)).collect(),
                    families.chain(based(GeneanetBaseKind::Family)).collect(),
                )
            }
        };
        let mut builder = Builder::new(read, &identities, &bases, &index);
        builder.renames();
        builder.persons(&changed_persons);
        builder.families(&changed_families);
        let indexed_records = read
            .media_entries
            .iter()
            .filter(|entry| {
                !matches!(
                    entry.modification_type,
                    oxidgene_geneanet::sync::history::MediaKind::AddMediaPortrait
                        | oxidgene_geneanet::sync::history::MediaKind::Other(_)
                )
            })
            .count();
        let (media, offered) = super::writes::media::offered(db, tree_id, &index).await?;
        Ok(Self {
            unsent_media: offered.unsent,
            changed_media: offered.changed,
            orphan_deposits: offered.orphans,
            people: builder.people(),
            items: builder.items,
            renames: builder.renamed,
            local_newest,
            media: read
                .media
                .as_ref()
                .map(|read| read.view(&media, &index))
                .unwrap_or_default(),
            indexed_records: u32::try_from(indexed_records).unwrap_or(u32::MAX),
            read: read_summary(link, read),
        })
    }

    /// Applies the review with the reader's choices.
    pub(super) async fn apply(
        &mut self,
        viewer: &ViewerContext,
        context: &SyncContext<'_>,
        tree_id: Uuid,
        link: &GeneanetLink,
        read: &Read,
        choices: &GeneanetApply,
    ) -> Result<GeneanetReceipt, OxidGeneError> {
        let resolutions: HashMap<&str, &GeneanetResolution> = choices
            .resolutions
            .iter()
            .map(|resolution| (resolution.record.as_str(), resolution))
            .collect();
        self.check_directions(&resolutions)?;
        if self
            .reread_if_moved(context.db, tree_id, link, read)
            .await?
        {
            return Ok(GeneanetReceipt {
                review_changed: true,
                ..GeneanetReceipt::default()
            });
        }
        let request = Request {
            viewer,
            context,
            tree_id,
            link,
            read,
            choices,
        };
        self.commit(&request, &resolutions).await
    }

    /// Writes the review's result in one transaction.
    async fn commit(
        &self,
        request: &Request<'_>,
        resolutions: &HashMap<&str, &GeneanetResolution>,
    ) -> Result<GeneanetReceipt, OxidGeneError> {
        let Request {
            viewer,
            context,
            tree_id,
            link,
            read,
            choices,
        } = *request;
        let mut receipt = GeneanetReceipt::default();
        let txn = begin_tree_write(context.db, tree_id).await?;
        let tree = TreeRecords::load(&txn, tree_id).await?;
        let index = Index::new(&tree);
        let identities = GeneanetRepo::identities_in_tree(&txn, tree_id).await?;
        let refs = self.renamed_refs(&identities);
        let (plans, mut unread_entries) = self.plans(resolutions, &mut receipt)?;
        // A person Geneanet did not find by their key was not read: the
        // next sync reads their entries again (§6.2).
        unread_entries.extend(read.edits.iter().enumerate().filter_map(|(at, entry)| {
            let key = entry.person.as_ref()?.key();
            read.not_found.contains(&key).then_some(at)
        }));
        let pending = prepare_change(viewer, &txn, tree_id, &index, &plans).await?;

        let mut writer = Writer::new(&txn, tree_id, refs, &index);
        let entity_of = write_plans(&mut writer, &index, &plans, &mut receipt).await?;
        let deleted = deletions(&plans);
        receipt.persons_deleted = u32::try_from(deleted.len()).unwrap_or(u32::MAX);
        let pending = refresh_and_delete(
            viewer,
            context,
            &txn,
            tree_id,
            &mut writer,
            deleted,
            pending,
        )
        .await?;
        receipt.warnings.append(&mut writer.warnings);

        let state = State {
            tree_id,
            identities: &identities,
            entity_of: &entity_of,
            read,
        };
        receipt.waiting = state.record(&txn, &plans, &self.renames).await?;
        let media_left = apply_media(context, &txn, tree_id, read, choices, &mut receipt).await?;
        let written = receipt.persons_created + receipt.persons_changed;
        pending
            .details(sync_details(usize::try_from(written).unwrap_or(usize::MAX)))
            .record(&txn)
            .await?;
        save_cursors(&txn, link, read, &unread_entries, media_left).await?;
        receipt.waiting_media = super::media_waiting(&txn, link).await?;
        receipt.can_replace = leaves_nothing(read, &plans, &receipt, media_left);
        commit_tx(txn).await?;
        Ok(receipt)
    }

    /// The references of the tree's records, under the keys Geneanet gave
    /// the persons it renamed.
    fn renamed_refs(&self, identities: &[GeneanetIdentity]) -> Refs {
        let mut refs = refs_of(identities);
        for (person, key) in &self.renames {
            refs.rekey(key, *person);
        }
        refs
    }

    /// Fails when a choice names no record of the review, a direction its
    /// record cannot take, or some of its conflicts only.
    fn check_directions(
        &self,
        resolutions: &HashMap<&str, &GeneanetResolution>,
    ) -> Result<(), OxidGeneError> {
        let items: HashMap<&str, &Item> = self
            .items
            .iter()
            .filter(|item| item.shown())
            .map(|item| (item.id.as_str(), item))
            .collect();
        for (record, choice) in resolutions {
            let Some(item) = items.get(record) else {
                return Err(OxidGeneError::Validation(format!(
                    "record {record} is not in the review"
                )));
            };
            if let Some(resolution) = item.direction(choice)? {
                settle(item, &resolution)?;
            }
        }
        Ok(())
    }

    /// When OxidGene moved while the review was open, reads it again and
    /// marks what changed (§6.4); whether it did.
    async fn reread_if_moved(
        &mut self,
        db: &DatabaseConnection,
        tree_id: Uuid,
        link: &GeneanetLink,
        read: &Read,
    ) -> Result<bool, OxidGeneError> {
        let newest = GeneanetRepo::newest_audit_entry(db, tree_id).await?;
        if newest == self.local_newest {
            return Ok(false);
        }
        let changed: HashSet<Uuid> = match self.local_newest {
            Some(after) => {
                let changes = GeneanetRepo::changed_since(db, tree_id, after).await?;
                changes
                    .persons
                    .into_iter()
                    .chain(changes.families)
                    .collect()
            }
            None => HashSet::new(),
        };
        let mut again = Self::build(db, link, read).await?;
        for item in &mut again.items {
            item.marked = item.entity.is_some_and(|id| changed.contains(&id));
        }
        *self = again;
        Ok(true)
    }

    /// The state each record takes, and the history entries of those left
    /// alone that Geneanet changed, which the next sync reads again.
    fn plans<'s>(
        &'s self,
        resolutions: &HashMap<&str, &GeneanetResolution>,
        receipt: &mut GeneanetReceipt,
    ) -> Result<(Vec<Plan<'s>>, Vec<usize>), OxidGeneError> {
        let mut plans = Vec::new();
        let mut unread_entries = Vec::new();
        for item in &self.items {
            if !item.shown() {
                // Both sides hold the same: the base alone moves.
                plans.push(Plan::Settled(
                    item,
                    settle(item, &Resolution::default())?,
                    false,
                ));
                continue;
            }
            let choice = resolutions.get(item.id.as_str());
            let direction = match choice {
                Some(choice) => item.direction(choice)?,
                None => None,
            };
            let Some(resolution) = direction else {
                receipt.untouched += 1;
                if item.changed_there() {
                    unread_entries.extend(item.entries.iter().copied());
                }
                plans.push(Plan::Untouched(item));
                continue;
            };
            let send = choice.is_some_and(|c| c.side != Some(GeneanetSide::Geneanet));
            plans.push(Plan::Settled(item, settle(item, &resolution)?, send));
        }
        Ok((plans, unread_entries))
    }
}

/// Whether `plans`, applied, left nothing of what Geneanet changed,
/// `media_left` telling it of the media.
fn leaves_nothing(
    read: &Read,
    plans: &[Plan<'_>],
    receipt: &GeneanetReceipt,
    media_left: bool,
) -> bool {
    !media_left
        && read.not_found.is_empty()
        && receipt.warnings.is_empty()
        && !plans.iter().any(Plan::leaves_geneanet)
}

/// What an apply was asked.
#[derive(Clone, Copy)]
struct Request<'a> {
    viewer: &'a ViewerContext,
    context: &'a SyncContext<'a>,
    tree_id: Uuid,
    link: &'a GeneanetLink,
    read: &'a Read,
    choices: &'a GeneanetApply,
}

/// The persons to delete, each with the person a remote merge merged them
/// into.
fn deletions(plans: &[Plan<'_>]) -> Vec<(Uuid, Option<Uuid>)> {
    plans
        .iter()
        .filter_map(|plan| match plan {
            Plan::Settled(item, Agreed::Person(None, true), _) => {
                Some((item.entity?, item.merged_into))
            }
            _ => None,
        })
        .collect()
}

/// The change history's entry of the writes, naming before them everyone
/// they change.
async fn prepare_change(
    viewer: &ViewerContext,
    txn: &impl ConnectionTrait,
    tree_id: Uuid,
    index: &Index<'_>,
    plans: &[Plan<'_>],
) -> Result<PendingChange, OxidGeneError> {
    let mut named: BTreeSet<Uuid> = BTreeSet::new();
    let mut families: BTreeSet<Uuid> = BTreeSet::new();
    for plan in plans {
        let Plan::Settled(item, agreed, _) = plan else {
            continue;
        };
        match (&item.merged, item.entity) {
            (Merged::Person(_), Some(person)) if agreed.write_local() => {
                named.insert(person);
                named.extend(item.merged_into);
            }
            (Merged::Family(_), Some(family)) if agreed.write_local() => {
                families.insert(family);
                let (father, mother) = index.couple(family);
                named.extend([father, mother].into_iter().flatten());
                named.extend(index.children_of(family).iter().map(|c| c.person_id));
            }
            _ => {}
        }
    }
    let mut change = Change::new(
        viewer,
        tree_id,
        AuditAction::Import,
        AuditEntity::Tree,
        tree_id,
    )
    .about_tree()
    .category(SYNC_CATEGORY)
    .persons(named.iter().copied());
    for family in &families {
        change = change.family(*family);
    }
    change.prepare(txn).await
}

/// Writes every record OxidGene takes: the persons created first, so that
/// every record names them, then the persons and the families written,
/// then the families deleted. Returns the records created, by review id.
async fn write_plans<C: ConnectionTrait>(
    writer: &mut Writer<'_, C>,
    index: &Index<'_>,
    plans: &[Plan<'_>],
    receipt: &mut GeneanetReceipt,
) -> Result<HashMap<String, Uuid>, OxidGeneError> {
    let mut entity_of: HashMap<String, Uuid> = HashMap::new();
    for plan in plans {
        if let Plan::Settled(item, Agreed::Person(Some(record), true), _) = plan
            && item.entity.is_none()
        {
            let person = writer.create_person(record).await?;
            if let Some(key) = &item.key {
                writer.refs.insert(key, person);
            }
            entity_of.insert(item.id.clone(), person);
            receipt.persons_created += 1;
        }
    }
    for plan in plans {
        let Plan::Settled(item, Agreed::Person(Some(record), true), _) = plan else {
            continue;
        };
        let Some(person) = item.entity.or_else(|| entity_of.get(&item.id).copied()) else {
            continue;
        };
        writer.write_person(person, index, record).await?;
        receipt.persons_changed += u32::from(item.entity.is_some());
    }
    for plan in plans {
        let Plan::Settled(item, Agreed::Family(record, true), _) = plan else {
            continue;
        };
        match (record, item.entity) {
            (Some(record), Some(family)) => {
                receipt.families_changed += 1;
                writer.write_family(family, index, record).await?;
            }
            (Some(record), None) => {
                receipt.families_created += 1;
                let family = writer.create_family().await?;
                entity_of.insert(item.id.clone(), family);
                writer.write_family(family, index, record).await?;
            }
            (None, Some(family)) => {
                writer.delete_family(family, index).await?;
                receipt.families_deleted += 1;
            }
            (None, None) => {}
        }
    }
    Ok(entity_of)
}

/// Refreshes the projections of everyone written, then deletes the persons
/// to delete, merging each one a remote merge merged into the person kept,
/// and last the sources and places the writes left unused, named in
/// `pending`, the change history's entry of the writes, which it returns.
async fn refresh_and_delete<C: ConnectionTrait>(
    viewer: &ViewerContext,
    context: &SyncContext<'_>,
    txn: &C,
    tree_id: Uuid,
    writer: &mut Writer<'_, C>,
    deleted: Vec<(Uuid, Option<Uuid>)>,
    pending: PendingChange,
) -> Result<PendingChange, OxidGeneError> {
    let touched: Vec<Uuid> = writer.touched.iter().copied().collect();
    let affected = invalidation::affected_persons_of_all(txn, &touched).await?;
    let gone: HashSet<Uuid> = deleted.iter().map(|(person, _)| *person).collect();
    let refresh: Vec<Uuid> =
        oxidgene_core::collections::sorted_unique(affected.into_iter().chain(touched))
            .into_iter()
            .filter(|id| !gone.contains(id))
            .collect();
    context
        .profiles
        .invalidate_for_mutation(txn, tree_id, &refresh)
        .await?;
    for (person, into) in deleted {
        if let Some(kept) = into {
            crate::service::duplicates::merge_persons_in(
                viewer,
                txn,
                context.profiles,
                tree_id,
                kept,
                person,
                &oxidgene_contract::duplicates::MergeChoices::default(),
            )
            .await?;
            continue;
        }
        let affected = invalidation::affected_persons(txn, person).await?;
        writer.delete_person(person).await?;
        context
            .profiles
            .invalidate_for_person_delete(txn, tree_id, person, &affected)
            .await?;
    }
    writer.drop_unused(pending).await
}

/// Applies the media changes chosen, and records which media the user sends;
/// whether a change of Geneanet's was left.
async fn apply_media(
    context: &SyncContext<'_>,
    txn: &impl ConnectionTrait,
    tree_id: Uuid,
    read: &Read,
    choices: &GeneanetApply,
    receipt: &mut GeneanetReceipt,
) -> Result<bool, OxidGeneError> {
    let Some(media) = read.media.as_ref() else {
        super::held::reconcile(txn, tree_id, None).await?;
        super::held::choose(txn, tree_id, choices).await?;
        return Ok(false);
    };
    let (applied, left) = super::media::apply(
        context,
        txn,
        tree_id,
        media,
        &choices.take_media,
        &mut receipt.warnings,
    )
    .await?;
    super::held::reconcile(txn, tree_id, Some(media.manifest())).await?;
    super::held::choose(txn, tree_id, choices).await?;
    receipt.media_changes = applied;
    receipt.untouched += left;
    Ok(left > 0)
}

/// The persons a sync read of whom no entry is at a position of `left`, with
/// the date of their newest entry (§6.2.2).
fn known_but(read: &Read, left: &[usize]) -> ReadUntil {
    let left: HashSet<RemoteKey> = left
        .iter()
        .filter_map(|at| Some(read.edits[*at].person.as_ref()?.key()))
        .collect();
    let mut until = super::known::newest(&read.edits);
    until.retain(|key, _| read.persons.contains_key(key) && !left.contains(key));
    until
}

/// Advances the cursors: the histories' to the newest entry read, but for
/// the oldest entry of a record left alone and every newer one, read again
/// at the next sync; the change history's to the sync's own entry. The
/// entries of the persons read and not left alone are known (§6.2.2).
async fn save_cursors(
    txn: &impl ConnectionTrait,
    link: &GeneanetLink,
    read: &Read,
    unread_entries: &[usize],
    media_left: bool,
) -> Result<(), OxidGeneError> {
    super::known::save(txn, link.tree_id, &known_but(read, unread_entries)).await?;
    let editing = match unread_entries.iter().max() {
        Some(oldest) => history::cursor_before(&read.edits, *oldest, stored(link.editing_cursor)),
        None => read.editing_cursor.or(stored(link.editing_cursor)),
    };
    let media = if media_left {
        stored(link.media_cursor)
    } else {
        read.media_cursor.or(stored(link.media_cursor))
    };
    let local_cursor = GeneanetRepo::newest_audit_entry(txn, link.tree_id).await?;
    // The link as it is now: its settings may have changed while the review
    // was open.
    let current = GeneanetRepo::link(txn, link.tree_id)
        .await?
        .unwrap_or_else(|| link.clone());
    GeneanetRepo::save_link(
        txn,
        &GeneanetLink {
            editing_cursor: kept(editing),
            media_cursor: kept(media),
            local_cursor,
            synced_at: Some(Utc::now()),
            ..current
        },
    )
    .await
}
/// What the reader's choice makes of a record.
enum Agreed {
    /// The person's agreed state (`None` deleted) and whether OxidGene
    /// writes it.
    Person(Option<Box<GwPerson>>, bool),
    Family(Option<GwFamily>, bool),
}

impl Agreed {
    fn write_local(&self) -> bool {
        matches!(self, Self::Person(_, true) | Self::Family(_, true))
    }
}

enum Plan<'a> {
    /// Its agreed state, and whether the user sends it to Geneanet.
    Settled(&'a Item, Agreed, bool),
    /// Left as it is on both sides.
    Untouched(&'a Item),
}

impl Plan<'_> {
    /// Whether it leaves aside what Geneanet changed.
    fn leaves_geneanet(&self) -> bool {
        matches!(self, Self::Untouched(item) if item.changed_there())
    }
}

fn settle(item: &Item, resolution: &Resolution) -> Result<Agreed, OxidGeneError> {
    let unsettled = |error| OxidGeneError::Validation(format!("record {}: {error}", item.id));
    Ok(match &item.merged {
        Merged::Person(three) => {
            let agreed = three
                .merge
                .resolve(resolution)
                .map_err(|error| unsettled(error.to_string()))?;
            Agreed::Person(agreed.record.map(Box::new), agreed.write_local)
        }
        Merged::Family(three) => {
            let agreed = three
                .merge
                .resolve(resolution)
                .map_err(|error| unsettled(error.to_string()))?;
            Agreed::Family(agreed.record, agreed.write_local)
        }
    })
}

/// What recording the identities and the base needs.
struct State<'a> {
    tree_id: Uuid,
    identities: &'a [GeneanetIdentity],
    entity_of: &'a HashMap<String, Uuid>,
    read: &'a Read,
}

/// The identity and base rows an applied plan writes.
struct Writes {
    tree_id: Uuid,
    identity_of: HashMap<GeneanetRecord, GeneanetIdentity>,
    inserts: Vec<GeneanetIdentity>,
    updates: Vec<GeneanetIdentity>,
    save: Vec<GeneanetBase>,
    delete: Vec<Uuid>,
    waiting: u32,
}

/// A settled record, as its base and identity see it.
struct Settled<'a> {
    item: &'a Item,
    kind: GeneanetBaseKind,
    /// The agreed state and Geneanet's, as the base stores them.
    agreed: Option<String>,
    remote: Option<String>,
    /// The local record once applied, when it exists.
    entity: Option<Uuid>,
    /// Whether the user sends it to Geneanet.
    send: bool,
}

impl Writes {
    fn push_update(&mut self, identity: GeneanetIdentity) {
        self.identity_of.insert(identity.record, identity.clone());
        self.updates.push(identity);
    }

    /// A record left alone keeps its base, marked waiting so that the next
    /// sync lists it again, and nothing sends it.
    fn untouched(&mut self, item: &Item) {
        if let Some(base) = &item.base {
            // Read in the state of its base, it takes the digest read: the
            // entries that name it are not read again.
            let digest = if item.changed_there() {
                base.digest.clone()
            } else {
                item.digest.clone()
            };
            self.save.push(GeneanetBase {
                digest,
                waiting: true,
                refusal: None,
                chosen: false,
                ..base.clone()
            });
        } else if let Some(entity) = item.entity
            && item.change == GeneanetRecordChange::CreatedInOxidgene
        {
            self.create_there(item.record(entity), false);
        }
    }

    /// The identity of a record Geneanet does not hold, without key or
    /// index, created there when `chosen`.
    fn create_there(&mut self, record: GeneanetRecord, chosen: bool) {
        match self.identity_of.get(&record).cloned() {
            Some(identity) => self.push_update(GeneanetIdentity {
                remote_key: None,
                remote_index: None,
                refusal: identity.refusal.clone().filter(|_| chosen),
                chosen,
                ..identity
            }),
            None => self.inserts.push(GeneanetIdentity {
                chosen,
                ..GeneanetIdentity::new(self.tree_id, record)
            }),
        }
    }

    fn settled(&mut self, record: &Settled<'_>) {
        match (&record.remote, record.entity) {
            (Some(remote), Some(entity)) => self.held_remotely(record, remote, entity),
            (None, Some(entity)) => self.kept_locally(record, entity),
            (remote, None) => self.gone(record.item, remote.is_some()),
        }
    }

    /// Geneanet holds the record: the base is Geneanet's state, waiting
    /// when OxidGene's differs.
    fn held_remotely(&mut self, record: &Settled<'_>, remote: &str, entity: Uuid) {
        let item = record.item;
        let is_waiting = record.agreed.as_deref() != Some(remote);
        let chosen = is_waiting && record.send;
        self.waiting += u32::from(chosen);
        self.save.push(GeneanetBase {
            id: item.base.as_ref().map_or_else(Uuid::now_v7, |b| b.id),
            tree_id: self.tree_id,
            kind: record.kind,
            entity_id: entity,
            remote_key: item.key.clone(),
            remote_index: item.index.map(i64::from),
            record: remote.to_owned(),
            format_version: canonical::FORMAT_VERSION,
            digest: item.digest.clone(),
            waiting: is_waiting,
            remote_record: None,
            refusal: None,
            chosen,
        });
        let person = record.kind == GeneanetBaseKind::Person;
        let key = item.key.clone().filter(|_| person);
        let index = item.index.map(i64::from);
        match self.identity_of.get(&record.item.record(entity)).cloned() {
            Some(mut identity) => {
                let changed = (person && identity.remote_key != key)
                    || (index.is_some() && identity.remote_index != index);
                if changed {
                    if person {
                        identity.remote_key = key;
                    }
                    identity.remote_index = index.or(identity.remote_index);
                    self.push_update(identity);
                }
            }
            None => self.inserts.push(GeneanetIdentity {
                remote_key: key,
                remote_index: index,
                ..GeneanetIdentity::new(self.tree_id, record.item.record(entity))
            }),
        }
    }

    /// Geneanet does not hold it and OxidGene keeps it: it waits to be
    /// created there.
    fn kept_locally(&mut self, record: &Settled<'_>, entity: Uuid) {
        self.waiting += 1;
        self.delete.extend(record.item.base.as_ref().map(|b| b.id));
        self.create_there(record.item.record(entity), true);
    }

    /// Deleted in OxidGene: still on Geneanet, the base waits; else the
    /// base goes.
    fn gone(&mut self, item: &Item, on_geneanet: bool) {
        match &item.base {
            Some(base) if on_geneanet => {
                self.waiting += 1;
                self.save.push(GeneanetBase {
                    waiting: true,
                    chosen: true,
                    ..base.clone()
                });
            }
            Some(base) => self.delete.push(base.id),
            None => {}
        }
    }
}

impl State<'_> {
    /// Writes the identities and the base the applied plan leaves; returns
    /// how many records wait for Geneanet.
    async fn record(
        &self,
        txn: &impl ConnectionTrait,
        plans: &[Plan<'_>],
        renames: &[(Uuid, String)],
    ) -> Result<u32, OxidGeneError> {
        let mut writes = Writes {
            tree_id: self.tree_id,
            identity_of: HashMap::new(),
            inserts: Vec::new(),
            updates: Vec::new(),
            save: Vec::new(),
            delete: Vec::new(),
            waiting: 0,
        };
        for identity in self.identities {
            writes
                .identity_of
                .entry(identity.record)
                .or_insert_with(|| identity.clone());
        }
        // Renamed persons take their new key, and every index learned is
        // kept.
        for (person, key) in renames {
            if let Some(identity) = writes.identity_of.get(&GeneanetRecord::Person(*person)) {
                let identity = GeneanetIdentity {
                    remote_key: Some(key.clone()),
                    ..identity.clone()
                };
                writes.push_update(identity);
            }
        }
        for identity in self.learned(&writes.identity_of) {
            writes.push_update(identity);
        }
        for plan in plans {
            match plan {
                Plan::Untouched(item) => writes.untouched(item),
                Plan::Settled(item, agreed, send) => {
                    if let Some(settled) = self.settled(item, agreed, *send) {
                        writes.settled(&settled);
                    }
                }
            }
        }
        for identity in &writes.updates {
            GeneanetRepo::update_identity(txn, identity).await?;
        }
        GeneanetRepo::insert_identities(txn, writes.inserts).await?;
        GeneanetRepo::delete_base(txn, self.tree_id, &writes.delete).await?;
        GeneanetRepo::save_base(txn, self.tree_id, &writes.save).await?;
        Ok(writes.waiting)
    }

    /// The person identities whose index the sync learned.
    fn learned(
        &self,
        identity_of: &HashMap<GeneanetRecord, GeneanetIdentity>,
    ) -> Vec<GeneanetIdentity> {
        identity_of
            .values()
            .filter(|identity| matches!(identity.record, GeneanetRecord::Person(_)))
            .filter_map(|identity| {
                let key = RemoteKey::parse(identity.remote_key.as_deref()?)?;
                let index = i64::from(*self.read.indexes.get(&key)?);
                (identity.remote_index != Some(index)).then(|| GeneanetIdentity {
                    remote_index: Some(index),
                    ..identity.clone()
                })
            })
            .collect()
    }

    fn settled<'a>(&self, item: &'a Item, agreed: &Agreed, send: bool) -> Option<Settled<'a>> {
        let entity = item
            .entity
            .or_else(|| self.entity_of.get(&item.id).copied());
        let (kind, agreed, remote) = match (&item.merged, agreed) {
            (Merged::Person(three), Agreed::Person(record, _)) => (
                GeneanetBaseKind::Person,
                record.as_deref().map(canonical::to_json),
                three.remote.as_ref().map(canonical::to_json),
            ),
            (Merged::Family(three), Agreed::Family(record, _)) => (
                GeneanetBaseKind::Family,
                record.as_ref().map(canonical::to_json),
                three.remote.as_ref().map(canonical::to_json),
            ),
            _ => return None,
        };
        Some(Settled {
            item,
            kind,
            entity: entity.filter(|_| agreed.is_some()),
            agreed,
            remote,
            send,
        })
    }
}

/// The persons and families the user chose to send to Geneanet, not sent
/// yet.
pub(super) async fn waiting_count(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
) -> Result<u32, OxidGeneError> {
    let count = GeneanetRepo::count_chosen_records(db, tree_id).await?;
    Ok(u32::try_from(count).unwrap_or(u32::MAX))
}

fn stored(cursor: Option<HistoryCursor>) -> Option<Cursor> {
    cursor.map(|c| Cursor {
        at: c.at,
        count: u32::try_from(c.count).unwrap_or(0),
    })
}

pub(super) fn kept(cursor: Option<Cursor>) -> Option<HistoryCursor> {
    cursor.map(|c| HistoryCursor {
        at: c.at,
        count: i32::try_from(c.count).unwrap_or(i32::MAX),
    })
}

/// The persons of the identities, by their keys.
pub(super) fn refs_of(identities: &[GeneanetIdentity]) -> Refs {
    let mut refs = Refs::default();
    for identity in identities {
        if let (GeneanetRecord::Person(person), Some(key)) =
            (identity.record, identity.remote_key.as_deref())
        {
            refs.insert(key, person);
        }
    }
    refs
}

/// The name and years of the persons the changes refer to, by their
/// references ([`GwRef`]), which only OxidGene reads.
type People = HashMap<String, String>;

/// Adds to `references` every text of `value` that has a reference's shape.
fn collect_references<'v>(value: &'v Value, references: &mut Vec<&'v str>) {
    match value {
        Value::String(text) if text.starts_with('@') || text.contains('|') => references.push(text),
        Value::Array(items) => items.iter().for_each(|v| collect_references(v, references)),
        Value::Object(map) => map.values().for_each(|v| collect_references(v, references)),
        _ => {}
    }
}

/// A change as a line of the review.
fn line(change: &FieldChange, people: &People) -> GeneanetReviewLine {
    let field = change
        .path
        .rsplit('.')
        .next()
        .unwrap_or("")
        .split('[')
        .next()
        .unwrap_or("")
        .to_owned();
    GeneanetReviewLine {
        path: change.path.clone(),
        field,
        kind: match change.kind {
            ChangeKind::TakeLocal => GeneanetChangeKind::ToGeneanet,
            ChangeKind::TakeRemote => GeneanetChangeKind::ToOxidgene,
            ChangeKind::BothSame => GeneanetChangeKind::Same,
            ChangeKind::Conflict => GeneanetChangeKind::Conflict,
        },
        base: display(&change.base, people),
        oxidgene: display(&change.local, people),
        geneanet: display(&change.remote, people),
        base_event: event_label(&change.base),
        oxidgene_event: event_label(&change.local),
        geneanet_event: event_label(&change.remote),
        of_event: event_of(&change.event),
    }
}

/// The event a change of one of its fields belongs to.
fn event_of(value: &Value) -> Option<GeneanetEventOf> {
    use oxidgene_geneanet::sync::vocabulary;
    let event = serde_json::from_value::<canonical::GwEvent>(value.clone()).ok()?;
    let date = event.date.as_ref().and_then(vocabulary::date_columns);
    Some(GeneanetEventOf {
        event: event_label(value)?,
        date_qualifier: date.as_ref().map(|d| d.qualifier).unwrap_or_default(),
        calendar: date.as_ref().map(|d| d.calendar).unwrap_or_default(),
        date_value2: date.as_ref().and_then(|d| d.value2.clone()),
        date_value: date.and_then(|d| d.value),
    })
}

/// The type of a value that is an event, or an event's type, as OxidGene
/// names it.
fn event_label(value: &Value) -> Option<GeneanetEventLabel> {
    use oxidgene_geneanet::sync::vocabulary;
    let name = serde_json::from_value::<canonical::GwEvent>(value.clone())
        .map(|event| event.name)
        .or_else(|_| serde_json::from_value::<canonical::GwEventName>(value.clone()))
        .ok()?;
    let (event_type, description) = vocabulary::event_type(&name);
    Some(GeneanetEventLabel {
        event_type,
        description,
    })
}

/// An event as text without its type, which the line names apart: its
/// date, place, source and note.
fn event_text(event: &canonical::GwEvent) -> Option<String> {
    let parts: Vec<String> = [
        event.date.as_ref().map(date_text),
        event.place.clone(),
        event.source.clone(),
        event.note.clone(),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// A value of the canonical form as text: a date as GEDCOM writes it, a
/// person by name, a list or a record as its parts.
fn display(value: &Value, people: &People) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(people.get(text).unwrap_or(text).clone()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Number(number) => Some(number.to_string()),
        Value::Array(items) => {
            let parts: Vec<String> = items.iter().filter_map(|v| display(v, people)).collect();
            (!parts.is_empty()).then(|| parts.join("; "))
        }
        Value::Object(map) => {
            if let Ok(date) = serde_json::from_value::<canonical::GwDate>(value.clone()) {
                return Some(date_text(&date));
            }
            if let Ok(event) = serde_json::from_value::<canonical::GwEvent>(value.clone()) {
                return event_text(&event);
            }
            if serde_json::from_value::<canonical::GwEventName>(value.clone()).is_ok() {
                return None;
            }
            if map.len() == 1 {
                let (variant, inner) = map.iter().next().expect("one entry");
                return match inner {
                    Value::String(text) if variant == "custom" => Some(text.clone()),
                    other => display(other, people),
                };
            }
            // Of a whole person, the sex and what is or is not so say
            // nothing without the name of their field.
            let parts: Vec<String> = map
                .iter()
                .filter(|(field, value)| *field != "sex" && !value.is_boolean())
                .filter_map(|(_, value)| display(value, people))
                .collect();
            (!parts.is_empty()).then(|| parts.join(", "))
        }
    }
}

fn date_text(date: &canonical::GwDate) -> String {
    use oxidgene_geneanet::sync::vocabulary;
    match vocabulary::date_columns(date) {
        Some(columns) => {
            let value = columns.value.unwrap_or_default();
            let qualifier = format!("{:?}", columns.qualifier).to_lowercase();
            match (columns.value2, qualifier.as_str()) {
                (Some(second), _) => format!("{qualifier} {value} – {second}"),
                (None, "exact") => value,
                (None, _) => format!("{qualifier} {value}"),
            }
        }
        None => serde_json::to_string(date).unwrap_or_default(),
    }
}

/// Gathers the review's records.
struct Builder<'a> {
    read: &'a Read,
    index: &'a Index<'a>,
    refs: Refs,
    /// Local person → identity.
    person_identity: HashMap<Uuid, &'a GeneanetIdentity>,
    family_identity: HashMap<Uuid, &'a GeneanetIdentity>,
    base_of: HashMap<(GeneanetBaseKind, Uuid), &'a GeneanetBase>,
    person_base_by_key: HashMap<&'a str, &'a GeneanetBase>,
    family_base_by_index: HashMap<i64, &'a GeneanetBase>,
    bases: &'a [GeneanetBase],
    items: Vec<Item>,
    seen: HashSet<String>,
    renamed: Vec<(Uuid, String)>,
    /// Vanished keys a rename accounts for.
    renamed_gone: HashSet<RemoteKey>,
}

impl<'a> Builder<'a> {
    fn new(
        read: &'a Read,
        identities: &'a [GeneanetIdentity],
        bases: &'a [GeneanetBase],
        index: &'a Index<'a>,
    ) -> Self {
        let mut person_identity = HashMap::new();
        let mut family_identity = HashMap::new();
        for identity in identities {
            match identity.record {
                GeneanetRecord::Person(id) => {
                    person_identity.entry(id).or_insert(identity);
                }
                GeneanetRecord::Family(id) => {
                    family_identity.entry(id).or_insert(identity);
                }
                _ => {}
            }
        }
        Self {
            read,
            index,
            refs: refs_of(identities),
            person_identity,
            family_identity,
            base_of: bases.iter().map(|b| ((b.kind, b.entity_id), b)).collect(),
            person_base_by_key: bases
                .iter()
                .filter(|b| b.kind == GeneanetBaseKind::Person)
                .filter_map(|b| Some((b.remote_key.as_deref()?, b)))
                .collect(),
            family_base_by_index: bases
                .iter()
                .filter(|b| b.kind == GeneanetBaseKind::Family)
                .filter_map(|b| Some((b.remote_index?, b)))
                .collect(),
            bases,
            items: Vec::new(),
            seen: HashSet::new(),
            renamed: Vec::new(),
            renamed_gone: HashSet::new(),
        }
    }

    fn local_only(&self, person: Uuid) -> bool {
        self.person_identity
            .get(&person)
            .is_some_and(|identity| identity.local_only)
    }

    /// Whether a spouse of the family is kept in OxidGene only: Geneanet
    /// cannot hold the family then.
    fn kept_local(&self, family: Uuid) -> bool {
        let (father, mother) = self.index.couple(family);
        [father, mother]
            .into_iter()
            .flatten()
            .any(|person| self.local_only(person))
    }

    fn has_key(&self, person: Uuid) -> bool {
        self.base_of
            .contains_key(&(GeneanetBaseKind::Person, person))
            || self.refs.key(person).is_some()
    }

    /// Whether the person has a name, GeneWeb's `?` being none.
    fn named(&self, person: Uuid) -> bool {
        self.local_person(person).is_some_and(|record| {
            [&record.first_name, &record.surname]
                .into_iter()
                .any(|part| !matches!(part.trim(), "" | "?"))
        })
    }

    /// Whether the user chose to send the record.
    fn chosen(&self, base: Option<&GeneanetBase>, identity: Option<&&GeneanetIdentity>) -> bool {
        base.is_some_and(|base| base.waiting && base.chosen)
            || (base.is_none() && identity.is_some_and(|identity| identity.chosen))
    }

    /// Finds renamed persons again (§6.3): a vanished key and a key no
    /// identity holds, matched by index or by their place among the
    /// families.
    fn renames(&mut self) {
        if self.read.changes.unknown.is_empty() {
            return;
        }
        let gone_people = self.gone_people();
        let new_people = self.new_people();
        let family_bases: Vec<GwFamily> = self
            .bases
            .iter()
            .filter(|b| b.kind == GeneanetBaseKind::Family)
            .filter_map(|b| canonical::from_json(&b.record, b.format_version).ok())
            .collect();
        let gone: Vec<Candidate<'_>> = gone_people
            .iter()
            .map(|(key, index, person)| {
                let me = GwRef::key(key);
                let mut neighbours = Neighbours::default();
                for family in &family_bases {
                    collect_neighbours(family, &me, &mut neighbours, true);
                }
                Candidate {
                    key: key.clone(),
                    index: *index,
                    person,
                    neighbours,
                }
            })
            .collect();
        let new: Vec<Candidate<'_>> = new_people
            .iter()
            .map(|(key, index, person, neighbours)| Candidate {
                key: key.clone(),
                index: *index,
                person,
                neighbours: neighbours.clone(),
            })
            .collect();
        for renamed in rename::match_renames(&gone, &new) {
            if let Renamed::Matched { gone, new } = renamed
                && let Some(person) = self.refs.person(&GwRef::key(&gone))
            {
                self.refs.rekey(&new.to_string(), person);
                self.renamed.push((person, new.to_string()));
                self.renamed_gone.insert(gone);
            }
        }
    }

    /// The keys that vanished, and those whose index a new key now has,
    /// with their base: Geneanet lists a rename under the new key alone, so
    /// the old one is in the new entries only when an earlier change listed
    /// it.
    fn gone_people(&self) -> Vec<(RemoteKey, Option<i32>, GwPerson)> {
        let changes = &self.read.changes;
        let new_indexes: HashSet<i64> = changes
            .unknown
            .iter()
            .filter_map(|key| self.read.persons.get(key))
            .map(|person| i64::from(person.index))
            .collect();
        let mut gone_keys: Vec<RemoteKey> = changes.vanished.clone();
        let renamed_by_index = self
            .bases
            .iter()
            .filter(|base| base.kind == GeneanetBaseKind::Person)
            .filter(|base| base.remote_index.is_some_and(|i| new_indexes.contains(&i)))
            .filter_map(|base| base.remote_key.as_deref().and_then(RemoteKey::parse));
        for key in renamed_by_index {
            if !changes.unknown.contains(&key) && !gone_keys.contains(&key) {
                gone_keys.push(key);
            }
        }
        gone_keys
            .into_iter()
            .filter_map(|key| {
                let base = self.person_base_by_key.get(key.to_string().as_str())?;
                let person = canonical::from_json(&base.record, base.format_version).ok()?;
                let index = base.remote_index.and_then(|i| i32::try_from(i).ok());
                Some((key, index, person))
            })
            .collect()
    }

    /// The persons read under a key no identity holds, with their index
    /// and the persons around them.
    fn new_people(&self) -> Vec<(RemoteKey, Option<i32>, GwPerson, Neighbours)> {
        self.read
            .changes
            .unknown
            .iter()
            .filter_map(|key| {
                let person = self.read.persons.get(key)?;
                let mut neighbours = Neighbours::default();
                for parent in [&person.father, &person.mother].into_iter().flatten() {
                    let r = &parent.reference;
                    let oc = u32::try_from(r.oc).unwrap_or(0);
                    neighbours
                        .parents
                        .push(GwRef::key(&RemoteKey::folded(&r.n, &r.p, oc)));
                }
                let me = GwRef::key(key);
                for family in self.read.families.values() {
                    collect_neighbours(&remote_family(family), &me, &mut neighbours, false);
                }
                Some((
                    key.clone(),
                    Some(person.index),
                    remote_person(person),
                    neighbours,
                ))
            })
            .collect()
    }

    fn local_person(&self, person: Uuid) -> Option<GwPerson> {
        let refs = &self.refs;
        self.index
            .local_person(person, &|p| refs.of(p))
            .map(|p| local::person(&p))
    }

    fn local_family(&self, family: Uuid) -> Option<GwFamily> {
        let refs = &self.refs;
        self.index
            .local_family(family, &|p| refs.of(p))
            .map(|f| local::family(&f))
    }

    fn base_person(&self, base: Option<&GeneanetBase>) -> Option<GwPerson> {
        let base = base?;
        canonical::from_json(&base.record, base.format_version).ok()
    }

    /// The edit history entries naming `keys`: their positions, and the
    /// editor and date of the newest.
    fn entries(&self, keys: &[String]) -> (Vec<usize>, Option<String>, Option<DateTime<Utc>>) {
        let positions: Vec<usize> = self
            .read
            .edits
            .iter()
            .enumerate()
            .filter(|(at, _)| !self.read.known_edits.contains(at))
            .filter(|(_, entry)| {
                entry
                    .person
                    .as_ref()
                    .is_some_and(|p| keys.contains(&p.key().to_string()))
            })
            .map(|(at, _)| at)
            .collect();
        let newest = positions.first().map(|at| &self.read.edits[*at]);
        (
            positions.clone(),
            newest.map(|e| e.editor.clone()).filter(|e| !e.is_empty()),
            newest.map(|e| e.date.and_utc()),
        )
    }

    fn persons(&mut self, changed: &[Uuid]) {
        let read = self.read;
        let merged_into = match read.changes.merged.as_slice() {
            [one] => self.refs.person(&GwRef::key(one)),
            _ => None,
        };
        // Geneanet's persons read.
        let mut keys: Vec<&RemoteKey> = read.persons.keys().collect();
        keys.sort();
        for key in keys {
            let person = &read.persons[key];
            let local = self.refs.person(&GwRef::key(key));
            self.person_item(
                Some(key.to_string()),
                local,
                Some((remote_person(person), Some(person.digest.clone()))),
                Some(person.index),
                None,
            );
        }
        // Geneanet's deletions, and vanished keys no rename accounts for.
        for key in read.changes.deleted.iter().chain(&read.changes.vanished) {
            if self.renamed_gone.contains(key) {
                continue;
            }
            let local = self.refs.person(&GwRef::key(key));
            let merged = read.changes.vanished.contains(key) && merged_into.is_some();
            self.person_item(
                Some(key.to_string()),
                local,
                None,
                None,
                merged.then_some(merged_into).flatten(),
            );
        }
        // OxidGene's changes, what waits, and Geneanet's states a link
        // found but no review settled yet.
        let waiting: Vec<Uuid> = self
            .bases
            .iter()
            .filter(|b| {
                b.kind == GeneanetBaseKind::Person && (b.waiting || b.remote_record.is_some())
            })
            .map(|b| b.entity_id)
            .collect();
        let pending: Vec<Uuid> = self
            .person_identity
            .iter()
            .filter(|(_, i)| !i.local_only && i.remote_key.is_none())
            .map(|(id, _)| *id)
            .collect();
        // A person of no name is Geneanet's unknown spouse, which no key
        // names and nothing creates.
        let mut local_ids: Vec<Uuid> = changed
            .iter()
            .chain(&pending)
            .filter(|person| self.has_key(**person) || self.named(**person))
            .chain(&waiting)
            .copied()
            .collect();
        local_ids.sort();
        local_ids.dedup();
        for person in local_ids {
            if self.local_only(person) {
                continue;
            }
            let base = self
                .base_of
                .get(&(GeneanetBaseKind::Person, person))
                .copied();
            let key = base
                .and_then(|b| b.remote_key.clone())
                .or_else(|| self.refs.key(person).map(str::to_owned));
            // Not read from Geneanet: its state is the one a link found,
            // else the base's.
            let remote = base
                .and_then(unreviewed_remote::<GwPerson>)
                .map(|p| (p, base.and_then(|b| b.digest.clone())));
            if !self.index.has_person(person) && base.is_none() {
                continue;
            }
            self.person_item(
                key,
                Some(person),
                remote,
                base.and_then(|b| b.remote_index)
                    .and_then(|i| i32::try_from(i).ok()),
                None,
            );
        }
    }

    fn person_item(
        &mut self,
        key: Option<String>,
        local: Option<Uuid>,
        remote: Option<(GwPerson, Option<String>)>,
        index: Option<i32>,
        merged_into: Option<Uuid>,
    ) {
        let id = match (local, &key) {
            (Some(person), _) => format!("p:{person}"),
            (None, Some(key)) => format!("p:{key}"),
            (None, None) => return,
        };
        if !self.seen.insert(id.clone()) {
            return;
        }
        let base = local
            .and_then(|person| {
                self.base_of
                    .get(&(GeneanetBaseKind::Person, person))
                    .copied()
            })
            .or_else(|| {
                key.as_deref()
                    .and_then(|k| self.person_base_by_key.get(k).copied())
            });
        let base_record = self.base_person(base);
        let local_record = local
            .filter(|p| self.index.has_person(*p))
            .and_then(|p| self.local_person(p));
        let (remote_record, digest) = match remote {
            Some((record, digest)) => (Some(record), digest),
            None => (None, None),
        };
        let merge = merge::merge_read(
            base_record.as_ref(),
            base.and_then(|b| b.digest.as_deref()),
            local_record.as_ref(),
            remote_record.as_ref(),
            digest.as_deref(),
        );
        if merge.outcome == Outcome::Unchanged
            && base.is_some_and(|b| b.digest == digest || remote_record.is_none())
        {
            return;
        }
        // The remote state the base takes: the read one, or the base's
        // when the digest says nothing changed there.
        let remote_state = match (&remote_record, &base_record) {
            (Some(_), Some(base_state))
                if merge::unchanged_since_base(
                    base.and_then(|b| b.digest.as_deref()),
                    digest.as_deref(),
                ) =>
            {
                Some(base_state.clone())
            }
            (read, _) => read.clone(),
        };
        let change = record_change(
            base_record.is_some(),
            local_record.is_some(),
            remote_state.is_some(),
            merged_into.is_some(),
        );
        let label = match local {
            Some(person) if self.index.has_person(person) => self.index.label(person),
            _ => remote_state
                .as_ref()
                .or(base_record.as_ref())
                .map(person_label)
                .unwrap_or_default(),
        };
        let (entries, editor, edited_at) = self.entries(key.as_slice());
        self.items.push(Item {
            id,
            entity: local.filter(|p| self.index.has_person(*p)),
            key,
            index: index.or_else(|| {
                base.and_then(|b| b.remote_index)
                    .and_then(|i| i32::try_from(i).ok())
            }),
            digest: digest.or_else(|| base.and_then(|b| b.digest.clone())),
            base: base.cloned(),
            merged: Merged::Person(Box::new(Three {
                merge,
                remote: remote_state,
            })),
            change,
            merged_into,
            label,
            editor,
            edited_at,
            entries,
            marked: false,
            chosen: self.chosen(base, local.and_then(|id| self.person_identity.get(&id))),
        });
    }

    fn families(&mut self, changed: &[Uuid]) {
        let read = self.read;
        let mut paired: HashSet<Uuid> = HashSet::new();
        // Geneanet's families read.
        for (family_index, family) in &read.families {
            let record = remote_family(family);
            let local = self.family_of_remote(*family_index, &record);
            if let Some(local) = local {
                paired.insert(local);
            }
            let base = self
                .family_base_by_index
                .get(&i64::from(*family_index))
                .copied();
            self.family_item(local, base, Some(record), Some(*family_index));
        }
        // Families deleted on Geneanet: a base family of a person whose
        // families were all read that none of them is.
        for key in &read.changes.families {
            if !read.persons.contains_key(key) {
                continue;
            }
            let me = GwRef::key(key);
            let gone: Vec<(Uuid, &GeneanetBase)> = self
                .bases
                .iter()
                .filter(|b| b.kind == GeneanetBaseKind::Family && !paired.contains(&b.entity_id))
                .filter(|b| {
                    canonical::from_json::<GwFamily>(&b.record, b.format_version).is_ok_and(|f| {
                        f.father.as_ref() == Some(&me) || f.mother.as_ref() == Some(&me)
                    })
                })
                .map(|b| (b.entity_id, b))
                .collect();
            for (family, base) in gone {
                paired.insert(family);
                let local = self.index.is_family(family).then_some(family);
                self.family_item(local.or(Some(family)), Some(base), None, None);
            }
        }
        self.local_families(changed);
    }

    /// The families OxidGene changed or created, and those that wait.
    fn local_families(&mut self, changed: &[Uuid]) {
        let pending: Vec<Uuid> = self
            .family_identity
            .iter()
            .filter(|(id, identity)| {
                !identity.local_only
                    && identity.remote_index.is_none()
                    && !self.base_of.contains_key(&(GeneanetBaseKind::Family, **id))
            })
            .map(|(id, _)| *id)
            .collect();
        let mut local_ids: Vec<Uuid> = changed
            .iter()
            .chain(&pending)
            .copied()
            .chain(
                self.bases
                    .iter()
                    .filter(|b| {
                        b.kind == GeneanetBaseKind::Family
                            && (b.waiting || b.remote_record.is_some())
                    })
                    .map(|b| b.entity_id),
            )
            .collect();
        local_ids.sort();
        local_ids.dedup();
        for family in local_ids {
            let base = self
                .base_of
                .get(&(GeneanetBaseKind::Family, family))
                .copied();
            if base.is_none() && (!self.index.is_family(family) || self.kept_local(family)) {
                continue;
            }
            let remote = base.and_then(unreviewed_remote::<GwFamily>);
            let index = base
                .and_then(|b| b.remote_index)
                .and_then(|i| i32::try_from(i).ok());
            self.family_item(Some(family), base, remote, index);
        }
    }

    /// The tree's family a family read stands for: by its identity's or
    /// base's index, else by its spouses.
    fn family_of_remote(&self, family_index: i32, record: &GwFamily) -> Option<Uuid> {
        let index = i64::from(family_index);
        if let Some((family, _)) = self
            .family_identity
            .iter()
            .find(|(_, identity)| identity.remote_index == Some(index))
        {
            return Some(*family);
        }
        if let Some(base) = self.family_base_by_index.get(&index) {
            return Some(base.entity_id);
        }
        let spouses: BTreeSet<Uuid> = [&record.father, &record.mother]
            .into_iter()
            .flatten()
            .filter_map(|r| self.refs.person(r))
            .collect();
        let first = *spouses.iter().next()?;
        self.index.unions_of(first).into_iter().find(|candidate| {
            let (f, m) = self.index.couple(*candidate);
            [f, m].into_iter().flatten().collect::<BTreeSet<Uuid>>() == spouses
        })
    }

    fn family_item(
        &mut self,
        local: Option<Uuid>,
        base: Option<&GeneanetBase>,
        remote: Option<GwFamily>,
        index: Option<i32>,
    ) {
        let base = base.or_else(|| {
            local.and_then(|family| {
                self.base_of
                    .get(&(GeneanetBaseKind::Family, family))
                    .copied()
            })
        });
        let id = match (local, index) {
            (Some(family), _) => format!("f:{family}"),
            (None, Some(index)) => format!("f:#{index}"),
            (None, None) => return,
        };
        if !self.seen.insert(id.clone()) {
            return;
        }
        let base_record: Option<GwFamily> =
            base.and_then(|b| canonical::from_json(&b.record, b.format_version).ok());
        let local_record = local.and_then(|family| self.local_family(family));
        let merge = merge::merge(base_record.as_ref(), local_record.as_ref(), remote.as_ref());
        if merge.outcome == Outcome::Unchanged && base.is_some() {
            return;
        }
        let change = record_change(
            base_record.is_some(),
            local_record.is_some(),
            remote.is_some(),
            false,
        );
        let shown = remote
            .as_ref()
            .or(base_record.as_ref())
            .or(local_record.as_ref());
        let label = shown.map(|f| self.family_label(f)).unwrap_or_default();
        let keys: Vec<String> = shown
            .map(|f| {
                [&f.father, &f.mother]
                    .into_iter()
                    .flatten()
                    .map(|r| r.0.clone())
                    .collect()
            })
            .unwrap_or_default();
        let (entries, editor, edited_at) = self.entries(&keys);
        self.items.push(Item {
            id,
            entity: local.filter(|f| self.index.is_family(*f)),
            key: None,
            index: index.or_else(|| {
                base.and_then(|b| b.remote_index)
                    .and_then(|i| i32::try_from(i).ok())
            }),
            digest: None,
            base: base.cloned(),
            merged: Merged::Family(Box::new(Three { merge, remote })),
            change,
            merged_into: None,
            label,
            editor,
            edited_at,
            entries,
            marked: false,
            chosen: self.chosen(base, local.and_then(|id| self.family_identity.get(&id))),
        });
    }

    /// The persons of the tree the changes shown refer to.
    fn people(&self) -> People {
        let mut references = Vec::new();
        for change in self.items.iter().flat_map(Item::changes_shown) {
            for side in [&change.base, &change.local, &change.remote] {
                collect_references(side, &mut references);
            }
        }
        references
            .into_iter()
            .filter_map(|text| {
                let person = self.refs.person(&GwRef(text.to_owned()))?;
                let known = self.index.has_person(person);
                known.then(|| (text.to_owned(), self.index.label(person)))
            })
            .collect()
    }

    fn family_label(&self, family: &GwFamily) -> String {
        let name = |reference: &Option<GwRef>| {
            reference.as_ref().map_or_else(
                || "?".to_owned(),
                |r| match self.refs.person(r) {
                    Some(person) if self.index.has_person(person) => self.index.label(person),
                    _ => r.0.replace('|', " ").trim().to_owned(),
                },
            )
        };
        format!("{} & {}", name(&family.father), name(&family.mother))
    }
}

/// Geneanet's state of a record not read from it: the one a link found
/// beside the base and no review settled yet (`remote_record`), else the
/// base's (docs/geneanet-sync.md §5, step 4).
fn unreviewed_remote<T: canonical::Canonical>(base: &GeneanetBase) -> Option<T> {
    let record = base.remote_record.as_deref().unwrap_or(&base.record);
    canonical::from_json(record, base.format_version).ok()
}

/// What became of a record, from which of its three states exist.
fn record_change(base: bool, local: bool, remote: bool, merged: bool) -> GeneanetRecordChange {
    match (base, local, remote) {
        (true, true, false) if merged => GeneanetRecordChange::MergedOnGeneanet,
        (true, true, false) => GeneanetRecordChange::DeletedOnGeneanet,
        (true, false, true) => GeneanetRecordChange::DeletedInOxidgene,
        (false, false, true) => GeneanetRecordChange::CreatedOnGeneanet,
        (false, true, false) => GeneanetRecordChange::CreatedInOxidgene,
        _ => GeneanetRecordChange::Changed,
    }
}

/// A canonical person's name and years.
fn person_label(person: &GwPerson) -> String {
    let (birth, death) = super::records::life_years(person);
    years_label(
        &format!("{} {}", person.first_name, person.surname),
        birth.map(|y| y.to_string()),
        death.map(|y| y.to_string()),
    )
}

/// Adds to `neighbours` who `me` is a child, spouse or parent of in
/// `family`; `parents_too` when the family's spouses count as parents.
fn collect_neighbours(
    family: &GwFamily,
    me: &GwRef,
    neighbours: &mut Neighbours,
    parents_too: bool,
) {
    let spouses: Vec<&GwRef> = [&family.father, &family.mother]
        .into_iter()
        .flatten()
        .collect();
    if spouses.contains(&me) {
        neighbours
            .spouses
            .extend(spouses.iter().filter(|s| **s != me).map(|s| (*s).clone()));
        neighbours.children.extend(family.children.iter().cloned());
    } else if parents_too && family.children.contains(me) {
        neighbours.parents.extend(spouses.into_iter().cloned());
    }
}

#[cfg(test)]
mod tests {
    use oxidgene_core::enums::EventType;
    use oxidgene_geneanet::sync::canonical::{GwEvent, GwEventName};
    use oxidgene_geneanet::sync::merge::{ChangeKind, FieldChange};
    use oxidgene_geneanet::sync::proto::write::PeventName;
    use serde_json::Value;

    use super::{People, line};

    /// An event of a line is its type apart, which the reader's language
    /// names, and the rest as text: never GeneWeb's name of the type.
    #[test]
    fn an_event_in_a_line_is_its_type_and_the_rest() {
        let event = GwEvent {
            name: GwEventName::Person(PeventName::EpersOccupation),
            date: None,
            place: Some("Town A".to_owned()),
            note: None,
            source: None,
            witnesses: Vec::new(),
        };
        let value = serde_json::to_value(&event).unwrap();
        let line = line(
            &FieldChange {
                path: "events[2]".to_owned(),
                kind: ChangeKind::TakeRemote,
                base: value.clone(),
                local: value,
                remote: Value::Null,
                event: Value::Null,
            },
            &People::new(),
        );
        assert_eq!(line.base.as_deref(), Some("Town A"));
        assert_eq!(
            line.base_event.map(|label| label.event_type),
            Some(EventType::Occupation)
        );
        assert_eq!(line.geneanet, None);
        assert_eq!(line.geneanet_event, None);
    }

    /// A person is named, never shown by their reference, and a whole
    /// record leaves out what reads as nothing without its field.
    #[test]
    fn a_line_names_the_persons_and_leaves_flags_out() {
        let people = People::from([("@id-1".to_owned(), "Child A (1835–)".to_owned())]);
        let line = line(
            &FieldChange {
                path: "children".to_owned(),
                kind: ChangeKind::TakeLocal,
                base: Value::Null,
                local: serde_json::json!(["@id-1", "branch a|child b|0"]),
                remote: serde_json::json!({
                    "first_name": "Child", "surname": "Branch A", "sex": "FEMALE", "dead": false
                }),
                event: Value::Null,
            },
            &people,
        );
        assert_eq!(
            line.oxidgene.as_deref(),
            Some("Child A (1835–); branch a|child b|0")
        );
        assert_eq!(line.geneanet.as_deref(), Some("Child, Branch A"));
    }
}
