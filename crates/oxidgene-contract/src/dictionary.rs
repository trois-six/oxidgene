//! The dictionary: its bulk edits and what its reads return (docs/api.md,
//! Dictionary).

use oxidgene_core::enums::DateQualifier;
use oxidgene_core::types::{Place, QualifiedYear, Source};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A distinct dictionary value (a surname, an occupation label) with the
/// number of persons who carry it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlDictionaryEntry")
)]
pub struct DictionaryEntry {
    /// The value as it should be displayed: for a surname, its particle
    /// included ("de la Cruz").
    pub value: String,
    /// The key this value files under when surname particles are ignored,
    /// for a surname the root only, lowercased.
    ///
    /// Entries arrive sorted by `value` (particles included); a client whose
    /// user prefers the other convention re-sorts on this without
    /// refetching.
    pub sort_key: String,
    pub count: i64,
    /// Family names only: how many of `count` carry the value as their
    /// primary name, i.e. how many a rename would reach.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_count: Option<i64>,
}

/// A person reached from a dictionary usage drill-down: the name parts and
/// the birth and death years, resolved in bulk so that no request is made
/// per person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlPersonUsageEntry")
)]
pub struct PersonUsageEntry {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "person_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub person_id: Uuid,
    pub given_names: Option<String>,
    pub surname: Option<String>,
    pub birth_year: Option<i32>,
    /// Precision of `birth_year`, so that a list hedges the way the pedigree
    /// cards do. Beside the year rather than folded into it: the year stays
    /// an integer to sort on.
    pub birth_qualifier: DateQualifier,
    pub death_year: Option<i32>,
    pub death_qualifier: DateQualifier,
}

impl PersonUsageEntry {
    /// The birth and death years with their precision, ready to be formatted
    /// as a lifespan.
    #[must_use]
    pub fn lifespan_years(&self) -> (Option<QualifiedYear>, Option<QualifiedYear>) {
        (
            self.birth_year
                .map(|year| QualifiedYear::new(year, self.birth_qualifier)),
            self.death_year
                .map(|year| QualifiedYear::new(year, self.death_qualifier)),
        )
    }
}

/// The outcome of the bulk surname-particle edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlFamilyNameParticleUpdate")
)]
pub struct FamilyNameParticleUpdate {
    /// The surname as it will still be listed: re-cutting moves the boundary
    /// inside the name, never the text.
    pub value: String,
    /// The particle now stored, `None` when the name was declared to have
    /// none.
    pub surname_prefix: Option<String>,
    /// The root now stored, i.e. what the name files under.
    pub surname: String,
    /// `person_name` rows rewritten. Rows already cut that way are skipped,
    /// so a second identical call reports zero.
    pub names_updated: usize,
    /// Distinct persons behind `names_updated`.
    pub persons_updated: usize,
}

/// The outcome of a family-name rename.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlFamilyNameRename")
)]
pub struct FamilyNameRename {
    /// The surname renamed, as it was listed.
    pub value: String,
    /// The surname its carriers now bear, as it will be listed.
    pub new_value: String,
    /// The particle the renamed rows now store, `None` for none.
    pub surname_prefix: Option<String>,
    /// The root the renamed rows now store, i.e. what the name files under.
    pub surname: String,
    /// `person_name` rows rewritten.
    pub names_updated: usize,
    /// Distinct persons behind `names_updated`.
    pub persons_updated: usize,
    /// The new value was already listed: the renamed names joined it.
    pub merged: bool,
}

/// The outcome of an occupation rename.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlOccupationRename")
)]
pub struct OccupationRename {
    /// The occupation renamed, as it was listed.
    pub value: String,
    /// The label its events now carry.
    pub new_value: String,
    /// Occupation events rewritten.
    pub events_updated: usize,
    /// Distinct persons behind `events_updated`.
    pub persons_updated: usize,
    /// The new value was already listed: the renamed events joined it.
    pub merged: bool,
}

/// A place paired with its usage count: the events and media referencing it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlPlaceDictionaryEntry")
)]
pub struct PlaceDictionaryEntry {
    #[serde(flatten)]
    pub place: Place,
    pub count: i64,
}

/// A source paired with the number of citations that use it. GraphQL shows
/// `source` through a resolver of its own, which reads what the source leads
/// to (`GqlSourceDictionaryEntry`), and this record under the name
/// `SourceDictionaryEntryFields`, which no field returns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "SourceDictionaryEntryFields")
)]
pub struct SourceDictionaryEntry {
    #[serde(flatten)]
    #[cfg_attr(feature = "graphql", graphql(skip))]
    pub source: Source,
    pub count: i64,
    /// The names of the repositories holding the source, each once.
    #[serde(default)]
    pub repositories: Vec<String>,
}

/// One selectable prefix of the source dictionary's drill-down: `label` is
/// the resolved prefix extended by exactly one more character, with how many
/// sources fall under it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlSourceDictionaryGroup")
)]
pub struct SourceDictionaryGroup {
    pub label: String,
    pub count: i64,
}

/// The next level of the source dictionary's smart drill-down
/// (docs/ui-dictionary.md §8.10): the backend auto-skips forced
/// single-choice levels, so `prefix` may be longer than the one asked for.
/// `groups` is empty once `total` has dropped to the drill threshold or
/// below, and the final flat list of the level comes with it in `sources`,
/// so that the page needs no second request. GraphQL shows `sources`
/// through a resolver of its own, as for [`SourceDictionaryEntry`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "SourceDictionaryDrillFields")
)]
pub struct SourceDictionaryDrill {
    pub prefix: String,
    pub total: i64,
    pub groups: Vec<SourceDictionaryGroup>,
    /// The sources under `prefix`, when there is no group left to choose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "graphql", graphql(skip))]
    pub sources: Option<Vec<SourceDictionaryEntry>>,
}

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
