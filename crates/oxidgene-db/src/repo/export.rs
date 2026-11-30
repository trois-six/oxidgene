//! The rows an export reads, a page at a time (docs/architecture.md §6.2):
//! a tree's records of one table in pages of their ids (keyset on the
//! `(tree_id, id)` indexes), and the rows that hang from a page of records,
//! read by the indexed column naming them.
//!
//! The pages of a tree's records filter by tree; the rows read by the ids
//! of a page do not, the ids being the tree's own (see [`rows_in`]). The
//! rows come in no particular order: the export orders each page itself.

use oxidgene_core::error::OxidGeneError;
use oxidgene_core::types::{
    Citation, Event, EventWitness, Family, FamilyChild, FamilySpouse, GedcomKept, KeptEntityKind,
    Media, MediaLink, Note, Person, PersonName, Place, Repository, Source, SourceRepository,
    Vignette,
};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect};
use uuid::Uuid;

use crate::entities::{
    citation, event, event_witness, family, family_child, family_spouse, gedcom_kept, media,
    media_link, note, person, place, repository, source, source_repository, vignette,
};
use crate::repo::batch::in_chunks;
use crate::repo::db_err;

/// The record a row hangs from, by the column naming it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportAnchor {
    Person,
    Family,
    Event,
    Source,
    Repository,
    Media,
}

/// The rows of tree `tree_id` whose `id_col` follows `after`, at most
/// `limit` of them, in id order.
async fn keyset<E: EntityTrait>(
    db: &impl ConnectionTrait,
    tree_col: E::Column,
    id_col: E::Column,
    tree_id: Uuid,
    after: Option<Uuid>,
    limit: u64,
) -> Result<Vec<E::Model>, OxidGeneError> {
    let mut query = E::find().filter(tree_col.eq(tree_id));
    if let Some(after) = after {
        query = query.filter(id_col.gt(after));
    }
    query
        .order_by_asc(id_col)
        .limit(limit)
        .all(db)
        .await
        .map_err(db_err)
}

/// The ids [`keyset`] reads, alone.
async fn keyset_ids<E: EntityTrait>(
    db: &impl ConnectionTrait,
    tree_col: E::Column,
    id_col: E::Column,
    tree_id: Uuid,
    after: Option<Uuid>,
    limit: u64,
) -> Result<Vec<Uuid>, OxidGeneError> {
    let mut query = E::find()
        .select_only()
        .column(id_col)
        .filter(tree_col.eq(tree_id));
    if let Some(after) = after {
        query = query.filter(id_col.gt(after));
    }
    query
        .order_by_asc(id_col)
        .limit(limit)
        .into_tuple::<Uuid>()
        .all(db)
        .await
        .map_err(db_err)
}

/// The rows whose `col` is one of `ids`. The ids are a tree's own already:
/// a filter by tree would let the database read the tree's rows through
/// their `(tree_id, …)` index rather than the rows named through the
/// index of `col`, and the whole tree for every page.
async fn rows_in<E: EntityTrait>(
    db: &impl ConnectionTrait,
    col: E::Column,
    ids: &[Uuid],
) -> Result<Vec<E::Model>, OxidGeneError> {
    in_chunks(ids, |chunk| async move {
        E::find()
            .filter(col.is_in(chunk))
            .all(db)
            .await
            .map_err(db_err)
    })
    .await
}

/// The reads of an export.
pub struct ExportRepo;

impl ExportRepo {
    // ── Pages of a tree's records ───────────────────────────────────────

