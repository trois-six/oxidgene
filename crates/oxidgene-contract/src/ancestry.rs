//! How complete a tree's ancestry is (docs/api.md, Tools).

use oxidgene_core::enums::Sex;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::statistics::{PersonRef, RecordDate};

/// A tree's ancestry completeness.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct AncestryCompleteness {
    /// The SOSA root, `None` when the tree has none.
    pub root: Option<PersonRef>,
    /// One per generation, the root's first, up to the generations asked
    /// for; empty without a root.
    pub generations: Vec<AncestryGeneration>,
}

/// One generation of ancestors.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct AncestryGeneration {
    /// 1 for the root, 2 for the parents…
    pub generation: i32,
    /// The ancestors a complete tree has there: 2^(generation − 1).
    pub expected: i64,
    /// Those known. An ancestor reached through two lines (pedigree
    /// collapse) counts at each of their SOSA numbers.
    pub found: i64,
    /// Found ancestors with a birth or a baptism, with a death or a burial,
    /// and with a union to the other parent of their child (§4).
    pub with_birth: i64,
    pub with_death: i64,
    pub with_union: i64,
    /// Found ancestors with no death recorded who may be alive.
    pub living: i64,
    /// Ancestors missing because their child is missing too: implied, not
    /// listed in `entries`.
    pub implied_missing: i64,
    /// The found ancestors, and the missing parents of the previous
    /// generation's found ones, by SOSA number.
    pub entries: Vec<AncestryEntry>,
}

/// One SOSA number of a generation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct AncestryEntry {
    pub sosa: i64,
    /// `None` for a missing ancestor.
    pub person: Option<AncestorFacts>,
}

/// A found ancestor and which key facts are recorded.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct AncestorFacts {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "person_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub person_id: Uuid,
    pub name: String,
    pub sex: Sex,
    /// The birth, or the baptism, when it carries a date.
    pub birth: Option<RecordDate>,
    /// The death, or the burial, when it carries a date.
    pub death: Option<RecordDate>,
    pub has_birth: bool,
    pub has_death: bool,
    /// The union of the line, or for an unmarried couple their relation, is
    /// recorded.
    pub has_union: bool,
    /// The couple of the line is recorded as not married (a `no_marriage`
    /// event and nothing attesting a union): what `has_union` records is a
    /// relation, not a union.
    pub unmarried: bool,
    pub living: bool,
}
