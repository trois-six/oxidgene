//! Repository for `Vignette` entities — crop rectangles on a media file.
//!
//! A vignette is a coordinate annotation, not a record anyone cites, and the
//! history does not version it. It belongs to its page: deleting the person it
//! shows or the event it is evidence for only clears that attribution
//! ([`VignetteRepo::detach_person`], [`VignetteRepo::detach_events`]).

use chrono::Utc;
use oxidgene_core::error::OxidGeneError;
use oxidgene_core::types::Vignette;
use sea_orm::entity::prelude::*;
use sea_orm::sea_query::Expr;
use sea_orm::{ActiveModelTrait, ConnectionTrait, IntoActiveModel, QueryFilter, QueryOrder, Set};
use uuid::Uuid;

use crate::entities::vignette::{self, ActiveModel, Column, Entity};
use crate::repo::batch::in_chunks;
use crate::repo::db_err;
use crate::repo::{EventRepo, MediaRepo, PersonRepo};

/// The rectangle and attribution a vignette records.
#[derive(Debug, Clone)]
pub struct VignetteInput {
    pub media_id: Uuid,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub person_id: Option<Uuid>,
    pub event_id: Option<Uuid>,
}

/// Fields a caller may change on an existing vignette.
///
/// Every field is a `Some`-means-change patch: re-cropping moves the
/// rectangle, and clearing an attribution sends `Some(None)`.
#[derive(Debug, Clone, Default)]
pub struct VignettePatch {
    pub rect: Option<(i32, i32, i32, i32)>,
    pub person_id: Option<Option<Uuid>>,
    pub event_id: Option<Option<Uuid>>,
}

/// Repository for vignette CRUD operations.
pub struct VignetteRepo;

impl VignetteRepo {
    /// Every vignette on a set of media files.
    pub async fn list_for_medias(
        db: &impl ConnectionTrait,
        media_ids: &[Uuid],
    ) -> Result<Vec<Vignette>, OxidGeneError> {
        in_chunks(media_ids, |chunk| async move {
            let models = Entity::find()
                .filter(Column::MediaId.is_in(chunk))
                .order_by_asc(Column::MediaId)
                .order_by_asc(Column::Id)
                .all(db)
                .await
                .map_err(db_err)?;
            Ok(models.into_iter().map(into_domain).collect())
        })
        .await
    }

    /// Every vignette on a media file, oldest first.
    pub async fn list_for_media(
        db: &impl ConnectionTrait,
        media_id: Uuid,
    ) -> Result<Vec<Vignette>, OxidGeneError> {
        let models = Entity::find()
            .filter(Column::MediaId.eq(media_id))
            // `id` is a UUID v7, so this is creation order.
            .order_by_asc(Column::Id)
            .all(db)
            .await
            .map_err(db_err)?;
        Ok(models.into_iter().map(into_domain).collect())
    }

    /// Every vignette attributed to a person, across all media.
    pub async fn list_for_person(
        db: &impl ConnectionTrait,
        person_id: Uuid,
    ) -> Result<Vec<Vignette>, OxidGeneError> {
        let models = Entity::find()
            .filter(Column::PersonId.eq(person_id))
            .order_by_asc(Column::Id)
            .all(db)
            .await
            .map_err(db_err)?;
        Ok(models.into_iter().map(into_domain).collect())
    }

    /// Every vignette standing as evidence for an event.
    pub async fn list_for_event(
        db: &impl ConnectionTrait,
        event_id: Uuid,
    ) -> Result<Vec<Vignette>, OxidGeneError> {
        let models = Entity::find()
            .filter(Column::EventId.eq(event_id))
            .order_by_asc(Column::Id)
            .all(db)
            .await
            .map_err(db_err)?;
        Ok(models.into_iter().map(into_domain).collect())
    }

    /// Every vignette standing as evidence for one of `event_ids`, oldest
    /// first within each event.
    pub async fn list_for_events(
        db: &impl ConnectionTrait,
        event_ids: &[Uuid],
    ) -> Result<Vec<Vignette>, OxidGeneError> {
        in_chunks(event_ids, |chunk| async move {
            let models = Entity::find()
                .filter(Column::EventId.is_in(chunk))
                .order_by_asc(Column::EventId)
                .order_by_asc(Column::Id)
                .all(db)
                .await
                .map_err(db_err)?;
            Ok(models.into_iter().map(into_domain).collect())
        })
        .await
    }

    /// Several by id, in one query. Missing ids are simply absent from the
    /// result — a portrait pointing at a deleted crop is "no portrait", not an
    /// error a reader can act on.
    pub async fn get_many(
        db: &impl ConnectionTrait,
        ids: &[Uuid],
    ) -> Result<Vec<Vignette>, OxidGeneError> {
        in_chunks(ids, |chunk| async move {
            let models = Entity::find()
                .filter(Column::Id.is_in(chunk))
                .all(db)
                .await
                .map_err(db_err)?;
            Ok(models.into_iter().map(into_domain).collect())
        })
        .await
    }

    /// Get a vignette by ID.
    pub async fn get(db: &impl ConnectionTrait, id: Uuid) -> Result<Vignette, OxidGeneError> {
        Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(db_err)?
            .map(into_domain)
            .ok_or(OxidGeneError::NotFound {
                entity: "Vignette",
                id,
            })
    }

