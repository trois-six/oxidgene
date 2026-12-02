//! GraphQL twins of the notifications (docs/messaging.md §2, §6, §11): the
//! signed-in user's notifications and email preferences, the long poll of
//! their updates, and the one-click unsubscribe of the mail, calling the
//! same services as REST. Web build only, and absent from the `none` mode.

use std::time::Duration;

use async_graphql::{Context, ID, Object, Result, SimpleObject};
use oxidgene_contract::notification::PreferencesPatch;
use oxidgene_db::repo::PaginationParams;

use super::account::auth_from_ctx;
use super::scope::{boxed, uuids, viewer_from_ctx};
use super::types::{db_from_ctx, reader_from_ctx};
use oxidgene_service::service::notification::{
    self, MarkRead, NotificationPage, NotificationPreferences, NotificationView,
};
use oxidgene_service::service::updates::{self, Updates};

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlNotificationEdge {
    pub cursor: String,
    pub node: NotificationView,
}

/// A page of notifications, newest first, and how many are unread.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlNotificationConnection {
    pub edges: Vec<GqlNotificationEdge>,
    pub page_info: oxidgene_core::types::PageInfo,
    pub total_count: i64,
    pub unread_count: i64,
}

impl From<NotificationPage> for GqlNotificationConnection {
    fn from(page: NotificationPage) -> Self {
        Self {
            edges: page
                .page
                .edges
                .into_iter()
                .map(|edge| GqlNotificationEdge {
                    cursor: edge.cursor,
                    node: edge.node,
                })
                .collect(),
            page_info: page.page.page_info,
            total_count: page.page.total_count,
            unread_count: i64::try_from(page.unread_count).unwrap_or(i64::MAX),
        }
    }
}

/// The notification queries.
#[derive(Default)]
pub struct NotificationQuery;

#[Object]
impl NotificationQuery {
    /// The signed-in user's notifications, newest first.
    #[graphql(complexity = "crate::graphql::page_complexity(first, child_complexity)")]
    async fn notifications(
        &self,
        ctx: &Context<'_>,
        first: Option<i32>,
        after: Option<String>,
    ) -> Result<GqlNotificationConnection> {
        boxed(async move {
            let params = PaginationParams {
                first: first.map_or(20, |first| u64::try_from(first).unwrap_or(0)),
                after,
            };
            let page =
                notification::list(viewer_from_ctx(ctx), reader_from_ctx(ctx), &params).await?;
            Ok(page.into())
        })
        .await
    }

    /// The signed-in user's notification preferences.
    async fn notification_preferences(&self, ctx: &Context<'_>) -> Result<NotificationPreferences> {
        boxed(async move {
            let preferences = notification::preferences(
                viewer_from_ctx(ctx),
                reader_from_ctx(ctx),
                auth_from_ctx(ctx).mailing(),
            )
            .await?;
            Ok(preferences)
        })
        .await
    }

    /// The long poll: the events after `after`, waiting up to `wait`
    /// seconds (at most 30, 25 by default) for one.
    async fn updates(
        &self,
        ctx: &Context<'_>,
        after: Option<String>,
        wait: Option<i32>,
    ) -> Result<Updates> {
        boxed(async move {
            let wait = wait.map_or(updates::DEFAULT_WAIT, |seconds| {
                Duration::from_secs(u64::try_from(seconds).unwrap_or(0))
            });
            let updates = updates::wait(
                viewer_from_ctx(ctx),
                reader_from_ctx(ctx),
                after.as_deref(),
                wait,
            )
            .await?;
            Ok(updates)
        })
        .await
    }
}

/// The notification mutations.
#[derive(Default)]
pub struct NotificationMutation;

#[Object]
impl NotificationMutation {
    /// Mark the notifications `ids` read, every one without ids; how many
    /// are left unread.
    async fn mark_notifications_read(
        &self,
        ctx: &Context<'_>,
        ids: Option<Vec<ID>>,
    ) -> Result<i64> {
        boxed(async move {
            let ids = ids.map(|ids| uuids(&ids)).transpose()?;
            let left =
                notification::mark_read(viewer_from_ctx(ctx), db_from_ctx(ctx), MarkRead { ids })
                    .await?;
            Ok(i64::try_from(left.unread_count).unwrap_or(i64::MAX))
        })
        .await
    }

    /// Change the signed-in user's notification preferences.
    async fn update_notification_preferences(
        &self,
        ctx: &Context<'_>,
        input: PreferencesPatch,
    ) -> Result<NotificationPreferences> {
        boxed(async move {
            let preferences = notification::update_preferences(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                auth_from_ctx(ctx).mailing(),
                input,
            )
            .await?;
            Ok(preferences)
        })
        .await
    }

    /// A mail's one-click unsubscribe, without a session: what the signed
    /// `token` names is no longer mailed. The kind, or `digest`.
    async fn unsubscribe(&self, ctx: &Context<'_>, token: String) -> Result<String> {
        boxed(async move {
            let keys = auth_from_ctx(ctx).unsubscribe_keys()?;
            let done = notification::unsubscribe(db_from_ctx(ctx), &keys, &token).await?;
            Ok(done.kind)
        })
        .await
    }
}
