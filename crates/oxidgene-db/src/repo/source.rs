//! Repository for `Source` entities (CRUD).

use std::collections::HashSet;

use chrono::Utc;
use oxidgene_core::error::OxidGeneError;
use oxidgene_core::types::{Connection, KeptEntityKind, RecordKind, Source};
use sea_orm::entity::prelude::*;
use sea_orm::{ActiveModelTrait, ConnectionTrait, IntoActiveModel, QueryFilter, Set};
use uuid::Uuid;

use crate::entities::source::{self, ActiveModel, Column, Entity};
use crate::entities::{citation, media_link, note, record_tag, source_repository};
use crate::repo::batch::in_chunks;
use crate::repo::pagination::{PaginationParams, paginate};
use crate::repo::record_tag::RecordTagRepo;
use crate::repo::{GedcomKeptRepo, db_err};

/// Repository for source CRUD operations.
pub struct SourceRepo;

/// What [`SourceRepo::list_filtered`] narrows a tree's sources to.
#[derive(Debug, Clone, Copy)]
pub struct SourceFilter<'a> {
    /// Sources titled exactly so — trimmed, ignoring case: how an editor
    /// finds the source a typed title names without reading every source of
    /// the tree.
    pub title: Option<&'a str>,
    /// These sources: how a link to a source finds its title without reading
    /// every source of the tree, an unknown id simply finding none.
    pub ids: Option<&'a [Uuid]>,
    /// The sources the viewer may not see, left out.
    pub unseen: crate::repo::Unseen,
}

impl SourceRepo {
    /// List the sources of a tree, narrowed by `filter`, with
    /// pagination.
    pub async fn list_filtered(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        filter: &SourceFilter<'_>,
        params: &PaginationParams,
    ) -> Result<Connection<Source>, OxidGeneError> {
        let mut query = Entity::find().filter(Column::TreeId.eq(tree_id)).filter(
            filter
                .unseen
                .keeping(oxidgene_core::types::RecordKind::Source, Column::Id),
        );
        if let Some(title) = filter.title {
            query = query.filter(crate::repo::lower_trim_eq(Column::Title, title));
        }
        if let Some(ids) = filter.ids {
            query = query.filter(Column::Id.is_in(ids.iter().copied()));
        }
        let mut page = paginate(db, query, Column::Id, params, |m| (m.id, into_domain(m))).await?;
        let sources = page.edges.iter().map(|edge| edge.node.clone()).collect();
        for (edge, source) in page.edges.iter_mut().zip(hydrate(db, sources).await?) {
            edge.node = source;
        }
        Ok(page)
    }

