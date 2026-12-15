//! The canonical form, projected from both sides (docs/geneanet-sync.md §7).

use oxidgene_core::enums::{
    Calendar as LocalCalendar, DateQualifier, EventType, NameType, Privacy,
};
use oxidgene_geneanet::sync::canonical::{
    self, FORMAT_VERSION, GwDate, GwDmy, GwEventName, GwFamily, GwName, GwPerson, GwRef,
};
use oxidgene_geneanet::sync::local::{self, LocalCitation, LocalFamily, LocalRelatedParent};
use oxidgene_geneanet::sync::proto::write::{
    self, Calendar, FeventName, PeventName, Precision, RelationParentType, WitnessType,
};
use oxidgene_geneanet::sync::vocabulary::{self, DateColumns};
use oxidgene_geneanet::sync::{remote, request};

use crate::sync_fixtures::{
    bare, citation, date, event, link, local_person, name, pevent, remote_person,
};

#[test]
fn a_remote_person_projects_what_both_models_hold() {
    let person = remote::person(&remote_person());
    assert_eq!(
        (person.surname.as_str(), person.first_name.as_str()),
        ("BRANCH_A", "Person_a")
    );
    assert_eq!(
        person.other_names,
        [GwName {
            given: "Person_b".to_owned(),
            surname: "BRANCH_A".to_owned()
        }]
    );
    assert_eq!(person.qualifiers, ["the elder"]);
    assert_eq!(person.occupation.as_deref(), Some("Carpenter"));
    assert!(person.dead);
    assert!(!person.private);
    assert_eq!(
        person.notes.as_deref(),
        Some("A first note.\n\nA second note.")
    );
    // The empty death the plugin adds is left out; the burial stays.
    let names: Vec<&GwEventName> = person.events.iter().map(|e| &e.name).collect();
    assert_eq!(
        names,
        [
            &GwEventName::Person(PeventName::EpersBirth),
            &GwEventName::Person(PeventName::EpersBaptism),
            &GwEventName::Person(PeventName::EpersBurial),
        ]
    );
    let birth = &person.events[0];
    assert_eq!(birth.witnesses.len(), 1);
    assert_eq!(
        birth.witnesses[0].person,
        GwRef("branch c|witness a|".to_owned())
    );
    assert_eq!(
        person.related_parents[0].parent,
        GwRef("branch d|godfather a|".to_owned())
    );
    assert_eq!(
        remote::person_key(&remote_person()).unwrap().to_string(),
        "branch a|person a|"
    );
}

#[test]
fn an_imported_person_projects_onto_the_remote_record() {
    // What an import of the tree's `.gw` export makes of the person reads
    // as the person Geneanet answers: the first sync finds nothing to do.
    assert_eq!(
        local::person(&local_person()),
        remote::person(&remote_person())
    );
}

#[test]
fn a_person_survives_the_base_json() {
    let person = remote::person(&remote_person());
    let json = canonical::to_json(&person);
    assert!(json.contains("\"EPERS_BIRTH\""), "{json}");
    let back: GwPerson = canonical::from_json(&json, FORMAT_VERSION).unwrap();
    assert_eq!(back, person);
    assert!(canonical::from_json::<GwPerson>(&json, FORMAT_VERSION + 1).is_err());
}

#[test]
fn every_kind_of_other_name_reads_alike_on_both_sides() {
    let mut message = remote_person();
    message.public_name = Some("Public_a".to_owned());
    message.surname_aliases = vec!["BRANCH_E".to_owned()];
    message.aliases = vec!["Whole alias".to_owned()];
    message.qualifiers = vec!["the elder".to_owned(), "the tall".to_owned()];

    let mut person = local_person();
    let mut byname = name(NameType::Byname, None, None, false);
    byname.nickname = Some("the tall".to_owned());
    person.names.extend([
        name(
            NameType::AlsoKnownAs,
            Some("Public_a"),
            Some("BRANCH_A"),
            false,
        ),
        name(
            NameType::AlsoKnownAs,
            Some("Person_a"),
            Some("BRANCH_E"),
            false,
        ),
        name(NameType::AlsoKnownAs, Some("Whole alias"), None, false),
        byname,
    ]);
    assert_eq!(local::person(&person), remote::person(&message));
}

