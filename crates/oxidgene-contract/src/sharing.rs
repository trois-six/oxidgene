//! Sharing a tree (docs/api.md, Sharing).

use chrono::{DateTime, Utc};
use oxidgene_core::access::TreeRole;
use oxidgene_core::id::Id;
use oxidgene_core::sharing::ScopeDefinition;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::member::MemberView;
use crate::patch::Patch;

/// A share: one of `email`, `username` and `user_id`, the role, and
/// optionally a scope, the membership's expiry and the invitation's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "ShareTreeInput")
)]
pub struct ShareRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id: Option<Id>,
    /// `editor` or `guest`.
    pub role: TreeRole,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<ScopeDefinition>,
    /// When the membership ends; none for never.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<DateTime<Utc>>,
    /// When an invitation this share makes stops waiting: 14 days by
    /// default, at most 90.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invitation_expires_at: Option<DateTime<Utc>>,
}

/// A share link to create.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "CreateShareLinkInput")
)]
pub struct NewShareLinkRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<ScopeDefinition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<DateTime<Utc>>,
}

/// What a share link update changes: a field left out is kept, `null`
/// clears it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdateShareLinkInput")
)]
pub struct ShareLinkPatch {
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub label: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub scope: Patch<ScopeDefinition>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub expires_at: Patch<DateTime<Utc>>,
}

/// How an invitation reaches its address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlDelivery")
)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    /// OxidGene mails it.
    Email,
    /// The owner copies the link and sends it themselves.
    Manual,
}

/// A share link as the owner's sharing section lists it: never its token.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlShareLink")
)]
pub struct ShareLinkView {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub id: Uuid,
    pub label: Option<String>,
    pub scope: Option<ScopeView>,
    pub expires_at: Option<DateTime<Utc>>,
    /// Whether the link has expired: it grants nothing any more.
    pub expired: bool,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub use_count: i64,
}

/// A link just created, with its URL: shown once.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlCreatedShareLink")
)]
pub struct CreatedShareLink {
    pub link: ShareLinkView,
    /// `{public_url}/auth/share/{token}`.
    pub url: String,
}

/// A scope as the sharing surfaces show it: its definition, its root's
/// name, and whether the root is deleted, which leaves the scope empty until
/// the root is restored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlAccessScope")
)]
pub struct ScopeView {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub id: Uuid,
    #[serde(flatten)]
    #[cfg_attr(feature = "graphql", graphql(flatten))]
    pub definition: ScopeDefinition,
    /// The root's display name; none when they have none.
    pub person_name: Option<String>,
    /// The root is deleted: the scope reaches nobody until it is restored.
    pub person_deleted: bool,
}

/// What a scope reaches (docs/authorization.md §6.5, Preview).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlScopePreview")
)]
pub struct ScopePreview {
    /// The persons the definition reaches, or the tree's live persons
    /// without one.
    pub person_count: u64,
    /// Of those, the persons a Visitor sees: neither excluded from sharing,
    /// nor private, nor contemporary under the tree's settings
    /// (docs/privacy.md §3.1). What the visibility settings announce before
    /// saving (§6.4).
    pub visitor_count: u64,
    /// Of those, the persons excluded from sharing, whom no share reaches.
    pub excluded_count: u64,
}

/// An invitation as the owner's members section lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlTreeInvitation")
)]
pub struct InvitationView {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub id: Uuid,
    pub email: String,
    pub role: TreeRole,
    pub scope: Option<ScopeView>,
    pub membership_expires_at: Option<DateTime<Utc>>,
    pub expires_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub last_sent_at: Option<DateTime<Utc>>,
    /// The link to send by hand, `{public_url}/invitations`: it carries no
    /// secret, and only the invited verified address accepts.
    pub link: String,
    pub delivery: Delivery,
}

/// An invitation as the invited user sees it on their home.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlMyInvitation")
)]
pub struct MyInvitation {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "tree_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub tree_id: Uuid,
    pub tree_name: String,
    /// The display name of the owner who invited.
    pub inviter_name: Option<String>,
    pub role: TreeRole,
    /// Whether the membership will be limited to a part of the tree.
    pub scoped: bool,
    pub membership_expires_at: Option<DateTime<Utc>>,
    pub expires_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
}

/// One of the people the owner already shares with (§6.1): never their
/// address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlShareCandidate")
)]
pub struct ShareCandidate {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "user_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub user_id: Uuid,
    pub display_name: Option<String>,
}

/// What sharing made: a membership (`201`), or an invitation (`202`) for
/// an address no account has.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlShareOutcome")
)]
pub struct ShareOutcome {
    pub member: Option<MemberView>,
    pub invitation: Option<InvitationView>,
}

impl InvitationView {
    /// Whether the owner sends the invitation's link themselves.
    #[must_use]
    pub fn manual(&self) -> bool {
        self.delivery == Delivery::Manual
    }
}

/// What accepting an invitation answers: the membership it became.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AcceptedInvitation {
    pub member: MemberView,
}
