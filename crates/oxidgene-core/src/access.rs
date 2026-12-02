//! Who a request acts for, and what they may do with each tree
//! (docs/authorization.md §3, §4).
//!
//! - A [`Principal`] is who the request's credential names: the local owner
//!   of the desktop and of the web build's `none` mode, an anonymous
//!   visitor, or a signed-in user with the [`Identity`] their validated
//!   token carries.
//! - A [`ViewerContext`] holds the principal for one request, with the
//!   [`TreeAccess`] of each tree the request names, resolved once and kept
//!   for the request's later fields. Every service that writes takes it, to
//!   attribute its audit entry ([`Author`]); every surface checks it before
//!   an operation runs.
//! - A [`TreeRole`] maps to a [`PermissionSet`] by the matrix of §3.2.
//!
//! The types are shared by every build. Only the web build's `auth` feature
//! resolves another principal than [`Principal::Local`]; the desktop's
//! requests are always the local owner's, with every permission.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The issuer and subject the `none` mode's local owner is known by in a
/// job's recorded actor (docs/authentication.md §2).
pub const LOCAL_IDENTITY: &str = "local";

/// What a user may do on the instance as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlInstanceRole")
)]
pub enum InstanceRole {
    /// Manages users and ownerless trees; reads no tree's content by virtue
    /// of the role.
    Admin,
    User,
}

impl InstanceRole {
    /// The stored and serialized value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::User => "user",
        }
    }

    /// The role a stored value names; anything but `admin` is a user.
    pub fn parse(value: &str) -> Self {
        if value == "admin" {
            Self::Admin
        } else {
            Self::User
        }
    }
}

/// Whether an account may be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlUserStatus")
)]
pub enum UserStatus {
    Active,
    /// Signed out everywhere and refused at sign-in; reactivation restores
    /// the account as it was.
    Deactivated,
    /// A tombstone: nothing identifies the person any more.
    Erased,
}

impl UserStatus {
    /// The stored and serialized value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Deactivated => "deactivated",
            Self::Erased => "erased",
        }
    }

    /// The status a stored value names; anything unknown is `Deactivated`,
    /// refused at sign-in, never an active account.
    pub fn parse(value: &str) -> Self {
        match value {
            "active" => Self::Active,
            "erased" => Self::Erased,
            _ => Self::Deactivated,
        }
    }
}

/// A viewer's role on one tree (§3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlTreeRole")
)]
pub enum TreeRole {
    /// Derived from the tree's visibility or a share link: no membership.
    Visitor,
    /// Trusted with the whole tree, changes nothing.
    Guest,
    /// Builds the tree with the owner.
    Editor,
    /// The one account the tree belongs to.
    Owner,
}

impl TreeRole {
    /// The roles a membership stores.
    pub const MEMBER_ROLES: [Self; 3] = [Self::Owner, Self::Editor, Self::Guest];

    /// The stored and serialized value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Editor => "editor",
            Self::Guest => "guest",
            Self::Visitor => "visitor",
        }
    }

    /// The role a stored value names.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "owner" => Some(Self::Owner),
            "editor" => Some(Self::Editor),
            "guest" => Some(Self::Guest),
            "visitor" => Some(Self::Visitor),
            _ => None,
        }
    }

    /// What the role may do: the matrix of §3.2.
    ///
    /// A Guest's `export` depends on the tree's `guests_may_export`, a
    /// setting of the privacy settings (Privacy §9): the role alone does not
    /// hold it, and the access a request resolves adds it
    /// ([`TreeAccess::with_guest_export`]).
    pub fn permissions(self) -> PermissionSet {
        use Permission as P;
        const VISITOR: &[Permission] = &[P::Read];
        const GUEST: &[Permission] = &[P::Read, P::ReadPrivate, P::ReadTags, P::Leave];
        const EDITOR: &[Permission] = &[
            P::Read,
            P::ReadPrivate,
            P::ReadConfidential,
            P::ReadTags,
            P::HistoryRead,
            P::Tools,
            P::Create,
            P::Edit,
            P::PrivacyEdit,
            P::Delete,
            P::Merge,
            P::HistoryRestore,
            P::Export,
            P::Leave,
        ];
        match self {
            Self::Visitor => PermissionSet::of(VISITOR),
            Self::Guest => PermissionSet::of(GUEST),
            Self::Editor => PermissionSet::of(EDITOR),
            // Every permission but leaving: the owner transfers or deletes.
            Self::Owner => PermissionSet::of(Permission::ALL).without(P::Leave),
        }
    }
}