    /// How many sources a tree has.
    pub async fn count_in_tree(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<u64, OxidGeneError> {
        Entity::find()
            .filter(Column::TreeId.eq(tree_id))
            .count(db)
            .await
            .map_err(db_err)
    }

    /// List all sources in a tree without pagination.
    pub async fn list_all(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<Vec<Source>, OxidGeneError> {
        let models = Entity::find()
            .filter(Column::TreeId.eq(tree_id))
            .all(db)
            .await
            .map_err(db_err)?;
        hydrate(db, models.into_iter().map(into_domain).collect()).await
    }

    /// Get a single source by ID.
    pub async fn get(db: &impl ConnectionTrait, id: Uuid) -> Result<Source, OxidGeneError> {
        let source = find_row(db, id).await.map(into_domain)?;
        hydrate_one(db, source).await
    }

    /// Get multiple sources from one tree.
    pub async fn get_many(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        ids: &[Uuid],
    ) -> Result<Vec<Source>, OxidGeneError> {
        let sources = in_chunks(ids, |chunk| async move {
            let models = Entity::find()
                .filter(Column::TreeId.eq(tree_id))
                .filter(Column::Id.is_in(chunk))
                .all(db)
                .await
                .map_err(db_err)?;
            Ok(models.into_iter().map(into_domain).collect())
        })
        .await?;
        hydrate(db, sources).await
    }

    /// Get multiple sources by ID, whatever their tree: for ids read from
    /// records of one tree already, such as a repository's links.
    pub async fn get_many_by_id(
        db: &impl ConnectionTrait,
        ids: &[Uuid],
    ) -> Result<Vec<Source>, OxidGeneError> {
        let sources = in_chunks(ids, |chunk| async move {
            let models = Entity::find()
                .filter(Column::Id.is_in(chunk))
                .all(db)
                .await
                .map_err(db_err)?;
            Ok(models.into_iter().map(into_domain).collect())
        })
        .await?;
        hydrate(db, sources).await
    }

    /// Create a new source.
    #[expect(
        clippy::too_many_arguments,
        reason = "one parameter per column the statement writes, already validated by the calling service"
    )]
    pub async fn create(
        db: &impl ConnectionTrait,
        id: Uuid,
        tree_id: Uuid,
        title: String,
        author: Option<String>,
        publisher: Option<String>,
        abbreviation: Option<String>,
        agency: Option<String>,
    ) -> Result<Source, OxidGeneError> {
        let now = Utc::now();
        let model = source::ActiveModel {
            id: Set(id),
            tree_id: Set(tree_id),
            title: Set(title),
            author: Set(author),
            publisher: Set(publisher),
            abbreviation: Set(abbreviation),
            agency: Set(agency),
            created_at: Set(now),
            updated_at: Set(now),
        };
        let result = model.insert(db).await.map_err(db_err)?;
        hydrate_one(db, into_domain(result)).await
    }

    /// Update an existing source.
    pub async fn update(
        db: &impl ConnectionTrait,
        id: Uuid,
        title: Option<String>,
        author: Option<Option<String>>,
        publisher: Option<Option<String>>,
        abbreviation: Option<Option<String>>,
        agency: Option<Option<String>>,
    ) -> Result<Source, OxidGeneError> {
        let existing = find_row(db, id).await?;

        let mut active: ActiveModel = existing.into_active_model();
        if let Some(title) = title {
            active.title = Set(title);
        }
        if let Some(author) = author {
            active.author = Set(author);
        }
        if let Some(publisher) = publisher {
            active.publisher = Set(publisher);
        }
        if let Some(abbreviation) = abbreviation {
            active.abbreviation = Set(abbreviation);
        }
        if let Some(agency) = agency {
            active.agency = Set(agency);
        }
        active.updated_at = Set(Utc::now());

        let result = active.update(db).await.map_err(db_err)?;
        hydrate_one(db, into_domain(result)).await
    }

    /// Delete a source, and with it every row that is its alone
    /// (docs/data-model.md, Deletion): the schema's cascades take the
    /// citations of it, its notes, media links, repository links and tags,
    /// and its kept GEDCOM goes first, in the same transaction.
    pub async fn delete(db: &impl ConnectionTrait, id: Uuid) -> Result<(), OxidGeneError> {
        find_row(db, id).await?;
        GedcomKeptRepo::delete_for(db, KeptEntityKind::Source, &[id]).await?;
        Entity::delete_by_id(id).exec(db).await.map_err(db_err)?;
        Ok(())
    }

