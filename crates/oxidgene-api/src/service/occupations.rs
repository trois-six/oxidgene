//! The dictionary's occupation rename, as one workflow for REST and GraphQL.
//!
//! See `docs/ui-dictionary.md` §10.1 and the occupation routes of
//! `docs/api.md`.

use oxidgene_contract::dictionary::OccupationRename;
use oxidgene_core::access::ViewerContext;
use oxidgene_core::error::OxidGeneError;
use oxidgene_db::repo::DictionaryRepo;
use oxidgene_db::sea_orm::DatabaseConnection;
use uuid::Uuid;

use oxidgene_contract::dictionary::OccupationChange;

use crate::profile::ProfileService;
use crate::service::history;
use crate::service::scope::{begin_tree_write, commit_tx};

/// Rename an occupation of `tree_id` on every event labelled with it (see
/// [`DictionaryRepo::rename_occupation`]), then refresh the persons holding
/// it and record the change, in one transaction.
///
/// An occupation shows on its holder's own profile and nowhere else, so only
/// those persons are refreshed.
pub async fn rename(
    viewer: &ViewerContext,
    db: &DatabaseConnection,
    profiles: &ProfileService,
    tree_id: Uuid,
    change: OccupationChange,
) -> Result<OccupationRename, OxidGeneError> {
    let txn = begin_tree_write(db, tree_id).await?;
    let holders =
        DictionaryRepo::persons_holding_occupations(&txn, tree_id, &[&change.value]).await?;
    let pending = history::occupation_change(viewer, tree_id, change.value.trim(), &holders)
        .prepare(&txn)
        .await?;
    let renamed =
        DictionaryRepo::rename_occupation(&txn, tree_id, &change.value, &change.new_value).await?;
    if renamed.outcome.events_updated > 0 {
        profiles
            .invalidate_for_mutation(&txn, tree_id, &renamed.person_ids)
            .await?;
        pending
            .details(history::occupation_rename_details(&renamed.outcome))
            .record(&txn)
            .await?;
    }
    commit_tx(txn).await?;
    Ok(renamed.outcome)
}
