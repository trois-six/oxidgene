//! Pedigrees asked for in a batch (docs/api.md, Pedigrees).

use oxidgene_core::projection::Pedigree;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// One requested pedigree, paired with the root it was asked for.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlPedigreeEntry")
)]
pub struct PedigreeEntry {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "root_person_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub root_person_id: Uuid,
    pub pedigree: Pedigree,
}