#[test]
fn privacy_reads_only_as_private_or_not() {
    let mut message = remote_person();
    message.access = Some(write::Access::AccessPublic as i32);
    assert!(!remote::person(&message).private);
    message.access = Some(write::Access::AccessPrivate as i32);
    assert!(remote::person(&message).private);

    let mut person = local_person();
    person.privacy = Privacy::Public;
    assert!(!local::person(&person).private);
    person.privacy = Privacy::Private;
    assert!(local::person(&person).private);
}

#[test]
fn a_person_not_known_dead_has_no_invented_death() {
    let mut message = remote_person();
    message.death_type = write::DeathType::DontKnowIfDead as i32;
    message.pevents = vec![
        pevent(PeventName::EpersBirth),
        pevent(PeventName::EpersDeath),
    ];
    let person = remote::person(&message);
    assert!(!person.dead);
    assert!(person.events.is_empty());
}

#[test]
fn titles_read_as_gwb2ged_writes_them() {
    let mut message = remote_person();
    message.titles = vec![write::Title {
        name: Some("Holder name".to_owned()),
        title: Some("Count".to_owned()),
        fief: Some("Fief A".to_owned()),
        date_begin: Some(date(0, 0, 1800, Precision::Sure)),
        date_end: Some(date(0, 0, 1820, Precision::Sure)),
        nth: Some(2),
    }];
    let mut person = local_person();
    let mut fact = event(
        EventType::NobilityTitle,
        Some("1800"),
        DateQualifier::Between,
    );
    fact.date_value2 = Some("1820".to_owned());
    fact.description = Some("Count, Fief A, 2".to_owned());
    person.events.push(bare(fact));
    let remote = remote::person(&message);
    assert_eq!(remote.titles[0].text, "Count, Fief A, 2");
    assert_eq!(local::person(&person), remote);
}

#[test]
fn several_citations_and_notes_render_as_one_string() {
    let citations = [
        citation("Register A"),
        LocalCitation {
            title: "Register B".to_owned(),
            page: Some("folio 3".to_owned()),
        },
        citation("  "),
    ];
    assert_eq!(
        local::render_citations(&citations).as_deref(),
        Some("Register A; Register B, folio 3")
    );
    assert_eq!(local::render_citations(&[]), None);
    assert_eq!(
        local::render_notes(&[
            "One.".to_owned(),
            " ".to_owned(),
            "Two.\r\nLine.".to_owned()
        ])
        .as_deref(),
        Some("One.\n\nTwo.\nLine.")
    );
}

#[test]
fn adoptive_parents_come_from_the_service() {
    let mut person = local_person();
    person.related_parents.push(LocalRelatedParent {
        kind: RelationParentType::RptAdoptionMother,
        parent: GwRef("branch f|mother a|".to_owned()),
    });
    let mut message = remote_person();
    message.rparents.push(write::RelationParent {
        rpt_type: RelationParentType::RptAdoptionMother as i32,
        person: Some(link(14, "BRANCH_F", "Mother_a", None)),
        source: Some("not compared".to_owned()),
    });
    assert_eq!(local::person(&person), remote::person(&message));
}

/// A date's columns.
fn columns(
    calendar: LocalCalendar,
    qualifier: DateQualifier,
    value: &str,
    value2: Option<&str>,
) -> DateColumns {
    DateColumns {
        calendar,
        qualifier,
        value: Some(value.to_owned()),
        value2: value2.map(str::to_owned),
    }
}

fn dmy(day: u8, month: u8, year: i32) -> GwDmy {
    GwDmy { day, month, year }
}

