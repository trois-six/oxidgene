//! Repository for the state of the synchronisation with a Geneanet tree
//! (docs/geneanet-sync.md §4): `geneanet_link`, `geneanet_identity`,
//! `geneanet_base` and `geneanet_held`.
//!
//! None of it is a domain record nor a cache: it is what a sync needs to
//! find a record again on the other side, and the state both sides last
//! agreed on. An identity goes with its record, by its foreign key's
//! cascade; the four tables go with their tree.

use chrono::{DateTime, NaiveDateTime, Utc};
use oxidgene_core::collections::sorted_unique;
use oxidgene_core::error::OxidGeneError;
use sea_orm::sea_query::{Expr, OnConflict};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
    QuerySelect, Set,
};
use uuid::Uuid;

use crate::entities::sea_enums::GeneanetBaseKind;
use crate::entities::{
    audit_entry, citation, event, family_child, family_spouse, geneanet_base, geneanet_held,
    geneanet_identity, geneanet_link, record_version,
};
use crate::repo::db_err;

/// Rows inserted per statement. An identity binds twelve values, so a
/// chunk stays far inside SQLite's variable limit.
const INSERT_CHUNK: usize = 500;

/// The record of the tree a Geneanet identity names.
///
/// A media page is a [`GeneanetRecord::Media`] whose row has a parent: the
/// document and each of its pages are media rows of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GeneanetRecord {
    Person(Uuid),
    Family(Uuid),
    Media(Uuid),
    MediaLink(Uuid),
    Vignette(Uuid),
}

impl GeneanetRecord {
    /// The record's id.
    #[must_use]
    pub const fn id(self) -> Uuid {
        match self {
            Self::Person(id)
            | Self::Family(id)
            | Self::Media(id)
            | Self::MediaLink(id)
            | Self::Vignette(id) => id,
        }
    }

    /// The column naming a record of this kind.
    const fn column(self) -> geneanet_identity::Column {
        match self {
            Self::Person(_) => geneanet_identity::Column::PersonId,
            Self::Family(_) => geneanet_identity::Column::FamilyId,
            Self::Media(_) => geneanet_identity::Column::MediaId,
            Self::MediaLink(_) => geneanet_identity::Column::MediaLinkId,
            Self::Vignette(_) => geneanet_identity::Column::VignetteId,
        }
    }
}

/// What names one record of the tree on Geneanet.
///
/// A person carries their GeneWeb key and, once a sync has read it, their
/// index in the base; a medium its deposit, a page its deposit and view, a
/// link or an identification box the deposit, view and reference it stands
/// for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneanetIdentity {
    pub id: Uuid,
    pub tree_id: Uuid,
    pub record: GeneanetRecord,
    /// `surname|first name|occurrence`, folded as Geneanet folds it
    /// (`oxidgene_geneanet::key`).
    pub remote_key: Option<String>,
    pub remote_index: Option<i64>,
    pub deposit_id: Option<i64>,
    pub view_id: Option<i64>,
    pub reference_id: Option<i64>,
    /// A person or family the reader left out of the synchronisation.
    pub local_only: bool,
    /// A link's or box's base: the key of the person its reference names.
    pub reference_person: Option<String>,
    /// A box's base: Geneanet's rectangle, as JSON.
    pub reference_box: Option<String>,
    /// A page's base: the hash of its transcript's text.
    pub transcript_hash: Option<String>,
    /// What keeps a record OxidGene created from being created on
    /// Geneanet, Geneanet's words or a code starting with `@`
    /// (docs/geneanet-sync.md §9.1).
    pub refusal: Option<String>,
    /// The user chose to create the record on Geneanet, or to send the
    /// medium or its changes; `false` once that is done.
    pub chosen: bool,
    /// Up to when a person's entries of Geneanet's edit history are known,
    /// which [`GeneanetRepo::mark_read`] alone moves.
    pub read_until: Option<NaiveDateTime>,
}

impl GeneanetIdentity {
    /// A new identity of `record`, naming nothing remote yet.
    #[must_use]
    pub fn new(tree_id: Uuid, record: GeneanetRecord) -> Self {
        Self {
            id: Uuid::now_v7(),
            tree_id,
            record,
            remote_key: None,
            remote_index: None,
            deposit_id: None,
            view_id: None,
            reference_id: None,
            local_only: false,
            reference_person: None,
            reference_box: None,
            transcript_hash: None,
            refusal: None,
            chosen: false,
            read_until: None,
        }
    }

