//! Citations (docs/api.md, Citations).

use oxidgene_core::enums::Confidence;
use oxidgene_core::id::Id;
use serde::{Deserialize, Serialize};

use crate::patch::Patch;

/// A citation to create: the source it cites, what it is attached to, and
/// what it says.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "CreateCitationInput")
)]
pub struct NewCitation {
    pub source_id: Id,
    pub person_id: Option<Id>,
    pub event_id: Option<Id>,
    pub family_id: Option<Id>,
    pub page: Option<String>,
    /// `None` (or omitted) when the evidence is not assessed.
    #[serde(default)]
    pub confidence: Option<Confidence>,
    pub text: Option<String>,
}

/// The fields a citation update changes: `None` keeps a field, and
/// `Some(None)` clears an optional one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdateCitationInput")
)]
pub struct CitationPatch {
    /// Repoints the citation at another source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub page: Patch<String>,
    /// `Some(None)` (JSON `null`) marks the evidence as not assessed.
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub confidence: Patch<Confidence>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub text: Patch<String>,
}
