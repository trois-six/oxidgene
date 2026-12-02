//! The value suggestions of the entry forms (docs/api.md, Value
//! suggestions).

use serde::{Deserialize, Serialize};

/// The field a suggestion is for: the `{field}` of its path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlSuggestionField")
)]
#[serde(rename_all = "kebab-case")]
pub enum SuggestionField {
    FamilyNames,
    /// One given name, not the whole field: the form completes the word
    /// being typed.
    GivenNames,
    Occupations,
    /// Source titles.
    Sources,
    /// The tree's place names, which a place field offers beside the
    /// place dictionary's.
    Places,
}

impl SuggestionField {
    /// The segment of the path naming the field.
    #[must_use]
    pub const fn path(self) -> &'static str {
        match self {
            Self::FamilyNames => "family-names",
            Self::GivenNames => "given-names",
            Self::Occupations => "occupations",
            Self::Sources => "sources",
            Self::Places => "places",
        }
    }
}

/// A value an entry-form field suggests: one the tree holds, or a term a
/// reference sheet answers to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlValueSuggestion")
)]
pub struct ValueSuggestion {
    pub value: String,
    /// Persons carrying the value, or citations of the source; 0 for a term
    /// only a reference sheet knows.
    pub count: i64,
    /// Whether a reference sheet answers to the value itself.
    pub reference: bool,
}

#[cfg(test)]
mod tests {
    use super::SuggestionField;

    #[test]
    fn the_path_segment_is_the_serde_value() {
        for field in [
            SuggestionField::FamilyNames,
            SuggestionField::GivenNames,
            SuggestionField::Occupations,
            SuggestionField::Sources,
            SuggestionField::Places,
        ] {
            assert_eq!(
                serde_json::to_value(field).unwrap(),
                serde_json::Value::from(field.path())
            );
        }
    }
}
