//! Exclusions from sharing (docs/api.md, Exclusions).

use chrono::{DateTime, Utc};
use oxidgene_core::enums::ExclusionKind;
use oxidgene_core::id::Id;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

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

/// An exclusion as its list shows it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlExclusion")
)]
pub struct ExclusionView {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub id: Uuid,
    pub kind: ExclusionKind,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "person_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub person_id: Uuid,
    pub depth: Option<i32>,
    pub include_root: bool,
    pub include_spouses: bool,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "created_by",
                into = "Option<oxidgene_core::id::Id>",
                with = "oxidgene_core::graphql::option_id",
                owned = true
            )
        )
    )]
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    /// The root's display name; none when they have none.
    pub person_name: Option<String>,
    /// Whether the root is deleted: the exclusion covers nobody until it is
    /// restored.
    pub person_deleted: bool,
    /// The persons it covers now.
    pub person_count: u64,
}
