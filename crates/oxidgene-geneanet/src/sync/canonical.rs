//! The canonical form both sides are compared in (docs/geneanet-sync.md §7).
//!
//! It is the GeneWeb model cut down to what both models hold and both sides
//! can say alike: a record of Geneanet ([`super::remote`]) and a record of
//! OxidGene ([`super::local`]) project onto it, the merge
//! ([`super::merge`]) compares three of them, and `geneanet_base.record`
//! stores the agreed one as JSON, versioned by [`FORMAT_VERSION`].
//!
//! Every field is written, an absent value as `null` and an empty list as
//! `[]`, so that two records compare field for field; strings are trimmed,
//! with Windows line breaks made plain, and an empty one is absent. Lists
//! whose order means nothing are sorted, and events by type
//! ([`Canonical::normalize`]).

use anyhow::{Result, bail};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::proto::write::{
    Calendar, FeventName, PeventName, Precision, RelationParentType, Sex, WitnessType,
};

/// The version of the canonical form `geneanet_base.format_version` stores.
/// Bumped whenever a field changes meaning or appears: a base of another
/// version is not compared but re-read (§4).
pub const FORMAT_VERSION: i32 = 2;

/// Another person as a record names them: their key (`n|p|oc`, see
/// [`crate::key::RemoteKey`]), or `#<index>` for a person GeneWeb does not
/// name (`?`), whom only their index in the base tells apart.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GwRef(pub String);

impl GwRef {
    /// The reference of a key.
    pub fn key(key: &crate::key::RemoteKey) -> Self {
        Self(key.to_string())
    }

    /// The reference of a person GeneWeb does not name.
    pub fn index(index: i32) -> Self {
        Self(format!("#{index}"))
    }
}

/// A person (§7.1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GwPerson {
    /// The primary name's surname, particle included.
    pub surname: String,
    /// The primary name's given names.
    pub first_name: String,
    /// Every other name, sorted: GeneWeb's public name and first-name
    /// aliases (the surname kept), surname aliases (the first name kept) and
    /// aliases (a whole name, its surname empty).
    pub other_names: Vec<GwName>,
    /// GeneWeb's qualifiers, OxidGene's nicknames and bynames; sorted.
    pub qualifiers: Vec<String>,
    /// The sex.
    pub sex: Sex,
    /// GeneWeb's `occupation` string, OxidGene's undated occupation fact.
    pub occupation: Option<String>,
    /// Titles, OxidGene's title facts.
    pub titles: Vec<GwTitle>,
    /// Whether the person is private: GeneWeb's private access, OxidGene's
    /// private privacy. GeneWeb's public and if-titles accesses both read
    /// as OxidGene's default, as an import makes them.
    pub private: bool,
    /// Whether the person is known dead: a GeneWeb death type other than
    /// alive and don't-know, or any death, burial or cremation event.
    pub dead: bool,
    /// The notes, OxidGene's several notes joined by a blank line (§7.5).
    pub notes: Option<String>,
    /// The person's own citations as GeneWeb's `psources` string (§7.4).
    pub sources: Option<String>,
    /// The individual events but the birth and death that carry nothing,
    /// which the plugin invents.
    pub events: Vec<GwEvent>,
    /// Adoptive, recognising, candidate, god- and foster parents; sorted.
    pub related_parents: Vec<GwRelatedParent>,
}

/// A name other than the primary one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct GwName {
    /// The given names, or the whole name of an alias.
    pub given: String,
    /// The surname, empty for an alias.
    pub surname: String,
}

/// A title, as `gwb2ged` writes one for OxidGene's title fact: its text
/// `ident, fief, nth` and the dates it was held between. Who held it under
/// which name is GeneWeb's alone and not compared.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GwTitle {
    /// `ident`, then `, fief` and `, nth` when there are.
    pub text: String,
    /// Held from.
    pub begin: Option<GwDate>,
    /// Held until.
    pub end: Option<GwDate>,
}

/// A related parent. Their source string is GeneWeb's alone and not
/// compared.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct GwRelatedParent {
    /// The relation, and whether they are its father or its mother.
    pub kind: RelationParentType,
    /// The parent.
    pub parent: GwRef,
}

/// A family (§7.2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GwFamily {
    /// The father, or the first spouse.
    pub father: Option<GwRef>,
    /// The mother, or the second spouse.
    pub mother: Option<GwRef>,
    /// The children, in order.
    pub children: Vec<GwRef>,
    /// The family events.
    pub events: Vec<GwEvent>,
    /// The family's notes, GeneWeb's `comment` (§7.5).
    pub notes: Option<String>,
    /// The family's own citations as GeneWeb's `fsources` string (§7.4).
    pub sources: Option<String>,
}

/// An event (§7.3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GwEvent {
    /// Its type.
    pub name: GwEventName,
    /// Its date.
    pub date: Option<GwDate>,
    /// Its place string.
    pub place: Option<String>,
    /// Its notes.
    pub note: Option<String>,
    /// Its citations as GeneWeb's source string.
    pub source: Option<String>,
    /// Its witnesses. A witness's note is GeneWeb's alone and not compared.
    pub witnesses: Vec<GwWitness>,
}

