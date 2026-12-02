//! The tag operations and what they return (docs/api.md, Tags).

use std::str::FromStr;

use oxidgene_core::OxidGeneError;
use oxidgene_core::enums::{Calendar, DateQualifier, EventType};
use oxidgene_core::id::Id;
use oxidgene_core::types::RecordKind;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::dictionary::PersonUsageEntry;
use crate::search::PersonSearchFilters;

/// The live records of each kind carrying a tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlTagCounts")
)]
pub struct TagCounts {
    pub persons: i64,
    pub families: i64,
    pub events: i64,
    pub places: i64,
    pub sources: i64,
    pub citations: i64,
    pub repositories: i64,
    pub media: i64,
    pub notes: i64,
}

/// A tag of the tree's vocabulary, with its counts per record kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlTag")
)]
pub struct TagView {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub id: Uuid,
    pub label: String,
    /// Index of the tag's colour, 0 to 11.
    pub color: i16,
    pub counts: TagCounts,
}

/// A live record carrying a tag, as the tag's list shows it: its id, its
/// kind, a label to show, and for an event, citation or note the person or
/// family it belongs to. For a person, its name parts and lifespan, as the
/// dictionary's usage lists show them. For an event, its own details; for a
/// citation, its source and page; for an event, citation or note, and for a
/// couple, the persons it shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlTaggedRecord")
)]
pub struct TaggedRecord {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub id: Uuid,
    pub kind: RecordKind,
    /// The text the record is named by: a person's name is in `person`, an
    /// event's in `event`, a citation's source in `citation`. Empty when the
    /// record has no text to show (a note with blank text, a citation whose
    /// source is gone, a couple).
    pub label: String,
    /// For an event, citation or note: the person it belongs to.
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "person_id",
                into = "Option<oxidgene_core::id::Id>",
                with = "oxidgene_core::graphql::option_id",
                owned = true
            )
        )
    )]
    pub person_id: Option<Uuid>,
    /// For an event, citation or note: the family it belongs to.
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "family_id",
                into = "Option<oxidgene_core::id::Id>",
                with = "oxidgene_core::graphql::option_id",
                owned = true
            )
        )
    )]
    pub family_id: Option<Uuid>,
    /// For a person: its name parts and lifespan, as the usage lists show
    /// them.
    pub person: Option<PersonUsageEntry>,
    /// For an event: its type, dates, place and description, without
    /// sources.
    pub event: Option<TaggedEvent>,
    /// For a citation: its source's title and its page, without the event.
    pub citation: Option<TaggedCitation>,
    /// For an event, citation or note: the person it belongs to, or the two
    /// spouses of the couple it belongs to. For a couple: its spouses, in
    /// their order. Empty when nothing owns the record; `None` for the other
    /// kinds.
    pub persons: Option<Vec<PersonUsageEntry>>,
}

/// An event as a tag's list shows it: what happened, when and where, and
/// what the event says about it. Its sources are not part of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlTaggedEvent")
)]
pub struct TaggedEvent {
    pub event_type: EventType,
    pub date_value: Option<String>,
    pub date_qualifier: DateQualifier,
    pub date_value2: Option<String>,
    pub calendar: Calendar,
    pub place_name: Option<String>,
    pub description: Option<String>,
}

/// A citation as a tag's list shows it: the title of its source, and its
/// page when it has one. Both are `None` when the source is gone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlTaggedCitation")
)]
pub struct TaggedCitation {
    pub source_title: Option<String>,
    pub page: Option<String>,
}

/// The number of persons a bulk tag change changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlBulkTagCount")
)]
pub struct BulkTagCount {
    pub count: u64,
}

/// A tag carried by at least one person of a target, with how many carry
/// it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlTagTargetCount")
)]
pub struct TagTargetCount {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "tag_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub tag_id: Uuid,
    pub count: i64,
}

/// The size of a target and, per tag, how many of its persons carry the
/// tag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlTagTargetCounts")
)]
pub struct TargetCounts {
    pub total: i64,
    pub tags: Vec<TagTargetCount>,
}

