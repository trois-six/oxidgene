//! GraphQL twins of the account operations of the web build
//! (docs/authentication.md §6, docs/authorization.md §10): the signed-in
//! user's profile, sessions, account data and deletion, other users'
//! profiles, and the administrator's user management. The avatar image
//! stays a direct HTTP read, which `UserProfile.avatarUrl` addresses.
//!
//! Every resolver reads the request's [`Principal`], which the
//! authentication layer resolved, and calls the account service as REST
//! does.

use std::sync::Arc;

use async_graphql::{ComplexObject, Context, ID, InputObject, Object, Result, SimpleObject};
use base64::Engine as _;
use oxidgene_db::repo::PaginationParams;

use super::scope::{boxed, uuid, viewer_from_ctx};
use super::types::{db_from_ctx, media_from_ctx, reader_from_ctx};
use oxidgene_contract::account::{IdentityRebind, ProfilePatch, UserPatch};
use oxidgene_service::auth::{Auth, Principal};
use oxidgene_service::service::account::{
    self, AccountData, ManagedUser, Me, SessionView, UserProfile,
};
use oxidgene_service::service::avatar;

/// The request's principal: anonymous when none was resolved.
fn principal<'a>(ctx: &'a Context<'_>) -> &'a Principal {
    viewer_from_ctx(ctx).principal()
}

/// The server's authentication; `none` when the request carries none.
pub(crate) fn auth_from_ctx(ctx: &Context<'_>) -> Arc<Auth> {
    ctx.data_opt::<Arc<Auth>>()
        .cloned()
        .unwrap_or_else(|| Arc::new(Auth::none()))
}

/// End the browser's session, as REST does: the request's own session
/// ended, so its cookie and the pictures its browser kept go.
fn sign_out(ctx: &Context<'_>) {
    use crate::auth::cookie;
    ctx.append_http_header("set-cookie", cookie::clear(cookie::SESSION));
    ctx.insert_http_header(cookie::CLEAR_SITE_DATA, cookie::CLEAR_CACHE);
}

/// Another user as their viewers see them: REST `GET /users/{user_id}`.
#[derive(Debug, Clone, SimpleObject)]
#[graphql(complex)]
pub struct GqlUserProfile {
    #[graphql(flatten)]
    pub profile: UserProfile,
}

impl From<UserProfile> for GqlUserProfile {
    fn from(profile: UserProfile) -> Self {
        Self { profile }
    }
}

#[ComplexObject]
impl GqlUserProfile {
    /// The address of the uploaded avatar's image at `size` (256 or 64),
    /// to fetch with the client's credentials; `null` with the generated
    /// avatar. Its `v` changes with the avatar.
    async fn avatar_url(&self, #[graphql(default = 256)] size: i32) -> Option<String> {
        self.profile.avatar.as_ref().map(|avatar| {
            format!(
                "/api/v1/users/{}/avatar?size={size}&v={}",
                self.profile.id, avatar.version
            )
        })
    }
}

connection!(GqlUserEdge, GqlUserConnection, ManagedUser, ManagedUser);

/// REST `PUT /me/avatar`: the image and the crop square, in pixels of the
/// upright image; without the square, the centred largest one.
#[derive(Debug, InputObject)]
pub struct UploadAvatarInput {
    pub content_base64: String,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub size: Option<i32>,
}

fn non_negative(value: i32) -> Result<u32> {
    u32::try_from(value).map_err(|_| {
        oxidgene_core::OxidGeneError::Validation("the crop square lies outside the image".into())
            .into()
    })
}

/// The account queries.
#[derive(Default)]
pub struct AccountQuery;

#[Object]
impl AccountQuery {
    /// The signed-in user's own account.
    async fn me(&self, ctx: &Context<'_>) -> Result<Me> {
        boxed(async move {
            let user = account::me(reader_from_ctx(ctx), principal(ctx)).await?;
            Ok(Me::from(&user))
        })
        .await
    }

    /// Everything OxidGene holds about the signed-in user.
    async fn my_account_data(&self, ctx: &Context<'_>) -> Result<AccountData> {
        boxed(async move { Ok(account::account_data(reader_from_ctx(ctx), principal(ctx)).await?) })
            .await
    }

    /// The signed-in user's sessions, newest first.
    async fn my_sessions(&self, ctx: &Context<'_>) -> Result<Vec<SessionView>> {
        boxed(async move {
            let sessions = account::my_sessions(&auth_from_ctx(ctx), principal(ctx)).await?;
            Ok(sessions.into_iter().collect())
        })
        .await
    }

    /// A user, for whoever may see them; `null` for anyone else.
    async fn user_profile(&self, ctx: &Context<'_>, user_id: ID) -> Result<Option<GqlUserProfile>> {
        boxed(async move {
            let id = uuid(&user_id)?;
            match account::visible_user(reader_from_ctx(ctx), principal(ctx), id).await {
                Ok(user) => Ok(Some(UserProfile::from(&user).into())),
                Err(oxidgene_core::OxidGeneError::NotFound { .. }) => Ok(None),
                Err(error) => Err(error.into()),
            }
        })
        .await
    }

