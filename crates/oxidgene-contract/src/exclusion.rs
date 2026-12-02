//! Exclusions from sharing (docs/api.md, Exclusions).

use oxidgene_core::enums::ExclusionKind;
use oxidgene_core::id::Id;
use serde::{Deserialize, Serialize};

/// An exclusion to create.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "CreateExclusionInput")
)]
pub struct NewExclusion {
    pub kind: ExclusionKind,
    /// The person excluded, or the root of the excluded branch.
    pub person_id: Id,
    /// The generations an ancestry or a descendancy walks, 1 to 30; all of
    /// them when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<i32>,
    /// The root itself: `false` by default for ancestors, `true` for
    /// descendants.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_root: Option<bool>,
    /// The spouses of the descendants: `true` by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_spouses: Option<bool>,
}
