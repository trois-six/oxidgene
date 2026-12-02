//! The dictionary's bulk edits (docs/api.md, Dictionary).

use serde::{Deserialize, Serialize};

/// A surname to re-cut at a particle: the dictionary's bulk surname-particle
/// edit.
///
/// `value` is a surname as listed by the dictionary, particle included;
/// `particle` is the new cut to apply to every occurrence of it, empty
/// meaning "this name has no particle". The particle must already be at the
/// head of `value` — this edit moves a boundary, it never adds a word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "SetFamilyNameParticleInput")
)]
pub struct ParticleChange {
    /// The surname as the dictionary lists it.
    pub value: String,
    /// The particle it starts with ("de la", "van der"); empty for none.
    pub particle: String,
}

/// A surname to rename: every person whose primary name carries surname
/// `value` (as listed, matched exactly) gets `new_value`, stored as sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "RenameFamilyNameInput")
)]
pub struct FamilyNameChange {
    /// The surname as the dictionary lists it.
    pub value: String,
    /// What it becomes.
    pub new_value: String,
    /// The particle the new surname starts with, if any: where `new_value`
    /// splits, which must be at its head. Absent, the split `new_value`
    /// already has in the tree is kept, or detected when it is new.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub particle: Option<String>,
}

/// An occupation to rename: every occupation event labelled `value` (as
/// listed, trimmed) gets `new_value`, trimmed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "RenameOccupationInput")
)]
pub struct OccupationChange {
    /// The occupation as the dictionary lists it.
    pub value: String,
    /// What it becomes.
    pub new_value: String,
}
