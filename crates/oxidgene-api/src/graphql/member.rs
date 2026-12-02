//! GraphQL twins of the memberships, ownership and access log operations
//! of the web build (docs/authorization.md §5, §9.2, §10), calling the same
//! services as REST with the request's viewer.

use async_graphql::{Context, ID, Object, Result};
use oxidgene_db::repo::{AccessEvent, PaginationParams};

use super::scope::{boxed, live_tree, uuid, viewer_from_ctx};
use super::types::{db_from_ctx, profiles_from_ctx, reader_from_ctx};
use oxidgene_contract::member::MemberPatch;
use oxidgene_service::service::access_log;
use oxidgene_service::service::membership::{self, AdminTree, MemberView};

fn params(first: Option<i32>, after: Option<String>) -> PaginationParams {
    PaginationParams {
        first: first.map_or(25, |first| u64::try_from(first).unwrap_or(0)),
        after,
    }
}

connection!(
    GqlTreeMemberEdge,
    GqlTreeMemberConnection,
    MemberView,
    MemberView
);

connection!(
    GqlAdminTreeEdge,
    GqlAdminTreeConnection,
    AdminTree,
    AdminTree
);

connection!(
    GqlAccessEventEdge,
    GqlAccessEventConnection,
    AccessEvent,
    AccessEvent
);

/// The membership queries.
#[derive(Default)]
pub struct MemberQuery;

#[Object]
impl MemberQuery {
    /// The members of a tree: all of them for its owner, the viewer's own
    /// membership for anyone else.
    #[graphql(complexity = "crate::graphql::page_complexity(first, child_complexity)")]
    async fn tree_members(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        first: Option<i32>,
        after: Option<String>,
    ) -> Result<GqlTreeMemberConnection> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let members = membership::list_members(
                viewer_from_ctx(ctx),
                reader_from_ctx(ctx),
                tree_id,
                &params(first, after),
            )
            .await?;
            Ok(members.into())
        })
        .await
    }

    /// The access events of a tree, newest first, for its owner.
    #[graphql(complexity = "crate::graphql::page_complexity(first, child_complexity)")]
    async fn tree_access_events(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        first: Option<i32>,
        after: Option<String>,
    ) -> Result<GqlAccessEventConnection> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let events = access_log::tree_events(
                viewer_from_ctx(ctx),
                reader_from_ctx(ctx),
                tree_id,
                &params(first, after),
            )
            .await?;
            Ok(events.into())
        })
        .await
    }

    /// Every tree of the instance with its owner and size, for an
    /// administrator: metadata only.
    #[graphql(complexity = "crate::graphql::page_complexity(first, child_complexity)")]
    async fn admin_trees(
        &self,
        ctx: &Context<'_>,
        first: Option<i32>,
        after: Option<String>,
    ) -> Result<GqlAdminTreeConnection> {
        boxed(async move {
            let trees = membership::admin_trees(
                viewer_from_ctx(ctx),
                reader_from_ctx(ctx),
                &params(first, after),
            )
            .await?;
            Ok(trees.into())
        })
        .await
    }

    /// The instance's access events, newest first, for an administrator.
    #[graphql(complexity = "crate::graphql::page_complexity(first, child_complexity)")]
    async fn access_events(
        &self,
        ctx: &Context<'_>,
        first: Option<i32>,
        after: Option<String>,
    ) -> Result<GqlAccessEventConnection> {
        boxed(async move {
            let events = access_log::instance_events(
                viewer_from_ctx(ctx),
                reader_from_ctx(ctx),
                &params(first, after),
            )
            .await?;
            Ok(events.into())
        })
        .await
    }
}

/// The membership mutations.
#[derive(Default)]
pub struct MemberMutation;

#[Object]
impl MemberMutation {
    /// Change a member's role or expiry (the owner), or one's own "Who am
    /// I?" person.
    async fn update_tree_member(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        user_id: ID,
        input: MemberPatch,
    ) -> Result<MemberView> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let member = membership::update_member(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx).cache(),
                super::account::auth_from_ctx(ctx).mailing(),
                tree_id,
                uuid(&user_id)?,
                input,
            )
            .await?;
            Ok(member)
        })
        .await
    }

    /// End a membership: the owner removes a member, a member leaves.
    async fn remove_tree_member(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        user_id: ID,
    ) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            membership::remove_member(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx).cache(),
                super::account::auth_from_ctx(ctx).mailing(),
                tree_id,
                uuid(&user_id)?,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    /// Hand the tree to one of its members, the owner becoming an editor.
    async fn transfer_tree_ownership(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        user_id: ID,
    ) -> Result<MemberView> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let owner = membership::transfer_ownership(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx).cache(),
                super::account::auth_from_ctx(ctx).mailing(),
                tree_id,
                uuid(&user_id)?,
            )
            .await?;
            Ok(owner)
        })
        .await
    }

    /// Give an ownerless tree an owner: an administrator's act.
    async fn assign_tree_owner(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        user_id: ID,
    ) -> Result<MemberView> {
        boxed(async move {
            let owner = membership::assign_owner(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                super::account::auth_from_ctx(ctx).mailing(),
                uuid(&tree_id)?,
                uuid(&user_id)?,
            )
            .await?;
            Ok(owner)
        })
        .await
    }
}
