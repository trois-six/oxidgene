//! OxidGene's records projected onto the canonical form
//! (docs/geneanet-sync.md §7).
//!
//! This crate reads no database: the service gathers a person or a family
//! into a [`LocalPerson`] or a [`LocalFamily`], with the strings already
//! resolved — a place's name, a citation's source title, every other person
//! as the [`GwRef`] their identity gives (their key, or `#<index>`) — and
//! these functions project it. What GeneWeb cannot hold is not read: tags,
//! research items, place coordinates and hierarchy, repositories, the
//! source records' other fields, citation quality, media links, DNA, name
//! prefixes and suffixes, event causes, ages and agencies.

use oxidgene_core::enums::{EventType, NameType, Privacy, Sex as LocalSex};
use oxidgene_core::types::{Event, PersonName};

use super::canonical::{
    Canonical, GwDate, GwEvent, GwFamily, GwName, GwPerson, GwRef, GwRelatedParent, GwTitle,
    GwWitness, clean, is_birth_or_death, is_empty_event, tells_death,
};
use super::proto::write::{RelationParentType, Sex};
use super::vocabulary::{self, DateColumns};

/// The separator of a citation list rendered as one GeneWeb source string.
pub const CITATION_SEPARATOR: &str = "; ";

/// The separator of several notes rendered as one GeneWeb note (§7.5).
pub const NOTE_SEPARATOR: &str = "\n\n";

/// A citation, as GeneWeb's source string renders it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalCitation {
    /// The source's title.
    pub title: String,
    /// The citation's page, if any.
    pub page: Option<String>,
}

/// A witness of an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalWitness {
    /// The witness.
    pub person: GwRef,
    /// `event_witness.relation`.
    pub relation: Option<String>,
}

/// An event with what it links to.
#[derive(Clone, Debug)]
pub struct LocalEvent {
    /// The event.
    pub event: Event,
    /// Its place's name, as the tree writes it.
    pub place: Option<String>,
    /// Its notes' texts, in order.
    pub notes: Vec<String>,
    /// Its citations, in order.
    pub citations: Vec<LocalCitation>,
    /// Its witnesses, in order.
    pub witnesses: Vec<LocalWitness>,
}

/// A related parent other than a godparent (godparents are the birth's
/// `GODF` and `GODM` witnesses): an adoptive, recognising, candidate or
/// foster parent, as the service reads them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalRelatedParent {
    /// The relation, and whether they are its father or its mother.
    pub kind: RelationParentType,
    /// The parent.
    pub parent: GwRef,
}

/// A person with everything of theirs the canonical form reads.
#[derive(Clone, Debug)]
pub struct LocalPerson {
    /// `person.sex`.
    pub sex: LocalSex,
    /// `person.privacy`.
    pub privacy: Privacy,
    /// Every name of the person.
    pub names: Vec<PersonName>,
    /// The person's own events.
    pub events: Vec<LocalEvent>,
    /// The person's own notes' texts, in order.
    pub notes: Vec<String>,
    /// The person's own citations, in order.
    pub citations: Vec<LocalCitation>,
    /// Their related parents but godparents.
    pub related_parents: Vec<LocalRelatedParent>,
}

/// A family with everything of its the canonical form reads.
#[derive(Clone, Debug)]
pub struct LocalFamily {
    /// The husband, or the first partner.
    pub father: Option<GwRef>,
    /// The wife, or the second partner.
    pub mother: Option<GwRef>,
    /// The children, in order.
    pub children: Vec<GwRef>,
    /// The family's events.
    pub events: Vec<LocalEvent>,
    /// The family's notes' texts, in order.
    pub notes: Vec<String>,
    /// The family's own citations, in order.
    pub citations: Vec<LocalCitation>,
}

/// Renders citations as one GeneWeb source string: each source's title,
/// with `, <page>` when the citation has a page, joined by
/// [`CITATION_SEPARATOR`]. An import of a GeneWeb string gives one source
/// titled by the whole string, without a page, which renders back as it
/// came.
pub fn render_citations(citations: &[LocalCitation]) -> Option<String> {
    let parts: Vec<String> = citations
        .iter()
        .filter_map(|citation| {
            let title = clean(Some(&citation.title))?;
            Some(match clean(citation.page.as_deref()) {
                Some(page) => format!("{title}, {page}"),
                None => title,
            })
        })
        .collect();
    clean(Some(&parts.join(CITATION_SEPARATOR)))
}

