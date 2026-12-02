//! GraphQL twins of the exclusions from sharing (docs/privacy.md §6), in the
//! web build only: they call the exclusion service as REST does.

use async_graphql::{Context, ID, Object, Result};

use super::scope::{boxed, live_tree, uuid, viewer_from_ctx};
use super::types::db_from_ctx;
use oxidgene_contract::exclusion::NewExclusion;
use oxidgene_service::service::exclusion::{self, ExclusionView};

/// The exclusion queries.
#[derive(Default)]
pub struct ExclusionQuery;

#[Object]
impl ExclusionQuery {
    /// The exclusions from sharing of a tree, oldest first.
    async fn exclusions(&self, ctx: &Context<'_>, tree_id: ID) -> Result<Vec<ExclusionView>> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let list = exclusion::list_exclusions(db_from_ctx(ctx), tree_id).await?;
            Ok(list.into_iter().collect())
        })
        .await
    }
}

/// The exclusion mutations.
#[derive(Default)]
pub struct ExclusionMutation;

#[Object]
impl ExclusionMutation {
    /// Exclude a person, their ancestors or their descendants from sharing.
    async fn create_exclusion(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: NewExclusion,
    ) -> Result<ExclusionView> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let created =
                exclusion::create_exclusion(viewer_from_ctx(ctx), db_from_ctx(ctx), tree_id, input)
                    .await?;
            Ok(created)
        })
        .await
    }

    /// Remove an exclusion from sharing; true once removed.
    async fn delete_exclusion(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        exclusion_id: ID,
    ) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            exclusion::delete_exclusion(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                tree_id,
                uuid(&exclusion_id)?,
            )
            .await?;
            Ok(true)
        })
        .await
    }
}
