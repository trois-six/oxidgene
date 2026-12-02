//! The notification preferences (docs/api.md, Notifications).

use oxidgene_core::notification::NotificationKind;
use serde::{Deserialize, Serialize};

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
