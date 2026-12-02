//! Repositories and the links of sources to them (docs/api.md, Repositories).

use oxidgene_core::enums::SourceMediaType;
use oxidgene_core::id::Id;
use oxidgene_core::types::{Source, SourceRepository};
use serde::{Deserialize, Serialize};

use crate::patch::Patch;

/// A repository to create.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "CreateRepositoryInput")
)]
pub struct NewRepository {
    pub name: String,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub website: Option<String>,
}

/// The fields a repository update changes: `None` keeps a field, and
/// `Some(None)` clears an optional one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdateRepositoryInput")
)]
pub struct RepositoryPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub address: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub phone: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub email: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub website: Patch<String>,
}

/// Repository `id` folded into repository `into`, which takes the fields
/// given: the ones the merge chose, field by field, from either repository.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "MergeRepositoryInput")
)]
pub struct RepositoryMerge {
    pub into: Id,
    pub name: String,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub website: Option<String>,
}

/// A source's link to a repository holding it, to create.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "AddSourceRepositoryInput")
)]
pub struct NewSourceRepository {
    pub repository_id: Id,
    #[serde(default)]
    pub call_number: Option<String>,
    #[serde(default)]
    pub media_type: Option<SourceMediaType>,
    /// Where it goes among the source's links; after them when omitted.
    #[serde(default)]
    pub sort_order: Option<i32>,
}

/// The fields a link update changes: `None` keeps a field, and `Some(None)`
/// clears an optional one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdateSourceRepositoryInput")
)]
pub struct SourceRepositoryPatch {
    /// Points the link at another repository.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub call_number: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub media_type: Patch<SourceMediaType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_order: Option<i32>,
}

/// A source a repository holds, with the link saying under which call
/// number.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeldSource {
    #[serde(flatten)]
    pub link: SourceRepository,
    pub source: Source,
}
