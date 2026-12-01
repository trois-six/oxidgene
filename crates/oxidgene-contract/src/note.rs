//! Notes (docs/api.md, Notes).

use oxidgene_core::id::Id;
use serde::{Deserialize, Serialize};

/// A note to create: its text and what it is about.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "CreateNoteInput")
)]
pub struct NewNote {
    pub text: String,
    pub person_id: Option<Id>,
    pub event_id: Option<Id>,
    pub family_id: Option<Id>,
    pub source_id: Option<Id>,
    /// The media this note is about — distinct from the media's own
    /// description, which is the caption shown under its tile.
    pub media_id: Option<Id>,
    /// The repository this note is about.
    #[serde(default)]
    pub repository_id: Option<Id>,
    /// Withhold the note from viewers without `read_confidential`
    /// (docs/privacy.md §3.2). Defaults to `false`; setting it takes
    /// `privacy_edit`.
    #[serde(default)]
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub confidential: bool,
}

/// What a note update changes: `None` keeps the text, and the
/// confidentiality.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdateNoteInput")
)]
pub struct NotePatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Changing it takes `privacy_edit`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidential: Option<bool>,
}
