//! Fictitious records of the synchronisation's tests, built with the
//! derived messages and OxidGene's own types: nothing here comes from a
//! real tree or a capture.

use chrono::Utc;
use oxidgene_core::enums::{Calendar, DateQualifier, EventType, NameType, Privacy, Sex};
use oxidgene_core::types::{Event, PersonName};
use oxidgene_geneanet::sync::canonical::GwRef;
use oxidgene_geneanet::sync::local::{LocalCitation, LocalEvent, LocalPerson, LocalWitness};
use oxidgene_geneanet::sync::proto::write;
use uuid::Uuid;

/// A saisie date: day, month, year of a precision, Gregorian.
pub fn date(day: i32, month: i32, year: i32, prec: write::Precision) -> write::Date {
    write::Date {
        cal: None,
        prec: Some(prec as i32),
        dmy: Some(write::Dmy {
            day: Some(day),
            month: Some(month),
            year: Some(year),
            delta: Some(0),
        }),
        dmy2: None,
        text: None,
    }
}

/// A person link, as witnesses and children are named.
pub fn link(index: i32, lastname: &str, firstname: &str, occ: Option<i32>) -> write::PersonLink {
    write::PersonLink {
        create_link: write::CreateOrLink::Link as i32,
        index,
        sex: write::Sex::Unknown as i32,
        lastname: lastname.to_owned(),
        firstname: firstname.to_owned(),
        occ,
        dates: None,
    }
}

/// An individual event of a type.
pub fn pevent(kind: write::PeventName) -> write::Pevent {
    write::Pevent {
        pevent_type: Some(kind as i32),
        date: None,
        place: None,
        reason: None,
        note: None,
        src: None,
        witnesses: Vec::new(),
        event_perso: None,
    }
}

/// `BRANCH_A Person_a`, born on 3 March 1850 in Town A with one witness,
/// baptised, dead, a carpenter, with a qualifier, a first-name alias and a
/// godfather — as `API_EDIT_PERSON` would answer, with the empty death the
/// plugin adds when none is recorded left out here.
pub fn remote_person() -> write::Person {
    let mut birth = pevent(write::PeventName::EpersBirth);
    birth.date = Some(date(3, 3, 1850, write::Precision::Sure));
    birth.place = Some("Town A, Region A".to_owned());
    birth.src = Some("Register A, folio 12".to_owned());
    birth.witnesses.push(write::Witness {
        witness_type: write::WitnessType::Witness as i32,
        person: Some(link(12, "BRANCH_C", "Witness_a", None)),
        witness_note: Some("neighbour".to_owned()),
    });
    let mut baptism = pevent(write::PeventName::EpersBaptism);
    baptism.date = Some(date(4, 3, 1850, write::Precision::About));
    let mut burial = pevent(write::PeventName::EpersBurial);
    burial.date = Some(date(0, 0, 1920, write::Precision::Before));
    write::Person {
        digest: "0123456789abcdef0123456789abcdef".to_owned(),
        create_link: write::CreateOrLink::Link as i32,
        index: 7,
        sex: write::Sex::Male as i32,
        lastname: "BRANCH_A".to_owned(),
        firstname: "Person_a".to_owned(),
        occ: None,
        public_name: None,
        aliases: Vec::new(),
        qualifiers: vec!["the elder".to_owned()],
        firstname_aliases: vec!["Person_b".to_owned()],
        surname_aliases: Vec::new(),
        image: None,
        death_type: write::DeathType::DeadDontKnowWhen as i32,
        occupation: Some("Carpenter".to_owned()),
        psources: Some("Census A".to_owned()),
        notes: Some("A first note.\r\n\r\nA second note.".to_owned()),
        titles: Vec::new(),
        pevents: vec![
            birth,
            baptism,
            burial,
            pevent(write::PeventName::EpersDeath),
        ],
        related: Vec::new(),
        rparents: vec![write::RelationParent {
            rpt_type: write::RelationParentType::RptGodParentFather as i32,
            person: Some(link(13, "BRANCH_D", "Godfather_a", None)),
            source: None,
        }],
        access: Some(write::Access::AccessIftitles as i32),
        parents: Some(3),
        families: vec![5],
        is_contemporary: false,
        name_is_hidden: false,
        name_is_restricted: false,
        father: None,
        mother: None,
    }
}

