//! Finding a renamed person again (docs/geneanet-sync.md §6.3).
//!
//! Geneanet records a renamed person as modified under their new key: a
//! known key the history says no longer exists ([`super::history`]'s
//! `vanished`) and a key no identity holds (`unknown`) are the two halves of
//! a rename. They are matched by their index when the base was not rebuilt
//! in between; otherwise by their place among the families (same parents,
//! spouses and children) with the same sex and the same birth and death
//! dates, and offered to the reader when more than one fits.

use super::canonical::{GwDate, GwEventName, GwPerson, GwRef};
use super::proto::write::PeventName;
use crate::key::RemoteKey;

/// A person's place among the families: the persons around them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Neighbours {
    /// Their parents.
    pub parents: Vec<GwRef>,
    /// Their spouses.
    pub spouses: Vec<GwRef>,
    /// Their children.
    pub children: Vec<GwRef>,
}

impl Neighbours {
    fn sorted(&self) -> [Vec<&GwRef>; 3] {
        [&self.parents, &self.spouses, &self.children].map(|list| {
            let mut list: Vec<&GwRef> = list.iter().collect();
            list.sort();
            list
        })
    }

    fn is_empty(&self) -> bool {
        self.parents.is_empty() && self.spouses.is_empty() && self.children.is_empty()
    }
}

/// One half of a possible rename: a vanished key with its base, or an
/// unknown key with the record read.
#[derive(Clone, Debug)]
pub struct Candidate<'a> {
    /// The key.
    pub key: RemoteKey,
    /// The index in the base, when known.
    pub index: Option<i32>,
    /// The record: the base's for a vanished key, the one read for a new.
    pub person: &'a GwPerson,
    /// The persons around them, from the same source.
    pub neighbours: Neighbours,
}

/// What became of a vanished key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Renamed {
    /// It is this new key.
    Matched {
        /// The key that vanished.
        gone: RemoteKey,
        /// The key it became.
        new: RemoteKey,
    },
    /// It is one of these new keys; the reader chooses.
    Ambiguous {
        /// The key that vanished.
        gone: RemoteKey,
        /// The new keys that fit.
        candidates: Vec<RemoteKey>,
    },
}

/// Matches vanished keys to new ones. A vanished key that fits none is not
/// listed: the person was deleted by a means the history did not record as
/// a deletion, which the merge then sees.
pub fn match_renames(gone: &[Candidate<'_>], new: &[Candidate<'_>]) -> Vec<Renamed> {
    let mut out = Vec::new();
    let by_index: Vec<Option<usize>> = gone
        .iter()
        .map(|g| {
            g.index
                .and_then(|index| new.iter().position(|n| n.index == Some(index)))
        })
        .collect();
    for (g, matched) in gone.iter().zip(&by_index) {
        if let Some(at) = matched {
            out.push(Renamed::Matched {
                gone: g.key.clone(),
                new: new[*at].key.clone(),
            });
            continue;
        }
        let fitting: Vec<RemoteKey> = new
            .iter()
            .enumerate()
            .filter(|(at, _)| !by_index.contains(&Some(*at)))
            .filter(|(_, n)| fits(g, n))
            .map(|(_, n)| n.key.clone())
            .collect();
        match fitting.len() {
            0 => {}
            1 => out.push(Renamed::Matched {
                gone: g.key.clone(),
                new: fitting.into_iter().next().expect("one"),
            }),
            _ => out.push(Renamed::Ambiguous {
                gone: g.key.clone(),
                candidates: fitting,
            }),
        }
    }
    out
}

/// Whether a new record stands where a vanished one stood.
fn fits(gone: &Candidate<'_>, new: &Candidate<'_>) -> bool {
    !gone.neighbours.is_empty()
        && gone.neighbours.sorted() == new.neighbours.sorted()
        && alike(gone.person, new.person)
}

/// Whether two records may be one person whatever their names: the same
/// sex and the same birth and death dates, or both without them.
pub fn alike(one: &GwPerson, other: &GwPerson) -> bool {
    one.sex == other.sex && life_dates(one) == life_dates(other)
}

fn life_dates(person: &GwPerson) -> [Option<&GwDate>; 2] {
    let date_of = |kind: PeventName| {
        person
            .events
            .iter()
            .find(|event| event.name == GwEventName::Person(kind))
            .and_then(|event| event.date.as_ref())
    };
    [
        date_of(PeventName::EpersBirth),
        date_of(PeventName::EpersDeath),
    ]
}
