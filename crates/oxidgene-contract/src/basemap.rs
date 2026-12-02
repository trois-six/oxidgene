//! The basemap of the Statistics page's heat map: country outlines and
//! populated places (docs/ui-statistics.md).

use serde::{Deserialize, Serialize};

/// One country's outline and populated places.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct BasemapCountry {
    /// ISO 3166-1 alpha-2 code, `-99` where Natural Earth has none.
    pub iso: String,
    pub name: String,
    /// Outer rings, each a flat list of `longitude, latitude` pairs in tenths
    /// of a degree.
    pub rings: Vec<Vec<i32>>,
    /// Populated places, by the zoom they are labelled from, then the most
    /// populated first.
    pub cities: Vec<BasemapCity>,
}

/// A populated place, labelled on the map from a zoom on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct BasemapCity {
    pub name: String,
    /// Its names in the interface languages, where they differ.
    pub names: Vec<LocalName>,
    /// Longitude and latitude in tenths of a degree.
    pub lon: i32,
    pub lat: i32,
    /// The web map zoom level it is labelled from, in tenths (Natural
    /// Earth's `MIN_ZOOM`).
    pub zoom: i32,
    /// In thousands.
    pub population: i64,
}

/// A name in one interface language.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct LocalName {
    pub lang: String,
    pub name: String,
}
