//! Persons and their names (docs/api.md, Persons, Person Names).

use oxidgene_core::enums::{NameType, Privacy, Sex};
use serde::{Deserialize, Serialize};

use crate::patch::Patch;

/// A person to create.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "CreatePersonInput")
)]
pub struct NewPerson {
    pub sex: Sex,
}

/// The fields a person update changes; `None` keeps a field.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdatePersonInput")
)]
pub struct PersonPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sex: Option<Sex>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub privacy: Option<Privacy>,
}

/// A name to give a person.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "PersonNameInput")
)]
pub struct NewPersonName {
    pub name_type: NameType,
    pub given_names: Option<String>,
    /// The surname root, particle excluded.
    ///
    /// Stored verbatim: the server does not detect a particle hiding in it.
    /// Callers holding a full surname split it with
    /// `oxidgene_core::types::split_surname_particle` first, as the UI does.
    pub surname: Option<String>,
    /// The surname particle, GEDCOM `SPFX` ("de la", "van der").
    #[serde(default)]
    pub surname_prefix: Option<String>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    pub nickname: Option<String>,
    pub is_primary: bool,
    #[serde(default)]
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub sort_order: i32,
}

/// The fields a name update changes: `None` keeps a field, and `Some(None)`
/// clears an optional one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdatePersonNameInput")
)]
pub struct PersonNamePatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_type: Option<NameType>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub given_names: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub surname: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub surname_prefix: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub prefix: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub suffix: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub nickname: Patch<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_primary: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_order: Option<i32>,
}
