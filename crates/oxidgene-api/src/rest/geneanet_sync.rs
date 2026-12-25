//! REST handlers for the synchronisation with the user's own Geneanet tree
//! (docs/api.md, Geneanet synchronisation; docs/geneanet-sync.md).
//!
//! The server sends nothing to Geneanet: the client runs each step's
//! requests in the desktop's Geneanet window and posts their answers. Every
//! operation takes the tree's `import` permission, as the import wizard's
//! do: a sync writes into the tree what Geneanet changed.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use oxidgene_contract::geneanet_sync::{
    GeneanetAnswers, GeneanetApply, GeneanetLinkChoices, GeneanetLinkProposal, GeneanetLinkStart,
    GeneanetPush, GeneanetPushStart, GeneanetReceipt, GeneanetReview, GeneanetStatus, GeneanetStep,
};
use oxidgene_service::service::geneanet_sync::{self, SyncContext};
use serde::Deserialize;
use uuid::Uuid;

use super::authorize::Viewer;
use super::error::ApiError;
use crate::AppState;

/// What every step of a link or a sync needs of the state.
fn context(state: &AppState) -> SyncContext<'_> {
    SyncContext {
        db: &state.db,
        profiles: &state.profiles,
        media: &*state.media,
        work_dir: &state.work_dir,
        sessions: &state.geneanet_sync,
    }
}

/// GET /api/v1/trees/:tree_id/geneanet/sync
///
/// Whether the tree is linked, to which Geneanet tree, when it last
/// synchronised, how many changes wait for Geneanet, and whether a review
/// is held.
pub async fn status(
    State(state): State<AppState>,
    Path(tree_id): Path<Uuid>,
) -> Result<Json<GeneanetStatus>, ApiError> {
    Ok(Json(
        geneanet_sync::status(&state.db, &state.geneanet_sync, tree_id).await?,
    ))
}

/// POST /api/v1/trees/:tree_id/geneanet/sync/link
///
/// Start linking the tree: the Geneanet tree's GeneWeb export and what the
/// window read of its page. Answers the first step's requests.
pub async fn start_link(
    State(state): State<AppState>,
    Path(tree_id): Path<Uuid>,
    Json(body): Json<GeneanetLinkStart>,
) -> Result<Json<GeneanetStep>, ApiError> {
    Ok(Json(
        geneanet_sync::start_link(&context(&state), tree_id, body).await?,
    ))
}

/// GET /api/v1/trees/:tree_id/geneanet/sync/link
///
/// The matching of the link under way, once its last step is answered.
pub async fn link_proposal(
    State(state): State<AppState>,
    Path(tree_id): Path<Uuid>,
) -> Result<Json<GeneanetLinkProposal>, ApiError> {
    Ok(Json(geneanet_sync::link_proposal(
        &state.geneanet_sync,
        tree_id,
    )?))
}

/// POST /api/v1/trees/:tree_id/geneanet/sync/link/confirm
///
/// Record the link with the reader's choices on its matching.
pub async fn confirm_link(
    viewer: Viewer,
    State(state): State<AppState>,
    Path(tree_id): Path<Uuid>,
    Json(body): Json<GeneanetLinkChoices>,
) -> Result<Json<GeneanetStatus>, ApiError> {
    Ok(Json(
        geneanet_sync::confirm_link(&viewer, &context(&state), tree_id, body).await?,
    ))
}