    fn into_active(self) -> geneanet_identity::ActiveModel {
        let (mut person, mut family, mut media, mut link, mut vignette) =
            (None, None, None, None, None);
        match self.record {
            GeneanetRecord::Person(id) => person = Some(id),
            GeneanetRecord::Family(id) => family = Some(id),
            GeneanetRecord::Media(id) => media = Some(id),
            GeneanetRecord::MediaLink(id) => link = Some(id),
            GeneanetRecord::Vignette(id) => vignette = Some(id),
        }
        geneanet_identity::ActiveModel {
            id: Set(self.id),
            tree_id: Set(self.tree_id),
            person_id: Set(person),
            family_id: Set(family),
            media_id: Set(media),
            media_link_id: Set(link),
            vignette_id: Set(vignette),
            remote_key: Set(self.remote_key),
            remote_index: Set(self.remote_index),
            deposit_id: Set(self.deposit_id),
            view_id: Set(self.view_id),
            reference_id: Set(self.reference_id),
            local_only: Set(self.local_only),
            reference_person: Set(self.reference_person),
            reference_box: Set(self.reference_box),
            transcript_hash: Set(self.transcript_hash),
            refusal: Set(self.refusal),
            chosen: Set(self.chosen),
            read_until: Set(self.read_until),
        }
    }

    fn from_model(model: geneanet_identity::Model) -> Result<Self, OxidGeneError> {
        let record = match (
            model.person_id,
            model.family_id,
            model.media_id,
            model.media_link_id,
            model.vignette_id,
        ) {
            (Some(id), None, None, None, None) => GeneanetRecord::Person(id),
            (None, Some(id), None, None, None) => GeneanetRecord::Family(id),
            (None, None, Some(id), None, None) => GeneanetRecord::Media(id),
            (None, None, None, Some(id), None) => GeneanetRecord::MediaLink(id),
            (None, None, None, None, Some(id)) => GeneanetRecord::Vignette(id),
            _ => {
                return Err(OxidGeneError::Internal(format!(
                    "geneanet_identity row {} names no single record",
                    model.id
                )));
            }
        };
        Ok(Self {
            id: model.id,
            tree_id: model.tree_id,
            record,
            remote_key: model.remote_key,
            remote_index: model.remote_index,
            deposit_id: model.deposit_id,
            view_id: model.view_id,
            reference_id: model.reference_id,
            local_only: model.local_only,
            reference_person: model.reference_person,
            reference_box: model.reference_box,
            transcript_hash: model.transcript_hash,
            refusal: model.refusal,
            chosen: model.chosen,
            read_until: model.read_until,
        })
    }
}

/// Where a sync stopped reading one of Geneanet's histories: the date of
/// the newest entry it read, as Geneanet writes it, and how many entries of
/// that date it read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryCursor {
    pub at: NaiveDateTime,
    pub count: i32,
}

/// A tree linked to the user's Geneanet tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneanetLink {
    pub tree_id: Uuid,
    /// The GeneWeb base name.
    pub base: String,
    pub editing_cursor: Option<HistoryCursor>,
    pub media_cursor: Option<HistoryCursor>,
    /// The newest `audit_entry` of the tree the last sync covered.
    pub local_cursor: Option<Uuid>,
    pub synced_at: Option<DateTime<Utc>>,
    /// Whether record-by-record writes to Geneanet are on.
    pub record_writes: bool,
    /// Geneanet's place format for the tree.
    pub place_format: Option<String>,
    /// When OxidGene handed the user the file that replaces the Geneanet
    /// tree, until the link after the replacement (docs/geneanet-sync.md
    /// §9.2).
    pub replaced_at: Option<DateTime<Utc>>,
    /// Whether a sync imports the persons media name outside the tree
    /// (docs/geneanet-sync.md §10.1).
    pub outside_tree: bool,
}

impl GeneanetLink {
    fn from_model(model: geneanet_link::Model) -> Self {
        let cursor = |at: Option<NaiveDateTime>, count| at.map(|at| HistoryCursor { at, count });
        Self {
            tree_id: model.tree_id,
            base: model.base,
            editing_cursor: cursor(model.editing_cursor_at, model.editing_cursor_count),
            media_cursor: cursor(model.media_cursor_at, model.media_cursor_count),
            local_cursor: model.local_cursor,
            synced_at: model.synced_at,
            record_writes: model.record_writes,
            place_format: model.place_format,
            replaced_at: model.replaced_at,
            outside_tree: model.outside_tree,
        }
    }
}

