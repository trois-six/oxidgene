use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::enums::SourceMediaType;
use crate::types::TagRef;

/// A place holding sources — an archive, a library, a registry office
/// (GEDCOM `REPO`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "RepositoryFields")
)]
pub struct Repository {
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "id", into = "crate::id::Id", owned = true))
    )]
    pub id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "tree_id", into = "crate::id::Id", owned = true))
    )]
    pub tree_id: Uuid,
    pub name: String,
    /// The postal address, over several lines.
    pub address: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub website: Option<String>,
    /// The tags the repository carries, sorted by folded label (docs/data-model.md, RecordTag).
    #[serde(default)]
    pub tags: Vec<TagRef>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// That a source is held at a repository, under one call number (GEDCOM
/// `SOUR.REPO` with its `CALN` and `MEDI`). A source held under several call
/// numbers at the same repository has one link per call number.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "SourceRepositoryFields")
)]
pub struct SourceRepository {
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "id", into = "crate::id::Id", owned = true))
    )]
    pub id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "source_id", into = "crate::id::Id", owned = true)
        )
    )]
    pub source_id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "repository_id", into = "crate::id::Id", owned = true)
        )
    )]
    pub repository_id: Uuid,
    pub call_number: Option<String>,
    /// The medium the source is kept on there.
    pub media_type: Option<SourceMediaType>,
    pub sort_order: i32,
}
