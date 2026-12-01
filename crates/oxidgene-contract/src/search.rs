//! The parameters of a person search (docs/api.md, Persons).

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
