//! GraphQL twins of sharing (docs/authorization.md §6, §10): sharing with
//! users and invitations by email, share links and the preview of an
//! access scope, calling the same services as REST with the request's
//! viewer. Web build only, and absent from the `none` mode.

use async_graphql::{Context, ID, Object, Result};
use oxidgene_core::sharing::ScopeDefinition;
use oxidgene_db::repo::PaginationParams;

use super::account::auth_from_ctx;

use super::scope::{boxed, live_tree, uuid, viewer_from_ctx};
use super::types::{db_from_ctx, profiles_from_ctx, reader_from_ctx};
use oxidgene_contract::member::MemberView;
use oxidgene_contract::sharing::{NewShareLinkRequest, ShareLinkPatch, ShareRequest};
use oxidgene_service::service::access_scope::{self, ScopePreview, ScopePreviewRequest, ScopeView};
use oxidgene_service::service::share_link::{self, CreatedShareLink, ShareLinkView};
use oxidgene_service::service::sharing::{
    self, InvitationView, MyInvitation, ShareCandidate, ShareOutcome,
};

fn params(first: Option<i32>, after: Option<String>) -> PaginationParams {
    PaginationParams {
        first: first.map_or(25, |first| u64::try_from(first).unwrap_or(0)),
        after,
    }
}

connection!(
    GqlTreeInvitationEdge,
    GqlTreeInvitationConnection,
    InvitationView,
    InvitationView
);

connection!(
    GqlShareLinkEdge,
    GqlShareLinkConnection,
    ShareLinkView,
    ShareLinkView
);

/// The sharing queries.
#[derive(Default)]
pub struct SharingQuery;

#[Object]
impl SharingQuery {
    /// The pending invitations of the signed-in user's verified address.
    async fn my_invitations(&self, ctx: &Context<'_>) -> Result<Vec<MyInvitation>> {
        boxed(async move {
            auth_from_ctx(ctx).sharing_env()?;
            let list = sharing::my_invitations(viewer_from_ctx(ctx), reader_from_ctx(ctx)).await?;
            Ok(list.into_iter().collect())
        })
        .await
    }

    /// The people the tree's owner already shares with, at most 50.
    async fn share_candidates(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
    ) -> Result<Vec<ShareCandidate>> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            auth_from_ctx(ctx).sharing_env()?;
            let list =
                sharing::share_candidates(viewer_from_ctx(ctx), reader_from_ctx(ctx), tree_id)
                    .await?;
            Ok(list.into_iter().collect())
        })
        .await
    }

    /// The pending invitations of a tree, oldest first.
    #[graphql(complexity = "crate::graphql::page_complexity(first, child_complexity)")]
    async fn tree_invitations(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        first: Option<i32>,
        after: Option<String>,
    ) -> Result<GqlTreeInvitationConnection> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let env = auth_from_ctx(ctx).sharing_env()?;
            let page = sharing::list_invitations(
                viewer_from_ctx(ctx),
                reader_from_ctx(ctx),
                &env,
                tree_id,
                &params(first, after),
            )
            .await?;
            Ok(page.into())
        })
        .await
    }

    /// The share links of a tree not revoked, oldest first.
    #[graphql(complexity = "crate::graphql::page_complexity(first, child_complexity)")]
    async fn share_links(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        first: Option<i32>,
        after: Option<String>,
    ) -> Result<GqlShareLinkConnection> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            auth_from_ctx(ctx).sharing_env()?;
            let page =
                share_link::list(reader_from_ctx(ctx), tree_id, &params(first, after)).await?;
            Ok(page.into())
        })
        .await
    }

    /// The scope a tree's Visitors are limited to; `null` for the whole
    /// tree.
    async fn visitor_scope(&self, ctx: &Context<'_>, tree_id: ID) -> Result<Option<ScopeView>> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            auth_from_ctx(ctx).sharing_env()?;
            let scope = access_scope::visitor_scope(reader_from_ctx(ctx), tree_id).await?;
            Ok(scope)
        })
        .await
    }

    /// How many persons a scope reaches — the whole tree without one — and
    /// how many of them a Visitor sees.
    async fn access_scope_preview(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        scope: Option<ScopeDefinition>,
    ) -> Result<ScopePreview> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            auth_from_ctx(ctx).sharing_env()?;
            let request = ScopePreviewRequest { scope };
            let preview =
                access_scope::preview(db_from_ctx(ctx), profiles_from_ctx(ctx), tree_id, &request)
                    .await?;
            Ok(preview)
        })
        .await
    }
}

