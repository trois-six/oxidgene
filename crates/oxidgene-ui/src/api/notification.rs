//! Client calls of the notifications (docs/messaging.md §2, §6): the
//! signed-in user's notifications and preferences, the long poll of their
//! updates, and a mail's unsubscribe. Web build in `oidc` mode only; nothing
//! here is cached.

use oxidgene_contract::notification::PreferencesPatch;
use serde::Serialize;
use uuid::Uuid;

pub use oxidgene_contract::notification::{
    NotificationPage, NotificationPreferences, NotificationView, UnreadCount, Unsubscribed,
    UpdateEvent, Updates,
};

use super::{ApiClient, ApiError};

#[derive(Serialize)]
struct MarkRead<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    ids: Option<&'a [Uuid]>,
}

/// How many notifications the bell's panel lists.
pub const PANEL_SIZE: u64 = 10;

/// `value` encoded for a query string.
fn query_value(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

impl ApiClient {
    /// The latest notifications, newest first, and the unread count.
    pub async fn notifications(&self) -> Result<NotificationPage, ApiError> {
        self.get_fresh(&format!("/api/v1/me/notifications?first={PANEL_SIZE}"))
            .await
    }

    /// Mark `ids` read, every notification for `None`.
    pub async fn mark_notifications_read(
        &self,
        ids: Option<&[Uuid]>,
    ) -> Result<UnreadCount, ApiError> {
        self.post("/api/v1/me/notifications/read", &MarkRead { ids })
            .await
    }

    /// The long poll: what happened after `cursor`, waiting up to `wait`
    /// seconds for it; without a cursor, the current one at once.
    pub async fn updates(&self, cursor: Option<&str>, wait: u32) -> Result<Updates, ApiError> {
        let path = match cursor {
            Some(cursor) => format!(
                "/api/v1/me/updates?after={}&wait={wait}",
                query_value(cursor)
            ),
            None => "/api/v1/me/updates".to_string(),
        };
        self.get_fresh(&path).await
    }

    pub async fn notification_preferences(&self) -> Result<NotificationPreferences, ApiError> {
        self.get_fresh("/api/v1/me/notification-preferences").await
    }

    pub async fn update_notification_preferences(
        &self,
        patch: &PreferencesPatch,
    ) -> Result<NotificationPreferences, ApiError> {
        self.put("/api/v1/me/notification-preferences", patch).await
    }

    /// A mail's unsubscribe, with the token of its link.
    pub async fn unsubscribe(&self, token: &str) -> Result<Unsubscribed, ApiError> {
        self.post(
            &format!("/api/v1/mail/unsubscribe?token={}", query_value(token)),
            &serde_json::json!({}),
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_travels_in_the_query_intact() {
        assert_eq!(query_value("AZaz09-_.~"), "AZaz09-_.~");
        assert_eq!(query_value("a+b/c="), "a%2Bb%2Fc%3D");
    }
}
