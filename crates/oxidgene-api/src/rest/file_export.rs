//! Export jobs, of a `.ged` or a GEDZIP, and their artifacts' downloads.

use super::authorize::Viewer;
use axum::Json;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use uuid::Uuid;

use super::dto::{JobStatusQuery, StartExportJobQuery};
use super::error::ApiError;
use crate::AppState;
use oxidgene_contract::job::JobStarted;
use oxidgene_service::service::background_job::{self, DownloadableExport, ExportJobStatus};

/// POST /api/v1/trees/:tree_id/export-jobs
pub async fn start(
    State(state): State<AppState>,
    viewer: Viewer,
    Path(tree_id): Path<Uuid>,
    Query(query): Query<StartExportJobQuery>,
) -> Result<(StatusCode, Json<JobStarted>), ApiError> {
    let scope = query.scope()?;
    let job_id = background_job::start_export_job(
        &viewer,
        &state.db,
        tree_id,
        query.format()?,
        query.destination.as_deref(),
        query.choices(),
        scope.as_ref(),
    )
    .await?;
    Ok((StatusCode::ACCEPTED, Json(JobStarted { job_id })))
}

/// GET /api/v1/trees/:tree_id/export-jobs/downloadable
///
/// The viewer's most recent export of the tree that can still be
/// downloaded, or `null`.
pub async fn downloadable(
    State(state): State<AppState>,
    viewer: Viewer,
    Path(tree_id): Path<Uuid>,
) -> Result<Json<Option<DownloadableExport>>, ApiError> {
    Ok(Json(
        background_job::downloadable_export(&viewer, &state.reader, &*state.media, tree_id).await?,
    ))
}

/// GET /api/v1/trees/:tree_id/export-jobs/:job_id
///
/// With `since` and `wait`, answers once the job's state differs from
/// version `since`, or after `wait` seconds.
pub async fn status(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((tree_id, job_id)): Path<(Uuid, Uuid)>,
    Query(query): Query<JobStatusQuery>,
) -> Result<Json<ExportJobStatus>, ApiError> {
    Ok(Json(
        background_job::wait_export_job_status(
            &viewer,
            &state.reader,
            tree_id,
            job_id,
            &query.wait(),
        )
        .await?,
    ))
}

/// GET /api/v1/trees/:tree_id/export-jobs/:job_id/download
pub async fn download(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((tree_id, job_id)): Path<(Uuid, Uuid)>,
) -> Result<Response, ApiError> {
    let artifact_key =
        background_job::export_artifact(&viewer, &state.reader, tree_id, job_id).await?;
    // Kept for its hour whatever the downloads: a save that went wrong can
    // be downloaded again.
    let stream = state.media.get_stream(&artifact_key).await?;
    // The artifact's key names its format by its extension.
    let (content_type, disposition) = if artifact_key.ends_with(".ged") {
        (
            "application/x-gedcom",
            "attachment; filename=\"export.ged\"",
        )
    } else if artifact_key.ends_with(".gw") {
        (
            "text/plain; charset=utf-8",
            "attachment; filename=\"export.gw\"",
        )
    } else {
        ("application/zip", "attachment; filename=\"export.gdz\"")
    };
    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            (header::CONTENT_DISPOSITION, disposition),
        ],
        Body::from_stream(stream),
    )
        .into_response())
}

/// POST /api/v1/trees/:tree_id/export-jobs/:job_id/cancel
///
/// Stop the export: at once when it is queued, at its next medium when it
/// runs. Answers where it stands then.
pub async fn cancel(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((tree_id, job_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<ExportJobStatus>, ApiError> {
    Ok(Json(
        background_job::cancel_export_job(
            &viewer,
            &state.db,
            &state.reader,
            &*state.media,
            tree_id,
            job_id,
        )
        .await?,
    ))
}
