//! Agreed records written back onto the records Geneanet answered
//! (docs/geneanet-sync.md §9.1): the other way from [`super::remote`].
//!
//! A write sends the whole person or family read at the sync's step 2 with
//! the fields the agreed record changed replaced, so that whatever GeneWeb
//! holds that the canonical form does not — an event's reason, a witness's
//! note, a title's name, the plugin's own flags — goes back as it came. A
//! field is replaced only when its canonical value differs from the agreed
//! one; an event or a related parent is kept whole when the agreed record
//! still has it, patched when only its content moved (matched within its
//! type by rank, as the merge matches them, §7.3), and built anew otherwise.
//!
//! Notes go back to GeneWeb's form ([`geneweb_note`]); another person is
//! named through [`Links`], which knows each linked person's index.

use anyhow::{Result, bail};

use super::canonical::{
    GwDate, GwDmy, GwEvent, GwEventName, GwFamily, GwName, GwPerson, GwRef, GwRelatedParent,
    GwTitle, GwWitness, is_birth_or_death, is_empty_event, tells_death,
};
use super::proto::write::{self, Access, CreateOrLink, DeathType, Precision};
use super::remote;

/// Another person as a write names them.
pub trait Links {
    /// The link of the person `reference` names, `None` when Geneanet does
    /// not hold them yet: a write naming them waits for their creation.
    fn link(&self, reference: &GwRef) -> Option<write::PersonLink>;
}

/// A note as OxidGene stores it, in GeneWeb's form: each newline a `<br>`
/// followed by a newline, the entities of the stored HTML kept (§7.5).
pub fn geneweb_note(stored: &str) -> String {
    stored.replace('\n', "<br>\n")
}

/// The person `read` with the fields of `agreed` that differ from it.
///
/// `stored` puts a GeneWeb note in OxidGene's stored form, as the
/// comparison did, so that the fields compare as they were merged.
///
/// # Errors
///
/// When the agreed record names a person [`Links`] does not know.
pub fn person(
    read: &write::Person,
    agreed: &GwPerson,
    links: &impl Links,
    stored: &impl Fn(&str) -> String,
) -> Result<write::Person> {
    let mut current = remote::person(read);
    super::canonical::store_person_notes(&mut current, stored);
    let mut out = read.clone();
    names(&mut out, &current, agreed);
    facts(&mut out, &current, agreed);
    if current.events != agreed.events {
        out.pevents = pevents(&read.pevents, &agreed.events, links, stored)?;
    }
    if current.related_parents != agreed.related_parents {
        out.rparents = related_parents(&read.rparents, &agreed.related_parents, links)?;
    }
    if current.dead != agreed.dead || current.events != agreed.events {
        out.death_type = death_type(read.death_type, agreed) as i32;
    }
    Ok(out)
}

/// The primary name, the other names and the qualifiers.
fn names(out: &mut write::Person, current: &GwPerson, agreed: &GwPerson) {
    if current.surname != agreed.surname {
        out.lastname.clone_from(&agreed.surname);
    }
    if current.first_name != agreed.first_name {
        out.firstname.clone_from(&agreed.first_name);
    }
    if current.other_names != agreed.other_names {
        other_names(out, agreed);
    }
    if current.qualifiers != agreed.qualifiers {
        out.qualifiers.clone_from(&agreed.qualifiers);
    }
}

/// The sex, occupation, titles, privacy, notes and sources.
fn facts(out: &mut write::Person, current: &GwPerson, agreed: &GwPerson) {
    if current.sex != agreed.sex {
        out.sex = agreed.sex as i32;
    }
    if current.occupation != agreed.occupation {
        out.occupation.clone_from(&agreed.occupation);
    }
    if current.titles != agreed.titles {
        out.titles = titles(&out.titles, &agreed.titles);
    }
    if current.private != agreed.private {
        out.access = Some(if agreed.private {
            Access::AccessPrivate
        } else {
            Access::AccessIftitles
        } as i32);
    }
    if current.notes != agreed.notes {
        out.notes = agreed.notes.as_deref().map(geneweb_note);
    }
    if current.sources != agreed.sources {
        out.psources.clone_from(&agreed.sources);
    }
}