    /// A page of the ids of a tree's persons, after `after`.
    pub async fn person_ids(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Uuid>, OxidGeneError> {
        use person::Column;
        keyset_ids::<person::Entity>(db, Column::TreeId, Column::Id, tree_id, after, limit).await
    }

    /// A page of the ids of a tree's families.
    pub async fn family_ids(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Uuid>, OxidGeneError> {
        use family::Column;
        keyset_ids::<family::Entity>(db, Column::TreeId, Column::Id, tree_id, after, limit).await
    }

    /// A page of the ids of a tree's sources.
    pub async fn source_ids(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Uuid>, OxidGeneError> {
        use source::Column;
        keyset_ids::<source::Entity>(db, Column::TreeId, Column::Id, tree_id, after, limit).await
    }

    /// A page of the ids of a tree's repositories.
    pub async fn repository_ids(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Uuid>, OxidGeneError> {
        use repository::Column;
        keyset_ids::<repository::Entity>(db, Column::TreeId, Column::Id, tree_id, after, limit)
            .await
    }

    /// A page of the ids of a tree's places.
    pub async fn place_ids(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Uuid>, OxidGeneError> {
        use place::Column;
        keyset_ids::<place::Entity>(db, Column::TreeId, Column::Id, tree_id, after, limit).await
    }

    /// A page of the ids of a tree's media, documents and pages.
    pub async fn media_ids(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Uuid>, OxidGeneError> {
        use media::Column;
        keyset_ids::<media::Entity>(db, Column::TreeId, Column::Id, tree_id, after, limit).await
    }

    /// A page of a tree's persons, without their tags.
    pub async fn persons_page(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Person>, OxidGeneError> {
        use person::Column;
        let models =
            keyset::<person::Entity>(db, Column::TreeId, Column::Id, tree_id, after, limit).await?;
        Ok(models.into_iter().map(super::person::into_domain).collect())
    }

    /// A page of a tree's families, without their tags.
    pub async fn families_page(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Family>, OxidGeneError> {
        use family::Column;
        let models =
            keyset::<family::Entity>(db, Column::TreeId, Column::Id, tree_id, after, limit).await?;
        Ok(models.into_iter().map(super::family::into_domain).collect())
    }

    /// A page of a tree's spouse links.
    pub async fn family_spouses_page(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<FamilySpouse>, OxidGeneError> {
        use family_spouse::Column;
        let models =
            keyset::<family_spouse::Entity>(db, Column::TreeId, Column::Id, tree_id, after, limit)
                .await?;
        Ok(models
            .into_iter()
            .map(super::family_spouse::into_domain)
            .collect())
    }

    /// A page of a tree's events, without their tags and spouse ages.
    pub async fn events_page(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Event>, OxidGeneError> {
        use event::Column;
        let models =
            keyset::<event::Entity>(db, Column::TreeId, Column::Id, tree_id, after, limit).await?;
        Ok(models.into_iter().map(super::event::into_domain).collect())
    }

    /// A page of a tree's places, with their tags.
    pub async fn places_page(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Place>, OxidGeneError> {
        use place::Column;
        let models =
            keyset::<place::Entity>(db, Column::TreeId, Column::Id, tree_id, after, limit).await?;
        super::place::hydrate(
            db,
            models.into_iter().map(super::place::into_domain).collect(),
        )
        .await
    }

    /// A page of a tree's citations, without their tags.
    pub async fn citations_page(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Citation>, OxidGeneError> {
        use citation::Column;
        let models =
            keyset::<citation::Entity>(db, Column::TreeId, Column::Id, tree_id, after, limit)
                .await?;
        Ok(models
            .into_iter()
            .map(super::citation::into_domain)
            .collect())
    }

    /// A page of a tree's media, documents and pages, with their tags.
    pub async fn media_page(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Media>, OxidGeneError> {
        use media::Column;
        let models =
            keyset::<media::Entity>(db, Column::TreeId, Column::Id, tree_id, after, limit).await?;
        let mut media: Vec<Media> = models.into_iter().map(super::media::into_domain).collect();
        super::media::hydrate_tags(db, &mut media).await?;
        Ok(media)
    }

    /// A page of a tree's notes, without their tags.
    pub async fn notes_page(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Note>, OxidGeneError> {
        use note::Column;
        let models =
            keyset::<note::Entity>(db, Column::TreeId, Column::Id, tree_id, after, limit).await?;
        Ok(models.into_iter().map(super::note::into_domain).collect())
    }

    /// A page of a tree's notes of a shared group, with their tags.
    pub async fn shared_notes_page(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Note>, OxidGeneError> {
        use note::Column;
        let mut query = note::Entity::find()
            .filter(Column::TreeId.eq(tree_id))
            .filter(Column::SharedGroup.is_not_null());
        if let Some(after) = after {
            query = query.filter(Column::Id.gt(after));
        }
        let models = query
            .order_by_asc(Column::Id)
            .limit(limit)
            .all(db)
            .await
            .map_err(db_err)?;
        super::note::hydrate(
            db,
            models.into_iter().map(super::note::into_domain).collect(),
        )
        .await
    }

    /// A page of a tree's kept GEDCOM rows.
    pub async fn kept_page(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<GedcomKept>, OxidGeneError> {
        use gedcom_kept::Column;
        keyset::<gedcom_kept::Entity>(db, Column::TreeId, Column::Id, tree_id, after, limit)
            .await?
            .into_iter()
            .map(gedcom_kept::Model::into_domain)
            .collect()
    }

    // ── Records by id ───────────────────────────────────────────────────

    /// The persons `ids`, with their tags.
    pub async fn persons(
        db: &impl ConnectionTrait,
        ids: &[Uuid],
    ) -> Result<Vec<Person>, OxidGeneError> {
        use person::Column;
        let models = rows_in::<person::Entity>(db, Column::Id, ids).await?;
        let mut persons: Vec<Person> = models.into_iter().map(super::person::into_domain).collect();
        super::person::hydrate_all_tags(db, &mut persons).await?;
        Ok(persons)
    }

    /// The families `ids`, with their tags.
    pub async fn families(
        db: &impl ConnectionTrait,
        ids: &[Uuid],
    ) -> Result<Vec<Family>, OxidGeneError> {
        use family::Column;
        let models = rows_in::<family::Entity>(db, Column::Id, ids).await?;
        let mut families: Vec<Family> =
            models.into_iter().map(super::family::into_domain).collect();
        super::family::hydrate_all_tags(db, &mut families).await?;
        Ok(families)
    }

    /// The events `ids`, with their tags and spouse ages.
    pub async fn events(
        db: &impl ConnectionTrait,
        ids: &[Uuid],
    ) -> Result<Vec<Event>, OxidGeneError> {
        Self::events_by(db, event::Column::Id, ids).await
    }

    /// The events of the persons `ids`, with their tags and spouse ages.
    pub async fn events_of_persons(
        db: &impl ConnectionTrait,
        ids: &[Uuid],
    ) -> Result<Vec<Event>, OxidGeneError> {
        Self::events_by(db, event::Column::PersonId, ids).await
    }

    /// The events of the families `ids`, with their tags and spouse ages.
    pub async fn events_of_families(
        db: &impl ConnectionTrait,
        ids: &[Uuid],
    ) -> Result<Vec<Event>, OxidGeneError> {
        Self::events_by(db, event::Column::FamilyId, ids).await
    }

    async fn events_by(
        db: &impl ConnectionTrait,
        col: event::Column,
        ids: &[Uuid],
    ) -> Result<Vec<Event>, OxidGeneError> {
        let models = rows_in::<event::Entity>(db, col, ids).await?;
        super::event::hydrate(
            db,
            models.into_iter().map(super::event::into_domain).collect(),
        )
        .await
    }

    /// The events naming the places `ids`, without their tags.
    pub async fn events_naming_places(
        db: &impl ConnectionTrait,
        ids: &[Uuid],
    ) -> Result<Vec<Event>, OxidGeneError> {
        use event::Column;
        let models = rows_in::<event::Entity>(db, Column::PlaceId, ids).await?;
        Ok(models.into_iter().map(super::event::into_domain).collect())
    }

    /// The places `ids`, with their tags.
    pub async fn places(
        db: &impl ConnectionTrait,
        ids: &[Uuid],
    ) -> Result<Vec<Place>, OxidGeneError> {
        use place::Column;
        let models = rows_in::<place::Entity>(db, Column::Id, ids).await?;
        super::place::hydrate(
            db,
            models.into_iter().map(super::place::into_domain).collect(),
        )
        .await
    }

    /// The sources `ids`, with their tags.
    pub async fn sources(
        db: &impl ConnectionTrait,
        ids: &[Uuid],
    ) -> Result<Vec<Source>, OxidGeneError> {
        use source::Column;
        let models = rows_in::<source::Entity>(db, Column::Id, ids).await?;
        super::source::hydrate(
            db,
            models.into_iter().map(super::source::into_domain).collect(),
        )
        .await
    }

    /// The repositories `ids`, with their tags.
    pub async fn repositories(
        db: &impl ConnectionTrait,
        ids: &[Uuid],
    ) -> Result<Vec<Repository>, OxidGeneError> {
        use repository::Column;
        let models = rows_in::<repository::Entity>(db, Column::Id, ids).await?;
        super::repository::hydrate(
            db,
            models
                .into_iter()
                .map(super::repository::into_domain)
                .collect(),
        )
        .await
    }

    /// The media `ids`, with their tags.
    pub async fn media(
        db: &impl ConnectionTrait,
        ids: &[Uuid],
    ) -> Result<Vec<Media>, OxidGeneError> {
        Self::media_by(db, media::Column::Id, ids).await
    }

    /// The pages of the documents `ids`, with their tags.
    pub async fn pages_of(
        db: &impl ConnectionTrait,
        ids: &[Uuid],
    ) -> Result<Vec<Media>, OxidGeneError> {
        Self::media_by(db, media::Column::ParentMediaId, ids).await
    }

    async fn media_by(
        db: &impl ConnectionTrait,
        col: media::Column,
        ids: &[Uuid],
    ) -> Result<Vec<Media>, OxidGeneError> {
        let models = rows_in::<media::Entity>(db, col, ids).await?;
        let mut media: Vec<Media> = models.into_iter().map(super::media::into_domain).collect();
        super::media::hydrate_tags(db, &mut media).await?;
        Ok(media)
    }

    // ── Rows hanging from records ───────────────────────────────────────

    /// The names of the persons `ids`.
    pub async fn names_of(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        ids: &[Uuid],
    ) -> Result<Vec<PersonName>, OxidGeneError> {
        super::PersonNameRepo::list_by_persons_in_tree(db, tree_id, ids).await
    }

    /// The spouse links of the persons (`by_family` false) or of the
    /// families `ids`.
    pub async fn family_spouses(
        db: &impl ConnectionTrait,
        by_family: bool,
        ids: &[Uuid],
    ) -> Result<Vec<FamilySpouse>, OxidGeneError> {
        use family_spouse::Column;
        let col = if by_family {
            Column::FamilyId
        } else {
            Column::PersonId
        };
        let models = rows_in::<family_spouse::Entity>(db, col, ids).await?;
        Ok(models
            .into_iter()
            .map(super::family_spouse::into_domain)
            .collect())
    }

    /// The child links of the persons (`by_family` false) or of the
    /// families `ids`.
    pub async fn family_children(
        db: &impl ConnectionTrait,
        by_family: bool,
        ids: &[Uuid],
    ) -> Result<Vec<FamilyChild>, OxidGeneError> {
        use family_child::Column;
        let col = if by_family {
            Column::FamilyId
        } else {
            Column::PersonId
        };
        let models = rows_in::<family_child::Entity>(db, col, ids).await?;
        Ok(models
            .into_iter()
            .map(super::family_child::into_domain)
            .collect())
    }

    /// The witnesses of the events (`by_event`) or the witness rows of the
    /// persons `ids`.
    pub async fn witnesses(
        db: &impl ConnectionTrait,
        by_event: bool,
        ids: &[Uuid],
    ) -> Result<Vec<EventWitness>, OxidGeneError> {
        use event_witness::Column;
        let col = if by_event {
            Column::EventId
        } else {
            Column::PersonId
        };
        let models = rows_in::<event_witness::Entity>(db, col, ids).await?;
        Ok(models
            .into_iter()
            .map(super::event_witness::into_domain)
            .collect())
    }

    /// The links of the sources `ids` to their repositories.
    pub async fn source_repositories(
        db: &impl ConnectionTrait,
        ids: &[Uuid],
    ) -> Result<Vec<SourceRepository>, OxidGeneError> {
        use source_repository::Column;
        let models = rows_in::<source_repository::Entity>(db, Column::SourceId, ids).await?;
        Ok(models
            .into_iter()
            .map(super::repository::link_into_domain)
            .collect())
    }

    /// The citations of the records `ids` of `anchor`, with their tags.
    pub async fn citations(
        db: &impl ConnectionTrait,
        anchor: ExportAnchor,
        ids: &[Uuid],
    ) -> Result<Vec<Citation>, OxidGeneError> {
        use citation::Column;
        let col = match anchor {
            ExportAnchor::Person => Column::PersonId,
            ExportAnchor::Family => Column::FamilyId,
            ExportAnchor::Event => Column::EventId,
            ExportAnchor::Source => Column::SourceId,
            // A repository or a medium holds no citation.
            ExportAnchor::Repository | ExportAnchor::Media => return Ok(Vec::new()),
        };
        let models = rows_in::<citation::Entity>(db, col, ids).await?;
        super::citation::hydrate(
            db,
            models
                .into_iter()
                .map(super::citation::into_domain)
                .collect(),
        )
        .await
    }

    /// The notes of the records `ids` of `anchor`, with their tags.
    pub async fn notes(
        db: &impl ConnectionTrait,
        anchor: ExportAnchor,
        ids: &[Uuid],
    ) -> Result<Vec<Note>, OxidGeneError> {
        use note::Column;
        let col = match anchor {
            ExportAnchor::Person => Column::PersonId,
            ExportAnchor::Family => Column::FamilyId,
            ExportAnchor::Event => Column::EventId,
            ExportAnchor::Source => Column::SourceId,
            ExportAnchor::Repository => Column::RepositoryId,
            ExportAnchor::Media => Column::MediaId,
        };
        let models = rows_in::<note::Entity>(db, col, ids).await?;
        super::note::hydrate(
            db,
            models.into_iter().map(super::note::into_domain).collect(),
        )
        .await
    }

    /// The media links of the records `ids` of `anchor`.
    pub async fn media_links(
        db: &impl ConnectionTrait,
        anchor: ExportAnchor,
        ids: &[Uuid],
    ) -> Result<Vec<MediaLink>, OxidGeneError> {
        use media_link::Column;
        let col = match anchor {
            ExportAnchor::Person => Column::PersonId,
            ExportAnchor::Family => Column::FamilyId,
            ExportAnchor::Event => Column::EventId,
            ExportAnchor::Source => Column::SourceId,
            ExportAnchor::Media => Column::MediaId,
            // A repository shows no medium.
            ExportAnchor::Repository => return Ok(Vec::new()),
        };
        let models = rows_in::<media_link::Entity>(db, col, ids).await?;
        Ok(models
            .into_iter()
            .map(super::media_link::into_domain)
            .collect())
    }

    /// The crops of the records `ids` of `anchor`: of persons, events or
    /// media.
    pub async fn vignettes(
        db: &impl ConnectionTrait,
        anchor: ExportAnchor,
        ids: &[Uuid],
    ) -> Result<Vec<Vignette>, OxidGeneError> {
        use vignette::Column;
        let col = match anchor {
            ExportAnchor::Person => Column::PersonId,
            ExportAnchor::Event => Column::EventId,
            ExportAnchor::Media => Column::MediaId,
            // A crop names no family, source or repository.
            ExportAnchor::Family | ExportAnchor::Source | ExportAnchor::Repository => {
                return Ok(Vec::new());
            }
        };
        let models = rows_in::<vignette::Entity>(db, col, ids).await?;
        Ok(models
            .into_iter()
            .map(super::vignette::into_domain)
            .collect())
    }

    /// The kept GEDCOM rows of the entities `ids` of `kind`.
    pub async fn kept(
        db: &impl ConnectionTrait,
        kind: KeptEntityKind,
        ids: &[Uuid],
    ) -> Result<Vec<GedcomKept>, OxidGeneError> {
        use gedcom_kept::Column;
        in_chunks(ids, |chunk| async move {
            gedcom_kept::Entity::find()
                .filter(Column::EntityKind.eq(kind.as_str()))
                .filter(Column::EntityId.is_in(chunk))
                .all(db)
                .await
                .map_err(db_err)?
                .into_iter()
                .map(gedcom_kept::Model::into_domain)
                .collect()
        })
        .await
    }
}
