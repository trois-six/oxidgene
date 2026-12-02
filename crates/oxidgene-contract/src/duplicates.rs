//! Merging two persons (docs/api.md, Duplicates).

use oxidgene_core::id::Id;
use serde::{Deserialize, Serialize};

/// What the comparison of a merge chose. Every field defaults to "as the
/// kept person has it, everything else moves": the kept person's name and
/// sex stay, and everything the duplicate carried moves.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "MergeChoicesInput")
)]
#[serde(default)]
pub struct MergeChoices {
    /// Own events of either person left out of the merged record: deleted.
    /// The kept person's birth, say, when the duplicate's is the one chosen.
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub left_out_events: Vec<Id>,
    /// The duplicate's direct media links not taken: removed, the media
    /// staying in the library.
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub left_out_media_links: Vec<Id>,
    /// The merged primary name takes the duplicate's surname, particle
    /// included.
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub surname_from_duplicate: bool,
    /// The merged primary name takes the duplicate's given names.
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub given_names_from_duplicate: bool,
    /// The merged record takes the duplicate's sex.
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub sex_from_duplicate: bool,
}