/// The family `read` with the fields of `agreed` that differ from it. Its
/// spouses go back as they were read, each with their `digest`, which is
/// how Geneanet refuses a family whose spouse changed in between (§6.4).
///
/// # Errors
///
/// When the agreed family has other spouses than the one read — a change
/// no write of the family alone makes — or names a person [`Links`] does
/// not know.
pub fn family(
    read: &write::Family,
    agreed: &GwFamily,
    links: &impl Links,
    stored: &impl Fn(&str) -> String,
) -> Result<write::Family> {
    let mut current = remote::family(read);
    super::canonical::store_family_notes(&mut current, stored);
    if current.father != agreed.father || current.mother != agreed.mother {
        bail!("a family's spouses changed: no write of the family alone makes that change");
    }
    let mut out = read.clone();
    if current.children != agreed.children {
        out.children = agreed
            .children
            .iter()
            .map(|child| {
                read.children
                    .iter()
                    .find(|link| remote::link_ref(link) == *child)
                    .cloned()
                    .map_or_else(|| linked(links, child), Ok)
            })
            .collect::<Result<_>>()?;
    }
    if current.events != agreed.events {
        out.fevents = fevents(&read.fevents, &agreed.events, links, stored)?;
    }
    if current.notes != agreed.notes {
        out.comment = agreed.notes.as_deref().map(geneweb_note);
    }
    if current.sources != agreed.sources {
        out.fsources.clone_from(&agreed.sources);
    }
    Ok(out)
}

fn linked(links: &impl Links, reference: &GwRef) -> Result<write::PersonLink> {
    let Some(mut link) = links.link(reference) else {
        bail!("a person the record names is not on Geneanet yet");
    };
    link.create_link = CreateOrLink::Link as i32;
    Ok(link)
}

/// GeneWeb's other names from the agreed ones: an alias for a whole name
/// (no surname), the public name or a first-name alias for one of the
/// person's surname, a surname alias for one of the person's first name.
/// A name of another first name and another surname has no GeneWeb field
/// but the alias, which holds it whole.
fn other_names(out: &mut write::Person, agreed: &GwPerson) {
    let public = out.public_name.take();
    out.firstname_aliases.clear();
    out.surname_aliases.clear();
    out.aliases.clear();
    for GwName { given, surname } in &agreed.other_names {
        if surname.is_empty() {
            out.aliases.push(given.clone());
        } else if *surname == agreed.surname {
            if public.as_deref() == Some(given.as_str()) && out.public_name.is_none() {
                out.public_name = Some(given.clone());
            } else {
                out.firstname_aliases.push(given.clone());
            }
        } else if *given == agreed.first_name {
            out.surname_aliases.push(surname.clone());
        } else {
            out.aliases.push(format!("{given} {surname}"));
        }
    }
}

fn titles(read: &[write::Title], agreed: &[GwTitle]) -> Vec<write::Title> {
    agreed
        .iter()
        .map(|title| {
            read.iter()
                .find(|kept| remote::title(kept) == *title)
                .cloned()
                .unwrap_or_else(|| write::Title {
                    name: None,
                    title: Some(title.text.clone()),
                    fief: None,
                    date_begin: title.begin.as_ref().map(date),
                    date_end: title.end.as_ref().map(date),
                    nth: None,
                })
        })
        .collect()
}

fn related_parents(
    read: &[write::RelationParent],
    agreed: &[GwRelatedParent],
    links: &impl Links,
) -> Result<Vec<write::RelationParent>> {
    agreed
        .iter()
        .map(|parent| {
            if let Some(kept) = read
                .iter()
                .find(|kept| remote::related_parent(kept).as_ref() == Some(parent))
            {
                return Ok(kept.clone());
            }
            Ok(write::RelationParent {
                rpt_type: parent.kind as i32,
                person: Some(linked(links, &parent.parent)?),
                source: None,
            })
        })
        .collect()
}

