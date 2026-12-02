//! The members of a tree (docs/api.md, Members). Web build only.

use chrono::{DateTime, Utc};
use oxidgene_core::access::TreeRole;
use oxidgene_core::id::Id;
use oxidgene_core::sharing::ScopeDefinition;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::patch::Patch;
use crate::sharing::ScopeView;

/// What a member update changes: a field left out is kept, `null` clears an
/// optional one. The role and the expiry are the owner's to change; the
/// "Who am I?" person is the member's own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdateTreeMemberInput")
)]
pub struct MemberPatch {
    /// `editor` or `guest`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<TreeRole>,
    /// The part of the tree the member is limited to; `null` for the whole
    /// tree.
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub scope: Patch<ScopeDefinition>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub expires_at: Patch<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub self_person_id: Patch<Id>,
}

/// A member of a tree, as the members list shows them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlTreeMember")
)]
pub struct MemberView {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "user_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub user_id: Uuid,
    /// The member's name; `None` for one without, shown by the generated
    /// avatar's initials.
    pub display_name: Option<String>,
    pub role: TreeRole,
    /// The part of the tree the member is limited to; none for the whole
    /// tree (§6.5).
    pub scope: Option<ScopeView>,
    /// The member's own "Who am I?" person.
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "self_person_id",
                into = "Option<oxidgene_core::id::Id>",
                with = "oxidgene_core::graphql::option_id",
                owned = true
            )
        )
    )]
    pub self_person_id: Option<Uuid>,
    pub expires_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A tree as an administrator sees it: metadata only, never its content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlAdminTree")
)]
pub struct AdminTree {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub id: Uuid,
    pub name: String,
    /// `None` for an ownerless tree, created in the `none` mode.
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "owner_id",
                into = "Option<oxidgene_core::id::Id>",
                with = "oxidgene_core::graphql::option_id",
                owned = true
            )
        )
    )]
    pub owner_id: Option<Uuid>,
    pub owner_name: Option<String>,
    /// The number of persons: the tree's size.
    pub person_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// One event of the access log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlAccessEvent")
)]
pub struct AccessEvent {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub id: Uuid,
    pub occurred_at: DateTime<Utc>,
    /// What happened: `request_refused`, `login_succeeded`, `membership_expired`…
    pub kind: String,
    /// `user`, `api_client`, `link`, `anonymous` or `local`.
    pub principal_kind: String,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "user_id",
                into = "Option<oxidgene_core::id::Id>",
                with = "oxidgene_core::graphql::option_id",
                owned = true
            )
        )
    )]
    pub user_id: Option<Uuid>,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "api_client_id",
                into = "Option<oxidgene_core::id::Id>",
                with = "oxidgene_core::graphql::option_id",
                owned = true
            )
        )
    )]
    pub api_client_id: Option<Uuid>,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "share_link_id",
                into = "Option<oxidgene_core::id::Id>",
                with = "oxidgene_core::graphql::option_id",
                owned = true
            )
        )
    )]
    pub share_link_id: Option<Uuid>,
    pub client_id: Option<String>,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "tree_id",
                into = "Option<oxidgene_core::id::Id>",
                with = "oxidgene_core::graphql::option_id",
                owned = true
            )
        )
    )]
    pub tree_id: Option<Uuid>,
    /// The route template, or the GraphQL root fields.
    pub route: Option<String>,
    /// The permission refused.
    pub permission: Option<String>,
    /// The outcome code.
    pub outcome: String,
    pub request_id: Option<String>,
}
