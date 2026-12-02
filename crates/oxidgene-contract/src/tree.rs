//! Trees (docs/api.md, Trees).

use oxidgene_core::access::ViewerAccess;
use oxidgene_core::enums::{HiddenDisplay, TreeDefaultPrivacy};
use oxidgene_core::id::Id;
use oxidgene_core::projection::SearchEntry;
use oxidgene_core::sharing::{ScopeDefinition, TreeVisibility};
use oxidgene_core::types::{AnomalyThresholds, Tree};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::patch::Patch;

/// A tree to create.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "CreateTreeInput")
)]
pub struct NewTree {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// The settings a tree update changes: a field left out keeps its value,
/// and a clearable one is cleared with `null`.
///
/// `visibility` and `visitor_scope` exist in every build, so that the UI
/// sends one shape to both; only the web build stores them, and the
/// desktop's API leaves them out of what it applies.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdateTreeInput")
)]
pub struct TreePatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub description: Patch<String>,
    /// The person SOSA numbers count from.
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub sosa_root_person_id: Patch<Id>,
    /// The person identifying the current user.
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub self_person_id: Patch<Id>,
    /// What `privacy: "default"` resolves to for everything in the tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_privacy: Option<TreeDefaultPrivacy>,
    /// Whether contemporary persons are hidden (`docs/privacy.md` §9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contemporary_rule: Option<bool>,
    /// The contemporary rule's threshold, 50 to 150 years.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contemporary_years: Option<i32>,
    /// How a hidden person appears.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden_display: Option<HiddenDisplay>,
    /// Whether a hidden person's placeholder can be navigated through.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden_navigation: Option<bool>,
    /// Whether visitors see the photographs of contemporary persons.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contemporary_photos: Option<bool>,
    /// Whether guests may export the tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guests_may_export: Option<bool>,
    /// Who is a Visitor (`docs/authorization.md` §6.4). Web build only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<TreeVisibility>,
    /// The scope Visitors are limited to; `null` for the whole tree. Web
    /// build only.
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub visitor_scope: Patch<ScopeDefinition>,
    /// Who the tree's GEDCOM exports say they are from.
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub submitter_name: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub submitter_email: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub submitter_address: Patch<String>,
    /// The thresholds of the anomaly rules, all at once: a threshold left
    /// out takes its default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anomaly_thresholds: Option<AnomalyThresholds>,
    /// The hosts whose pictures the tree's readers load without being
    /// asked, all at once (`docs/cross-cutting.md` §7.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trusted_media_hosts: Option<Vec<String>>,
}

/// One tree's most recently modified persons, in a batch.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlTreeRecentPersons")
)]
pub struct TreeRecentPersons {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "tree_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub tree_id: Uuid,
    pub persons: Vec<SearchEntry>,
}

/// The outcome of a projection rebuild.
#[derive(Debug, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlProfileRebuildResult")
)]
pub struct ProfileRebuild {
    pub rebuilt: bool,
    pub persons_count: usize,
}

/// The outcome of dropping a tree's projections.
#[derive(Debug, Serialize, Deserialize)]
pub struct ProfileDropped {
    pub dropped: bool,
}

/// A tree as the tree list shows it, with the import running into it.
///
/// The import fields come from the job queue, not the tree: they are set
/// while a job is queued or running and vanish once it completes, fails or
/// is cancelled.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TreeListItem {
    #[serde(flatten)]
    pub tree: Tree,
    /// Whether an import is queued or running into the tree.
    pub import_in_progress: bool,
    /// That import's job, while it is.
    pub import_job_id: Option<Uuid>,
    /// Whether that import was asked to stop and is undoing what it wrote.
    pub import_cancelling: bool,
    /// What the viewer may do with the tree (docs/authorization.md §4.1).
    pub viewer_access: ViewerAccess,
}

/// A tree as a read returns it: with what the viewer may do with it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TreeView {
    #[serde(flatten)]
    pub tree: Tree,
    pub viewer_access: ViewerAccess,
}

impl std::ops::Deref for TreeListItem {
    type Target = Tree;

    fn deref(&self) -> &Tree {
        &self.tree
    }
}