    /// Create a vignette.
    pub async fn create(
        db: &impl ConnectionTrait,
        id: Uuid,
        input: VignetteInput,
    ) -> Result<Vignette, OxidGeneError> {
        let tree_id = validate_input(db, &input).await?;
        let now = Utc::now();
        let model = vignette::ActiveModel {
            id: Set(id),
            tree_id: Set(tree_id),
            media_id: Set(input.media_id),
            x: Set(input.x),
            y: Set(input.y),
            width: Set(input.width),
            height: Set(input.height),
            person_id: Set(input.person_id),
            event_id: Set(input.event_id),
            created_at: Set(now),
            updated_at: Set(now),
        };
        let result = model.insert(db).await.map_err(db_err)?;
        Ok(into_domain(result))
    }

    /// Apply a patch to an existing vignette.
    pub async fn update(
        db: &impl ConnectionTrait,
        id: Uuid,
        patch: VignettePatch,
    ) -> Result<Vignette, OxidGeneError> {
        let existing = Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(db_err)?
            .ok_or(OxidGeneError::NotFound {
                entity: "Vignette",
                id,
            })?;

        let (x, y, width, height) =
            patch
                .rect
                .unwrap_or((existing.x, existing.y, existing.width, existing.height));
        validate_input(
            db,
            &VignetteInput {
                media_id: existing.media_id,
                x,
                y,
                width,
                height,
                person_id: patch.person_id.unwrap_or(existing.person_id),
                event_id: patch.event_id.unwrap_or(existing.event_id),
            },
        )
        .await?;
        let mut active: ActiveModel = existing.into_active_model();
        if let Some((x, y, width, height)) = patch.rect {
            active.x = Set(x);
            active.y = Set(y);
            active.width = Set(width);
            active.height = Set(height);
        }
        if let Some(person_id) = patch.person_id {
            active.person_id = Set(person_id);
        }
        if let Some(event_id) = patch.event_id {
            active.event_id = Set(event_id);
        }
        active.updated_at = Set(Utc::now());

        let result = active.update(db).await.map_err(db_err)?;
        Ok(into_domain(result))
    }

    /// Clear the person attribution of every vignette showing `person_id`,
    /// in the transaction deleting them: the region stays on its page, and a
    /// crop lives on with its rectangle. The foreign key would refuse the
    /// deletion otherwise.
    pub async fn detach_person(
        db: &impl ConnectionTrait,
        person_id: Uuid,
    ) -> Result<(), OxidGeneError> {
        Entity::update_many()
            .col_expr(Column::PersonId, Expr::value(Option::<Uuid>::None))
            .col_expr(Column::UpdatedAt, Expr::value(Utc::now()))
            .filter(Column::PersonId.eq(person_id))
            .exec(db)
            .await
            .map_err(db_err)?;
        Ok(())
    }

    /// Clear the event attribution of every vignette standing as evidence
    /// for one of `event_ids`, in the transaction deleting them, as
    /// [`Self::detach_person`] does.
    pub async fn detach_events(
        db: &impl ConnectionTrait,
        event_ids: &[Uuid],
    ) -> Result<(), OxidGeneError> {
        let now = Utc::now();
        for chunk in event_ids.chunks(crate::repo::batch::MAX_BOUND_IDS) {
            Entity::update_many()
                .col_expr(Column::EventId, Expr::value(Option::<Uuid>::None))
                .col_expr(Column::UpdatedAt, Expr::value(now))
                .filter(Column::EventId.is_in(chunk.iter().copied()))
                .exec(db)
                .await
                .map_err(db_err)?;
        }
        Ok(())
    }

    /// Delete a vignette outright. A portrait that was this crop is cleared
    /// by its foreign key (`ON DELETE SET NULL`).
    pub async fn delete(db: &impl ConnectionTrait, id: Uuid) -> Result<(), OxidGeneError> {
        let result = Entity::delete_by_id(id).exec(db).await.map_err(db_err)?;
        if result.rows_affected == 0 {
            return Err(OxidGeneError::NotFound {
                entity: "Vignette",
                id,
            });
        }
        Ok(())
    }
}

/// Check `input` against its page; the page's tree, which is the vignette's.
async fn validate_input(
    db: &impl ConnectionTrait,
    input: &VignetteInput,
) -> Result<Uuid, OxidGeneError> {
    let media = MediaRepo::get(db, input.media_id).await?;
    media.validate_crop(input.x, input.y, input.width, input.height)?;
    if let Some(parent_id) = media.parent_media_id {
        let parent = MediaRepo::get(db, parent_id).await?;
        if !parent.is_document() || parent.tree_id != media.tree_id {
            return Err(OxidGeneError::Validation("invalid page document".into()));
        }
    }
    if let Some(id) = input.person_id
        && PersonRepo::get(db, id).await?.tree_id != media.tree_id
    {
        return Err(OxidGeneError::NotFound {
            entity: "Person",
            id,
        });
    }
    if let Some(id) = input.event_id
        && EventRepo::get(db, id).await?.tree_id != media.tree_id
    {
        return Err(OxidGeneError::NotFound {
            entity: "Event",
            id,
        });
    }
    Ok(media.tree_id)
}

pub(crate) fn into_domain(v: vignette::Model) -> Vignette {
    Vignette {
        id: v.id,
        media_id: v.media_id,
        x: v.x,
        y: v.y,
        width: v.width,
        height: v.height,
        person_id: v.person_id,
        event_id: v.event_id,
        created_at: v.created_at,
        updated_at: v.updated_at,
    }
}
