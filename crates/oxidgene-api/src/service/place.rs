//! Place writes: the same steps whether REST or GraphQL asked.
//!
//! A place's name is what every event at it shows, so it may never be blank.
//! Each write rewrites the projections of the persons whose events it changes
//! and records the change, in one transaction.

use oxidgene_contract::place::{NewPlace, PlaceMerge, PlacePatch};
use oxidgene_core::OxidGeneError;
use oxidgene_core::access::ViewerContext;
use oxidgene_core::collections::sorted_unique;
use oxidgene_core::history::{AuditAction, AuditDetails, AuditEntity};
use oxidgene_core::types::Place;
use oxidgene_db::repo::PlaceRepo;
use oxidgene_db::sea_orm::DatabaseConnection;
use uuid::Uuid;

use crate::profile::{ProfileService, invalidation};
use crate::service::history::Change;
use crate::service::scope::{TreeResource, begin_tree_write, commit_tx, require_tree_resource};

/// Create a place in `tree_id`. A blank name is refused.
pub async fn create_place(
    viewer: &ViewerContext,
    db: &DatabaseConnection,
    tree_id: Uuid,
    new: NewPlace,
) -> Result<Place, OxidGeneError> {
    require_name(&new.name)?;
    let id = Uuid::now_v7();
    let txn = begin_tree_write(db, tree_id).await?;
    let pending = Change::create(viewer, tree_id, AuditEntity::Place, id)
        .place(id)
        .prepare(&txn)
        .await?;
    let place = PlaceRepo::create(&txn, id, tree_id, new.name, new.latitude, new.longitude).await?;
    pending.record(&txn).await?;
    commit_tx(txn).await?;
    Ok(place)
}

/// Update place `id` of `tree_id`. A blank name is refused.
pub async fn update_place(
    viewer: &ViewerContext,
    db: &DatabaseConnection,
    profiles: &ProfileService,
    tree_id: Uuid,
    id: Uuid,
    patch: PlacePatch,
) -> Result<Place, OxidGeneError> {
    if let Some(name) = &patch.name {
        require_name(name)?;
    }
    let txn = begin_tree_write(db, tree_id).await?;
    require_tree_resource(&txn, tree_id, TreeResource::Place, id).await?;
    let affected = invalidation::affected_persons_for_place(&txn, id).await?;
    let pending = Change::update(viewer, tree_id, AuditEntity::Place, id)
        .place(id)
        .prepare(&txn)
        .await?;
    let place = PlaceRepo::update(
        &txn,
        id,
        patch.name,
        patch.latitude.into_option(),
        patch.longitude.into_option(),
    )
    .await?;
    profiles
        .invalidate_for_mutation(&txn, tree_id, &affected)
        .await?;
    pending.record(&txn).await?;
    commit_tx(txn).await?;
    Ok(place)
}

/// Delete place `id` of `tree_id`; the events there lose their place.
pub async fn delete_place(
    viewer: &ViewerContext,
    db: &DatabaseConnection,
    profiles: &ProfileService,
    tree_id: Uuid,
    id: Uuid,
) -> Result<(), OxidGeneError> {
    let txn = begin_tree_write(db, tree_id).await?;
    require_tree_resource(&txn, tree_id, TreeResource::Place, id).await?;
    let affected = invalidation::affected_persons_for_place(&txn, id).await?;
    // The deleted place's events lose their place: their owners change too.
    let pending = Change::delete(viewer, tree_id, AuditEntity::Place, id)
        .place(id)
        .persons(affected.iter().copied())
        .prepare(&txn)
        .await?;
    PlaceRepo::delete(&txn, id).await?;
    profiles
        .invalidate_for_mutation(&txn, tree_id, &affected)
        .await?;
    pending.record(&txn).await?;
    commit_tx(txn).await
}

/// Merge place `id` of `tree_id` into place `merge.into`: the events and media
/// at `id` move there, its tags join, and `id` is deleted; `into` takes the
/// fields chosen. A blank name, or a place merged into itself, is refused.
pub async fn merge_place(
    viewer: &ViewerContext,
    db: &DatabaseConnection,
    profiles: &ProfileService,
    tree_id: Uuid,
    id: Uuid,
    merge: PlaceMerge,
) -> Result<Place, OxidGeneError> {
    require_name(&merge.name)?;
    if merge.into == id {
        return Err(OxidGeneError::Validation(
            "a place cannot be merged into itself".to_string(),
        ));
    }
    let txn = begin_tree_write(db, tree_id).await?;
    require_tree_resource(&txn, tree_id, TreeResource::Place, id).await?;
    require_tree_resource(&txn, tree_id, TreeResource::Place, merge.into.uuid()).await?;
    // Read before the merge moves the events: the persons both places show
    // on, and the name the absorbed place leaves in the history.
    let mut affected = invalidation::affected_persons_for_place(&txn, id).await?;
    affected.extend(invalidation::affected_persons_for_place(&txn, merge.into.uuid()).await?);
    let affected = sorted_unique(affected);
    let absorbed = PlaceRepo::get(&txn, id).await?;
    let pending = Change::new(
        viewer,
        tree_id,
        AuditAction::Merge,
        AuditEntity::Place,
        merge.into.uuid(),
    )
    .place(merge.into.uuid())
    .place(id)
    .persons(affected.iter().copied())
    .details(AuditDetails {
        other_label: Some(absorbed.name),
        ..AuditDetails::default()
    })
    .prepare(&txn)
    .await?;
    PlaceRepo::absorb(&txn, tree_id, merge.into.uuid(), id).await?;
    let place = PlaceRepo::update(
        &txn,
        merge.into.uuid(),
        Some(merge.name),
        Some(merge.latitude),
        Some(merge.longitude),
    )
    .await?;
    profiles
        .invalidate_for_mutation(&txn, tree_id, &affected)
        .await?;
    pending.record(&txn).await?;
    commit_tx(txn).await?;
    Ok(place)
}

fn require_name(name: &str) -> Result<(), OxidGeneError> {
    if name.trim().is_empty() {
        return Err(OxidGeneError::Validation(
            "name must not be empty".to_string(),
        ));
    }
    Ok(())
}