/// One permission of the matrix (§3.2): a stable identifier the server
/// checks and `viewer_access.permissions` lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// Persons, families, events, places, sources, citations, notes and
    /// media within the viewer's scope.
    Read,
    /// Private records and contemporaries unredacted.
    ReadPrivate,
    /// Persons excluded from sharing.
    ReadExcluded,
    /// Confidential notes.
    ReadConfidential,
    /// The tag vocabulary and the tags of records.
    ReadTags,
    /// The audit log and record versions.
    HistoryRead,
    /// Anomalies, potential duplicates, ancestry completeness, unlocated
    /// places.
    Tools,
    Create,
    Edit,
    /// A record's privacy and a note's confidentiality.
    PrivacyEdit,
    Delete,
    /// Person merges, dictionary renames and merges, bulk tagging.
    Merge,
    HistoryRestore,
    Export,
    /// Into the existing tree.
    Import,
    /// Name, roots, privacy settings, visibility.
    SettingsManage,
    ExclusionsManage,
    /// Members, invitations, share links.
    MembersManage,
    ApiClientsManage,
    AccessLogRead,
    /// With the instance's tree creation right.
    TreeDuplicate,
    TreeDelete,
    OwnershipTransfer,
    /// End one's own membership.
    Leave,
}

impl Permission {
    /// Every permission, in the matrix's order.
    pub const ALL: &'static [Self] = &[
        Self::Read,
        Self::ReadPrivate,
        Self::ReadExcluded,
        Self::ReadConfidential,
        Self::ReadTags,
        Self::HistoryRead,
        Self::Tools,
        Self::Create,
        Self::Edit,
        Self::PrivacyEdit,
        Self::Delete,
        Self::Merge,
        Self::HistoryRestore,
        Self::Export,
        Self::Import,
        Self::SettingsManage,
        Self::ExclusionsManage,
        Self::MembersManage,
        Self::ApiClientsManage,
        Self::AccessLogRead,
        Self::TreeDuplicate,
        Self::TreeDelete,
        Self::OwnershipTransfer,
        Self::Leave,
    ];

    /// The OAuth scope a bearer token needs to use the permission
    /// (docs/authorization.md §7.2): those of the table, and `tree:admin`
    /// for the owner's other operations, which fail closed.
    #[must_use]
    pub fn oauth_scope(self) -> &'static str {
        match self {
            Self::Read
            | Self::ReadPrivate
            | Self::ReadExcluded
            | Self::ReadConfidential
            | Self::ReadTags
            | Self::Tools => "tree:read",
            Self::Create
            | Self::Edit
            | Self::PrivacyEdit
            | Self::Delete
            | Self::Merge
            | Self::HistoryRestore => "tree:write",
            Self::HistoryRead => "history:read",
            Self::Import => "import",
            Self::Export => "export",
            Self::SettingsManage
            | Self::ExclusionsManage
            | Self::MembersManage
            | Self::ApiClientsManage
            | Self::AccessLogRead
            | Self::TreeDuplicate
            | Self::TreeDelete
            | Self::OwnershipTransfer
            | Self::Leave => "tree:admin",
        }
    }

    /// The stable identifier.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::ReadPrivate => "read_private",
            Self::ReadExcluded => "read_excluded",
            Self::ReadConfidential => "read_confidential",
            Self::ReadTags => "read_tags",
            Self::HistoryRead => "history_read",
            Self::Tools => "tools",
            Self::Create => "create",
            Self::Edit => "edit",
            Self::PrivacyEdit => "privacy_edit",
            Self::Delete => "delete",
            Self::Merge => "merge",
            Self::HistoryRestore => "history_restore",
            Self::Export => "export",
            Self::Import => "import",
            Self::SettingsManage => "settings_manage",
            Self::ExclusionsManage => "exclusions_manage",
            Self::MembersManage => "members_manage",
            Self::ApiClientsManage => "api_clients_manage",
            Self::AccessLogRead => "access_log_read",
            Self::TreeDuplicate => "tree_duplicate",
            Self::TreeDelete => "tree_delete",
            Self::OwnershipTransfer => "ownership_transfer",
            Self::Leave => "leave",
        }
    }

    fn bit(self) -> u32 {
        1 << (self as u32)
    }
}