    /// Every user of the instance, for an administrator.
    #[graphql(complexity = "crate::graphql::page_complexity(first, child_complexity)")]
    async fn users(
        &self,
        ctx: &Context<'_>,
        first: Option<i32>,
        after: Option<String>,
    ) -> Result<GqlUserConnection> {
        boxed(async move {
            let params = PaginationParams {
                first: first.map_or(25, |first| u64::try_from(first).unwrap_or(0)),
                after,
            };
            let users = account::list_users(reader_from_ctx(ctx), principal(ctx), &params).await?;
            Ok(users.map(|user| ManagedUser::from(&user)).into())
        })
        .await
    }

    /// One user, for an administrator; `null` when there is none.
    async fn user(&self, ctx: &Context<'_>, user_id: ID) -> Result<Option<ManagedUser>> {
        boxed(async move {
            let id = uuid(&user_id)?;
            match account::managed_user(reader_from_ctx(ctx), principal(ctx), id).await {
                Ok(user) => Ok(Some(ManagedUser::from(&user))),
                Err(oxidgene_core::OxidGeneError::NotFound { .. }) => Ok(None),
                Err(error) => Err(error.into()),
            }
        })
        .await
    }
}

/// The account mutations.
#[derive(Default)]
pub struct AccountMutation;

#[Object]
impl AccountMutation {
    /// Change the signed-in user's display name or language.
    async fn update_me(&self, ctx: &Context<'_>, input: ProfilePatch) -> Result<Me> {
        boxed(async move {
            let user = account::update_profile(db_from_ctx(ctx), principal(ctx), input).await?;
            Ok(Me::from(&user))
        })
        .await
    }

    /// Replace the signed-in user's avatar. Mirrors `PUT /me/avatar`, the
    /// image base64-encoded as for `uploadMediaFile`, within the GraphQL
    /// body limit.
    async fn upload_my_avatar(&self, ctx: &Context<'_>, input: UploadAvatarInput) -> Result<Me> {
        boxed(async move {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(&input.content_base64)
                .map_err(|_| {
                    oxidgene_core::OxidGeneError::Validation("contentBase64 is not base64".into())
                })?;
            let crop = match (input.x, input.y, input.size) {
                (Some(x), Some(y), Some(size)) => Some(avatar::Crop {
                    x: non_negative(x)?,
                    y: non_negative(y)?,
                    size: non_negative(size)?,
                }),
                (None, None, None) => None,
                _ => {
                    return Err(oxidgene_core::OxidGeneError::Validation(
                        "x, y and size go together".into(),
                    )
                    .into());
                }
            };
            let user = avatar::set_avatar(
                db_from_ctx(ctx),
                media_from_ctx(ctx),
                principal(ctx),
                bytes,
                crop,
            )
            .await?;
            Ok(Me::from(&user))
        })
        .await
    }

    /// Return the signed-in user to the generated avatar.
    async fn delete_my_avatar(&self, ctx: &Context<'_>) -> Result<bool> {
        boxed(async move {
            avatar::delete_avatar(db_from_ctx(ctx), media_from_ctx(ctx), principal(ctx)).await?;
            Ok(true)
        })
        .await
    }

    /// End one of the signed-in user's sessions; ending the request's own
    /// signs the browser out.
    async fn end_my_session(&self, ctx: &Context<'_>, session_id: ID) -> Result<bool> {
        boxed(async move {
            let id = uuid(&session_id)?;
            if account::end_my_session(&auth_from_ctx(ctx), principal(ctx), id).await? {
                sign_out(ctx);
            }
            Ok(true)
        })
        .await
    }

    /// Erase the signed-in user's account.
    async fn delete_my_account(&self, ctx: &Context<'_>) -> Result<bool> {
        boxed(async move {
            account::delete_my_account(
                db_from_ctx(ctx),
                &auth_from_ctx(ctx),
                media_from_ctx(ctx),
                principal(ctx),
            )
            .await?;
            sign_out(ctx);
            Ok(true)
        })
        .await
    }

    /// Change a user's instance role, tree creation or status.
    async fn update_user(
        &self,
        ctx: &Context<'_>,
        user_id: ID,
        input: UserPatch,
    ) -> Result<ManagedUser> {
        boxed(async move {
            let id = uuid(&user_id)?;
            let user = account::update_user(
                db_from_ctx(ctx),
                &auth_from_ctx(ctx),
                principal(ctx),
                id,
                input,
            )
            .await?;
            Ok(ManagedUser::from(&user))
        })
        .await
    }

    /// Bind a user to another identity at the provider.
    async fn rebind_user_identity(
        &self,
        ctx: &Context<'_>,
        user_id: ID,
        input: IdentityRebind,
    ) -> Result<ManagedUser> {
        boxed(async move {
            let id = uuid(&user_id)?;
            let user = account::rebind_identity(
                db_from_ctx(ctx),
                &auth_from_ctx(ctx),
                principal(ctx),
                id,
                input,
            )
            .await?;
            Ok(ManagedUser::from(&user))
        })
        .await
    }

    /// Erase a user.
    async fn erase_user(&self, ctx: &Context<'_>, user_id: ID) -> Result<bool> {
        boxed(async move {
            let id = uuid(&user_id)?;
            account::erase_user(
                db_from_ctx(ctx),
                &auth_from_ctx(ctx),
                media_from_ctx(ctx),
                principal(ctx),
                id,
            )
            .await?;
            Ok(true)
        })
        .await
    }
}
