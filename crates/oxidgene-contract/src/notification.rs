//! The notification preferences (docs/api.md, Notifications).

use chrono::{DateTime, Utc};
use oxidgene_core::notification::NotificationKind;
use oxidgene_core::types::Connection;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// How a user wants one kind of notification by email.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlEmailPreference")
)]
#[serde(rename_all = "snake_case")]
pub enum EmailPreference {
    Off,
    Immediate,
    Daily,
}

impl EmailPreference {
    /// The stored and serialized form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Immediate => "immediate",
            Self::Daily => "daily",
        }
    }

    /// The preference `value` stores, if it is one.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        [Self::Off, Self::Immediate, Self::Daily]
            .into_iter()
            .find(|preference| preference.as_str() == value)
    }
}

/// One kind's preference: what a read returns, and what a change sets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject, async_graphql::InputObject),
    graphql(name = "GqlKindPreference", input_name = "KindPreferenceInput")
)]
pub struct KindPreference {
    pub kind: NotificationKind,
    pub email: EmailPreference,
}

/// A change to the notification preferences: `PUT /me/notification-preferences`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "NotificationPreferencesInput")
)]
pub struct PreferencesPatch {
    /// The switch turning all email off or on; left out, it is kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email_enabled: Option<bool>,
    /// The kinds whose preference changes; the others are kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub kinds: Vec<KindPreference>,
}

/// A user's notification preferences: in the application always; by
/// email as each kind says, unless all email is off.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlNotificationPreferences")
)]
pub struct NotificationPreferences {
    /// Whether the deployment mails at all: without, the email preferences
    /// are hidden.
    pub email_available: bool,
    /// The switch turning all email off.
    pub email_enabled: bool,
    pub kinds: Vec<KindPreference>,
}

/// What a one-click unsubscribe turned off: a kind, or the digest's kinds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Unsubscribed {
    /// The kind, or `digest`.
    pub kind: String,
}

/// A notification as its reader sees it, what it names resolved under
/// their access now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlNotification")
)]
pub struct NotificationView {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub id: Uuid,
    pub kind: NotificationKind,
    /// The tree it is about, while the reader sees it.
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
    pub tree_name: Option<String>,
    /// Whether it is about a tree the reader no longer sees.
    pub tree_unavailable: bool,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "actor_id",
                into = "Option<oxidgene_core::id::Id>",
                with = "oxidgene_core::graphql::option_id",
                owned = true
            )
        )
    )]
    pub actor_id: Option<Uuid>,
    pub actor_name: Option<String>,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "subject_id",
                into = "Option<oxidgene_core::id::Id>",
                with = "oxidgene_core::graphql::option_id",
                owned = true
            )
        )
    )]
    pub subject_id: Option<Uuid>,
    /// The user it is about, for `ownership_transferred`.
    pub subject_name: Option<String>,
    /// How the job ended, for `job_finished`: `import_completed`,
    /// `import_failed`, `export_completed`, `export_failed` or `ended`.
    pub outcome: Option<String>,
    pub count: i32,
    pub created_at: DateTime<Utc>,
    pub read_at: Option<DateTime<Utc>>,
}

/// A page of notifications, newest first, and how many are unread.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationPage {
    #[serde(flatten)]
    pub page: Connection<NotificationView>,
    pub unread_count: u64,
}

/// How many notifications are left unread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnreadCount {
    pub unread_count: u64,
}

/// One event: what happened, by type and id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlUpdateEvent")
)]
pub struct UpdateEvent {
    /// `notification`.
    #[serde(rename = "type")]
    #[cfg_attr(feature = "graphql", graphql(name = "type"))]
    pub kind: String,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub id: Uuid,
}

/// What a long poll answers: the events after the cursor, and the cursor
/// to ask from next.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlUpdates")
)]
pub struct Updates {
    pub events: Vec<UpdateEvent>,
    pub cursor: String,
}

impl NotificationPage {
    /// The notifications of the page, newest first.
    #[must_use]
    pub fn into_notifications(self) -> Vec<NotificationView> {
        self.page.edges.into_iter().map(|edge| edge.node).collect()
    }
}
