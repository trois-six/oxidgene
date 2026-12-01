//! The notification preferences (docs/api.md, Notifications).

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
