//! Notes (docs/api.md, Notes).

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A note to create: its text and what it is about.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct NewNote {
    pub text: String,
    pub person_id: Option<Uuid>,
    pub event_id: Option<Uuid>,
    pub family_id: Option<Uuid>,
    pub source_id: Option<Uuid>,
    /// The media this note is about — distinct from the media's own
    /// description, which is the caption shown under its tile.
    pub media_id: Option<Uuid>,
    /// The repository this note is about.
    #[serde(default)]
    pub repository_id: Option<Uuid>,
    /// Withhold the note from viewers without `read_confidential`
    /// (docs/privacy.md §3.2). Defaults to `false`; setting it takes
    /// `privacy_edit`.
    #[serde(default)]
    pub confidential: bool,
}

/// What a note update changes: `None` keeps the text, and the
/// confidentiality.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct NotePatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Changing it takes `privacy_edit`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidential: Option<bool>,
}
