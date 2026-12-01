//! Events and their witnesses (docs/api.md, Events).

use oxidgene_core::enums::{Calendar, DateQualifier, EventType};
use oxidgene_core::types::SpouseAge;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::patch::double_option;

/// An event to create: what happened, when, where, and to whom — a person or
/// a family.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct NewEvent {
    pub event_type: EventType,
    pub date_value: Option<String>,
    #[serde(default)]
    pub date_qualifier: DateQualifier,
    #[serde(default)]
    pub date_value2: Option<String>,
    #[serde(default)]
    pub calendar: Calendar,
    #[serde(default)]
    pub cause: Option<String>,
    /// The age the record gives, for an individual event: a GEDCOM age
    /// (`34y`, `< 1y 6m`, `CHILD`), stored in canonical form.
    #[serde(default)]
    pub age: Option<String>,
    /// The authority responsible for the event's record.
    #[serde(default)]
    pub agency: Option<String>,
    /// What an attribute's value is, when the record says it apart from the
    /// value (its `TYPE`); blank for none.
    #[serde(default)]
    pub classification: Option<String>,
    /// For an individual event, a family it names without belonging to it
    /// (an adoptive family, the family a child is sealed to).
    #[serde(default)]
    pub related_family_id: Option<Uuid>,
    /// For a family event, the age its record gives for each spouse named.
    #[serde(default)]
    pub spouse_ages: Vec<SpouseAge>,
    pub place_id: Option<Uuid>,
    pub person_id: Option<Uuid>,
    pub family_id: Option<Uuid>,
    pub description: Option<String>,
}

/// The fields an event update changes: `None` keeps a field, and `Some(None)`
/// clears an optional one. The owner of an event never changes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct EventPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<EventType>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub date_value: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_qualifier: Option<DateQualifier>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub date_value2: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar: Option<Calendar>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub cause: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub age: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub agency: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub classification: Option<Option<String>>,
    /// The family an individual event names without belonging to it.
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub related_family_id: Option<Option<Uuid>>,
    /// Replaces a family event's spouse ages when given; an empty list
    /// clears them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spouse_ages: Option<Vec<SpouseAge>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub place_id: Option<Option<Uuid>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub description: Option<Option<String>>,
}

/// A witness to add to an event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct NewWitness {
    pub person_id: Uuid,
    pub relation: Option<String>,
    #[serde(default)]
    pub sort_order: i32,
}
