//! The signed-in user's account, and the administrator's changes to users
//! (docs/api.md, Accounts). Web build only: the desktop has one local user.

use oxidgene_core::access::{InstanceRole, UserStatus};
use serde::{Deserialize, Serialize};

use crate::patch::Patch;

/// What `PUT /me` changes: an absent field is kept, `display_name: null`
/// returns to the provider's name and `locale: null` to the provider's.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdateMeInput")
)]
pub struct ProfilePatch {
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub display_name: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub locale: Patch<String>,
}

/// What an administrator changes on a user: `PUT /admin/users/{user_id}`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdateUserInput")
)]
pub struct UserPatch {
    /// Refused while the roles claim decides it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_role: Option<InstanceRole>,
    /// Refused while the roles claim decides it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_create_trees: Option<bool>,
    /// `active` or `deactivated`; an erased account stays erased.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<UserStatus>,
}

/// A user's new identity at the provider: `PUT /admin/users/{user_id}/identity`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "RebindUserIdentityInput")
)]
pub struct IdentityRebind {
    pub issuer: String,
    pub subject: String,
}