/// Renders notes as one GeneWeb note, joined by [`NOTE_SEPARATOR`].
pub fn render_notes(notes: &[String]) -> Option<String> {
    let parts: Vec<String> = notes.iter().filter_map(|n| clean(Some(n))).collect();
    clean(Some(&parts.join(NOTE_SEPARATOR)))
}

/// What of a person's events the canonical form reads, and where each
/// comes from.
#[derive(Clone, Debug, Default)]
pub struct PersonEvents {
    /// The individual events in the canonical order, each with the position
    /// in [`LocalPerson::events`] of the event it projects.
    pub events: Vec<(usize, GwEvent)>,
    /// The title facts, with their positions.
    pub titles: Vec<(usize, GwTitle)>,
    /// GeneWeb's occupation string: the occupation facts that are one of
    /// its professions, as an import splits it, with their positions, and
    /// their professions joined back.
    pub occupation: Option<(Vec<usize>, String)>,
    /// The godparents, the birth's `GODF` and `GODM` witnesses.
    pub godparents: Vec<GwRelatedParent>,
    /// Whether an event says the person died.
    pub dead: bool,
}

/// A person's events as the canonical form reads them, each traced back to
/// its OxidGene event: what the service matches the canonical events it
/// writes against.
pub fn person_events(person: &LocalPerson) -> PersonEvents {
    let mut out = PersonEvents::default();
    let mut professions: Vec<(usize, String)> = Vec::new();
    for (position, local) in person.events.iter().enumerate() {
        let event = &local.event;
        match event.event_type {
            EventType::NobilityTitle => out.titles.push((position, title(local))),
            EventType::Occupation if is_occupation_string(local) => {
                professions.push((position, event.description.clone().unwrap_or_default()));
            }
            _ => {
                let mut projected = self::event(local, false);
                if event.event_type == EventType::Birth {
                    take_godparents(&mut projected, local, &mut out.godparents);
                }
                out.dead |= tells_death(&projected.name);
                if !(is_birth_or_death(&projected.name) && is_empty_event(&projected)) {
                    out.events.push((position, projected));
                }
            }
        }
    }
    sort_traced(&mut out.events);
    let texts: Vec<&str> = professions.iter().map(|(_, text)| text.as_str()).collect();
    out.occupation = oxidgene_core::occupation::join(&texts)
        .and_then(|joined| oxidgene_core::occupation::normalized(&joined))
        .map(|text| (professions.iter().map(|(at, _)| *at).collect(), text));
    out
}

/// Sorts traced events as [`Canonical::normalize`] sorts a record's: by
/// type, those of one type in the order they came, witnesses sorted.
fn sort_traced(events: &mut [(usize, GwEvent)]) {
    events.sort_by(|a, b| a.1.name.cmp(&b.1.name));
    for (_, event) in events {
        event.witnesses.sort();
    }
}

/// A family's events in the canonical order, each with the position in
/// [`LocalFamily::events`] of the event it projects.
pub fn family_events(family: &LocalFamily) -> Vec<(usize, GwEvent)> {
    let mut events: Vec<(usize, GwEvent)> = family
        .events
        .iter()
        .enumerate()
        .map(|(position, local)| (position, event(local, true)))
        .collect();
    sort_traced(&mut events);
    events
}

/// A person in the canonical form.
pub fn person(person: &LocalPerson) -> GwPerson {
    let primary = PersonName::primary(&person.names);
    let (surname, first_name) = primary.map_or_else(Default::default, |name| {
        (
            name.full_surname().unwrap_or_default(),
            name.given_names.clone().unwrap_or_default(),
        )
    });
    let traced = person_events(person);
    let mut related_parents: Vec<GwRelatedParent> = person
        .related_parents
        .iter()
        .map(|p| GwRelatedParent {
            kind: p.kind,
            parent: p.parent.clone(),
        })
        .collect();
    related_parents.extend(traced.godparents);
    let events = traced.events.into_iter().map(|(_, event)| event).collect();
    let titles = traced.titles.into_iter().map(|(_, title)| title).collect();
    let occupation = traced.occupation.map(|(_, text)| text);
    let dead = traced.dead;
    let mut record = GwPerson {
        surname: surname.trim().to_owned(),
        first_name: first_name.trim().to_owned(),
        other_names: other_names(&person.names, primary),
        qualifiers: qualifiers(&person.names),
        sex: match person.sex {
            LocalSex::Male => Sex::Male,
            LocalSex::Female => Sex::Female,
            LocalSex::Unknown => Sex::Unknown,
        },
        occupation,
        titles,
        private: person.privacy == Privacy::Private,
        dead,
        notes: render_notes(&person.notes),
        sources: render_citations(&person.citations),
        events,
        related_parents,
    };
    record.normalize();
    record
}

