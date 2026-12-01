//! REST handlers for Source CRUD operations.

use super::authorize::Viewer;
use crate::service::{archive, source};
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use oxidgene_archives::ArchiveTarget;
use oxidgene_contract::source::{NewSource, SourcePatch};
use oxidgene_core::types::{Connection, Source};
use oxidgene_db::repo::{PaginationParams, SourceFilter, SourceRepo};
use uuid::Uuid;

use super::dto::{ArchiveTargetBody, DeleteSourceQuery, SourceListQuery};
use super::error::ApiError;
use super::state::AppState;
use crate::service::scope::{TreeResource, require_tree_resource};

/// GET /api/v1/trees/:tree_id/sources
pub async fn list_sources(
    State(state): State<AppState>,
    viewer: Viewer,
    Path(tree_id): Path<Uuid>,
    Query(query): Query<SourceListQuery>,
) -> Result<Json<Connection<Source>>, ApiError> {
    let params = PaginationParams {
        first: query.first.unwrap_or(25),
        after: query.after,
    };
    let ids = query
        .ids
        .as_deref()
        .map(super::dto::comma_separated_ids)
        .transpose()?;
    let records = state.records(&viewer, tree_id).await?;
    let filter = SourceFilter {
        title: query.title.as_deref(),
        ids: ids.as_deref(),
        unseen: records.unseen(),
    };
    Ok(Json(records.page(
        SourceRepo::list_filtered(&state.reader, tree_id, &filter, &params).await?,
    )))
}

/// POST /api/v1/trees/:tree_id/sources
pub async fn create_source(
    State(state): State<AppState>,
    viewer: Viewer,
    Path(tree_id): Path<Uuid>,
    Json(body): Json<NewSource>,
) -> Result<(StatusCode, Json<Source>), ApiError> {
    let source = source::create_source(&viewer, &state.db, tree_id, body).await?;
    Ok((StatusCode::CREATED, Json(source)))
}

/// GET /api/v1/trees/:tree_id/sources/:source_id
pub async fn get_source(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((tree_id, source_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Source>, ApiError> {
    require_tree_resource(&state.reader, tree_id, TreeResource::Source, source_id).await?;
    let records = state.records(&viewer, tree_id).await?;
    Ok(Json(records.require(
        SourceRepo::get(&state.reader, source_id).await?,
    )?))
}

/// PUT /api/v1/trees/:tree_id/sources/:source_id
pub async fn update_source(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((tree_id, source_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<SourcePatch>,
) -> Result<Json<Source>, ApiError> {
    Ok(Json(
        source::update_source(&viewer, &state.db, tree_id, source_id, body).await?,
    ))
}

/// DELETE /api/v1/trees/:tree_id/sources/:source_id
///
/// `only_if_unused` turns the delete into a cleanup: a source still cited
/// anywhere is kept, which the 200/204 split reports back.
pub async fn delete_source(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((tree_id, source_id)): Path<(Uuid, Uuid)>,
    Query(query): Query<DeleteSourceQuery>,
) -> Result<StatusCode, ApiError> {
    let deleted = source::delete_source(
        &viewer,
        &state.db,
        &state.profiles,
        tree_id,
        source_id,
        query.only_if_unused,
    )
    .await?;
    Ok(if deleted {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::OK
    })
}

/// POST /api/v1/trees/:tree_id/sources/:source_id/archive-target
///
/// A `POST` although it writes nothing: it may send requests to an archive
/// portal, one per reader's click, and its answer is not to be cached by
/// the HTTP layer.
pub async fn archive_target(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((tree_id, source_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<ArchiveTargetBody>,
) -> Result<Json<ArchiveTarget>, ApiError> {
    let supplied = body
        .parts
        .map(|parts| {
            archive::supplied_parts(parts.locality, parts.act.as_deref(), parts.year, parts.view)
        })
        .transpose()?;
    let records = state.records(&viewer, tree_id).await?;
    Ok(Json(
        archive::archive_target(
            &state.reader,
            &state.archives,
            &records,
            tree_id,
            source_id,
            body.citation_id,
            body.view,
            supplied,
        )
        .await?,
    ))
}
