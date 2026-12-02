//! The dictionary's family-name repairs — re-cutting a surname at its
//! particle, renaming it — as one workflow each for REST and GraphQL.
//!
//! See `docs/ui-dictionary.md` §7.1 and the family-name routes of
//! `docs/api.md`.

use oxidgene_core::access::ViewerContext;
use oxidgene_core::error::OxidGeneError;
use oxidgene_db::repo::DictionaryRepo;
use oxidgene_db::sea_orm::DatabaseConnection;
use uuid::Uuid;

use oxidgene_contract::dictionary::{
    FamilyNameChange, FamilyNameParticleUpdate, FamilyNameRename, ParticleChange,
};

use crate::profile::{ProfileService, invalidation};
use crate::service::history;
use crate::service::scope::{begin_tree_write, commit_tx};

/// Re-cut every occurrence of a surname of `tree_id` at a particle — the
/// bulk repair for an import that guessed wrong across a whole family.
///
/// A surname is shown by its bearers' own projections and search rows, and
/// by their relatives', as for [`rename`]: those persons are refreshed in
/// the transaction of the change, a slice at a time, and nobody else, so
/// the cost follows the name's family rather than the tree. Nothing is
/// refreshed, or recorded, when nothing changed.
pub async fn set_particle(
    viewer: &ViewerContext,
    db: &DatabaseConnection,
    profiles: &ProfileService,
    tree_id: Uuid,
    change: ParticleChange,
) -> Result<FamilyNameParticleUpdate, OxidGeneError> {
    let txn = begin_tree_write(db, tree_id).await?;
    let bearers =
        DictionaryRepo::persons_bearing_family_names(&txn, tree_id, &[&change.value]).await?;
    let pending = history::family_name_change(viewer, tree_id, change.value.trim(), &bearers)
        .prepare(&txn)
        .await?;
    let update =
        DictionaryRepo::set_family_name_particle(&txn, tree_id, &change.value, &change.particle)
            .await?;
    if update.outcome.names_updated > 0 {
        let affected = invalidation::affected_persons_of_all(&txn, &bearers).await?;
        profiles
            .invalidate_for_mutation(&txn, tree_id, &affected)
            .await?;
        pending
            .details(history::family_name_details(&update.outcome))
            .record(&txn)
            .await?;
    }
    commit_tx(txn).await?;
    Ok(update.outcome)
}

/// Rename a surname of `tree_id` on every primary name carrying it (see
/// [`DictionaryRepo::rename_family_name`]), then refresh what shows it and
/// record the change, in one transaction.
///
/// A surname is shown by its carriers' own projections and search rows, and
/// by their relatives': a spouse's or child's family link and a child's
/// father and mother filters name it. Those persons are refreshed, and nobody
/// else, so the cost follows the name's family rather than the tree.
pub async fn rename(
    viewer: &ViewerContext,
    db: &DatabaseConnection,
    profiles: &ProfileService,
    tree_id: Uuid,
    change: FamilyNameChange,
) -> Result<FamilyNameRename, OxidGeneError> {
    let txn = begin_tree_write(db, tree_id).await?;
    // Bearers of the new name too: an explicit particle re-cuts them.
    let bearers = DictionaryRepo::persons_bearing_family_names(
        &txn,
        tree_id,
        &[&change.value, &change.new_value],
    )
    .await?;
    let pending = history::family_name_change(viewer, tree_id, change.value.trim(), &bearers)
        .prepare(&txn)
        .await?;
    let renamed = DictionaryRepo::rename_family_name(
        &txn,
        tree_id,
        &change.value,
        &change.new_value,
        change.particle.as_deref(),
    )
    .await?;
    if renamed.outcome.names_updated > 0 {
        let affected = invalidation::affected_persons_of_all(&txn, &renamed.person_ids).await?;
        profiles
            .invalidate_for_mutation(&txn, tree_id, &affected)
            .await?;
        pending
            .details(history::family_name_rename_details(&renamed.outcome))
            .record(&txn)
            .await?;
    }
    commit_tx(txn).await?;
    Ok(renamed.outcome)
}