/// A set of permissions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PermissionSet(u32);

impl PermissionSet {
    /// The set of `permissions`.
    pub fn of(permissions: &[Permission]) -> Self {
        Self(permissions.iter().fold(0, |bits, p| bits | p.bit()))
    }

    /// This set less `permission`.
    #[must_use]
    pub fn without(self, permission: Permission) -> Self {
        Self(self.0 & !permission.bit())
    }

    /// This set with `permission`.
    #[must_use]
    pub fn with(self, permission: Permission) -> Self {
        Self(self.0 | permission.bit())
    }

    pub fn contains(self, permission: Permission) -> bool {
        self.0 & permission.bit() != 0
    }

    /// The permissions held, in the matrix's order.
    pub fn iter(self) -> impl Iterator<Item = Permission> {
        Permission::ALL
            .iter()
            .copied()
            .filter(move |p| self.contains(*p))
    }
}

/// What a viewer may do with one tree, for one request (§4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreeAccess {
    pub role: TreeRole,
    pub permissions: PermissionSet,
    /// The access scope the viewer is limited to: the persons a share
    /// reaches (§6.5), none for the whole tree.
    pub scope_id: Option<Uuid>,
    /// Whether the owner's exclusions hide persons from the viewer: always,
    /// unless the viewer is the owner (Privacy §6).
    pub exclusions_apply: bool,
    /// The share link the access comes from, for a Visitor who holds one
    /// (§6.3): the access log names it.
    pub share_link_id: Option<Uuid>,
}

impl TreeAccess {
    /// The access of a member holding `role`, unscoped.
    pub fn of_role(role: TreeRole) -> Self {
        Self {
            role,
            permissions: role.permissions(),
            scope_id: None,
            exclusions_apply: role != TreeRole::Owner,
            share_link_id: None,
        }
    }

    /// This access limited to scope `scope_id`, when there is one.
    #[must_use]
    pub fn scoped(self, scope_id: Option<Uuid>) -> Self {
        Self { scope_id, ..self }
    }

    /// Whether this access is preferred to `other` for the same viewer
    /// (§3.1): the higher role, and at equal role the one without a scope.
    pub fn outranks(&self, other: &Self) -> bool {
        (self.role, self.scope_id.is_none()) > (other.role, other.scope_id.is_none())
    }

    pub fn allows(&self, permission: Permission) -> bool {
        self.permissions.contains(permission)
    }

    /// This access with `export` when the tree lets its Guests export
    /// (`guests_may_export`, Privacy §9) and the access is a Guest's.
    #[must_use]
    pub fn with_guest_export(mut self, guests_may_export: bool) -> Self {
        if self.role == TreeRole::Guest && guests_may_export {
            self.permissions = self.permissions.with(Permission::Export);
        }
        self
    }

    /// The part the frontend sees, to offer what the viewer may do.
    pub fn viewer_access(&self) -> ViewerAccess {
        ViewerAccess {
            role: self.role,
            permissions: self.permissions.iter().collect(),
            scoped: self.scope_id.is_some(),
        }
    }
}

