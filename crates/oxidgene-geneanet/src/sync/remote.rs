//! Geneanet's records projected onto the canonical form
//! (docs/geneanet-sync.md §7): a [`write::Person`] read with
//! `API_EDIT_PERSON`, a [`write::Family`] read with `API_EDIT_FAMILY`.

use super::canonical::{
    Canonical, GwDate, GwDmy, GwEvent, GwEventName, GwFamily, GwName, GwPerson, GwRef,
    GwRelatedParent, GwTitle, GwWitness, clean, is_birth_or_death, is_empty_event, tells_death,
};
use super::proto::write::{
    self, Access, Calendar, DeathType, FeventName, PeventName, Precision, RelationParentType, Sex,
    WitnessType,
};
use super::request::oc;
use crate::key::RemoteKey;

/// The key of a person read, `None` for one GeneWeb does not name.
pub fn person_key(person: &write::Person) -> Option<RemoteKey> {
    RemoteKey::named(
        &person.lastname,
        &person.firstname,
        oc(person.occ.unwrap_or(0)),
    )
}

/// How a record names another person: by key, else by index.
fn reference(lastname: &str, firstname: &str, occ: Option<i32>, index: i32) -> GwRef {
    RemoteKey::named(lastname, firstname, oc(occ.unwrap_or(0)))
        .map_or_else(|| GwRef::index(index), |key| GwRef::key(&key))
}

pub(crate) fn link_ref(link: &write::PersonLink) -> GwRef {
    reference(&link.lastname, &link.firstname, link.occ, link.index)
}

fn spouse_ref(person: &write::Person) -> GwRef {
    reference(
        &person.lastname,
        &person.firstname,
        person.occ,
        person.index,
    )
}

/// A person read, in the canonical form.
pub fn person(person: &write::Person) -> GwPerson {
    let first_name = person.firstname.trim().to_owned();
    let surname = person.lastname.trim().to_owned();
    let other_names = other_names(person, &first_name, &surname);
    let events: Vec<GwEvent> = person
        .pevents
        .iter()
        .map(pevent)
        .filter(|event| !(is_birth_or_death(&event.name) && is_empty_event(event)))
        .collect();
    let dead = matches!(
        DeathType::try_from(person.death_type),
        Ok(DeathType::Dead | DeathType::DeadYoung | DeathType::DeadDontKnowWhen)
            | Ok(DeathType::OfCourseDead)
    ) || events.iter().any(|event| tells_death(&event.name));
    let mut record = GwPerson {
        surname,
        first_name,
        other_names,
        qualifiers: person
            .qualifiers
            .iter()
            .filter_map(|q| clean(Some(q)))
            .collect(),
        sex: Sex::try_from(person.sex).unwrap_or(Sex::Unknown),
        occupation: person
            .occupation
            .as_deref()
            .and_then(oxidgene_core::occupation::normalized),
        titles: person.titles.iter().map(title).collect(),
        private: person.access == Some(Access::AccessPrivate as i32),
        dead,
        notes: clean(person.notes.as_deref()),
        sources: clean(person.psources.as_deref()),
        events,
        related_parents: person.rparents.iter().filter_map(related_parent).collect(),
    };
    record.normalize();
    record
}

/// GeneWeb's other names as the names an import of them makes.
fn other_names(person: &write::Person, first_name: &str, surname: &str) -> Vec<GwName> {
    let name = |given: &str, surname: &str| GwName {
        given: given.trim().to_owned(),
        surname: surname.trim().to_owned(),
    };
    let public = person.public_name.iter().map(|given| name(given, surname));
    let given = person.firstname_aliases.iter().map(|g| name(g, surname));
    let surnames = person.surname_aliases.iter().map(|s| name(first_name, s));
    let aliases = person.aliases.iter().map(|alias| name(alias, ""));
    public
        .chain(given)
        .chain(surnames)
        .chain(aliases)
        .filter(|n| !n.given.is_empty() || !n.surname.is_empty())
        .collect()
}

