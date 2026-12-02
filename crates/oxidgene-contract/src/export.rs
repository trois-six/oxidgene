//! What an export reports and the destinations a `.ged` can be written for
//! (docs/api.md, Export).

use serde::{Deserialize, Serialize};

/// A program a `.ged` can be written for: one of `oxidged`'s export
/// profiles.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct ExportDestination {
    /// The profile id the export's `destination` takes.
    pub id: String,
    /// The program's name, as `oxidged` gives it (not translated).
    pub label: String,
    /// The GEDCOM version written: `5.5.1` or `7.0`.
    pub version: String,
    /// Whether it writes standard GEDCOM for any program (`generic-551`,
    /// `generic-70`) rather than for one.
    pub standard: bool,
    /// Whether its facts are to be re-verified against the program's recent
    /// versions (`oxidged`'s tier 1).
    pub to_be_verified: bool,
}

/// What writing a `.ged` for its destination lost: the folds of the
/// destination's export profile that lost something, and the limits of the
/// destination program the file exceeds. Empty for the standard
/// destinations, which fold nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlDestinationReport")
)]
pub struct DestinationReport {
    /// The destination's export profile id (`generic-551`, `geneanet`, …).
    pub destination: String,
    /// The folds that lost something, in the order made.
    pub losses: Vec<ExportLoss>,
    /// The destination's limits the file exceeds.
    pub limits: Vec<ExportLimit>,
}

/// A fold that lost something: several occupations made one, a structure
/// written as a note, a link left out, ….
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlExportLoss")
)]
pub struct ExportLoss {
    /// What kind of change: `merged`, `moved`, `relabelled`, `added`,
    /// `as_text`, `omitted`, `reordered`, `recoded`, or `other`.
    pub kind: String,
    /// The cross-reference of the record it was in (`@I12@`), if one.
    pub record: Option<String>,
    /// What was changed, in `oxidged`'s words (English).
    pub detail: String,
}

/// A limit of the destination program the file exceeds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlExportLimit")
)]
pub struct ExportLimit {
    /// The cross-reference of the record concerned, if one.
    pub record: Option<String>,
    /// The limit and what exceeds it, in `oxidged`'s words (English).
    pub detail: String,
}
