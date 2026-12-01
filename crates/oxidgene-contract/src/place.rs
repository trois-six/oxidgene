//! Places and the place dictionary (docs/api.md, Places).

use serde::{Deserialize, Serialize};

/// What a row of the place dictionary is. The order is the order
/// suggestions are ranked in when their names match equally well.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlPlaceKind")
)]
#[serde(rename_all = "snake_case")]
pub enum PlaceKind {
    Commune,
    MunicipalArrondissement,
    Settlement,
    Parish,
    FormerName,
    FormerCommune,
}

impl PlaceKind {
    /// The kind a dictionary row's `token` names, if it names one.
    #[must_use]
    pub fn parse(token: &str) -> Option<Self> {
        Some(match token {
            "commune" => Self::Commune,
            "municipal_arrondissement" => Self::MunicipalArrondissement,
            "settlement" => Self::Settlement,
            "parish" => Self::Parish,
            "former_name" => Self::FormerName,
            "former_commune" => Self::FormerCommune,
            _ => return None,
        })
    }
}