/// A remote person or family as both sides agreed on it at the end of the
/// last sync.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneanetBase {
    pub id: Uuid,
    pub tree_id: Uuid,
    pub kind: GeneanetBaseKind,
    /// The local record, by id alone: the base outlives its deletion.
    pub entity_id: Uuid,
    pub remote_key: Option<String>,
    pub remote_index: Option<i64>,
    /// The record in the canonical form, as JSON.
    pub record: String,
    pub format_version: i32,
    /// The Geneanet `digest` read with the record.
    pub digest: Option<String>,
    /// OxidGene's state differs from `record` and waits to be sent.
    pub waiting: bool,
    /// Geneanet's state read since `record` was agreed and not yet
    /// reviewed, in the same form: the export's record at a link whose base
    /// an import recorded before it (docs/geneanet-sync.md §4).
    pub remote_record: Option<String>,
    /// Why Geneanet refused OxidGene's last write of the record, in
    /// Geneanet's words, or what keeps it from being written, as a code
    /// starting with `@` (docs/geneanet-sync.md §9.1).
    pub refusal: Option<String>,
    /// The user chose to send OxidGene's change; nothing waiting is sent
    /// otherwise.
    pub chosen: bool,
}

impl GeneanetBase {
    fn from_model(model: geneanet_base::Model) -> Self {
        Self {
            id: model.id,
            tree_id: model.tree_id,
            kind: model.kind,
            entity_id: model.entity_id,
            remote_key: model.remote_key,
            remote_index: model.remote_index,
            record: model.record,
            format_version: model.format_version,
            digest: model.digest,
            waiting: model.waiting,
            remote_record: model.remote_record,
            refusal: model.refusal,
            chosen: model.chosen,
        }
    }
}

/// A deposit or a reference the tree holds on Geneanet, whatever becomes of
/// its local record (docs/geneanet-sync.md §10.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneanetHeld {
    pub id: Uuid,
    pub tree_id: Uuid,
    pub deposit_id: i64,
    /// The reference and its view; `None` for the deposit itself.
    pub reference: Option<(i64, i64)>,
    /// The deposit's title.
    pub label: Option<String>,
    /// Whether the reference has a box on Geneanet.
    pub boxed: bool,
    /// The user confirmed the deletion of the deposit on Geneanet.
    pub delete_confirmed: bool,
}

/// The records of a tree its change history names after a point
/// (docs/geneanet-sync.md §6.1, step 3).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalChanges {
    /// The persons written, those whose events, names, notes or citations
    /// were, and those using a place or a source written.
    pub persons: Vec<Uuid>,
    /// The families written, and those of the persons above.
    pub families: Vec<Uuid>,
    /// The newest entry read, the next cursor; `None` when the history
    /// has none after the point.
    pub newest: Option<Uuid>,
}

/// Repository for the Geneanet synchronisation's state.
pub struct GeneanetRepo;

impl GeneanetRepo {
    /// Insert `identities`, chunked to stay within the database's parameter
    /// limit.
    pub async fn insert_identities(
        db: &impl ConnectionTrait,
        identities: Vec<GeneanetIdentity>,
    ) -> Result<(), OxidGeneError> {
        let mut identities = identities.into_iter().peekable();
        while identities.peek().is_some() {
            let chunk: Vec<_> = identities
                .by_ref()
                .take(INSERT_CHUNK)
                .map(GeneanetIdentity::into_active)
                .collect();
            geneanet_identity::Entity::insert_many(chunk)
                .exec(db)
                .await
                .map_err(db_err)?;
        }
        Ok(())
    }

    /// The identities of `record`.
    pub async fn identities_of(
        db: &impl ConnectionTrait,
        record: GeneanetRecord,
    ) -> Result<Vec<GeneanetIdentity>, OxidGeneError> {
        geneanet_identity::Entity::find()
            .filter(record.column().eq(record.id()))
            .order_by_asc(geneanet_identity::Column::Id)
            .all(db)
            .await
            .map_err(db_err)?
            .into_iter()
            .map(GeneanetIdentity::from_model)
            .collect()
    }