/// The public part of a [`TreeAccess`], returned on every tree read as
/// `viewer_access` (§4.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlViewerAccess")
)]
pub struct ViewerAccess {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "role",
                into = "String",
                with = "crate::graphql::role_text",
                owned = true
            )
        )
    )]
    pub role: TreeRole,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "permissions",
                into = "Vec<String>",
                with = "crate::graphql::permission_texts",
                owned = true
            )
        )
    )]
    pub permissions: Vec<Permission>,
    /// The viewer sees a share's scope rather than the whole tree.
    pub scoped: bool,
}

impl ViewerAccess {
    /// The local owner's: every permission of the owner, unscoped.
    pub fn local() -> Self {
        TreeAccess::of_role(TreeRole::Owner).viewer_access()
    }

    pub fn allows(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }
}

impl Default for ViewerAccess {
    /// What a tree read missing its `viewer_access` grants: a Visitor's
    /// `read`, never more. Every read carries one — the local owner's on the
    /// desktop and in `none` mode ([`Self::local`]) — so a client that falls
    /// back to this fails closed, offering no control the server would
    /// refuse.
    fn default() -> Self {
        TreeAccess::of_role(TreeRole::Visitor).viewer_access()
    }
}

/// The identity of a signed-in request, from a token validated for it
/// (docs/authentication.md §5.4).
#[derive(Clone, PartialEq, Eq)]
pub struct Identity {
    /// The access token's `iss`.
    pub issuer: String,
    /// The access token's `sub`: never logged.
    pub subject: String,
    /// The user row the issuer and subject key.
    pub user_id: Uuid,
    /// The token's `client_id`, else `azp`.
    pub client_id: Option<String>,
    /// The token's scopes.
    pub scopes: Vec<String>,
    /// The digest of the session id, for a cookie session.
    pub session_id: Option<String>,
    /// The API client the `client_id` names, once API clients ship.
    pub api_client_id: Option<Uuid>,
    /// The user's instance role, read with the user row.
    pub instance_role: InstanceRole,
    /// Whether the user may create trees, read with the user row.
    pub can_create_trees: bool,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The subject identifies a person at the provider: never printed.
        f.debug_struct("Identity")
            .field("user_id", &self.user_id)
            .field("client_id", &self.client_id)
            .field("scopes", &self.scopes)
            .field("instance_role", &self.instance_role)
            .field("can_create_trees", &self.can_create_trees)
            .finish_non_exhaustive()
    }
}

/// Who a request acts for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Principal {
    /// The single user of the desktop and of the `none` mode, owner of
    /// every tree: issuer and subject `local`.
    Local,
    /// No credential.
    Anonymous,
    /// A signed-in user, through a session or a trusted client's token.
    User(Identity),
}

impl Principal {
    /// The signed-in user, if any.
    pub fn user(&self) -> Option<&Identity> {
        match self {
            Self::User(identity) => Some(identity),
            Self::Local | Self::Anonymous => None,
        }
    }

    /// The client the request came through, for logs, spans and the
    /// history: configuration, not personal data.
    pub fn client_id(&self) -> Option<&str> {
        self.user()
            .and_then(|identity| identity.client_id.as_deref())
    }
}

/// Who an audit entry names as its author (§9.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlAuthorKind")
)]
pub enum AuthorKind {
    User,
    ApiClient,
    /// The desktop's user, or the `none` mode's.
    #[default]
    Local,
}

impl AuthorKind {
    /// Every kind: the values the `audit_entry.author_kind` column accepts.
    pub const ALL: [Self; 3] = [Self::User, Self::ApiClient, Self::Local];

    /// The stored and serialized value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::ApiClient => "api_client",
            Self::Local => "local",
        }
    }

    /// The kind a stored value names; anything unknown is local.
    pub fn parse(value: &str) -> Self {
        match value {
            "user" => Self::User,
            "api_client" => Self::ApiClient,
            _ => Self::Local,
        }
    }
}

/// The author a write records: who, and through which client.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Author {
    pub kind: AuthorKind,
    pub user_id: Option<Uuid>,
    pub api_client_id: Option<Uuid>,
    /// The OAuth client the write came through: the web client, an
    /// assistant, an API client.
    pub client_id: Option<String>,
}

