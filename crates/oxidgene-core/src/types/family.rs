use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::enums::{ChildType, Privacy, SpouseRole};
use crate::types::TagRef;

/// A family unit linking spouses and children.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "FamilyFields")
)]
pub struct Family {
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "id", into = "crate::id::Id", owned = true))
    )]
    pub id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "tree_id", into = "crate::id::Id", owned = true))
    )]
    pub tree_id: Uuid,
    /// Whether this is shown when the tree is published. Recorded now,
    /// enforced when authentication lands — see the roadmap.
    #[serde(default)]
    pub privacy: Privacy,
    /// The tags the couple carries, sorted by folded label (docs/data-model.md, Tag).
    #[serde(default)]
    pub tags: Vec<TagRef>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A spouse's membership in a family.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlFamilySpouse")
)]
pub struct FamilySpouse {
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "id", into = "crate::id::Id", owned = true))
    )]
    pub id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "family_id", into = "crate::id::Id", owned = true)
        )
    )]
    pub family_id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "person_id", into = "crate::id::Id", owned = true)
        )
    )]
    pub person_id: Uuid,
    pub role: SpouseRole,
    pub sort_order: i32,
}

/// A child's membership in a family.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlFamilyChild")
)]
pub struct FamilyChild {
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "id", into = "crate::id::Id", owned = true))
    )]
    pub id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "family_id", into = "crate::id::Id", owned = true)
        )
    )]
    pub family_id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "person_id", into = "crate::id::Id", owned = true)
        )
    )]
    pub person_id: Uuid,
    pub child_type: ChildType,
    pub sort_order: i32,
}