#[test]
fn dates_of_every_calendar_and_precision_go_both_ways() {
    let cases = [
        (
            columns(
                LocalCalendar::Gregorian,
                DateQualifier::Exact,
                "7 SEP 1830",
                None,
            ),
            Calendar::Gregorian,
            Precision::Sure,
            dmy(7, 9, 1830),
            None,
        ),
        (
            columns(
                LocalCalendar::Julian,
                DateQualifier::About,
                "FEB 1700",
                None,
            ),
            Calendar::Julian,
            Precision::About,
            dmy(0, 2, 1700),
            None,
        ),
        (
            columns(
                LocalCalendar::FrenchRepublican,
                DateQualifier::Perhaps,
                "3 BRUM 12",
                None,
            ),
            Calendar::French,
            Precision::Maybe,
            dmy(3, 2, 12),
            None,
        ),
        (
            columns(
                LocalCalendar::Hebrew,
                DateQualifier::Before,
                "ELL 5600",
                None,
            ),
            Calendar::Hebrew,
            Precision::Before,
            dmy(0, 13, 5600),
            None,
        ),
        (
            columns(
                LocalCalendar::Gregorian,
                DateQualifier::After,
                "44 B.C.",
                None,
            ),
            Calendar::Gregorian,
            Precision::After,
            dmy(0, 0, -44),
            None,
        ),
        (
            columns(
                LocalCalendar::Gregorian,
                DateQualifier::Or,
                "1850",
                Some("1851"),
            ),
            Calendar::Gregorian,
            Precision::Oryear,
            dmy(0, 0, 1850),
            Some(dmy(0, 0, 1851)),
        ),
        (
            columns(
                LocalCalendar::Gregorian,
                DateQualifier::Between,
                "1 JAN 1850",
                Some("31 DEC 1855"),
            ),
            Calendar::Gregorian,
            Precision::Yearint,
            dmy(1, 1, 1850),
            Some(dmy(31, 12, 1855)),
        ),
    ];
    for (local, calendar, precision, first, second) in cases {
        let expected = GwDate::Dmy {
            calendar,
            precision,
            dmy: first,
            dmy2: second,
        };
        assert_eq!(
            vocabulary::date(&local),
            Some(expected.clone()),
            "{local:?}"
        );
        assert_eq!(vocabulary::date_columns(&expected), Some(local));
    }
}

#[test]
fn dates_geneweb_has_no_word_for() {
    // Calculated and estimated read as about; an age has no date.
    for qualifier in [DateQualifier::Calculated, DateQualifier::Estimated] {
        let date = vocabulary::date(&columns(LocalCalendar::Gregorian, qualifier, "1850", None));
        assert!(matches!(
            date,
            Some(GwDate::Dmy {
                precision: Precision::About,
                ..
            })
        ));
    }
    assert_eq!(
        vocabulary::date(&columns(
            LocalCalendar::Gregorian,
            DateQualifier::FromAge,
            "1850",
            None
        )),
        None
    );
    // A date in words keeps its words, without GEDCOM's parentheses.
    let phrase = columns(
        LocalCalendar::Gregorian,
        DateQualifier::Exact,
        "(about Saint John's day)",
        None,
    );
    let text = GwDate::Text("about Saint John's day".to_owned());
    assert_eq!(vocabulary::date(&phrase), Some(text.clone()));
    assert_eq!(vocabulary::date_columns(&text), Some(phrase));
    // OxidGene has no Islamic calendar.
    let islamic = GwDate::Dmy {
        calendar: Calendar::Islamic,
        precision: Precision::Sure,
        dmy: dmy(1, 1, 1300),
        dmy2: None,
    };
    assert_eq!(vocabulary::date_columns(&islamic), None);
}

#[test]
fn remote_dates_read_their_calendar_text_and_second_date() {
    let mut french = date(3, 2, 12, Precision::Yearint);
    french.cal = Some(Calendar::French as i32);
    french.dmy2 = Some(write::Dmy {
        day: Some(0),
        month: Some(0),
        year: Some(13),
        delta: Some(0),
    });
    assert_eq!(
        remote::date(&french),
        Some(GwDate::Dmy {
            calendar: Calendar::French,
            precision: Precision::Yearint,
            dmy: dmy(3, 2, 12),
            dmy2: Some(dmy(0, 0, 13)),
        })
    );
    // A second date is read only for `or` and `between`.
    let mut sure = date(1, 1, 1900, Precision::Sure);
    sure.dmy2 = french.dmy2.clone();
    assert!(matches!(
        remote::date(&sure),
        Some(GwDate::Dmy { dmy2: None, .. })
    ));
    let text = write::Date {
        text: Some(" in the spring ".to_owned()),
        ..write::Date::default()
    };
    assert_eq!(
        remote::date(&text),
        Some(GwDate::Text("in the spring".to_owned()))
    );
    assert_eq!(remote::date(&date(0, 0, 0, Precision::Sure)), None);
}