/// The actor of a background job, recorded at submission and acted for by
/// the worker (docs/authentication.md §5.5). Never a token.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct JobActor {
    pub issuer: Option<String>,
    pub subject: Option<String>,
    /// The user, `None` for the local owner.
    pub user_id: Option<Uuid>,
    pub client_id: Option<String>,
    pub api_client_id: Option<Uuid>,
    pub scopes: Vec<String>,
    /// The digest of the submitting session's id.
    pub session: Option<String>,
}

impl JobActor {
    /// The local owner's: the desktop's, and every request's in the `none`
    /// mode.
    #[must_use]
    pub fn local() -> Self {
        Self {
            issuer: Some(LOCAL_IDENTITY.to_string()),
            subject: Some(LOCAL_IDENTITY.to_string()),
            ..Self::default()
        }
    }

    /// Whether it is the local owner's, who owns every tree: never an actor
    /// without a user that says nothing else, such as an anonymous one.
    #[must_use]
    pub fn is_local(&self) -> bool {
        self.user_id.is_none()
            && self.issuer.as_deref() == Some(LOCAL_IDENTITY)
            && self.subject.as_deref() == Some(LOCAL_IDENTITY)
    }
}

impl std::fmt::Debug for JobActor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JobActor")
            .field("user_id", &self.user_id)
            .field("client_id", &self.client_id)
            .finish_non_exhaustive()
    }
}

/// One request's viewer: its principal, the share links its browser
/// session holds, and the access to each tree it named, resolved once
/// (§4.1). Never shared between requests.
#[derive(Debug)]
pub struct ViewerContext {
    principal: Principal,
    /// The share links whose grant the session holds (§6.3): each makes
    /// its holder a Visitor of its tree while it is live.
    share_links: Vec<Uuid>,
    trees: Mutex<HashMap<Uuid, TreeAccess>>,
    /// What the viewer sees of each tree the request read (Privacy §5),
    /// built once by the first read that redacts.
    redactions: Mutex<HashMap<Uuid, std::sync::Arc<crate::redaction::Redaction>>>,
    /// What the API layer derives from a tree's redaction for the rest of
    /// the request — the records it hides — one value per tree and type.
    derived: Derived,
}

/// The values [`ViewerContext::derived`] keeps, by tree and type.
#[derive(Default)]
struct Derived(Mutex<HashMap<(Uuid, std::any::TypeId), DerivedValue>>);

/// A value [`ViewerContext::derived`] keeps.
type DerivedValue = std::sync::Arc<dyn std::any::Any + Send + Sync>;

impl std::fmt::Debug for Derived {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Derived").finish_non_exhaustive()
    }
}

