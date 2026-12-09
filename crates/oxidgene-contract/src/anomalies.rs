//! The anomalies a tree's rules find (docs/api.md, Tools).

use oxidgene_core::types::AnomalyThresholds;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::statistics::{PersonRef, RecordDate};

/// A place an anomaly names.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct AnomalyPlace {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "place_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub place_id: Uuid,
    pub name: String,
}

/// A tree's anomalies.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct TreeAnomalies {
    /// Persons examined.
    pub persons: i64,
    /// The thresholds the rules applied: the tree's.
    pub thresholds: AnomalyThresholds,
    /// The rules that found something, in catalogue order.
    pub rules: Vec<AnomalyRule>,
}

/// What one rule found.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct AnomalyRule {
    pub rule: String,
    /// `dates`, `filiation`, `unions`, `witnesses`, `data_quality` or
    /// `places`.
    pub category: String,
    /// `error` for the impossible, `warning` for the unlikely.
    pub severity: String,
    /// Everything found, of which `items` lists the most a rule lists.
    pub count: i64,
    pub items: Vec<Anomaly>,
}

/// One anomaly: the persons concerned, the subject first, and what the
/// rule measured.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct Anomaly {
    pub persons: Vec<PersonRef>,
    /// The union concerned, for the rules about one.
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
    /// The places concerned, for the rules about places.
    pub places: Vec<AnomalyPlace>,
    /// The figure the rule measured: whole years for ages and gaps in
    /// years, days for gaps between births and deaths, kilometres for
    /// distances, a count for what is recorded too often.
    pub value: Option<i64>,
    /// The event concerned, an `EventType` in its snake_case form.
    pub event_type: Option<String>,
    /// The event `event_type` is compared with, for the rules comparing two.
    pub other_event_type: Option<String>,
    /// The date of `event_type` as recorded, for the rules comparing two
    /// dates: a child's birth or baptism against a parent's.
    pub date: Option<RecordDate>,
    /// The date of `other_event_type` as recorded: the parent's birth or
    /// baptism, death or burial.
    pub other_date: Option<RecordDate>,
    /// Recorded text the rule is about: an unreadable date, a relation, a
    /// given name.
    pub text: Option<String>,
}