    /// Deletes a source only if nothing points at it any more, and reports
    /// whether it did.
    ///
    /// Free-text source entry mints a `Source` per distinct title, so a typo
    /// corrected on the next save would otherwise leave its row in the tree —
    /// and in the source dictionary — forever. A source is "unused" only when
    /// no citation, note, media link *and* repository link reference it; a
    /// source that is still cited, or was catalogued at a repository, is left
    /// alone, so this can never take out a source the user is relying on.
    ///
    /// Returns `Ok(false)` for a source that is still referenced, and for one
    /// that is already gone — the caller asked for it to be absent, and it is.
    pub async fn delete_if_unused(
        db: &impl ConnectionTrait,
        id: Uuid,
    ) -> Result<bool, OxidGeneError> {
        let referenced = |count: u64| count > 0;

        let cited = citation::Entity::find()
            .filter(citation::Column::SourceId.eq(id))
            .count(db)
            .await
            .map_err(db_err)?;
        if referenced(cited) {
            return Ok(false);
        }

        // Notes and media links carry the source optionally, so only rows
        // that actually name it count.
        let noted = note::Entity::find()
            .filter(note::Column::SourceId.eq(id))
            .count(db)
            .await
            .map_err(db_err)?;
        if referenced(noted) {
            return Ok(false);
        }

        let linked = media_link::Entity::find()
            .filter(media_link::Column::SourceId.eq(id))
            .count(db)
            .await
            .map_err(db_err)?;
        if referenced(linked) {
            return Ok(false);
        }

        let held = source_repository::Entity::find()
            .filter(source_repository::Column::SourceId.eq(id))
            .count(db)
            .await
            .map_err(db_err)?;
        if referenced(held) {
            return Ok(false);
        }

        match Self::delete(db, id).await {
            Ok(()) => Ok(true),
            Err(OxidGeneError::NotFound { .. }) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// The sources of a tree something uses: a citation, a note, a media
    /// link, a repository or a tag names them.
    pub async fn used_in_tree(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<HashSet<Uuid>, OxidGeneError> {
        use crate::repo::named_in_tree;
        let mut used = HashSet::new();
        used.extend(
            named_in_tree::<citation::Entity>(
                db,
                citation::Column::TreeId,
                citation::Column::SourceId,
                tree_id,
            )
            .await?,
        );
        used.extend(
            named_in_tree::<note::Entity>(
                db,
                note::Column::TreeId,
                note::Column::SourceId,
                tree_id,
            )
            .await?,
        );
        used.extend(
            named_in_tree::<media_link::Entity>(
                db,
                media_link::Column::TreeId,
                media_link::Column::SourceId,
                tree_id,
            )
            .await?,
        );
        used.extend(
            named_in_tree::<source_repository::Entity>(
                db,
                source_repository::Column::TreeId,
                source_repository::Column::SourceId,
                tree_id,
            )
            .await?,
        );
        used.extend(
            named_in_tree::<record_tag::Entity>(
                db,
                record_tag::Column::TreeId,
                record_tag::Column::SourceId,
                tree_id,
            )
            .await?,
        );
        Ok(used)
    }
}

pub(crate) fn into_domain(m: source::Model) -> Source {
    Source {
        id: m.id,
        tree_id: m.tree_id,
        title: m.title,
        author: m.author,
        publisher: m.publisher,
        abbreviation: m.abbreviation,
        agency: m.agency,
        tags: Vec::new(),
        created_at: m.created_at,
        updated_at: m.updated_at,
    }
}

/// Fill the tags of each source from one grouped read.
pub(crate) async fn hydrate(
    db: &impl ConnectionTrait,
    mut sources: Vec<Source>,
) -> Result<Vec<Source>, OxidGeneError> {
    let ids: Vec<Uuid> = sources.iter().map(|source| source.id).collect();
    let mut tags = RecordTagRepo::tags_of(db, RecordKind::Source, &ids).await?;
    for source in &mut sources {
        source.tags = tags.remove(&source.id).unwrap_or_default();
    }
    Ok(sources)
}

/// [`hydrate`] for one source.
async fn hydrate_one(db: &impl ConnectionTrait, source: Source) -> Result<Source, OxidGeneError> {
    let mut sources = hydrate(db, vec![source]).await?;
    Ok(sources.remove(0))
}

/// Row `id`; `NotFound` when it is missing.
async fn find_row(
    db: &impl ConnectionTrait,
    id: Uuid,
) -> Result<<Entity as EntityTrait>::Model, OxidGeneError> {
    crate::repo::find_row::<Entity>(db, id, "Source").await
}