    /// Every identity of a tree, in creation order.
    pub async fn identities_in_tree(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<Vec<GeneanetIdentity>, OxidGeneError> {
        geneanet_identity::Entity::find()
            .filter(geneanet_identity::Column::TreeId.eq(tree_id))
            .order_by_asc(geneanet_identity::Column::Id)
            .all(db)
            .await
            .map_err(db_err)?
            .into_iter()
            .map(GeneanetIdentity::from_model)
            .collect()
    }

    /// Move the identities of `from` onto `to`, a record of the same kind:
    /// the person kept by a merge takes the identities of the person merged
    /// into it, and a link kept in place of another the identities of the
    /// one dropped.
    ///
    /// # Errors
    ///
    /// [`OxidGeneError::Internal`] when the two records are of different
    /// kinds.
    pub async fn repoint(
        db: &impl ConnectionTrait,
        from: GeneanetRecord,
        to: GeneanetRecord,
    ) -> Result<(), OxidGeneError> {
        if std::mem::discriminant(&from) != std::mem::discriminant(&to) {
            return Err(OxidGeneError::Internal(
                "an identity moves only onto a record of its own kind".to_string(),
            ));
        }
        geneanet_identity::Entity::update_many()
            .col_expr(to.column(), Expr::value(to.id()))
            .filter(from.column().eq(from.id()))
            .exec(db)
            .await
            .map_err(db_err)?;
        Ok(())
    }

    /// The link of a tree, if it is linked.
    pub async fn link(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<Option<GeneanetLink>, OxidGeneError> {
        Ok(geneanet_link::Entity::find_by_id(tree_id)
            .one(db)
            .await
            .map_err(db_err)?
            .map(GeneanetLink::from_model))
    }

    /// The link to GeneWeb base `base`, whichever tree holds it: a Geneanet
    /// account holds one tree, linked to one tree at a time.
    pub async fn link_of_base(
        db: &impl ConnectionTrait,
        base: &str,
    ) -> Result<Option<GeneanetLink>, OxidGeneError> {
        Ok(geneanet_link::Entity::find()
            .filter(geneanet_link::Column::Base.eq(base))
            .one(db)
            .await
            .map_err(db_err)?
            .map(GeneanetLink::from_model))
    }

    /// Write `link`, the tree's only one: created, or replacing the
    /// previous.
    pub async fn save_link(
        db: &impl ConnectionTrait,
        link: &GeneanetLink,
    ) -> Result<(), OxidGeneError> {
        use geneanet_link::Column;
        let model = geneanet_link::ActiveModel {
            tree_id: Set(link.tree_id),
            base: Set(link.base.clone()),
            editing_cursor_at: Set(link.editing_cursor.map(|cursor| cursor.at)),
            editing_cursor_count: Set(link.editing_cursor.map_or(0, |cursor| cursor.count)),
            media_cursor_at: Set(link.media_cursor.map(|cursor| cursor.at)),
            media_cursor_count: Set(link.media_cursor.map_or(0, |cursor| cursor.count)),
            local_cursor: Set(link.local_cursor),
            synced_at: Set(link.synced_at),
            record_writes: Set(link.record_writes),
            place_format: Set(link.place_format.clone()),
            replaced_at: Set(link.replaced_at),
            outside_tree: Set(link.outside_tree),
        };
        geneanet_link::Entity::insert(model)
            .on_conflict(
                OnConflict::column(Column::TreeId)
                    .update_columns([
                        Column::Base,
                        Column::EditingCursorAt,
                        Column::EditingCursorCount,
                        Column::MediaCursorAt,
                        Column::MediaCursorCount,
                        Column::LocalCursor,
                        Column::SyncedAt,
                        Column::RecordWrites,
                        Column::PlaceFormat,
                        Column::ReplacedAt,
                        Column::OutsideTree,
                    ])
                    .to_owned(),
            )
            .exec(db)
            .await
            .map(drop)
            .map_err(db_err)
    }

    /// Mark tree `tree_id`'s Geneanet tree as being replaced since `at`, or
    /// no longer (`None`).
    pub async fn set_replaced(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        at: Option<DateTime<Utc>>,
    ) -> Result<(), OxidGeneError> {
        geneanet_link::Entity::update_many()
            .col_expr(geneanet_link::Column::ReplacedAt, Expr::value(at))
            .filter(geneanet_link::Column::TreeId.eq(tree_id))
            .exec(db)
            .await
            .map(drop)
            .map_err(db_err)
    }

    /// Delete every base row of tree `tree_id`: a replaced Geneanet tree
    /// agrees on nothing the old base says.
    pub async fn clear_base(db: &impl ConnectionTrait, tree_id: Uuid) -> Result<(), OxidGeneError> {
        geneanet_base::Entity::delete_many()
            .filter(geneanet_base::Column::TreeId.eq(tree_id))
            .exec(db)
            .await
            .map(drop)
            .map_err(db_err)
    }

    /// Insert `rows` into the base.
    pub async fn insert_base(
        db: &impl ConnectionTrait,
        rows: &[GeneanetBase],
    ) -> Result<(), OxidGeneError> {
        for chunk in rows.chunks(INSERT_CHUNK) {
            let models = chunk.iter().map(|row| geneanet_base::ActiveModel {
                id: Set(row.id),
                tree_id: Set(row.tree_id),
                kind: Set(row.kind),
                entity_id: Set(row.entity_id),
                remote_key: Set(row.remote_key.clone()),
                remote_index: Set(row.remote_index),
                record: Set(row.record.clone()),
                format_version: Set(row.format_version),
                digest: Set(row.digest.clone()),
                waiting: Set(row.waiting),
                remote_record: Set(row.remote_record.clone()),
                refusal: Set(row.refusal.clone()),
                chosen: Set(row.chosen),
            });
            geneanet_base::Entity::insert_many(models)
                .exec(db)
                .await
                .map_err(db_err)?;
        }
        Ok(())
    }

    /// The base of a tree, in creation order.
    pub async fn base_of_tree(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<Vec<GeneanetBase>, OxidGeneError> {
        Ok(geneanet_base::Entity::find()
            .filter(geneanet_base::Column::TreeId.eq(tree_id))
            .order_by_asc(geneanet_base::Column::Id)
            .all(db)
            .await
            .map_err(db_err)?
            .into_iter()
            .map(GeneanetBase::from_model)
            .collect())
    }

    /// How many persons and families of tree `tree_id` the user chose to
    /// send and that are not sent yet: those Geneanet holds by their base,
    /// the ones to create there by their identity.
    pub async fn count_chosen_records(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<u64, OxidGeneError> {
        use geneanet_identity::Column;
        let held = geneanet_base::Entity::find()
            .filter(geneanet_base::Column::TreeId.eq(tree_id))
            .filter(geneanet_base::Column::Waiting.eq(true))
            .filter(geneanet_base::Column::Chosen.eq(true))
            .count(db)
            .await
            .map_err(db_err)?;
        let new = geneanet_identity::Entity::find()
            .filter(Column::TreeId.eq(tree_id))
            .filter(Column::Chosen.eq(true))
            .filter(
                Condition::any()
                    .add(Column::PersonId.is_not_null())
                    .add(Column::FamilyId.is_not_null()),
            )
            .count(db)
            .await
            .map_err(db_err)?;
        Ok(held + new)
    }

    /// The media of tree `tree_id` the user chose to send, pages included.
    pub async fn chosen_media(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<Vec<Uuid>, OxidGeneError> {
        use geneanet_identity::Column;
        geneanet_identity::Entity::find()
            .select_only()
            .column(Column::MediaId)
            .filter(Column::TreeId.eq(tree_id))
            .filter(Column::Chosen.eq(true))
            .filter(Column::MediaId.is_not_null())
            .order_by_asc(Column::Id)
            .into_tuple::<Uuid>()
            .all(db)
            .await
            .map_err(db_err)
    }

    /// Whether the user confirmed the deletion of a deposit of tree
    /// `tree_id` that Geneanet still holds.
    pub async fn deletion_confirmed(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<bool, OxidGeneError> {
        let confirmed = geneanet_held::Entity::find()
            .filter(geneanet_held::Column::TreeId.eq(tree_id))
            .filter(geneanet_held::Column::DeleteConfirmed.eq(true))
            .count(db)
            .await
            .map_err(db_err)?;
        Ok(confirmed > 0)
    }

    /// What the user chose of tree `tree_id` that the last writes left
    /// unwritten, with why: the bases, and the identities of what Geneanet
    /// does not hold.
    pub async fn refused(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<(Vec<GeneanetBase>, Vec<GeneanetIdentity>), OxidGeneError> {
        use geneanet_identity::Column;
        let bases = geneanet_base::Entity::find()
            .filter(geneanet_base::Column::TreeId.eq(tree_id))
            .filter(geneanet_base::Column::Waiting.eq(true))
            .filter(geneanet_base::Column::Chosen.eq(true))
            .filter(geneanet_base::Column::Refusal.is_not_null())
            .order_by_asc(geneanet_base::Column::Id)
            .all(db)
            .await
            .map_err(db_err)?
            .into_iter()
            .map(GeneanetBase::from_model)
            .collect();
        let identities = geneanet_identity::Entity::find()
            .filter(Column::TreeId.eq(tree_id))
            .filter(Column::Chosen.eq(true))
            .filter(Column::RemoteKey.is_null())
            .filter(Column::Refusal.is_not_null())
            .order_by_asc(Column::Id)
            .all(db)
            .await
            .map_err(db_err)?
            .into_iter()
            .map(GeneanetIdentity::from_model)
            .collect::<Result<_, _>>()?;
        Ok((bases, identities))
    }

    /// Rewrite `identity`, found by its id: its remote key and index, its
    /// local-only mark and its media base.
    pub async fn update_identity(
        db: &impl ConnectionTrait,
        identity: &GeneanetIdentity,
    ) -> Result<(), OxidGeneError> {
        use geneanet_identity::Column;
        geneanet_identity::Entity::update_many()
            .col_expr(Column::RemoteKey, Expr::value(identity.remote_key.clone()))
            .col_expr(Column::RemoteIndex, Expr::value(identity.remote_index))
            .col_expr(Column::LocalOnly, Expr::value(identity.local_only))
            .col_expr(
                Column::ReferencePerson,
                Expr::value(identity.reference_person.clone()),
            )
            .col_expr(
                Column::ReferenceBox,
                Expr::value(identity.reference_box.clone()),
            )
            .col_expr(
                Column::TranscriptHash,
                Expr::value(identity.transcript_hash.clone()),
            )
            .col_expr(Column::Refusal, Expr::value(identity.refusal.clone()))
            .col_expr(Column::Chosen, Expr::value(identity.chosen))
            .filter(Column::Id.eq(identity.id))
            .exec(db)
            .await
            .map(drop)
            .map_err(db_err)
    }

    /// Record that the entries of Geneanet's edit history naming the person
    /// of identity `id` are known up to `until`.
    pub async fn mark_read(
        db: &impl ConnectionTrait,
        id: Uuid,
        until: NaiveDateTime,
    ) -> Result<(), OxidGeneError> {
        use geneanet_identity::Column;
        geneanet_identity::Entity::update_many()
            .col_expr(Column::ReadUntil, Expr::value(until))
            .filter(Column::Id.eq(id))
            .exec(db)
            .await
            .map(drop)
            .map_err(db_err)
    }

    /// Delete the identities `ids` of tree `tree_id`.
    pub async fn delete_identities(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        ids: &[Uuid],
    ) -> Result<(), OxidGeneError> {
        for chunk in ids.chunks(INSERT_CHUNK) {
            geneanet_identity::Entity::delete_many()
                .filter(geneanet_identity::Column::TreeId.eq(tree_id))
                .filter(geneanet_identity::Column::Id.is_in(chunk.iter().copied()))
                .exec(db)
                .await
                .map_err(db_err)?;
        }
        Ok(())
    }

    /// Write `rows` into the base: each replaces the row of its id, or is
    /// added.
    pub async fn save_base(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        rows: &[GeneanetBase],
    ) -> Result<(), OxidGeneError> {
        let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
        Self::delete_base(db, tree_id, &ids).await?;
        Self::insert_base(db, rows).await
    }

    /// Delete the base rows `ids` of tree `tree_id`.
    pub async fn delete_base(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        ids: &[Uuid],
    ) -> Result<(), OxidGeneError> {
        for chunk in ids.chunks(INSERT_CHUNK) {
            geneanet_base::Entity::delete_many()
                .filter(geneanet_base::Column::TreeId.eq(tree_id))
                .filter(geneanet_base::Column::Id.is_in(chunk.iter().copied()))
                .exec(db)
                .await
                .map_err(db_err)?;
        }
        Ok(())
    }

    /// The deposits and references tree `tree_id` holds on Geneanet, in
    /// creation order.
    pub async fn held_in_tree(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<Vec<GeneanetHeld>, OxidGeneError> {
        Ok(geneanet_held::Entity::find()
            .filter(geneanet_held::Column::TreeId.eq(tree_id))
            .order_by_asc(geneanet_held::Column::Id)
            .all(db)
            .await
            .map_err(db_err)?
            .into_iter()
            .map(|model| GeneanetHeld {
                id: model.id,
                tree_id: model.tree_id,
                deposit_id: model.deposit_id,
                reference: model.view_id.zip(model.reference_id),
                label: model.label,
                boxed: model.boxed,
                delete_confirmed: model.delete_confirmed,
            })
            .collect())
    }

    /// Write `rows` among the deposits and references held: each replaces
    /// the row of its id, or is added.
    pub async fn save_held(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        rows: &[GeneanetHeld],
    ) -> Result<(), OxidGeneError> {
        let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
        Self::delete_held(db, tree_id, &ids).await?;
        for chunk in rows.chunks(INSERT_CHUNK) {
            let models = chunk.iter().map(|row| geneanet_held::ActiveModel {
                id: Set(row.id),
                tree_id: Set(row.tree_id),
                deposit_id: Set(row.deposit_id),
                view_id: Set(row.reference.map(|(view, _)| view)),
                reference_id: Set(row.reference.map(|(_, reference)| reference)),
                label: Set(row.label.clone()),
                boxed: Set(row.boxed),
                delete_confirmed: Set(row.delete_confirmed),
            });
            geneanet_held::Entity::insert_many(models)
                .exec(db)
                .await
                .map_err(db_err)?;
        }
        Ok(())
    }

    /// Delete the held rows `ids` of tree `tree_id`.
    pub async fn delete_held(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        ids: &[Uuid],
    ) -> Result<(), OxidGeneError> {
        for chunk in ids.chunks(INSERT_CHUNK) {
            geneanet_held::Entity::delete_many()
                .filter(geneanet_held::Column::TreeId.eq(tree_id))
                .filter(geneanet_held::Column::Id.is_in(chunk.iter().copied()))
                .exec(db)
                .await
                .map_err(db_err)?;
        }
        Ok(())
    }

    /// Unlink tree `tree_id`: delete its link and the identities naming no
    /// Geneanet record (a person left local or waiting to be created, a
    /// family's index); keep what each other record is on Geneanet — a
    /// person's key, a medium's deposit, view and reference —, which an
    /// import recorded and a new link matches by, and the base, the last
    /// state both sides agreed on, which a new link merges from; without
    /// the synchronisation's indexes, choice, waiting marks, unreviewed
    /// Geneanet states and media base (docs/geneanet-sync.md §5).
    pub async fn unlink(db: &impl ConnectionTrait, tree_id: Uuid) -> Result<(), OxidGeneError> {
        use geneanet_identity::Column;
        geneanet_base::Entity::update_many()
            .col_expr(
                geneanet_base::Column::RemoteIndex,
                Expr::value(Option::<i64>::None),
            )
            .col_expr(geneanet_base::Column::Waiting, Expr::value(false))
            .col_expr(
                geneanet_base::Column::RemoteRecord,
                Expr::value(Option::<String>::None),
            )
            .filter(geneanet_base::Column::TreeId.eq(tree_id))
            .exec(db)
            .await
            .map_err(db_err)?;
        geneanet_held::Entity::delete_many()
            .filter(geneanet_held::Column::TreeId.eq(tree_id))
            .exec(db)
            .await
            .map_err(db_err)?;
        // The link's own marks: a person left local or waiting to be
        // created, a family's index. Nothing names a Geneanet record.
        geneanet_identity::Entity::delete_many()
            .filter(Column::TreeId.eq(tree_id))
            .filter(Column::RemoteKey.is_null())
            .filter(Column::DepositId.is_null())
            .filter(Column::ViewId.is_null())
            .filter(Column::ReferenceId.is_null())
            .exec(db)
            .await
            .map_err(db_err)?;
        // What a record is on Geneanet stays, as an import recorded it; the
        // synchronisation's index, choice and media base go.
        geneanet_identity::Entity::update_many()
            .col_expr(Column::RemoteIndex, Expr::value(Option::<i64>::None))
            .col_expr(Column::LocalOnly, Expr::value(false))
            .col_expr(Column::ReferencePerson, Expr::value(Option::<String>::None))
            .col_expr(Column::ReferenceBox, Expr::value(Option::<String>::None))
            .col_expr(Column::TranscriptHash, Expr::value(Option::<String>::None))
            .filter(Column::TreeId.eq(tree_id))
            .exec(db)
            .await
            .map_err(db_err)?;
        geneanet_link::Entity::delete_by_id(tree_id)
            .exec(db)
            .await
            .map(drop)
            .map_err(db_err)
    }

    /// The newest entry of the change history of tree `tree_id`.
    pub async fn newest_audit_entry(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<Option<Uuid>, OxidGeneError> {
        audit_entry::Entity::find()
            .select_only()
            .column(audit_entry::Column::Id)
            .filter(audit_entry::Column::TreeId.eq(tree_id))
            .order_by_desc(audit_entry::Column::Id)
            .into_tuple::<Uuid>()
            .one(db)
            .await
            .map_err(db_err)
    }

    /// The persons and families of tree `tree_id` that the entries of its
    /// change history after `after` name: as their entity or subject, by a
    /// version they stored, or through a place or a source written, which
    /// changes what the persons using it say. Every family of a person
    /// named is named too.
    pub async fn changed_since(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        after: Uuid,
    ) -> Result<LocalChanges, OxidGeneError> {
        type Entry = (Uuid, String, Option<Uuid>, Option<String>, Option<Uuid>);
        let entries: Vec<Entry> = audit_entry::Entity::find()
            .select_only()
            .column(audit_entry::Column::Id)
            .column(audit_entry::Column::Entity)
            .column(audit_entry::Column::EntityId)
            .column(audit_entry::Column::Subject)
            .column(audit_entry::Column::SubjectId)
            .filter(audit_entry::Column::TreeId.eq(tree_id))
            .filter(audit_entry::Column::Id.gt(after))
            .order_by_asc(audit_entry::Column::Id)
            .into_tuple()
            .all(db)
            .await
            .map_err(db_err)?;
        let mut named = Named::default();
        for (_, entity, entity_id, subject, subject_id) in &entries {
            named.add(entity, *entity_id);
            if let Some(subject) = subject {
                named.add(subject, *subject_id);
            }
        }
        let entry_ids: Vec<Uuid> = entries.iter().map(|entry| entry.0).collect();
        for chunk in entry_ids.chunks(INSERT_CHUNK) {
            let versions: Vec<(String, Uuid)> = record_version::Entity::find()
                .select_only()
                .column(record_version::Column::RecordType)
                .column(record_version::Column::RecordId)
                .filter(record_version::Column::TreeId.eq(tree_id))
                .filter(record_version::Column::AuditEntryId.is_in(chunk.iter().copied()))
                .into_tuple()
                .all(db)
                .await
                .map_err(db_err)?;
            for (kind, id) in versions {
                named.add(&kind, Some(id));
            }
        }
        let places = std::mem::take(&mut named.places);
        named.owners(Self::event_owners(db, tree_id, event::Column::PlaceId, places).await?);
        let sources = sorted_unique(std::mem::take(&mut named.sources));
        let mut events = Vec::new();
        for chunk in sources.chunks(INSERT_CHUNK) {
            type Owners = (Option<Uuid>, Option<Uuid>, Option<Uuid>);
            let owners: Vec<Owners> = citation::Entity::find()
                .select_only()
                .column(citation::Column::PersonId)
                .column(citation::Column::FamilyId)
                .column(citation::Column::EventId)
                .filter(citation::Column::TreeId.eq(tree_id))
                .filter(citation::Column::SourceId.is_in(chunk.iter().copied()))
                .into_tuple()
                .all(db)
                .await
                .map_err(db_err)?;
            for (person, family, event) in owners {
                named.owners([(person, family)]);
                events.extend(event);
            }
        }
        named.owners(Self::event_owners(db, tree_id, event::Column::Id, events).await?);
        let persons = sorted_unique(named.persons);
        let mut families = named.families;
        families.extend(Self::families_of(db, tree_id, &persons).await?);
        Ok(LocalChanges {
            persons,
            families: sorted_unique(families),
            newest: entries.last().map(|entry| entry.0),
        })
    }

    /// The person and family owning each event whose `column` is one of
    /// `ids`.
    async fn event_owners(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        column: event::Column,
        ids: Vec<Uuid>,
    ) -> Result<Vec<(Option<Uuid>, Option<Uuid>)>, OxidGeneError> {
        let mut out = Vec::new();
        for chunk in sorted_unique(ids).chunks(INSERT_CHUNK) {
            let owners: Vec<(Option<Uuid>, Option<Uuid>)> = event::Entity::find()
                .select_only()
                .column(event::Column::PersonId)
                .column(event::Column::FamilyId)
                .filter(event::Column::TreeId.eq(tree_id))
                .filter(column.is_in(chunk.iter().copied()))
                .into_tuple()
                .all(db)
                .await
                .map_err(db_err)?;
            out.extend(owners);
        }
        Ok(out)
    }

    /// The families `persons` are spouses or children in.
    async fn families_of(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        persons: &[Uuid],
    ) -> Result<Vec<Uuid>, OxidGeneError> {
        let mut families = Vec::new();
        for chunk in persons.chunks(INSERT_CHUNK) {
            let spouses: Vec<Uuid> = family_spouse::Entity::find()
                .select_only()
                .column(family_spouse::Column::FamilyId)
                .filter(family_spouse::Column::TreeId.eq(tree_id))
                .filter(family_spouse::Column::PersonId.is_in(chunk.iter().copied()))
                .into_tuple()
                .all(db)
                .await
                .map_err(db_err)?;
            families.extend(spouses);
            let children: Vec<Uuid> = family_child::Entity::find()
                .select_only()
                .column(family_child::Column::FamilyId)
                .filter(family_child::Column::TreeId.eq(tree_id))
                .filter(family_child::Column::PersonId.is_in(chunk.iter().copied()))
                .into_tuple()
                .all(db)
                .await
                .map_err(db_err)?;
            families.extend(children);
        }
        Ok(families)
    }
}

/// The records change history entries name, by kind.
#[derive(Default)]
struct Named {
    persons: Vec<Uuid>,
    families: Vec<Uuid>,
    places: Vec<Uuid>,
    sources: Vec<Uuid>,
}

impl Named {
    fn add(&mut self, kind: &str, id: Option<Uuid>) {
        let Some(id) = id else {
            return;
        };
        match kind {
            "person" => self.persons.push(id),
            "family" => self.families.push(id),
            "place" => self.places.push(id),
            "source" => self.sources.push(id),
            _ => {}
        }
    }

    fn owners(&mut self, owners: impl IntoIterator<Item = (Option<Uuid>, Option<Uuid>)>) {
        for (person, family) in owners {
            self.persons.extend(person);
            self.families.extend(family);
        }
    }
}
