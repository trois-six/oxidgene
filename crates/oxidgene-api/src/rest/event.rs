//! REST handlers for Event CRUD operations and event witnesses.

use super::authorize::Viewer;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use oxidgene_contract::event::{EventPatch, NewEvent, NewWitness};
use oxidgene_core::types::{Connection, Event, EventWitness};
use oxidgene_db::repo::{EventFilter, PaginationParams};
use uuid::Uuid;

use super::dto::EventListQuery;
use super::error::ApiError;
use crate::AppState;
use oxidgene_service::service::event;

/// GET /api/v1/trees/:tree_id/events
pub async fn list_events(
    State(state): State<AppState>,
    viewer: Viewer,
    Path(tree_id): Path<Uuid>,
    Query(query): Query<EventListQuery>,
) -> Result<Json<Connection<Event>>, ApiError> {
    let params = PaginationParams {
        first: query.first.unwrap_or(25),
        after: query.after,
    };
    let filter = EventFilter {
        event_type: query.event_type,
        person_id: query.person_id,
        family_id: query.family_id,
    };
    let records = state.records(&viewer, tree_id).await?;
    Ok(Json(
        event::list_events(&state.reader, &records, tree_id, &filter, &params).await?,
    ))
}

/// POST /api/v1/trees/:tree_id/events
pub async fn create_event(
    State(state): State<AppState>,
    viewer: Viewer,
    Path(tree_id): Path<Uuid>,
    Json(body): Json<NewEvent>,
) -> Result<(StatusCode, Json<Event>), ApiError> {
    let event = event::create_event(&viewer, &state.db, &state.profiles, tree_id, body).await?;
    Ok((StatusCode::CREATED, Json(event)))
}

/// GET /api/v1/trees/:tree_id/events/:event_id
pub async fn get_event(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((tree_id, event_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Event>, ApiError> {
    let records = state.records(&viewer, tree_id).await?;
    Ok(Json(
        event::get_event(&state.reader, &records, tree_id, event_id).await?,
    ))
}

/// PUT /api/v1/trees/:tree_id/events/:event_id
pub async fn update_event(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((tree_id, event_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<EventPatch>,
) -> Result<Json<Event>, ApiError> {
    let event =
        event::update_event(&viewer, &state.db, &state.profiles, tree_id, event_id, body).await?;
    Ok(Json(event))
}

/// DELETE /api/v1/trees/:tree_id/events/:event_id
pub async fn delete_event(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((tree_id, event_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    event::delete_event(&viewer, &state.db, &state.profiles, tree_id, event_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// GET /api/v1/trees/:tree_id/events/:event_id/witnesses
pub async fn list_witnesses(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((tree_id, event_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Vec<EventWitness>>, ApiError> {
    let records = state.records(&viewer, tree_id).await?;
    Ok(Json(
        event::list_witnesses(&state.reader, &records, tree_id, event_id).await?,
    ))
}

/// POST /api/v1/trees/:tree_id/events/:event_id/witnesses
pub async fn add_witness(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((tree_id, event_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<NewWitness>,
) -> Result<(StatusCode, Json<EventWitness>), ApiError> {
    let witness = event::add_witness(&viewer, &state.db, tree_id, event_id, body).await?;
    Ok((StatusCode::CREATED, Json(witness)))
}

/// DELETE /api/v1/trees/:tree_id/events/:event_id/witnesses/:witness_id
pub async fn remove_witness(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((tree_id, event_id, witness_id)): Path<(Uuid, Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    event::remove_witness(&viewer, &state.db, tree_id, Some(event_id), witness_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