/// The sharing mutations.
#[derive(Default)]
pub struct SharingMutation;

#[Object]
impl SharingMutation {
    /// Share a tree with a user, by exact email, exact username or among
    /// the people the owner already shares with; an email no account has
    /// becomes an invitation.
    async fn share_tree(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: ShareRequest,
    ) -> Result<ShareOutcome> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let env = auth_from_ctx(ctx).sharing_env()?;
            Ok(
                sharing::share(viewer_from_ctx(ctx), db_from_ctx(ctx), &env, tree_id, input)
                    .await?,
            )
        })
        .await
    }

    /// Send a pending invitation again.
    async fn resend_tree_invitation(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        invitation_id: ID,
    ) -> Result<InvitationView> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let env = auth_from_ctx(ctx).sharing_env()?;
            let invitation = sharing::resend_invitation(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                &env,
                tree_id,
                uuid(&invitation_id)?,
            )
            .await?;
            Ok(invitation)
        })
        .await
    }

    /// Revoke a pending invitation; true once revoked.
    async fn revoke_tree_invitation(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        invitation_id: ID,
    ) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            auth_from_ctx(ctx).sharing_env()?;
            sharing::revoke_invitation(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                tree_id,
                uuid(&invitation_id)?,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    /// Accept an invitation addressed to the signed-in user's verified
    /// address: it becomes their membership.
    async fn accept_invitation(&self, ctx: &Context<'_>, invitation_id: ID) -> Result<MemberView> {
        boxed(async move {
            let env = auth_from_ctx(ctx).sharing_env()?;
            let member = sharing::accept_invitation(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                env.mailing(),
                uuid(&invitation_id)?,
            )
            .await?;
            Ok(member)
        })
        .await
    }

    /// Decline an invitation; true once declined.
    async fn decline_invitation(&self, ctx: &Context<'_>, invitation_id: ID) -> Result<bool> {
        boxed(async move {
            auth_from_ctx(ctx).sharing_env()?;
            sharing::decline_invitation(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                uuid(&invitation_id)?,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    /// Create a share link; its URL is returned once.
    async fn create_share_link(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: NewShareLinkRequest,
    ) -> Result<CreatedShareLink> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let env = auth_from_ctx(ctx).sharing_env()?;
            let created =
                share_link::create(viewer_from_ctx(ctx), db_from_ctx(ctx), &env, tree_id, input)
                    .await?;
            Ok(created)
        })
        .await
    }

    /// Change a share link's label, scope or expiry.
    async fn update_share_link(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        link_id: ID,
        input: ShareLinkPatch,
    ) -> Result<ShareLinkView> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            auth_from_ctx(ctx).sharing_env()?;
            let link = share_link::update(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx).cache(),
                tree_id,
                uuid(&link_id)?,
                input,
            )
            .await?;
            Ok(link)
        })
        .await
    }

    /// Revoke a share link: every grant made from it ends; true once
    /// revoked.
    async fn revoke_share_link(&self, ctx: &Context<'_>, tree_id: ID, link_id: ID) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            auth_from_ctx(ctx).sharing_env()?;
            share_link::revoke(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx).cache(),
                tree_id,
                uuid(&link_id)?,
            )
            .await?;
            Ok(true)
        })
        .await
    }
}
