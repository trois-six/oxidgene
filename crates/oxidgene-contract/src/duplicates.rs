//! Merging two persons and the pairs of records that may be one (docs/api.md,
//! Duplicates).

use oxidgene_core::id::Id;
use oxidgene_core::projection::SearchEntry;
use serde::{Deserialize, Serialize};

use crate::statistics::RecordDate;

/// What the comparison of a merge chose. Every field defaults to "as the
/// kept person has it, everything else moves": the kept person's name and
/// sex stay, and everything the duplicate carried moves.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "MergeChoicesInput")
)]
#[serde(default)]
pub struct MergeChoices {
    /// Own events of either person left out of the merged record: deleted.
    /// The kept person's birth, say, when the duplicate's is the one chosen.
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub left_out_events: Vec<Id>,
    /// The duplicate's direct media links not taken: removed, the media
    /// staying in the library.
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub left_out_media_links: Vec<Id>,
    /// The merged primary name takes the duplicate's surname, particle
    /// included.
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub surname_from_duplicate: bool,
    /// The merged primary name takes the duplicate's given names.
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub given_names_from_duplicate: bool,
    /// The merged record takes the duplicate's sex.
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub sex_from_duplicate: bool,
}

/// Two records of a tree that may be one person.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlDuplicatePair")
)]
pub struct DuplicatePair {
    /// From 0 to 100, how alike the two records are (`docs/ui-tools.md` §6).
    pub score: i64,
    /// What they share, strongest first: `same_name`, `similar_name`,
    /// `same_birth_date`, `same_birth_year`, `close_birth`,
    /// `same_birth_place`, `same_death_year`, `same_parents`, `same_father`,
    /// `same_mother`, `same_spouse`.
    pub reasons: Vec<String>,
    /// Both records as the search rows show them.
    pub first: SearchEntry,
    pub second: SearchEntry,
    /// Their full birth and death dates, which the search rows reduce to a
    /// year: a comparison needs the day.
    pub first_dates: LifeDates,
    pub second_dates: LifeDates,
}

/// A record's birth (or baptism) and death (or burial) dates, as recorded.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct LifeDates {
    pub birth: Option<RecordDate>,
    pub death: Option<RecordDate>,
}

/// A tree's potential duplicates.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlPotentialDuplicates")
)]
pub struct PotentialDuplicates {
    /// Every pair found, of which `pairs` lists the most a tree lists.
    pub count: i64,
    pub pairs: Vec<DuplicatePair>,
}
