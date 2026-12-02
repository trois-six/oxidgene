//! The members of a tree (docs/api.md, Members). Web build only.

use chrono::{DateTime, Utc};
use oxidgene_core::access::TreeRole;
use oxidgene_core::id::Id;
use oxidgene_core::sharing::ScopeDefinition;
use serde::{Deserialize, Serialize};

use crate::patch::Patch;

/// What a member update changes: a field left out is kept, `null` clears an
/// optional one. The role and the expiry are the owner's to change; the
/// "Who am I?" person is the member's own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdateTreeMemberInput")
)]
pub struct MemberPatch {
    /// `editor` or `guest`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<TreeRole>,
    /// The part of the tree the member is limited to; `null` for the whole
    /// tree.
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub scope: Patch<ScopeDefinition>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub expires_at: Patch<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub self_person_id: Patch<Id>,
}