/// Every OxidGene event type.
const EVENT_TYPES: &[EventType] = &[
    EventType::Birth,
    EventType::Death,
    EventType::Baptism,
    EventType::Confirmation,
    EventType::FirstCommunion,
    EventType::BarBatMitzvah,
    EventType::BasMitzvah,
    EventType::MilitaryService,
    EventType::Burial,
    EventType::Cremation,
    EventType::Graduation,
    EventType::Immigration,
    EventType::Emigration,
    EventType::Naturalization,
    EventType::Census,
    EventType::Occupation,
    EventType::Residence,
    EventType::Retirement,
    EventType::Will,
    EventType::Probate,
    EventType::Adoption,
    EventType::CasteName,
    EventType::PhysicalDescription,
    EventType::Education,
    EventType::NationalId,
    EventType::NationalOrigin,
    EventType::ChildrenCount,
    EventType::MarriagesCount,
    EventType::Property,
    EventType::Religion,
    EventType::SocialSecurityNumber,
    EventType::NobilityTitle,
    EventType::Fact,
    EventType::Marriage,
    EventType::Divorce,
    EventType::Annulment,
    EventType::Engagement,
    EventType::MarriageBann,
    EventType::MarriageContract,
    EventType::MarriageLicense,
    EventType::MarriageSettlement,
    EventType::CivilUnion,
    EventType::Separation,
    EventType::DivorceFiled,
    EventType::Blessing,
    EventType::Ordination,
    EventType::Christening,
    EventType::AdultChristening,
    EventType::Accomplishment,
    EventType::Acquisition,
    EventType::Membership,
    EventType::ChangeName,
    EventType::Circumcision,
    EventType::Award,
    EventType::MilitaryDischarge,
    EventType::Degree,
    EventType::Distinction,
    EventType::Election,
    EventType::Excommunication,
    EventType::Funeral,
    EventType::Hospitalization,
    EventType::Illness,
    EventType::PassengerList,
    EventType::MilitaryDistinction,
    EventType::MilitaryPromotion,
    EventType::MilitaryMobilization,
    EventType::PropertySale,
    EventType::Endowment,
    EventType::LdsDotation,
    EventType::SealingChild,
    EventType::SealingSpouse,
    EventType::SealingParent,
    EventType::FamilyLinkLds,
    EventType::NoMarriage,
    EventType::NoMention,
    EventType::LdsBaptism,
    EventType::LdsConfirmation,
    EventType::LdsInitiatory,
];

#[test]
fn every_event_type_comes_back_as_the_type_it_left() {
    for &kind in EVENT_TYPES {
        for family in [false, true] {
            let name = vocabulary::event_name(kind, None, family);
            assert_eq!(
                vocabulary::event_type(&name),
                (kind, None),
                "{kind:?} on {family}"
            );
        }
    }
    // An `Other` event travels under its description and keeps it.
    let other = vocabulary::event_name(EventType::Other, Some("Apprenticeship"), false);
    assert_eq!(other, GwEventName::Custom("Apprenticeship".to_owned()));
    assert_eq!(
        vocabulary::event_type(&other),
        (EventType::Other, Some("Apprenticeship".to_owned()))
    );
    // GeneWeb's types map one to one where both models have one.
    assert_eq!(
        vocabulary::event_name(EventType::CivilUnion, None, true),
        GwEventName::Family(FeventName::EfamPacs)
    );
    assert_eq!(
        vocabulary::event_name(EventType::Census, None, false),
        GwEventName::Person(PeventName::EpersRecensement)
    );
}

#[test]
fn witness_parts_read_from_the_relations_an_import_writes() {
    let cases = [
        (None, WitnessType::Witness),
        (Some("Witness"), WitnessType::Witness),
        (Some("GODP"), WitnessType::WitnessGodparent),
        (Some("civil officer"), WitnessType::WitnessCivilofficer),
        (Some("Best man"), WitnessType::WitnessOther),
    ];
    for (relation, kind) in cases {
        assert_eq!(vocabulary::witness_type(relation), kind, "{relation:?}");
        assert_eq!(
            vocabulary::witness_type(Some(vocabulary::witness_relation(kind))),
            kind
        );
    }
}

