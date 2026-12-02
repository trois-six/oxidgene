//! REST handlers for the denormalized person projections and pedigrees.
//!
//! - Person projections (ready-to-render, read straight from `person_denorm`)
//! - Full tree rebuild (used after a GEDCOM import)
//! - Projection teardown
//! - Pedigree assembly and expansion
//!
//! Search is on the normal search path (`GET /persons/search?q=...`),
//! backed by the `person_search` rows and their words.

use axum::Json;
use axum::extract::{Path, Query, State};
use oxidgene_core::projection::{Pedigree, PedigreeDelta, PersonProfile};
use uuid::Uuid;

use super::authorize::Viewer;
use super::dto::{
    PaginationQuery, PedigreeExpandQuery, PedigreeQuery, PedigreesRequest, ProfileDropped,
    ProfileRebuild,
};
use super::error::ApiError;
use crate::AppState;

/// `GET /api/v1/trees/{tree_id}/persons/{person_id}/detail-bundle`
///
/// Returns only the family neighborhood and evidence rendered by the person
/// detail page, assembled in bounded batch queries.
pub async fn get_person_detail_bundle(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((tree_id, person_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<oxidgene_service::service::person_detail::PersonDetailBundle>, ApiError> {
    let records = state.records(&viewer, tree_id).await?;
    let bundle = oxidgene_service::service::person_detail::load_person_detail_bundle(
        &state.reader,
        &state.profiles,
        &records,
        tree_id,
        person_id,
    )
    .await?;
    Ok(Json(bundle))
}

/// `GET /api/v1/trees/{tree_id}/profiles/{person_id}`
///
/// Returns the denormalized person profile, building it on demand if it has
/// not been materialized yet.
pub async fn get_person_profile(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((tree_id, person_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<PersonProfile>, ApiError> {
    let redaction = viewer.redaction(&state, tree_id).await?;
    let profile = state
        .profiles
        .person_as(&redaction, tree_id, person_id)
        .await?;

    Ok(Json(profile))
}

/// `GET /api/v1/trees/{tree_id}/profiles?first=N&after=CURSOR`
///
/// One page of the tree's person projections, by person id, materializing
/// the tree first if it has never been built.
pub async fn get_person_profiles(
    State(state): State<AppState>,
    viewer: Viewer,
    Path(tree_id): Path<Uuid>,
    Query(query): Query<PaginationQuery>,
) -> Result<Json<oxidgene_core::types::Connection<PersonProfile>>, ApiError> {
    let params = oxidgene_db::repo::PaginationParams {
        first: query.first.unwrap_or(25),
        after: query.after,
    };
    let redaction = viewer.redaction(&state, tree_id).await?;
    Ok(Json(
        state
            .profiles
            .persons_page_as(&redaction, tree_id, &params)
            .await?,
    ))
}

/// `POST /api/v1/trees/{tree_id}/profiles/rebuild`
///
/// Rebuilds every projection of the tree, plus its search rows.
pub async fn rebuild_tree_profiles(
    State(state): State<AppState>,
    Path(tree_id): Path<Uuid>,
) -> Result<Json<ProfileRebuild>, ApiError> {
    let count = state.profiles.rebuild_tree(tree_id).await?;

    Ok(Json(ProfileRebuild {
        rebuilt: true,
        persons_count: count,
    }))
}

/// `POST /api/v1/trees/{tree_id}/profiles/rebuild/{person_id}`
///
/// Rebuilds a single person's projection and search row.
pub async fn rebuild_person_profile(
    State(state): State<AppState>,
    Path((tree_id, person_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<ProfileRebuild>, ApiError> {
    state.profiles.rebuild_one(tree_id, person_id).await?;

    Ok(Json(ProfileRebuild {
        rebuilt: true,
        persons_count: 1,
    }))
}

/// `DELETE /api/v1/trees/{tree_id}/profiles`
///
/// Drops every projection and search row of a tree. They are rebuilt lazily on
/// the next read. Useful for debugging or after a bulk operation.
pub async fn drop_tree_profiles(
    State(state): State<AppState>,
    Path(tree_id): Path<Uuid>,
) -> Result<Json<ProfileDropped>, ApiError> {
    state.profiles.drop_tree(tree_id).await?;

    Ok(Json(ProfileDropped { dropped: true }))
}

/// `GET /api/v1/trees/{tree_id}/pedigree/{root_person_id}?ancestor_depth=N&descendant_depth=N`
///
/// Returns a windowed pedigree for the given root person, assembled by walking
/// the family links and joining the reached persons against the stored
/// projections.
pub async fn get_pedigree(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((tree_id, root_person_id)): Path<(Uuid, Uuid)>,
    Query(params): Query<PedigreeQuery>,
) -> Result<Json<Pedigree>, ApiError> {
    let redaction = viewer.redaction(&state, tree_id).await?;
    let pedigree = oxidgene_service::service::pedigrees::pedigree(
        &state.profiles,
        &redaction,
        tree_id,
        root_person_id,
        params.ancestor_depth.into(),
        params.descendant_depth.into(),
    )
    .await?;

    Ok(Json(pedigree))
}

/// `GET /api/v1/trees/{tree_id}/pedigree?ancestor_depth=N&descendant_depth=N`
///
/// The pedigree around the tree's default root — its SOSA root, else its
/// first person — so a client opening a tree needs nothing else first.
pub async fn get_default_pedigree(
    State(state): State<AppState>,
    viewer: Viewer,
    Path(tree_id): Path<Uuid>,
    Query(params): Query<PedigreeQuery>,
) -> Result<Json<Pedigree>, ApiError> {
    let redaction = viewer.redaction(&state, tree_id).await?;
    let root =
        oxidgene_service::service::pedigrees::default_root(&state.reader, &redaction, tree_id)
            .await?;
    let pedigree = oxidgene_service::service::pedigrees::pedigree(
        &state.profiles,
        &redaction,
        tree_id,
        root,
        params.ancestor_depth.into(),
        params.descendant_depth.into(),
    )
    .await?;
    Ok(Json(pedigree))
}

/// `POST /api/v1/trees/{tree_id}/pedigrees`
///
/// Assemble the pedigrees of several roots in one operation, for a screen that
/// draws one small pedigree per row. Request order is preserved and a root that
/// cannot be assembled is omitted rather than failing the batch.
pub async fn load_pedigrees(
    State(state): State<AppState>,
    viewer: Viewer,
    Path(tree_id): Path<Uuid>,
    Json(body): Json<PedigreesRequest>,
) -> Result<Json<Vec<oxidgene_service::service::pedigrees::PedigreeEntry>>, ApiError> {
    let redaction = viewer.redaction(&state, tree_id).await?;
    let entries = oxidgene_service::service::pedigrees::load_pedigrees(
        &state.profiles,
        &redaction,
        tree_id,
        &body.root_person_ids,
        body.ancestor_depth.into(),
        body.descendant_depth.into(),
    )
    .await?;
    Ok(Json(entries))
}

/// `GET /api/v1/trees/{tree_id}/pedigree/{root_person_id}/expand?direction=…&from_depth=…&to_depth=…&other_depth=…`
///
/// Returns only the nodes and edges a pedigree gains when expanded in one
/// direction, so the client can merge a delta rather than re-render.
/// `other_depth` is the depth already loaded in the opposite direction.
pub async fn expand_pedigree(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((tree_id, root_person_id)): Path<(Uuid, Uuid)>,
    Query(params): Query<PedigreeExpandQuery>,
) -> Result<Json<PedigreeDelta>, ApiError> {
    use oxidgene_core::projection::PedigreeDirection;
    use oxidgene_service::service::pedigrees::Expansion;

    let direction = match params.direction.as_str() {
        "ancestors" => PedigreeDirection::Ancestors,
        "descendants" => PedigreeDirection::Descendants,
        _ => {
            return Err(ApiError(oxidgene_core::error::OxidGeneError::Validation(
                format!(
                    "Invalid direction '{}': must be 'ancestors' or 'descendants'",
                    params.direction
                ),
            )));
        }
    };

    let redaction = viewer.redaction(&state, tree_id).await?;
    let delta = oxidgene_service::service::pedigrees::expand_pedigree(
        &state.profiles,
        &redaction,
        tree_id,
        root_person_id,
        Expansion {
            direction,
            from_depth: params.from_depth.into(),
            to_depth: params.to_depth.into(),
            other_depth: params.other_depth.into(),
        },
    )
    .await?;

    Ok(Json(delta))
}