/// A death type that says what the agreed record says: a person known dead
/// whose type said alive or unknown is dead at an unknown date, and one no
/// longer known dead whose type said dead is of unknown death; any other
/// type is kept, with its nuance (dead young, of course dead).
fn death_type(read: i32, agreed: &GwPerson) -> DeathType {
    let read = DeathType::try_from(read).unwrap_or(DeathType::DontKnowIfDead);
    let says_dead = matches!(
        read,
        DeathType::Dead
            | DeathType::DeadYoung
            | DeathType::DeadDontKnowWhen
            | DeathType::OfCourseDead
    );
    let dated = agreed.events.iter().any(|event| tells_death(&event.name));
    match (agreed.dead, says_dead) {
        (true, false) if dated => DeathType::Dead,
        (true, false) => DeathType::DeadDontKnowWhen,
        (false, true) => DeathType::DontKnowIfDead,
        _ => read,
    }
}

/// One saisie event of either kind, as [`events`] patches it.
trait SaisieEvent: Clone {
    /// Whether an event of this name is of this kind: a person's, or a
    /// family's, or custom.
    fn holds(name: &GwEventName) -> bool;
    fn canonical(&self) -> GwEvent;
    fn build(event: &GwEvent, witnesses: Vec<write::Witness>) -> Self;
    fn witnesses(&self) -> &[write::Witness];
    /// The event with `event`'s content, its own GeneWeb-only parts (the
    /// reason, the witnesses' notes) kept.
    fn patch(&self, event: &GwEvent, witnesses: Vec<write::Witness>) -> Self;
}

impl SaisieEvent for write::Pevent {
    fn holds(name: &GwEventName) -> bool {
        !matches!(name, GwEventName::Family(_))
    }

    fn canonical(&self) -> GwEvent {
        remote::pevent(self)
    }

    fn build(event: &GwEvent, witnesses: Vec<write::Witness>) -> Self {
        let (pevent_type, event_perso) = match &event.name {
            GwEventName::Person(name) => (Some(*name as i32), None),
            GwEventName::Family(_) | GwEventName::Custom(_) => (None, custom(&event.name)),
        };
        Self {
            pevent_type,
            date: event.date.as_ref().map(date),
            place: event.place.clone(),
            reason: None,
            note: event.note.as_deref().map(geneweb_note),
            src: event.source.clone(),
            witnesses,
            event_perso,
        }
    }

    fn witnesses(&self) -> &[write::Witness] {
        &self.witnesses
    }

    fn patch(&self, event: &GwEvent, witnesses: Vec<write::Witness>) -> Self {
        Self {
            reason: self.reason.clone(),
            ..Self::build(event, witnesses)
        }
    }
}

impl SaisieEvent for write::Fevent {
    fn holds(name: &GwEventName) -> bool {
        !matches!(name, GwEventName::Person(_))
    }

    fn canonical(&self) -> GwEvent {
        remote::fevent(self)
    }

    fn build(event: &GwEvent, witnesses: Vec<write::Witness>) -> Self {
        let (fevent_type, event_perso) = match &event.name {
            GwEventName::Family(name) => (Some(*name as i32), None),
            GwEventName::Person(_) | GwEventName::Custom(_) => (None, custom(&event.name)),
        };
        Self {
            fevent_type,
            date: event.date.as_ref().map(date),
            place: event.place.clone(),
            reason: None,
            note: event.note.as_deref().map(geneweb_note),
            src: event.source.clone(),
            witnesses,
            event_perso,
        }
    }

    fn witnesses(&self) -> &[write::Witness] {
        &self.witnesses
    }

    fn patch(&self, event: &GwEvent, witnesses: Vec<write::Witness>) -> Self {
        Self {
            reason: self.reason.clone(),
            ..Self::build(event, witnesses)
        }
    }
}

/// A custom event's name; [`events`] refuses an event of the other kind
/// before any is built.
fn custom(name: &GwEventName) -> Option<String> {
    match name {
        GwEventName::Custom(name) => Some(name.clone()),
        GwEventName::Person(_) | GwEventName::Family(_) => None,
    }
}