/// A name of a person.
pub fn name(
    kind: NameType,
    given: Option<&str>,
    surname: Option<&str>,
    primary: bool,
) -> PersonName {
    PersonName {
        id: Uuid::now_v7(),
        person_id: Uuid::nil(),
        name_type: kind,
        given_names: given.map(str::to_owned),
        surname: surname.map(str::to_owned),
        surname_prefix: None,
        prefix: None,
        suffix: None,
        nickname: None,
        is_primary: primary,
        sort_order: 0,
        created_at: Utc::now(),
        updated_at: Utc::now(),
    }
}

/// An OxidGene event of a type with a date.
pub fn event(kind: EventType, value: Option<&str>, qualifier: DateQualifier) -> Event {
    Event {
        id: Uuid::now_v7(),
        tree_id: Uuid::nil(),
        event_type: kind,
        date_value: value.map(str::to_owned),
        date_sort: None,
        date_qualifier: qualifier,
        date_value2: None,
        calendar: Calendar::Gregorian,
        cause: None,
        age: None,
        agency: None,
        spouse_ages: Vec::new(),
        place_id: None,
        person_id: None,
        family_id: None,
        related_family_id: None,
        description: None,
        classification: None,
        tags: Vec::new(),
        created_at: Utc::now(),
        updated_at: Utc::now(),
    }
}

/// An event with nothing linked to it.
pub fn bare(event: Event) -> LocalEvent {
    LocalEvent {
        event,
        place: None,
        notes: Vec::new(),
        citations: Vec::new(),
        witnesses: Vec::new(),
    }
}

/// A citation of a source titled by a whole GeneWeb source string.
pub fn citation(title: &str) -> LocalCitation {
    LocalCitation {
        title: title.to_owned(),
        page: None,
    }
}

/// [`remote_person`] as an import of the tree's `.gw` export makes it in
/// OxidGene.
pub fn local_person() -> LocalPerson {
    let mut primary = name(NameType::Birth, Some("Person_a"), Some("BRANCH_A"), true);
    primary.nickname = Some("the elder".to_owned());
    let alias = name(
        NameType::AlsoKnownAs,
        Some("Person_b"),
        Some("BRANCH_A"),
        false,
    );

    let mut birth = bare(event(
        EventType::Birth,
        Some("3 MAR 1850"),
        DateQualifier::Exact,
    ));
    birth.place = Some("Town A, Region A".to_owned());
    birth.citations.push(citation("Register A, folio 12"));
    birth.witnesses = vec![
        LocalWitness {
            person: GwRef("branch c|witness a|".to_owned()),
            relation: Some("Witness".to_owned()),
        },
        LocalWitness {
            person: GwRef("branch d|godfather a|".to_owned()),
            relation: Some("GODF".to_owned()),
        },
    ];
    let baptism = bare(event(
        EventType::Baptism,
        Some("4 MAR 1850"),
        DateQualifier::About,
    ));
    let burial = bare(event(
        EventType::Burial,
        Some("1920"),
        DateQualifier::Before,
    ));
    let death = bare(event(EventType::Death, None, DateQualifier::Exact));
    let mut occupation = bare(event(EventType::Occupation, None, DateQualifier::Exact));
    occupation.event.description = Some("Carpenter".to_owned());

    LocalPerson {
        sex: Sex::Male,
        privacy: Privacy::Default,
        names: vec![primary, alias],
        events: vec![birth, baptism, burial, death, occupation],
        notes: vec!["A first note.".to_owned(), "A second note.".to_owned()],
        citations: vec![citation("Census A")],
        related_parents: Vec::new(),
    }
}