impl Derived {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(Uuid, std::any::TypeId), DerivedValue>> {
        // A panic while holding it leaves a valid map.
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl ViewerContext {
    pub fn new(principal: Principal) -> Self {
        Self {
            principal,
            share_links: Vec::new(),
            trees: Mutex::default(),
            redactions: Mutex::default(),
            derived: Derived::default(),
        }
    }

    /// This viewer holding the grants of `share_links` as well.
    #[must_use]
    pub fn with_share_links(mut self, share_links: Vec<Uuid>) -> Self {
        self.share_links = share_links;
        self
    }

    /// The share links whose grant the viewer's session holds.
    pub fn share_links(&self) -> &[Uuid] {
        &self.share_links
    }

    /// The local owner of every tree: the desktop, the `none` mode, the
    /// stdio MCP server.
    pub fn local() -> Self {
        Self::new(Principal::Local)
    }

    pub fn anonymous() -> Self {
        Self::new(Principal::Anonymous)
    }

    pub fn principal(&self) -> &Principal {
        &self.principal
    }

    /// The signed-in user, if any.
    pub fn user(&self) -> Option<&Identity> {
        self.principal.user()
    }

    pub fn is_local(&self) -> bool {
        matches!(self.principal, Principal::Local)
    }

    pub fn is_anonymous(&self) -> bool {
        matches!(self.principal, Principal::Anonymous)
    }

    /// The client the request came through.
    pub fn client_id(&self) -> Option<&str> {
        self.principal.client_id()
    }

    /// Whether the viewer may create a tree: the local owner always, a user
    /// with the instance's right.
    pub fn may_create_trees(&self) -> bool {
        match &self.principal {
            Principal::Local => true,
            Principal::User(identity) => identity.can_create_trees,
            Principal::Anonymous => false,
        }
    }

    /// Whether the viewer is an instance administrator.
    pub fn is_admin(&self) -> bool {
        self.user()
            .is_some_and(|identity| identity.instance_role == InstanceRole::Admin)
    }

    /// Whether the viewer's credential grants the OAuth scope `scope`: a
    /// bearer token's scopes bound what its request may do
    /// (docs/authentication.md §5.2), and so do those a job recorded from
    /// one. A session, the local owner and an anonymous viewer carry no
    /// scope to check.
    #[must_use]
    pub fn token_grants(&self, scope: &str) -> bool {
        match self.user() {
            Some(identity) if identity.session_id.is_none() => {
                identity.scopes.iter().any(|granted| granted == scope)
            }
            _ => true,
        }
    }

    /// The author the viewer's writes record.
    pub fn author(&self) -> Author {
        match &self.principal {
            Principal::User(identity) => Author {
                kind: if identity.api_client_id.is_some() {
                    AuthorKind::ApiClient
                } else {
                    AuthorKind::User
                },
                user_id: Some(identity.user_id),
                api_client_id: identity.api_client_id,
                client_id: identity.client_id.clone(),
            },
            Principal::Local | Principal::Anonymous => Author::default(),
        }
    }

    /// The actor a job the viewer submits records.
    pub fn job_actor(&self) -> JobActor {
        match &self.principal {
            Principal::User(identity) => JobActor {
                issuer: Some(identity.issuer.clone()),
                subject: Some(identity.subject.clone()),
                user_id: Some(identity.user_id),
                client_id: identity.client_id.clone(),
                api_client_id: identity.api_client_id,
                scopes: identity.scopes.clone(),
                session: identity.session_id.clone(),
            },
            Principal::Local => JobActor::local(),
            // Nobody: a job it submitted would act for no one, never for
            // the local owner.
            Principal::Anonymous => JobActor::default(),
        }
    }

    /// The access to tree `tree_id` this request already resolved.
    pub fn cached(&self, tree_id: Uuid) -> Option<TreeAccess> {
        self.lock().get(&tree_id).copied()
    }

    /// Keep the access to tree `tree_id` for the rest of the request.
    pub fn remember(&self, tree_id: Uuid, access: TreeAccess) {
        self.lock().insert(tree_id, access);
    }

    /// Forget what the request resolved for tree `tree_id`: a write of the
    /// request changed the viewer's role on it.
    pub fn forget(&self, tree_id: Uuid) {
        self.lock().remove(&tree_id);
        self.redactions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&tree_id);
        self.derived.lock().retain(|(tree, _), _| *tree != tree_id);
    }

    /// The request's value of type `T` for tree `tree_id`, made with
    /// `T::default()` the first time it is asked for: a slot the API layer
    /// fills once per request with what it derives from the tree's
    /// redaction.
    pub fn derived<T: Default + Send + Sync + 'static>(&self, tree_id: Uuid) -> std::sync::Arc<T> {
        let value = std::sync::Arc::clone(
            self.derived
                .lock()
                .entry((tree_id, std::any::TypeId::of::<T>()))
                .or_insert_with(|| std::sync::Arc::new(T::default())),
        );
        value
            .downcast::<T>()
            .expect("a derived value is filed under its type")
    }