pub(crate) fn title(title: &write::Title) -> GwTitle {
    let mut text = title.title.as_deref().unwrap_or_default().trim().to_owned();
    if let Some(fief) = clean(title.fief.as_deref()) {
        text.push_str(", ");
        text.push_str(&fief);
    }
    if let Some(nth) = title.nth.filter(|nth| *nth != 0) {
        text.push_str(&format!(", {nth}"));
    }
    GwTitle {
        text,
        begin: title.date_begin.as_ref().and_then(date),
        end: title.date_end.as_ref().and_then(date),
    }
}

pub(crate) fn related_parent(parent: &write::RelationParent) -> Option<GwRelatedParent> {
    Some(GwRelatedParent {
        kind: RelationParentType::try_from(parent.rpt_type).ok()?,
        parent: link_ref(parent.person.as_ref()?),
    })
}

/// The strings an individual and a family event both carry: place, note
/// and source.
type EventStrings<'a> = [Option<&'a str>; 3];

pub(crate) fn pevent(event: &write::Pevent) -> GwEvent {
    let name = event
        .pevent_type
        .and_then(|kind| PeventName::try_from(kind).ok())
        .map_or_else(|| custom(event.event_perso.as_deref()), GwEventName::Person);
    let strings = [&event.place, &event.note, &event.src].map(Option::as_deref);
    saisie_event(name, event.date.as_ref(), strings, &event.witnesses)
}

pub(crate) fn fevent(event: &write::Fevent) -> GwEvent {
    let name = event
        .fevent_type
        .and_then(|kind| FeventName::try_from(kind).ok())
        .map_or_else(|| custom(event.event_perso.as_deref()), GwEventName::Family);
    let strings = [&event.place, &event.note, &event.src].map(Option::as_deref);
    saisie_event(name, event.date.as_ref(), strings, &event.witnesses)
}

fn saisie_event(
    name: GwEventName,
    at: Option<&write::Date>,
    [place, note, source]: EventStrings<'_>,
    attending: &[write::Witness],
) -> GwEvent {
    GwEvent {
        name,
        date: at.and_then(date),
        place: clean(place),
        note: clean(note),
        source: clean(source),
        witnesses: witnesses(attending),
    }
}

fn custom(name: Option<&str>) -> GwEventName {
    GwEventName::Custom(clean(name).unwrap_or_default())
}

fn witnesses(witnesses: &[write::Witness]) -> Vec<GwWitness> {
    witnesses
        .iter()
        .filter_map(|witness| {
            Some(GwWitness {
                kind: WitnessType::try_from(witness.witness_type).unwrap_or(WitnessType::Witness),
                person: link_ref(witness.person.as_ref()?),
            })
        })
        .collect()
}

/// A saisie date in the canonical form; `None` for a date that says
/// nothing.
pub fn date(date: &write::Date) -> Option<GwDate> {
    if let Some(text) = clean(date.text.as_deref()) {
        return Some(GwDate::Text(text));
    }
    let dmy = to_dmy(date.dmy.as_ref()?);
    if dmy.year == 0 && dmy.month == 0 && dmy.day == 0 {
        return None;
    }
    let precision = date
        .prec
        .and_then(|p| Precision::try_from(p).ok())
        .unwrap_or(Precision::Sure);
    let dmy2 = matches!(precision, Precision::Oryear | Precision::Yearint)
        .then(|| date.dmy2.as_ref().map(to_dmy))
        .flatten();
    Some(GwDate::Dmy {
        calendar: date
            .cal
            .and_then(|c| Calendar::try_from(c).ok())
            .unwrap_or(Calendar::Gregorian),
        precision,
        dmy,
        dmy2,
    })
}

fn to_dmy(dmy: &write::Dmy) -> GwDmy {
    let small = |value: Option<i32>| u8::try_from(value.unwrap_or(0)).unwrap_or(0);
    GwDmy {
        day: small(dmy.day),
        month: small(dmy.month),
        year: dmy.year.unwrap_or(0),
    }
}

/// A family read, in the canonical form.
pub fn family(family: &write::Family) -> GwFamily {
    let mut record = GwFamily {
        father: Some(spouse_ref(&family.father)),
        mother: Some(spouse_ref(&family.mother)),
        children: family.children.iter().map(link_ref).collect(),
        events: family.fevents.iter().map(fevent).collect(),
        notes: clean(family.comment.as_deref()),
        sources: clean(family.fsources.as_deref()),
    };
    record.normalize();
    record
}
