//! The base an import records (docs/geneanet-sync.md §4): each person a
//! GeneWeb key names and each family, in the canonical form, as the import
//! wrote them. A later link keeps it as the state both sides last agreed
//! on, so that its first synchronisation tells what changed on Geneanet
//! since the import from what changed in OxidGene.

use std::collections::HashSet;

use oxidgene_core::error::OxidGeneError;
use oxidgene_db::entities::sea_enums::GeneanetBaseKind;
use oxidgene_db::repo::{GeneanetRecord, GeneanetRepo};
use oxidgene_db::sea_orm::ConnectionTrait;
use oxidgene_geneanet::sync::local;
use uuid::Uuid;

use super::link::base_row;
use super::records::{Index, TreeRecords};
use super::review::refs_of;

/// Records on `db` the base of tree `tree_id` as it stands: a row for
/// each person whose identity holds a GeneWeb key and for each family, as
/// a link records the export's (§5), those already in the base left as
/// they are. Called by an import that recorded identities, in its own
/// transaction.
///
/// # Errors
///
/// A database read or write that fails.
pub(crate) async fn record_import_base(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
) -> Result<(), OxidGeneError> {
    let identities = GeneanetRepo::identities_in_tree(db, tree_id).await?;
    let keyed: Vec<(Uuid, String)> = identities
        .iter()
        .filter_map(|identity| match (identity.record, &identity.remote_key) {
            (GeneanetRecord::Person(person), Some(key)) => Some((person, key.clone())),
            _ => None,
        })
        .collect();
    if keyed.is_empty() {
        return Ok(());
    }
    let present: HashSet<(GeneanetBaseKind, Uuid)> = GeneanetRepo::base_of_tree(db, tree_id)
        .await?
        .into_iter()
        .map(|row| (row.kind, row.entity_id))
        .collect();
    let tree = TreeRecords::load(db, tree_id).await?;
    let index = Index::new(&tree);
    let refs = refs_of(&identities);
    let named = |person: Uuid| refs.of(person);

    let mut rows = Vec::new();
    for (person, key) in keyed {
        if present.contains(&(GeneanetBaseKind::Person, person)) || !index.has_person(person) {
            continue;
        }
        let Some(record) = index.local_person(person, &named) else {
            continue;
        };
        rows.push(base_row(
            tree_id,
            GeneanetBaseKind::Person,
            person,
            Some(key),
            &local::person(&record),
        ));
    }
    for family in index.family_ids() {
        if present.contains(&(GeneanetBaseKind::Family, family)) {
            continue;
        }
        if let Some(record) = index.local_family(family, &named) {
            rows.push(base_row(
                tree_id,
                GeneanetBaseKind::Family,
                family,
                None,
                &local::family(&record),
            ));
        }
    }
    GeneanetRepo::insert_base(db, &rows).await
}