/// A tag to create, or the one its label folds to. `color` is a colour
/// index, 0 to 11; the least used colour of the tree when absent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "CreateTagInput")
)]
pub struct NewTag {
    pub label: String,
    // Not a doc comment: the MCP tool's schema, derived from this field,
    // describes none; the struct's documentation says what it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<i16>,
}

/// What a tag update changes: a field left out is kept.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdateTagInput")
)]
pub struct TagPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Colour index, 0 to 11.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<i16>,
}

/// The persons a bulk tag change, a tag count or an export reads. Exactly
/// one of `persons`, `ancestors_of`, `descendants_of`,
/// `ancestors_and_descendants_of`, `search` or `tag` is set; a request with
/// none or several is a `validation_error`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "TagTargetInput")
)]
#[serde(default)]
pub struct TagTarget {
    /// Persons named by id, at most 1,000.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub persons: Option<Vec<Id>>,
    /// The person whose ancestors are named.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ancestors_of: Option<Id>,
    /// The person whose descendants are named.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub descendants_of: Option<Id>,
    /// The person whose ancestors and descendants are named together; a
    /// person named on both sides is counted once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ancestors_and_descendants_of: Option<Id>,
    /// Generations walked, 1 to 30; absent means all of them, up to 30.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub depth: Option<i64>,
    /// Whether the root person is named as well.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub include_self: bool,
    /// Whether the spouses of the descendants are named as well.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub include_spouses: bool,
    /// Every person the search returns, not one page of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search: Option<SearchTarget>,
    /// Every person carrying this tag.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<Id>,
}

impl TagTarget {
    /// Persons named by id.
    #[must_use]
    pub fn persons(persons: Vec<Id>) -> Self {
        Self {
            persons: Some(persons),
            ..Self::default()
        }
    }

    /// The ancestors of `root`, `depth` generations of them.
    #[must_use]
    pub fn ancestors(root: Id, depth: Option<u8>, include_self: bool) -> Self {
        Self {
            ancestors_of: Some(root),
            depth: depth.map(i64::from),
            include_self,
            ..Self::default()
        }
    }

    /// The descendants of `root`, with their spouses when asked.
    #[must_use]
    pub fn descendants(
        root: Id,
        depth: Option<u8>,
        include_self: bool,
        include_spouses: bool,
    ) -> Self {
        Self {
            descendants_of: Some(root),
            depth: depth.map(i64::from),
            include_self,
            include_spouses,
            ..Self::default()
        }
    }

    /// The ancestors and the descendants of `root` together.
    #[must_use]
    pub fn ancestors_and_descendants(
        root: Id,
        depth: Option<u8>,
        include_self: bool,
        include_spouses: bool,
    ) -> Self {
        Self {
            ancestors_and_descendants_of: Some(root),
            depth: depth.map(i64::from),
            include_self,
            include_spouses,
            ..Self::default()
        }
    }

    /// Every person a search returns.
    #[must_use]
    pub fn search(search: SearchTarget) -> Self {
        Self {
            search: Some(search),
            ..Self::default()
        }
    }
}

/// A person search as a tag target: the query and the filters of the search.
/// The order and the page are not part of a target, since every match counts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "TagSearchTargetInput")
)]
#[serde(default)]
pub struct SearchTarget {
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub q: String,
    #[serde(flatten)]
    #[cfg_attr(feature = "graphql", graphql(flatten))]
    pub filters: PersonSearchFilters,
}

/// Whether a bulk tagging puts the tag on its persons or takes it off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlBulkTagAction")
)]
#[serde(rename_all = "lowercase")]
pub enum BulkTagAction {
    Add,
    Remove,
}

/// REST reads the action as text, so that an unknown one is a
/// `validation_error` naming the values it takes.
impl FromStr for BulkTagAction {
    type Err = OxidGeneError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "add" => Ok(Self::Add),
            "remove" => Ok(Self::Remove),
            _ => Err(OxidGeneError::Validation(
                "a bulk action is either add or remove".to_owned(),
            )),
        }
    }
}
