//! Client calls of sharing (docs/authorization.md §6, §10): a tree's
//! members, sharing with users and invitations, share links, the tree's
//! visitor scope and the preview of a scope, and the invitations addressed
//! to the signed-in user.
//!
//! None of these routes exists on the desktop or in the web build's `none`
//! mode; only the sharing surfaces call them, which appear once the server
//! says it authenticates its viewers ([`crate::sharing`]). Nothing here is
//! cached: the owner and the people they share with change it from other
//! devices.

use oxidgene_contract::member::MemberPatch;
use oxidgene_contract::sharing::{NewShareLinkRequest, ShareRequest};
use oxidgene_core::sharing::ScopeDefinition;
use serde::Serialize;
use uuid::Uuid;

pub use oxidgene_contract::member::MemberView;
pub use oxidgene_contract::sharing::{
    CreatedShareLink, InvitationView, MyInvitation, ScopePreview, ScopeView, ShareCandidate,
    ShareLinkView, ShareOutcome,
};

use super::{ApiClient, ApiError};

#[derive(Serialize)]
struct PreviewBody<'a> {
    scope: Option<&'a ScopeDefinition>,
}

#[derive(Serialize)]
struct OwnershipBody {
    user_id: Uuid,
}

/// Pages read at once for the owner's lists, which a tree keeps short.
const PAGE: u64 = 100;

impl ApiClient {
    /// The members of tree `tree_id`: all of them for the owner.
    pub async fn tree_members(&self, tree_id: Uuid) -> Result<Vec<MemberView>, ApiError> {
        self.collect_fresh_pages(&format!("/api/v1/trees/{tree_id}/members"), PAGE)
            .await
    }

    pub async fn share_tree(
        &self,
        tree_id: Uuid,
        body: &ShareRequest,
    ) -> Result<ShareOutcome, ApiError> {
        self.post(&format!("/api/v1/trees/{tree_id}/members"), body)
            .await
    }

    pub async fn update_member(
        &self,
        tree_id: Uuid,
        user_id: Uuid,
        body: &MemberPatch,
    ) -> Result<MemberView, ApiError> {
        self.put(&format!("/api/v1/trees/{tree_id}/members/{user_id}"), body)
            .await
    }

    /// Ends a membership: the owner removes a member, a member leaves.
    pub async fn remove_member(&self, tree_id: Uuid, user_id: Uuid) -> Result<(), ApiError> {
        self.delete_no_content(&format!("/api/v1/trees/{tree_id}/members/{user_id}"))
            .await
    }

    pub async fn transfer_ownership(
        &self,
        tree_id: Uuid,
        user_id: Uuid,
    ) -> Result<MemberView, ApiError> {
        self.post(
            &format!("/api/v1/trees/{tree_id}/ownership"),
            &OwnershipBody { user_id },
        )
        .await
    }

    pub async fn share_candidates(&self, tree_id: Uuid) -> Result<Vec<ShareCandidate>, ApiError> {
        self.get_fresh(&format!("/api/v1/trees/{tree_id}/share-candidates"))
            .await
    }

    pub async fn tree_invitations(&self, tree_id: Uuid) -> Result<Vec<InvitationView>, ApiError> {
        self.collect_fresh_pages(&format!("/api/v1/trees/{tree_id}/invitations"), PAGE)
            .await
    }

    pub async fn resend_invitation(
        &self,
        tree_id: Uuid,
        invitation_id: Uuid,
    ) -> Result<InvitationView, ApiError> {
        self.post(
            &format!("/api/v1/trees/{tree_id}/invitations/{invitation_id}/resend"),
            &serde_json::json!({}),
        )
        .await
    }

    pub async fn revoke_invitation(
        &self,
        tree_id: Uuid,
        invitation_id: Uuid,
    ) -> Result<(), ApiError> {
        self.delete_no_content(&format!(
            "/api/v1/trees/{tree_id}/invitations/{invitation_id}"
        ))
        .await
    }

    pub async fn my_invitations(&self) -> Result<Vec<MyInvitation>, ApiError> {
        self.get_fresh("/api/v1/me/invitations").await
    }

    /// Accepts an invitation: the tree joins the user's list.
    pub async fn accept_invitation(&self, invitation_id: Uuid) -> Result<(), ApiError> {
        self.post_no_content(
            &format!("/api/v1/me/invitations/{invitation_id}/accept"),
            &serde_json::json!({}),
        )
        .await
    }

    pub async fn decline_invitation(&self, invitation_id: Uuid) -> Result<(), ApiError> {
        self.post_no_content(
            &format!("/api/v1/me/invitations/{invitation_id}/decline"),
            &serde_json::json!({}),
        )
        .await
    }

    pub async fn share_links(&self, tree_id: Uuid) -> Result<Vec<ShareLinkView>, ApiError> {
        self.collect_fresh_pages(&format!("/api/v1/trees/{tree_id}/share-links"), PAGE)
            .await
    }

    pub async fn create_share_link(
        &self,
        tree_id: Uuid,
        body: &NewShareLinkRequest,
    ) -> Result<CreatedShareLink, ApiError> {
        self.post(&format!("/api/v1/trees/{tree_id}/share-links"), body)
            .await
    }

    pub async fn revoke_share_link(&self, tree_id: Uuid, link_id: Uuid) -> Result<(), ApiError> {
        self.delete_no_content(&format!("/api/v1/trees/{tree_id}/share-links/{link_id}"))
            .await
    }

    /// What `scope` reaches in tree `tree_id`, the whole tree without one.
    pub async fn scope_preview(
        &self,
        tree_id: Uuid,
        scope: Option<&ScopeDefinition>,
    ) -> Result<ScopePreview, ApiError> {
        self.post_read(
            &format!("/api/v1/trees/{tree_id}/access-scopes/preview"),
            &PreviewBody { scope },
        )
        .await
    }

    pub async fn visitor_scope(&self, tree_id: Uuid) -> Result<Option<ScopeView>, ApiError> {
        self.get_fresh(&format!("/api/v1/trees/{tree_id}/visitor-scope"))
            .await
    }

    /// Every page of the cursor-paginated list at `path`, never cached.
    async fn collect_fresh_pages<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        page_size: u64,
    ) -> Result<Vec<T>, ApiError> {
        self.walk_pages(path, page_size, Vec::new(), super::PageReads::Fresh)
            .await
    }
}