fn pevents(
    read: &[write::Pevent],
    agreed: &[GwEvent],
    links: &impl Links,
    stored: &impl Fn(&str) -> String,
) -> Result<Vec<write::Pevent>> {
    let mut out = events(read, agreed, links, stored)?;
    // The empty birth and death the plugin adds, which the canonical form
    // leaves out, go back when the agreed record has none of their type.
    for invented in read.iter().filter(|event| {
        let canonical = event.canonical();
        is_birth_or_death(&canonical.name) && is_empty_event(&canonical)
    }) {
        let name = invented.canonical().name;
        if !agreed.iter().any(|event| event.name == name) {
            out.push(invented.clone());
        }
    }
    Ok(out)
}

fn fevents(
    read: &[write::Fevent],
    agreed: &[GwEvent],
    links: &impl Links,
    stored: &impl Fn(&str) -> String,
) -> Result<Vec<write::Fevent>> {
    events(read, agreed, links, stored)
}

/// The agreed events over the ones read: an event read whose content is an
/// agreed one's is kept whole; the agreed events left are patched onto the
/// read ones left of their type, in rank order, and built anew past them.
fn events<E: SaisieEvent>(
    read: &[E],
    agreed: &[GwEvent],
    links: &impl Links,
    stored: &impl Fn(&str) -> String,
) -> Result<Vec<E>> {
    if agreed.iter().any(|event| !E::holds(&event.name)) {
        bail!("an event of a family on a person, or of a person on a family");
    }
    let canonical: Vec<GwEvent> = read
        .iter()
        .map(|event| {
            let mut event = event.canonical();
            event.note = super::canonical::clean(event.note.map(|note| stored(&note)).as_deref());
            event
        })
        .collect();
    let mut used = vec![false; read.len()];
    let mut out: Vec<Option<E>> = vec![None; agreed.len()];
    for (slot, event) in agreed.iter().enumerate() {
        if let Some(at) = (0..read.len()).find(|&at| !used[at] && canonical[at] == *event) {
            used[at] = true;
            out[slot] = Some(read[at].clone());
        }
    }
    for (slot, event) in agreed.iter().enumerate() {
        if out[slot].is_some() {
            continue;
        }
        let same_type = (0..read.len()).find(|&at| {
            !used[at] && canonical[at].name == event.name && !is_empty_event(&canonical[at])
        });
        let witnesses = |kept: &[write::Witness]| witnesses(kept, &event.witnesses, links);
        out[slot] = Some(match same_type {
            Some(at) => {
                used[at] = true;
                read[at].patch(event, witnesses(read[at].witnesses())?)
            }
            None => E::build(event, witnesses(&[])?),
        });
    }
    Ok(out.into_iter().flatten().collect())
}

fn witnesses(
    read: &[write::Witness],
    agreed: &[GwWitness],
    links: &impl Links,
) -> Result<Vec<write::Witness>> {
    agreed
        .iter()
        .map(|witness| {
            let kept = read.iter().find(|kept| {
                kept.person.as_ref().map(remote::link_ref).as_ref() == Some(&witness.person)
            });
            Ok(write::Witness {
                witness_type: witness.kind as i32,
                person: Some(match kept.and_then(|kept| kept.person.clone()) {
                    Some(person) => person,
                    None => linked(links, &witness.person)?,
                }),
                witness_note: kept.and_then(|kept| kept.witness_note.clone()),
            })
        })
        .collect()
}

/// A canonical date as the saisie messages write one.
pub fn date(date: &GwDate) -> write::Date {
    match date {
        GwDate::Text(text) => write::Date {
            cal: None,
            prec: None,
            dmy: None,
            dmy2: None,
            text: Some(text.clone()),
        },
        GwDate::Dmy {
            calendar,
            precision,
            dmy,
            dmy2,
        } => write::Date {
            cal: Some(*calendar as i32),
            prec: Some(*precision as i32),
            dmy: Some(to_dmy(*dmy)),
            dmy2: matches!(precision, Precision::Oryear | Precision::Yearint)
                .then(|| dmy2.map(to_dmy))
                .flatten(),
            text: None,
        },
    }
}

/// Day, month and year as the website writes them: an unknown part left
/// out rather than 0.
fn to_dmy(dmy: GwDmy) -> write::Dmy {
    let known = |part: u8| (part != 0).then(|| i32::from(part));
    write::Dmy {
        day: known(dmy.day),
        month: known(dmy.month),
        year: (dmy.year != 0).then_some(dmy.year),
        delta: None,
    }
}
