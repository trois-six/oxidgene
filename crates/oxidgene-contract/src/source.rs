//! Sources (docs/api.md, Sources).

use serde::{Deserialize, Serialize};

use crate::patch::Patch;

/// A source to create.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "CreateSourceInput")
)]
pub struct NewSource {
    pub title: String,
    pub author: Option<String>,
    pub publisher: Option<String>,
    pub abbreviation: Option<String>,
    /// The organisation responsible for the source's data.
    #[serde(default)]
    pub agency: Option<String>,
}

/// The fields a source update changes: `None` keeps a field, and `Some(None)`
/// clears an optional one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdateSourceInput")
)]
pub struct SourcePatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub author: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub publisher: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub abbreviation: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub agency: Patch<String>,
}
