//! The reference content: occupation sheets and given-name meanings,
//! localized to the language asked for (docs/api.md, Reference content).

use serde::{Deserialize, Serialize};

/// Static reference information for one occupation label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlOccupationReference")
)]
pub struct OccupationReference {
    pub label: String,
    pub summary: String,
    pub text: String,
}

/// An occupation term of a batch lookup with the sheet it resolved to.
/// REST writes the sheet's fields beside `term`, GraphQL under `reference`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlOccupationReferenceMatch")
)]
pub struct OccupationReferenceMatch {
    pub term: String,
    #[serde(flatten)]
    pub reference: OccupationReference,
}

/// Static reference information for one given name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGivenNameReference")
)]
pub struct GivenNameReference {
    pub label: String,
    pub origin: String,
    pub meaning: String,
    pub text: String,
    #[serde(default)]
    pub feast_day: Option<String>,
}

/// A given-name term of a batch lookup with the sheet it resolved to, as
/// the occupation match does for occupations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGivenNameReferenceMatch")
)]
pub struct GivenNameReferenceMatch {
    pub term: String,
    #[serde(flatten)]
    pub reference: GivenNameReference,
}
