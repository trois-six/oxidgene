//! The rows an export reads (docs/architecture.md §6.2): a tree's rows one
//! table at a time, a page of them at a time in id order (keyset on the
//! `(tree_id, id)` indexes), and the rows of the tables without such an
//! index read by the ids of a page of their parents, through the index of
//! the column naming them — every row of the tree once, as reading the
//! tree whole does, in pages.

use oxidgene_core::error::OxidGeneError;
use oxidgene_core::types::{
    Citation, Event, EventWitness, Family, FamilyChild, FamilySpouse, GedcomKept, Media, MediaLink,
    Note, Person, PersonName, Place, Repository, Source, SourceRepository, Vignette,
};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect};
use uuid::Uuid;

use crate::entities::{
    citation, event, event_witness, family, family_child, family_spouse, gedcom_kept, media,
    media_link, note, person, place, repository, source, source_repository, vignette,
};
use crate::repo::batch::in_chunks;
use crate::repo::db_err;

/// The rows of a tree of `page`, in id order.
async fn keyset<E: EntityTrait>(
    db: &impl ConnectionTrait,
    tree_col: E::Column,
    id_col: E::Column,
    page: KeysetPage,
) -> Result<Vec<E::Model>, OxidGeneError> {
    let mut query = E::find().filter(tree_col.eq(page.tree_id));
    if let Some(after) = page.after {
        query = query.filter(id_col.gt(after));
    }
    query
        .order_by_asc(id_col)
        .limit(page.limit)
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

/// A page of a tree's rows of one table, `limit` at most after `after`, in
/// id order.
#[derive(Debug, Clone, Copy)]
pub struct KeysetPage {
    pub tree_id: Uuid,
    pub after: Option<Uuid>,
    pub limit: u64,
}

macro_rules! ids_page {
    ($name:ident, $entity:ident, $what:literal) => {
        #[doc = concat!("A page of the ids of a tree's ", $what, ".")]
        pub async fn $name(
            db: &impl ConnectionTrait,
            page: KeysetPage,
        ) -> Result<Vec<Uuid>, OxidGeneError> {
            use $entity::Column;
            keyset_ids::<$entity::Entity>(
                db,
                Column::TreeId,
                Column::Id,
                page.tree_id,
                page.after,
                page.limit,
            )
            .await
        }
    };
}

impl ExportRepo {
    ids_page!(person_ids, person, "persons");
    ids_page!(family_ids, family, "families");
    ids_page!(source_ids, source, "sources");
    ids_page!(repository_ids, repository, "repositories");

    /// A page of a tree's persons, with their tags.
    pub async fn persons_page(
        db: &impl ConnectionTrait,
        page: KeysetPage,
    ) -> Result<Vec<Person>, OxidGeneError> {
        use person::Column;
        let models = keyset::<person::Entity>(db, Column::TreeId, Column::Id, page).await?;
        let mut persons: Vec<Person> = models.into_iter().map(super::person::into_domain).collect();
        super::person::hydrate_all_tags(db, &mut persons).await?;
        Ok(persons)
    }

    /// A page of a tree's families, with their tags.
    pub async fn families_page(
        db: &impl ConnectionTrait,
        page: KeysetPage,
    ) -> Result<Vec<Family>, OxidGeneError> {
        use family::Column;
        let models = keyset::<family::Entity>(db, Column::TreeId, Column::Id, page).await?;
        let mut families: Vec<Family> =
            models.into_iter().map(super::family::into_domain).collect();
        super::family::hydrate_all_tags(db, &mut families).await?;
        Ok(families)
    }

    /// A page of a tree's spouse links.
    pub async fn family_spouses_page(
        db: &impl ConnectionTrait,
        page: KeysetPage,
    ) -> Result<Vec<FamilySpouse>, OxidGeneError> {
        use family_spouse::Column;
        let models = keyset::<family_spouse::Entity>(db, Column::TreeId, Column::Id, page).await?;
        Ok(models
            .into_iter()
            .map(super::family_spouse::into_domain)
            .collect())
    }

    /// A page of a tree's events, with their tags and spouse ages.
    pub async fn events_page(
        db: &impl ConnectionTrait,
        page: KeysetPage,
    ) -> Result<Vec<Event>, OxidGeneError> {
        use event::Column;
        let models = keyset::<event::Entity>(db, Column::TreeId, Column::Id, page).await?;
        super::event::hydrate(
            db,
            models.into_iter().map(super::event::into_domain).collect(),
        )
        .await
    }

    /// A page of a tree's places, with their tags.
    pub async fn places_page(
        db: &impl ConnectionTrait,
        page: KeysetPage,
    ) -> Result<Vec<Place>, OxidGeneError> {
        use place::Column;
        let models = keyset::<place::Entity>(db, Column::TreeId, Column::Id, page).await?;
        super::place::hydrate(
            db,
            models.into_iter().map(super::place::into_domain).collect(),
        )
        .await
    }

    /// A page of a tree's citations, with their tags.
    pub async fn citations_page(
        db: &impl ConnectionTrait,
        page: KeysetPage,
    ) -> Result<Vec<Citation>, OxidGeneError> {
        use citation::Column;
        let models = keyset::<citation::Entity>(db, Column::TreeId, Column::Id, page).await?;
        super::citation::hydrate(
            db,
            models
                .into_iter()
                .map(super::citation::into_domain)
                .collect(),
        )
        .await
    }

    /// A page of a tree's media, documents and pages, with their tags.
    pub async fn media_page(
        db: &impl ConnectionTrait,
        page: KeysetPage,
    ) -> Result<Vec<Media>, OxidGeneError> {
        use media::Column;
        let models = keyset::<media::Entity>(db, Column::TreeId, Column::Id, page).await?;
        let mut media: Vec<Media> = models.into_iter().map(super::media::into_domain).collect();
        super::media::hydrate_tags(db, &mut media).await?;
        Ok(media)
    }

    /// A page of a tree's notes, with their tags.
    pub async fn notes_page(
        db: &impl ConnectionTrait,
        page: KeysetPage,
    ) -> Result<Vec<Note>, OxidGeneError> {
        use note::Column;
        let models = keyset::<note::Entity>(db, Column::TreeId, Column::Id, page).await?;
        super::note::hydrate(
            db,
            models.into_iter().map(super::note::into_domain).collect(),
        )
        .await
    }

    /// A page of a tree's sources, with their tags.
    pub async fn sources_page(
        db: &impl ConnectionTrait,
        page: KeysetPage,
    ) -> Result<Vec<Source>, OxidGeneError> {
        use source::Column;
        let models = keyset::<source::Entity>(db, Column::TreeId, Column::Id, page).await?;
        super::source::hydrate(
            db,
            models.into_iter().map(super::source::into_domain).collect(),
        )
        .await
    }

    /// A page of a tree's repositories, with their tags.
    pub async fn repositories_page(
        db: &impl ConnectionTrait,
        page: KeysetPage,
    ) -> Result<Vec<Repository>, OxidGeneError> {
        use repository::Column;
        let models = keyset::<repository::Entity>(db, Column::TreeId, Column::Id, page).await?;
        super::repository::hydrate(
            db,
            models
                .into_iter()
                .map(super::repository::into_domain)
                .collect(),
        )
        .await
    }

    /// A page of a tree's kept GEDCOM rows.
    pub async fn kept_page(
        db: &impl ConnectionTrait,
        page: KeysetPage,
    ) -> Result<Vec<GedcomKept>, OxidGeneError> {
        use gedcom_kept::Column;
        keyset::<gedcom_kept::Entity>(db, Column::TreeId, Column::Id, page)
            .await?
            .into_iter()
            .map(gedcom_kept::Model::into_domain)
            .collect()
    }

    // ── Rows of the tables without a (tree_id, id) index ────────────────

    /// The names of the persons `ids` of tree `tree_id`.
    pub async fn names_of(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        ids: &[Uuid],
    ) -> Result<Vec<PersonName>, OxidGeneError> {
        super::PersonNameRepo::list_by_persons_in_tree(db, tree_id, ids).await
    }

    /// The child links of the persons `ids`.
    pub async fn children_of(
        db: &impl ConnectionTrait,
        ids: &[Uuid],
    ) -> Result<Vec<FamilyChild>, OxidGeneError> {
        let col = family_child::Column::PersonId;
        let models = rows_in::<family_child::Entity>(db, col, ids).await?;
        Ok(models
            .into_iter()
            .map(super::family_child::into_domain)
            .collect())
    }

    /// The witnesses of the events `ids`.
    pub async fn witnesses_of(
        db: &impl ConnectionTrait,
        ids: &[Uuid],
    ) -> Result<Vec<EventWitness>, OxidGeneError> {
        let col = event_witness::Column::EventId;
        let models = rows_in::<event_witness::Entity>(db, col, ids).await?;
        Ok(models
            .into_iter()
            .map(super::event_witness::into_domain)
            .collect())
    }

    /// The links of the sources `ids` to their repositories.
    pub async fn repositories_of(
        db: &impl ConnectionTrait,
        ids: &[Uuid],
    ) -> Result<Vec<SourceRepository>, OxidGeneError> {
        let col = source_repository::Column::SourceId;
        let models = rows_in::<source_repository::Entity>(db, col, ids).await?;
        Ok(models
            .into_iter()
            .map(super::repository::link_into_domain)
            .collect())
    }

    /// The links to the media `ids`.
    pub async fn links_of(
        db: &impl ConnectionTrait,
        ids: &[Uuid],
    ) -> Result<Vec<MediaLink>, OxidGeneError> {
        let col = media_link::Column::MediaId;
        let models = rows_in::<media_link::Entity>(db, col, ids).await?;
        Ok(models
            .into_iter()
            .map(super::media_link::into_domain)
            .collect())
    }

    /// The crops of the media `ids`.
    pub async fn crops_of(
        db: &impl ConnectionTrait,
        ids: &[Uuid],
    ) -> Result<Vec<Vignette>, OxidGeneError> {
        let col = vignette::Column::MediaId;
        let models = rows_in::<vignette::Entity>(db, col, ids).await?;
        Ok(models
            .into_iter()
            .map(super::vignette::into_domain)
            .collect())
    }
}