/// Whether an occupation fact is GeneWeb's occupation string, as an import
/// of one makes it: a value, and no date, place, note or citation.
fn is_occupation_string(local: &LocalEvent) -> bool {
    clean(local.event.description.as_deref()).is_some()
        && local.event.date_value.is_none()
        && local.place.is_none()
        && local.notes.is_empty()
        && local.citations.is_empty()
}

/// The birth's `GODF` and `GODM` witnesses, which an import makes of
/// GeneWeb's godparents, moved to the related parents.
fn take_godparents(event: &mut GwEvent, local: &LocalEvent, related: &mut Vec<GwRelatedParent>) {
    for witness in &local.witnesses {
        let relation = witness.relation.as_deref().map(str::trim).unwrap_or("");
        let kind = if relation.eq_ignore_ascii_case("GODF") {
            RelationParentType::RptGodParentFather
        } else if relation.eq_ignore_ascii_case("GODM") {
            RelationParentType::RptGodParentMother
        } else {
            continue;
        };
        related.push(GwRelatedParent {
            kind,
            parent: witness.person.clone(),
        });
        if let Some(at) = event
            .witnesses
            .iter()
            .position(|w| w.person == witness.person)
        {
            event.witnesses.remove(at);
        }
    }
}

/// Every name but the primary one and the bynames, as given names and
/// surname.
fn other_names(names: &[PersonName], primary: Option<&PersonName>) -> Vec<GwName> {
    names
        .iter()
        .filter(|name| primary.is_none_or(|p| p.id != name.id))
        .filter(|name| name.name_type != NameType::Byname)
        .map(|name| GwName {
            given: name.given_names.as_deref().unwrap_or("").trim().to_owned(),
            surname: name.full_surname().unwrap_or_default().trim().to_owned(),
        })
        .filter(|name| !name.given.is_empty() || !name.surname.is_empty())
        .collect()
}

/// Every nickname of the person, the primary name's and the bynames'
/// included.
fn qualifiers(names: &[PersonName]) -> Vec<String> {
    names
        .iter()
        .filter_map(|name| clean(name.nickname.as_deref()))
        .collect()
}

/// A title fact as GeneWeb's title: its value, and the period an import
/// makes of `FROM … TO …`.
fn title(local: &LocalEvent) -> GwTitle {
    let event = &local.event;
    let first = vocabulary::date(&DateColumns {
        calendar: event.calendar,
        qualifier: oxidgene_core::DateQualifier::Exact,
        value: event.date_value.clone(),
        value2: None,
    });
    let second = || {
        vocabulary::date(&DateColumns {
            calendar: event.calendar,
            qualifier: oxidgene_core::DateQualifier::Exact,
            value: event.date_value2.clone(),
            value2: None,
        })
    };
    let (begin, end) = match event.date_qualifier {
        oxidgene_core::DateQualifier::Between => (first, second()),
        oxidgene_core::DateQualifier::Before => (None, first),
        _ => (first, None),
    };
    GwTitle {
        text: clean(event.description.as_deref()).unwrap_or_default(),
        begin,
        end,
    }
}

fn event(local: &LocalEvent, family: bool) -> GwEvent {
    let event = &local.event;
    GwEvent {
        name: vocabulary::event_name(event.event_type, event.description.as_deref(), family),
        date: event_date(event),
        place: clean(local.place.as_deref()),
        note: render_notes(&local.notes),
        source: render_citations(&local.citations),
        witnesses: local
            .witnesses
            .iter()
            .map(|witness| GwWitness {
                kind: vocabulary::witness_type(witness.relation.as_deref()),
                person: witness.person.clone(),
            })
            .collect(),
    }
}

/// An event's date in the canonical form.
pub fn event_date(event: &Event) -> Option<GwDate> {
    vocabulary::date(&DateColumns {
        calendar: event.calendar,
        qualifier: event.date_qualifier,
        value: event.date_value.clone(),
        value2: event.date_value2.clone(),
    })
}

/// A family in the canonical form.
pub fn family(family: &LocalFamily) -> GwFamily {
    let mut record = GwFamily {
        father: family.father.clone(),
        mother: family.mother.clone(),
        children: family.children.clone(),
        events: family.events.iter().map(|e| event(e, true)).collect(),
        notes: render_notes(&family.notes),
        sources: render_citations(&family.citations),
    };
    record.normalize();
    record
}
