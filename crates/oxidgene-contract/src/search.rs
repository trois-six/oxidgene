//! The parameters of a person search (docs/api.md, Persons).

use oxidgene_core::enums::{EventType, Sex};
use oxidgene_core::id::Id;
use oxidgene_core::redaction::HidingRules;
use serde::{Deserialize, Serialize};

/// The order a person search returns its matches in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlPersonSearchSort")
)]
#[serde(rename_all = "snake_case")]
pub enum PersonSearchSort {
    #[default]
    Relevance,
    NameAsc,
    NameDesc,
    BirthAsc,
    BirthDesc,
}

impl PersonSearchSort {
    /// The value of the `sort` query parameter.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Relevance => "relevance",
            Self::NameAsc => "name_asc",
            Self::NameDesc => "name_desc",
            Self::BirthAsc => "birth_asc",
            Self::BirthDesc => "birth_desc",
        }
    }
}

/// Structured filters applied before search pagination.
///
/// Every API surface that receives the filters as named fields — REST query
/// strings, an MCP tool, a tag target — reads them straight into this one
/// type instead of restating the field list. An absent field is no
/// constraint.
///
/// A name filter matches as the free text does: every word typed must begin
/// a word of that name, case and accents ignored, in any order — `cruz`
/// finds "de la Cruz", `sophie` finds "Anne-Sophie".
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "PersonSearchFiltersInput")
)]
#[serde(default)]
pub struct PersonSearchFilters {
    pub sex: Option<Sex>,
    /// Words beginning words of the primary surname, case- and
    /// accent-insensitive.
    pub surname: Option<String>,
    /// Words beginning words of the primary given names, case- and
    /// accent-insensitive.
    pub given_names: Option<String>,
    /// Substring of an occupation label.
    pub occupation: Option<String>,
    /// Words beginning words of a spouse's surname.
    pub spouse_surname: Option<String>,
    /// Words beginning words of a spouse's given names.
    pub spouse_given_names: Option<String>,
    /// Words beginning words of the father's surname.
    pub father_surname: Option<String>,
    /// Words beginning words of the father's given names.
    pub father_given_names: Option<String>,
    /// Words beginning words of the mother's surname.
    pub mother_surname: Option<String>,
    /// Words beginning words of the mother's given names.
    pub mother_given_names: Option<String>,
    /// Earliest birth year, inclusive; a birth may fall back to the baptism.
    pub birth_from: Option<i32>,
    /// Latest birth year, inclusive.
    pub birth_to: Option<i32>,
    /// Earliest death year, inclusive; a death may fall back to the burial.
    pub death_from: Option<i32>,
    /// Latest death year, inclusive.
    pub death_to: Option<i32>,
    /// Substring of the name of a place where the person has an event.
    pub place: Option<String>,
    /// Only persons with an event of this type.
    pub event_type: Option<EventType>,
    /// Earliest year of that event, inclusive.
    pub event_from: Option<i32>,
    /// Latest year of that event, inclusive.
    pub event_to: Option<i32>,
    /// Only persons with at least one attached media.
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub has_media: bool,
    /// Only persons carrying every one of these tags, by id.
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub tags: Vec<Id>,
    /// The rules hiding persons from the viewer — the owner's exclusions,
    /// the access scope (docs/authorization.md §6.5) and the privacy rules —
    /// whose persons are left out of the matches and the count
    /// (docs/privacy.md §7). Set by the server, never read from a request.
    #[serde(skip)]
    #[cfg_attr(feature = "schema", schemars(skip))]
    #[cfg_attr(feature = "graphql", graphql(skip))]
    pub unseen: HidingRules,
}

#[cfg(test)]
mod tests {
    use super::PersonSearchSort;

    #[test]
    fn the_query_value_is_the_serde_value() {
        for sort in [
            PersonSearchSort::Relevance,
            PersonSearchSort::NameAsc,
            PersonSearchSort::NameDesc,
            PersonSearchSort::BirthAsc,
            PersonSearchSort::BirthDesc,
        ] {
            assert_eq!(
                serde_json::to_value(sort).unwrap(),
                serde_json::Value::from(sort.as_str())
            );
        }
    }
}
