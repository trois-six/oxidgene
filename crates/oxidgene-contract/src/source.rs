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

/// The parts of a citation a reader supplies in the "Find in the archives"
/// dialog (docs/archives.md §5.3).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "ArchivePartsInput")
)]
#[serde(deny_unknown_fields)]
pub struct ArchiveParts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locality: Option<String>,
    /// The document kind's code: `N`, `BMS`, `TD`, `RP`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub act: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<u16>,
}
