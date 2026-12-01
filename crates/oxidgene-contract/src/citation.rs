//! Citations (docs/api.md, Citations).

use oxidgene_core::enums::Confidence;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::patch::double_option;

/// A citation to create: the source it cites, what it is attached to, and
/// what it says.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct NewCitation {
    pub source_id: Uuid,
    pub person_id: Option<Uuid>,
    pub event_id: Option<Uuid>,
    pub family_id: Option<Uuid>,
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
pub struct CitationPatch {
    /// Repoints the citation at another source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<Uuid>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub page: Option<Option<String>>,
    /// `Some(None)` (JSON `null`) marks the evidence as not assessed.
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub confidence: Option<Option<Confidence>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub text: Option<Option<String>>,
}
