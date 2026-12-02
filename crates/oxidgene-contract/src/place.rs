//! Places and the place dictionary (docs/api.md, Places).

use oxidgene_core::id::Id;
use serde::{Deserialize, Serialize};

use crate::patch::Patch;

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

/// A place to create.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "CreatePlaceInput")
)]
pub struct NewPlace {
    pub name: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

/// The fields a place update changes: `None` keeps a field, and `Some(None)`
/// clears a coordinate.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdatePlaceInput")
)]
pub struct PlacePatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub latitude: Patch<f64>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub longitude: Patch<f64>,
}

/// Place `id` folded into place `into`, which takes the fields given: the
/// ones the merge chose, field by field, from either place.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "MergePlaceInput")
)]
pub struct PlaceMerge {
    pub into: Id,
    pub name: String,
    #[serde(default)]
    pub latitude: Option<f64>,
    #[serde(default)]
    pub longitude: Option<f64>,
}

/// One place suggested from the place dictionary, with the parts its label
/// is made of (docs/place-dictionary.md).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlPlaceSuggestion")
)]
pub struct PlaceSuggestion {
    /// The place written the way a genealogy records it: its name, code,
    /// subdivision, region and country, most specific first.
    pub label: String,
    pub name: String,
    /// The INSEE commune code in France.
    pub code: Option<String>,
    pub subdivision: String,
    pub region: String,
    pub country: String,
    pub kind: PlaceKind,
    pub valid_from: Option<String>,
    pub valid_until: Option<String>,
    /// INSEE code of the commune holding a former commune's territory today.
    pub successor: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    /// Filed under today's subdivision and region rather than a former one.
    pub current: bool,
}
