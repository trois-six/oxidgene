//! The tag operations (docs/api.md, Tags).

use std::str::FromStr;

use oxidgene_core::OxidGeneError;
use oxidgene_core::id::Id;
use serde::{Deserialize, Serialize};

use crate::search::PersonSearchFilters;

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