/// An event's type: one of GeneWeb's, or a custom name.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GwEventName {
    /// An individual event type.
    Person(PeventName),
    /// A family event type.
    Family(FeventName),
    /// GeneWeb's `event_perso`.
    Custom(String),
}

/// A witness of an event.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct GwWitness {
    /// Their part.
    pub kind: WitnessType,
    /// The witness.
    pub person: GwRef,
}

/// A date (§7.3): a day, month and year with a calendar and a precision,
/// and a second one for `or` and `between`; or a date in words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GwDate {
    /// A date GeneWeb reads.
    Dmy {
        /// Its calendar; day, month and year are of that calendar.
        calendar: Calendar,
        /// Its precision.
        precision: Precision,
        /// The date.
        dmy: GwDmy,
        /// The second date of `ORYEAR` and `YEARINT`.
        dmy2: Option<GwDmy>,
    },
    /// A date in words.
    Text(String),
}

/// Day, month and year, 0 when unknown; months count from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GwDmy {
    /// The day, 0 when unknown.
    pub day: u8,
    /// The month, 0 when unknown.
    pub month: u8,
    /// The year, negative before year 1.
    pub year: i32,
}

/// A record of the canonical form.
pub trait Canonical: Clone + PartialEq + Serialize + DeserializeOwned {
    /// Sorts the lists whose order means nothing, so that two records of
    /// the same content are equal.
    fn normalize(&mut self);
}

/// Events in the order of their types, those of one type in the order they
/// came: GeneWeb and OxidGene order a person's events each their own way,
/// and the rank among events of a type is what matches them (§7.3).
fn sort_events(events: &mut [GwEvent]) {
    events.sort_by(|a, b| a.name.cmp(&b.name));
    for event in events {
        event.witnesses.sort();
    }
}

impl Canonical for GwPerson {
    fn normalize(&mut self) {
        sort_events(&mut self.events);
        self.other_names.sort();
        self.other_names.dedup();
        self.qualifiers.sort();
        self.qualifiers.dedup();
        self.related_parents.sort();
        self.related_parents.dedup();
    }
}

impl Canonical for GwFamily {
    fn normalize(&mut self) {
        sort_events(&mut self.events);
    }
}

/// A record as `geneanet_base.record` stores it.
///
/// # Panics
///
/// Never: the canonical types serialise to JSON infallibly.
pub fn to_json<T: Canonical>(record: &T) -> String {
    serde_json::to_string(record).expect("a canonical record serialises")
}

/// A stored record back, if it is of [`FORMAT_VERSION`].
///
/// # Errors
///
/// When the version is another, or the JSON is not the record.
pub fn from_json<T: Canonical>(json: &str, format_version: i32) -> Result<T> {
    if format_version != FORMAT_VERSION {
        bail!("a base of canonical format {format_version}, not {FORMAT_VERSION}");
    }
    Ok(serde_json::from_str(json)?)
}

/// Every note of a person — its own and its events' — rewritten by
/// `stored`, the form OxidGene stores a note in, then cleaned (§7.5): a
/// GeneWeb note, HTML-ish, compares with the stored one only once both are
/// in that form.
pub fn store_person_notes(person: &mut GwPerson, stored: impl Fn(&str) -> String) {
    person.notes = store_note(person.notes.take(), &stored);
    for event in &mut person.events {
        event.note = store_note(event.note.take(), &stored);
    }
}

/// [`store_person_notes`] for a family: its own notes and its events'.
pub fn store_family_notes(family: &mut GwFamily, stored: impl Fn(&str) -> String) {
    family.notes = store_note(family.notes.take(), &stored);
    for event in &mut family.events {
        event.note = store_note(event.note.take(), &stored);
    }
}

fn store_note(note: Option<String>, stored: &impl Fn(&str) -> String) -> Option<String> {
    clean(note.map(|note| stored(&note)).as_deref())
}

/// A string of either side made comparable: Windows line breaks made
/// plain, trimmed, `None` when empty.
pub fn clean(text: Option<&str>) -> Option<String> {
    let text = text?.replace("\r\n", "\n");
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Whether an event carries nothing but its type: the birth and death the
/// plugin invents, which neither side compares.
pub(crate) fn is_empty_event(event: &GwEvent) -> bool {
    event.date.is_none()
        && event.place.is_none()
        && event.note.is_none()
        && event.source.is_none()
        && event.witnesses.is_empty()
}

/// Whether an event is a birth or a death, which the plugin invents empty.
pub(crate) fn is_birth_or_death(name: &GwEventName) -> bool {
    matches!(
        name,
        GwEventName::Person(PeventName::EpersBirth | PeventName::EpersDeath)
    )
}

/// Whether an event says the person died.
pub(crate) fn tells_death(name: &GwEventName) -> bool {
    matches!(
        name,
        GwEventName::Person(
            PeventName::EpersDeath | PeventName::EpersBurial | PeventName::EpersCremation
        )
    )
}
