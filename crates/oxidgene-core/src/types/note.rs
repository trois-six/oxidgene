use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::types::TagRef;

/// A textual note attached to a person, event, family, source, media, or
/// repository.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlNote")
)]
pub struct Note {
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
    pub text: String,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "person_id",
                into = "Option<crate::id::Id>",
                with = "crate::graphql::option_id",
                owned = true
            )
        )
    )]
    pub person_id: Option<Uuid>,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "event_id",
                into = "Option<crate::id::Id>",
                with = "crate::graphql::option_id",
                owned = true
            )
        )
    )]
    pub event_id: Option<Uuid>,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "family_id",
                into = "Option<crate::id::Id>",
                with = "crate::graphql::option_id",
                owned = true
            )
        )
    )]
    pub family_id: Option<Uuid>,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "source_id",
                into = "Option<crate::id::Id>",
                with = "crate::graphql::option_id",
                owned = true
            )
        )
    )]
    pub source_id: Option<Uuid>,
    /// The media this note is about — "the left-hand column is water-damaged".
    /// Distinct from `Media::description`, which is the caption under a tile.
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "media_id",
                into = "Option<crate::id::Id>",
                with = "crate::graphql::option_id",
                owned = true
            )
        )
    )]
    pub media_id: Option<Uuid>,
    /// The repository this note is about (GEDCOM `REPO.NOTE`).
    #[serde(default)]
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "repository_id",
                into = "Option<crate::id::Id>",
                with = "crate::graphql::option_id",
                owned = true
            )
        )
    )]
    pub repository_id: Option<Uuid>,
    /// The shared note record (5.5.1 `NOTE`, 7.x `SNOTE`) this note was read
    /// from, the same for every note read from it; `None` for a note of its
    /// own. An export writes the notes of one group that say the same thing
    /// as one shared record again.
    #[serde(default)]
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "shared_group",
                into = "Option<crate::id::Id>",
                with = "crate::graphql::option_id",
                owned = true
            )
        )
    )]
    pub shared_group: Option<Uuid>,
    /// Withheld from every viewer without `read_confidential`: Guests and
    /// Visitors (docs/privacy.md §3.2).
    #[serde(default)]
    pub confidential: bool,
    /// The tags the note carries, sorted by folded label (docs/data-model.md, RecordTag).
    #[serde(default)]
    pub tags: Vec<TagRef>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}