/// DELETE /api/v1/trees/:tree_id/geneanet/sync/link
///
/// Unlink the tree: its synchronisation's state goes, nothing else.
pub async fn unlink(
    State(state): State<AppState>,
    Path(tree_id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    geneanet_sync::unlink(&state.db, &state.geneanet_sync, tree_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The body of `PUT …/geneanet/sync/record-writes`.
#[derive(Debug, Deserialize)]
pub struct RecordWrites {
    /// Whether OxidGene writes its changes on Geneanet record by record.
    pub enabled: bool,
}

/// PUT /api/v1/trees/:tree_id/geneanet/sync/record-writes
///
/// Turn the record-by-record writes on or off. Answers the status.
pub async fn set_record_writes(
    State(state): State<AppState>,
    Path(tree_id): Path<Uuid>,
    Json(body): Json<RecordWrites>,
) -> Result<Json<GeneanetStatus>, ApiError> {
    Ok(Json(
        geneanet_sync::set_record_writes(&state.db, &state.geneanet_sync, tree_id, body.enabled)
            .await?,
    ))
}

/// The body of `PUT …/geneanet/sync/outside-tree`.
#[derive(Debug, Deserialize)]
pub struct OutsideTree {
    /// Whether a sync imports the persons media name outside the tree.
    pub enabled: bool,
}

/// PUT /api/v1/trees/:tree_id/geneanet/sync/outside-tree
///
/// Say whether a sync imports the persons media name outside the tree.
/// Answers the status.
pub async fn set_outside_tree(
    State(state): State<AppState>,
    Path(tree_id): Path<Uuid>,
    Json(body): Json<OutsideTree>,
) -> Result<Json<GeneanetStatus>, ApiError> {
    Ok(Json(
        geneanet_sync::set_outside_tree(&state.db, &state.geneanet_sync, tree_id, body.enabled)
            .await?,
    ))
}

/// The body of `POST …/geneanet/sync/start`.
#[derive(Debug, Deserialize)]
pub struct StartSync {
    /// The base name the window read, which must be the linked tree's.
    pub base: String,
}

/// POST /api/v1/trees/:tree_id/geneanet/sync/start
///
/// Start a synchronisation. Answers the first step's requests.
pub async fn start(
    State(state): State<AppState>,
    Path(tree_id): Path<Uuid>,
    Json(body): Json<StartSync>,
) -> Result<Json<GeneanetStep>, ApiError> {
    Ok(Json(
        geneanet_sync::start_sync(&context(&state), tree_id, &body.base).await?,
    ))
}

/// POST /api/v1/trees/:tree_id/geneanet/sync/writes
///
/// Start writing the waiting records on Geneanet, one at a time. Answers
/// the first step's requests; the answers go to `…/sync/answers`.
pub async fn start_writes(
    State(state): State<AppState>,
    Path(tree_id): Path<Uuid>,
    Json(body): Json<StartSync>,
) -> Result<Json<GeneanetStep>, ApiError> {
    Ok(Json(
        geneanet_sync::start_writes(&context(&state), tree_id, &body.base).await?,
    ))
}

/// POST /api/v1/trees/:tree_id/geneanet/sync/answers
///
/// The answers to the last step's requests. Answers the next step.
pub async fn answers(
    viewer: Viewer,
    State(state): State<AppState>,
    Path(tree_id): Path<Uuid>,
    Json(body): Json<GeneanetAnswers>,
) -> Result<Json<GeneanetStep>, ApiError> {
    Ok(Json(
        geneanet_sync::answer(&viewer, &context(&state), tree_id, body.answers).await?,
    ))
}

/// GET /api/v1/trees/:tree_id/geneanet/sync/review
///
/// The review of the synchronisation under way.
pub async fn review(
    State(state): State<AppState>,
    Path(tree_id): Path<Uuid>,
) -> Result<Json<GeneanetReview>, ApiError> {
    Ok(Json(geneanet_sync::review(&state.geneanet_sync, tree_id)?))
}

/// POST /api/v1/trees/:tree_id/geneanet/sync/push
///
/// The file that replaces the Geneanet tree, once a sync's review lists
/// nothing for OxidGene; marks the replacement pending.
pub async fn start_push(
    State(state): State<AppState>,
    Path(tree_id): Path<Uuid>,
    Json(body): Json<GeneanetPushStart>,
) -> Result<Json<GeneanetPush>, ApiError> {
    Ok(Json(
        geneanet_sync::start_push(&state.db, &state.geneanet_sync, tree_id, body).await?,
    ))
}

/// DELETE /api/v1/trees/:tree_id/geneanet/sync/push
///
/// Cancel the pending replacement of the Geneanet tree.
pub async fn cancel_push(
    State(state): State<AppState>,
    Path(tree_id): Path<Uuid>,
) -> Result<Json<GeneanetStatus>, ApiError> {
    Ok(Json(
        geneanet_sync::cancel_push(&state.db, &state.geneanet_sync, tree_id).await?,
    ))
}

/// POST /api/v1/trees/:tree_id/geneanet/sync/apply
///
/// Apply the review with the reader's choices.
pub async fn apply(
    viewer: Viewer,
    State(state): State<AppState>,
    Path(tree_id): Path<Uuid>,
    Json(body): Json<GeneanetApply>,
) -> Result<Json<GeneanetReceipt>, ApiError> {
    Ok(Json(
        geneanet_sync::apply(&viewer, &context(&state), tree_id, body).await?,
    ))
}