    /// What the viewer sees of tree `tree_id`, as this request built it.
    pub fn cached_redaction(
        &self,
        tree_id: Uuid,
    ) -> Option<std::sync::Arc<crate::redaction::Redaction>> {
        self.redactions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&tree_id)
            .cloned()
    }

    /// Keep what the viewer sees of tree `tree_id` for the rest of the
    /// request.
    pub fn remember_redaction(
        &self,
        tree_id: Uuid,
        redaction: std::sync::Arc<crate::redaction::Redaction>,
    ) {
        self.redactions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(tree_id, redaction);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Uuid, TreeAccess>> {
        // A panic while holding it leaves a valid map.
        self.trees
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `AuthorKind::ALL` is the list the schema's `CHECK` on
    /// `audit_entry.author_kind` is written from. The match is exhaustive:
    /// a new variant does not compile until it is placed here.
    #[test]
    fn the_author_kinds_list_holds_every_variant() {
        fn after(kind: Option<AuthorKind>) -> Option<AuthorKind> {
            match kind {
                None => Some(AuthorKind::User),
                Some(AuthorKind::User) => Some(AuthorKind::ApiClient),
                Some(AuthorKind::ApiClient) => Some(AuthorKind::Local),
                Some(AuthorKind::Local) => None,
            }
        }
        let kinds: Vec<_> = std::iter::successors(after(None), |k| after(Some(*k))).collect();
        assert_eq!(kinds, AuthorKind::ALL);
        for kind in AuthorKind::ALL {
            assert_eq!(AuthorKind::parse(kind.as_str()), kind);
        }
    }

    /// The matrix of docs/authorization.md §3.2, row by row: owner, editor,
    /// guest, visitor.
    const MATRIX: &[(Permission, [bool; 4])] = &[
        (Permission::Read, [true, true, true, true]),
        (Permission::ReadPrivate, [true, true, true, false]),
        (Permission::ReadExcluded, [true, false, false, false]),
        (Permission::ReadConfidential, [true, true, false, false]),
        (Permission::ReadTags, [true, true, true, false]),
        (Permission::HistoryRead, [true, true, false, false]),
        (Permission::Tools, [true, true, false, false]),
        (Permission::Create, [true, true, false, false]),
        (Permission::Edit, [true, true, false, false]),
        (Permission::PrivacyEdit, [true, true, false, false]),
        (Permission::Delete, [true, true, false, false]),
        (Permission::Merge, [true, true, false, false]),
        (Permission::HistoryRestore, [true, true, false, false]),
        (Permission::Export, [true, true, false, false]),
        (Permission::Import, [true, false, false, false]),
        (Permission::SettingsManage, [true, false, false, false]),
        (Permission::ExclusionsManage, [true, false, false, false]),
        (Permission::MembersManage, [true, false, false, false]),
        (Permission::ApiClientsManage, [true, false, false, false]),
        (Permission::AccessLogRead, [true, false, false, false]),
        (Permission::TreeDuplicate, [true, false, false, false]),
        (Permission::TreeDelete, [true, false, false, false]),
        (Permission::OwnershipTransfer, [true, false, false, false]),
        (Permission::Leave, [false, true, true, false]),
    ];

    #[test]
    fn each_role_holds_the_permissions_of_the_matrix() {
        assert_eq!(MATRIX.len(), Permission::ALL.len());
        let roles = [
            TreeRole::Owner,
            TreeRole::Editor,
            TreeRole::Guest,
            TreeRole::Visitor,
        ];
        for (permission, expected) in MATRIX {
            for (role, allowed) in roles.iter().zip(expected) {
                assert_eq!(
                    role.permissions().contains(*permission),
                    *allowed,
                    "{} for {}",
                    permission.as_str(),
                    role.as_str()
                );
            }
        }
    }

    #[test]
    fn a_missing_viewer_access_grants_only_a_visitors_read() {
        let fallback = ViewerAccess::default();
        assert_eq!(fallback.role, TreeRole::Visitor);
        assert_eq!(fallback.permissions, vec![Permission::Read]);
        assert!(!fallback.scoped);
        // A read that omits it, as a client's `#[serde(default)]` takes it.
        #[derive(Deserialize)]
        struct Read {
            #[serde(default)]
            viewer_access: ViewerAccess,
        }
        let read: Read = serde_json::from_str("{}").unwrap();
        assert!(!read.viewer_access.allows(Permission::Edit));
        // The local owner's stays explicit.
        assert!(ViewerAccess::local().allows(Permission::SettingsManage));
    }

    #[test]
    fn identifiers_round_trip_through_serde() {
        for permission in Permission::ALL {
            let json = serde_json::to_string(permission).unwrap();
            assert_eq!(json, format!("\"{}\"", permission.as_str()));
        }
        for role in TreeRole::MEMBER_ROLES {
            assert_eq!(TreeRole::parse(role.as_str()), Some(role));
        }
        assert_eq!(TreeRole::parse("visitor"), Some(TreeRole::Visitor));
        assert_eq!(TreeRole::parse("admin"), None);
    }

    #[test]
    fn a_guest_exports_only_where_the_tree_lets_guests_export() {
        let guest = TreeAccess::of_role(TreeRole::Guest);
        assert!(!guest.with_guest_export(false).allows(Permission::Export));
        assert!(guest.with_guest_export(true).allows(Permission::Export));
        // The setting is a Guest's only: it takes nothing from anyone else.
        let editor = TreeAccess::of_role(TreeRole::Editor);
        assert!(editor.with_guest_export(false).allows(Permission::Export));
    }

    #[test]
    fn only_the_owner_skips_the_exclusions() {
        assert!(!TreeAccess::of_role(TreeRole::Owner).exclusions_apply);
        assert!(TreeAccess::of_role(TreeRole::Editor).exclusions_apply);
        assert!(TreeAccess::of_role(TreeRole::Guest).exclusions_apply);
    }

    #[test]
    fn the_local_owner_authors_as_local_and_a_user_as_themselves() {
        assert_eq!(ViewerContext::local().author(), Author::default());
        let identity = Identity {
            issuer: "https://id.example.invalid".into(),
            subject: "subject-value".into(),
            user_id: Uuid::nil(),
            client_id: Some("oxidgene-web".into()),
            scopes: vec![],
            session_id: Some("session-digest".into()),
            api_client_id: None,
            instance_role: InstanceRole::User,
            can_create_trees: false,
        };
        let viewer = ViewerContext::new(Principal::User(identity));
        let author = viewer.author();
        assert_eq!(author.kind, AuthorKind::User);
        assert_eq!(author.user_id, Some(Uuid::nil()));
        assert_eq!(author.client_id.as_deref(), Some("oxidgene-web"));
        assert!(!viewer.may_create_trees());
        let printed = format!("{viewer:?} {:?}", viewer.job_actor());
        assert!(!printed.contains("subject-value"), "{printed}");
        assert!(!printed.contains("session-digest"), "{printed}");
    }

    #[test]
    fn a_bearer_tokens_scopes_bound_it_and_a_sessions_do_not() {
        let identity = |session: Option<&str>| Identity {
            issuer: "https://id.example.invalid".into(),
            subject: "subject-value".into(),
            user_id: Uuid::nil(),
            client_id: Some("oxidgene-mcp".into()),
            scopes: vec!["tree:read".into()],
            session_id: session.map(str::to_owned),
            api_client_id: None,
            instance_role: InstanceRole::User,
            can_create_trees: false,
        };
        let bearer = ViewerContext::new(Principal::User(identity(None)));
        assert!(bearer.token_grants(Permission::Read.oauth_scope()));
        assert!(!bearer.token_grants(Permission::Edit.oauth_scope()));
        assert!(!bearer.token_grants(Permission::TreeDelete.oauth_scope()));
        let session = ViewerContext::new(Principal::User(identity(Some("digest"))));
        assert!(session.token_grants(Permission::TreeDelete.oauth_scope()));
        assert!(ViewerContext::local().token_grants("instance:admin"));
    }

    #[test]
    fn only_the_local_owner_submits_jobs_as_the_local_owner() {
        assert!(ViewerContext::local().job_actor().is_local());
        assert!(!ViewerContext::anonymous().job_actor().is_local());
        assert!(!JobActor::default().is_local());
    }
}
