//! Sharing a tree (docs/api.md, Sharing).

use chrono::{DateTime, Utc};
use oxidgene_core::access::TreeRole;
use oxidgene_core::id::Id;
use oxidgene_core::sharing::ScopeDefinition;
use serde::{Deserialize, Serialize};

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
