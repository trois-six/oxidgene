//! The signed-in user's account, and the administrator's changes to users
//! (docs/api.md, Accounts). Web build only: the desktop has one local user.

use chrono::{DateTime, Utc};
use oxidgene_core::access::{InstanceRole, TreeRole, UserStatus};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::member::AccessEvent;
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

/// An uploaded avatar's version: the frontend fetches it by URL and caches
/// it by this `etag`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlUserAvatar")
)]
pub struct AvatarInfo {
    /// The version its address carries (`docs/architecture.md` §4.3).
    pub version: String,
    pub updated_at: DateTime<Utc>,
}

/// A user as those who may see them see them: `GET /users/{user_id}`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "UserProfileFields")
)]
pub struct UserProfile {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub id: Uuid,
    /// The name the user set, else the provider's; `null` for an erased
    /// user, shown as a former member.
    pub display_name: Option<String>,
    pub avatar: Option<AvatarInfo>,
}

/// The signed-in user's own account: `GET /me`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlMe")
)]
pub struct Me {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub id: Uuid,
    pub display_name: Option<String>,
    /// The provider's name, which returns when the user clears their own.
    pub provider_name: Option<String>,
    pub avatar: Option<AvatarInfo>,
    pub email: Option<String>,
    pub email_verified: bool,
    pub locale: Option<String>,
    pub instance_role: InstanceRole,
    pub can_create_trees: bool,
}

/// A user as an administrator manages them: `GET /admin/users`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlUser")
)]
pub struct ManagedUser {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub id: Uuid,
    pub display_name: Option<String>,
    pub username: Option<String>,
    pub email: Option<String>,
    pub email_verified: bool,
    pub issuer: Option<String>,
    pub subject: Option<String>,
    pub avatar: Option<AvatarInfo>,
    pub instance_role: InstanceRole,
    pub can_create_trees: bool,
    /// `active`, `deactivated` or `erased`.
    pub status: UserStatus,
    pub created_at: DateTime<Utc>,
    pub last_sign_in_at: DateTime<Utc>,
    pub deactivated_at: Option<DateTime<Utc>>,
    pub erased_at: Option<DateTime<Utc>>,
}

/// Everything OxidGene holds about the user, as JSON (GDPR Art. 15 and 20):
/// `GET /me/export`. API clients and conversations join it as the phases
/// that store them ship.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlAccountData")
)]
pub struct AccountData {
    pub exported_at: DateTime<Utc>,
    pub user: ManagedUser,
    pub display_name_set: Option<String>,
    pub provider_name: Option<String>,
    pub locale: Option<String>,
    pub updated_at: DateTime<Utc>,
    /// The trees the user holds a role on.
    pub memberships: Vec<AccountMembership>,
    /// The invitations addressed to the user's address, whatever their
    /// state.
    pub invitations: Vec<AccountInvitation>,
    /// The notification preferences the user changed: a kind, or `all` for
    /// the switch of all email, and `off`, `immediate`, `daily`, `on`.
    pub notification_preferences: Vec<AccountPreference>,
    /// The access log's events about the user, oldest first.
    pub access_events: Vec<AccessEvent>,
}

/// A notification preference the user changed, in their account data.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlAccountPreference")
)]
pub struct AccountPreference {
    pub kind: String,
    pub email: String,
}

/// An invitation addressed to the user, in their account data.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlAccountInvitation")
)]
pub struct AccountInvitation {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "tree_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub tree_id: Uuid,
    pub role: TreeRole,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub accepted_at: Option<DateTime<Utc>>,
    pub declined_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
}

/// One of the user's memberships, in their account data.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlAccountMembership")
)]
pub struct AccountMembership {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "tree_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub tree_id: Uuid,
    pub role: TreeRole,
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
}

/// One of the signed-in user's sessions: `GET /me/sessions`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlUserSession")
)]
pub struct SessionView {
    /// An opaque handle, by which the session is ended.
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
    pub last_used_at: DateTime<Utc>,
    /// The client the session signed in through.
    pub client_id: String,
    /// `firefox`, `chrome`, `edge`, `safari`, `opera` or `other`.
    pub browser: String,
    /// Whether it is the session of this request.
    pub current: bool,
}

impl Me {
    /// Whether the user is an instance administrator.
    #[must_use]
    pub fn is_admin(&self) -> bool {
        self.instance_role == InstanceRole::Admin
    }
}

/// What `GET /auth/session` answers, always with `200`, whether anyone is
/// signed in or not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthSession {
    /// `oidc` or `none`.
    pub mode: String,
    pub authenticated: bool,
    pub user: Option<SessionUser>,
    /// The web client the user signs in through; none in `none` mode.
    pub client_id: Option<String>,
    pub csrf_token: Option<String>,
    pub expires_at: Option<DateTime<Utc>>,
    pub idle_expires_at: Option<DateTime<Utc>>,
    /// The provider's account page, for the password and second factor.
    pub account_url: Option<String>,
}

impl AuthSession {
    /// Whether the server signs users in, as opposed to the `none` mode.
    #[must_use]
    pub fn signs_in(&self) -> bool {
        self.mode == "oidc"
    }
}

/// The signed-in user as `/auth/session` names them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionUser {
    pub id: Uuid,
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub email_verified: bool,
    pub locale: Option<String>,
    pub instance_role: InstanceRole,
    pub can_create_trees: bool,
}

/// What a sign-out answers: the provider's end-session address, if any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogoutAnswer {
    /// The provider's end-session address to navigate to, or `null`.
    pub logout_url: Option<String>,
}