#[test]
fn a_family_projects_alike_from_both_sides() {
    let mut mother = remote_person();
    mother.lastname = "BRANCH_B".to_owned();
    mother.firstname = "Person_c".to_owned();
    let mut marriage = write::Fevent {
        fevent_type: Some(FeventName::EfamMarriage as i32),
        date: Some(date(1, 6, 1875, Precision::Sure)),
        place: Some("Town B".to_owned()),
        reason: None,
        note: None,
        src: Some("Register C".to_owned()),
        witnesses: Vec::new(),
        event_perso: None,
    };
    marriage.witnesses.push(write::Witness {
        witness_type: WitnessType::Witness as i32,
        person: Some(link(15, "BRANCH_G", "Witness_b", Some(1))),
        witness_note: None,
    });
    let family = write::Family {
        digest: String::new(),
        index: 5,
        fevents: vec![marriage],
        fsources: Some("Family book".to_owned()),
        origin_file: Some("base_a.gw".to_owned()),
        comment: Some("A family note.".to_owned()),
        father: remote_person(),
        mother,
        children: vec![
            link(9, "BRANCH_A", "Child_a", None),
            link(10, "?", "?", None),
        ],
        old_witnesses: Vec::new(),
    };
    let decoded: write::Family = request::decode(&prost::Message::encode_to_vec(&family)).unwrap();
    let from_remote = remote::family(&decoded);

    let mut wedding = bare(event(
        EventType::Marriage,
        Some("1 JUN 1875"),
        DateQualifier::Exact,
    ));
    wedding.place = Some("Town B".to_owned());
    wedding.citations.push(citation("Register C"));
    wedding
        .witnesses
        .push(oxidgene_geneanet::sync::local::LocalWitness {
            person: GwRef("branch g|witness b|1".to_owned()),
            relation: None,
        });
    let from_local = local::family(&LocalFamily {
        father: Some(GwRef("branch a|person a|".to_owned())),
        mother: Some(GwRef("branch b|person c|".to_owned())),
        children: vec![
            GwRef("branch a|child a|".to_owned()),
            GwRef("#10".to_owned()),
        ],
        events: vec![wedding],
        notes: vec!["A family note.".to_owned()],
        citations: vec![citation("Family book")],
    });
    assert_eq!(from_local, from_remote);
    let expected_children = [GwRef("branch a|child a|".to_owned()), GwRef::index(10)];
    assert_eq!(from_remote.children, expected_children);
    let json = canonical::to_json(&from_remote);
    assert_eq!(
        canonical::from_json::<GwFamily>(&json, FORMAT_VERSION).unwrap(),
        from_remote
    );
}

#[test]
fn each_canonical_event_is_traced_back_to_its_oxidgene_event() {
    let person = local_person();
    let traced = local::person_events(&person);
    // Birth (0), baptism (1) and burial (2); the empty death (3) is not
    // compared, and the occupation (4) is the occupation string.
    let mut expected = vec![0, 1, 2];
    expected
        .sort_by_key(|at| vocabulary::event_name(person.events[*at].event.event_type, None, false));
    let positions: Vec<usize> = traced.events.iter().map(|(at, _)| *at).collect();
    assert_eq!(positions, expected);
    assert_eq!(traced.occupation, Some((vec![4], "Carpenter".to_owned())));
    assert!(traced.dead);
    assert_eq!(traced.godparents.len(), 1);
    let events: Vec<_> = traced.events.into_iter().map(|(_, event)| event).collect();
    assert_eq!(local::person(&person).events, events);
}

/// The occupation facts an import splits GeneWeb's occupation string into
/// are that one string again, and no event: what Geneanet holds as one
/// field (`#occu Carpenter, weaver`) is never an occupation event.
#[test]
fn the_professions_of_one_string_are_that_string_again() {
    let mut person = local_person();
    let mut second = person.events[4].clone();
    second.event.description = Some("weaver".to_owned());
    person.events.push(second);
    let traced = local::person_events(&person);
    let at = person.events.len() - 1;
    assert_eq!(
        traced.occupation,
        Some((vec![4, at], "Carpenter, Weaver".to_owned()))
    );
    assert!(traced.events.iter().all(|(position, _)| *position != at));
    let mut from_remote = remote_person();
    from_remote.occupation = Some("carpenter,weaver".to_owned());
    assert_eq!(
        remote::person(&from_remote).occupation.as_deref(),
        Some("Carpenter, Weaver")
    );
}

/// A note read from Geneanet is rewritten in the form OxidGene stores, its
/// own and its events', and cleaned again; an absent note stays absent.
#[test]
fn notes_are_rewritten_as_stored_on_both_records() {
    let stored = |note: &str| format!(" {} \n", note.replace("<br>", "\n"));
    let mut person = remote::person(&remote_person());
    person.notes = Some("one<br>two".to_owned());
    person.events[0].note = Some("three<br>".to_owned());
    canonical::store_person_notes(&mut person, stored);
    assert_eq!(person.notes.as_deref(), Some("one\ntwo"));
    assert_eq!(person.events[0].note.as_deref(), Some("three"));

    let mut family = GwFamily {
        father: None,
        mother: None,
        children: Vec::new(),
        events: Vec::new(),
        notes: Some("<br>".to_owned()),
        sources: None,
    };
    canonical::store_family_notes(&mut family, stored);
    assert_eq!(family.notes, None);
}
