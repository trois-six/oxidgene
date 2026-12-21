//! The agreed records written back onto Geneanet's
//! (docs/geneanet-sync.md §9.1): what a write sends reads back as the
//! agreed record, and keeps whatever GeneWeb holds that the canonical form
//! does not.

use std::collections::HashMap;

use oxidgene_geneanet::sync::canonical::{GwDate, GwDmy, GwEvent, GwEventName, GwRef, GwWitness};
use oxidgene_geneanet::sync::outbound::{self, Links};
use oxidgene_geneanet::sync::proto::write;
use oxidgene_geneanet::sync::remote;

use super::sync_fixtures::{link, remote_person};

/// The persons Geneanet holds, by reference.
struct Known(HashMap<GwRef, write::PersonLink>);

impl Links for Known {
    fn link(&self, reference: &GwRef) -> Option<write::PersonLink> {
        self.0.get(reference).cloned()
    }
}

fn known() -> Known {
    let mut map = HashMap::new();
    map.insert(
        GwRef("branch e|witness b|".to_owned()),
        link(21, "BRANCH_E", "Witness_b", None),
    );
    Known(map)
}

/// Notes as they are compared: line breaks only, in these tests.
fn stored(note: &str) -> String {
    note.replace("<br>\n", "\n")
}

fn read_back(person: &write::Person) -> oxidgene_geneanet::sync::canonical::GwPerson {
    let mut back = remote::person(person);
    oxidgene_geneanet::sync::canonical::store_person_notes(&mut back, stored);
    back
}

#[test]
fn an_unchanged_person_goes_back_as_it_was_read() {
    let read = remote_person();
    let agreed = read_back(&read);
    let written = outbound::person(&read, &agreed, &known(), &stored).unwrap();
    assert_eq!(written, read);
}

#[test]
fn a_changed_field_alone_is_replaced() {
    let read = remote_person();
    let mut agreed = read_back(&read);
    agreed.occupation = Some("Joiner".to_owned());
    agreed.notes = Some("A first note.\nA second line.".to_owned());
    let written = outbound::person(&read, &agreed, &known(), &stored).unwrap();
    assert_eq!(written.occupation.as_deref(), Some("Joiner"));
    assert_eq!(
        written.notes.as_deref(),
        Some("A first note.<br>\nA second line.")
    );
    // Everything else is the person read: digest, index, flags, events.
    assert_eq!(written.digest, read.digest);
    assert_eq!(written.pevents, read.pevents);
    assert_eq!(written.rparents, read.rparents);
    assert_eq!(read_back(&written), agreed);
}

#[test]
fn an_event_moved_keeps_its_reason_and_its_witnesses_notes() {
    let mut read = remote_person();
    read.pevents[0].reason = Some("a reason of GeneWeb's".to_owned());
    let mut agreed = read_back(&read);
    let birth = agreed
        .events
        .iter_mut()
        .find(|event| event.name == GwEventName::Person(write::PeventName::EpersBirth))
        .unwrap();
    birth.place = Some("Town B, Region A".to_owned());
    let written = outbound::person(&read, &agreed, &known(), &stored).unwrap();
    let written_birth = &written.pevents[0];
    assert_eq!(written_birth.place.as_deref(), Some("Town B, Region A"));
    assert_eq!(
        written_birth.reason.as_deref(),
        Some("a reason of GeneWeb's")
    );
    assert_eq!(
        written_birth.witnesses[0].witness_note.as_deref(),
        Some("neighbour")
    );
    assert_eq!(read_back(&written), agreed);
}

#[test]
fn an_event_added_names_its_witness_by_index() {
    let read = remote_person();
    let mut agreed = read_back(&read);
    agreed.events.push(GwEvent {
        name: GwEventName::Person(write::PeventName::EpersResidence),
        date: Some(GwDate::Dmy {
            calendar: write::Calendar::Gregorian,
            precision: write::Precision::After,
            dmy: GwDmy {
                day: 0,
                month: 0,
                year: 1880,
            },
            dmy2: None,
        }),
        place: Some("Town C".to_owned()),
        note: None,
        source: None,
        witnesses: vec![GwWitness {
            kind: write::WitnessType::WitnessMentioned,
            person: GwRef("branch e|witness b|".to_owned()),
        }],
    });
    oxidgene_geneanet::sync::canonical::Canonical::normalize(&mut agreed);
    let written = outbound::person(&read, &agreed, &known(), &stored).unwrap();
    let residence = written
        .pevents
        .iter()
        .find(|event| event.pevent_type == Some(write::PeventName::EpersResidence as i32))
        .unwrap();
    let witness = residence.witnesses[0].person.as_ref().unwrap();
    assert_eq!(witness.index, 21);
    assert_eq!(witness.create_link, write::CreateOrLink::Link as i32);
    assert_eq!(read_back(&written), agreed);
}

#[test]
fn a_person_not_yet_on_geneanet_stops_the_write() {
    let read = remote_person();
    let mut agreed = read_back(&read);
    agreed.events[0].witnesses.push(GwWitness {
        kind: write::WitnessType::Witness,
        person: GwRef("branch z|nobody|".to_owned()),
    });
    assert!(outbound::person(&read, &agreed, &known(), &stored).is_err());
}

#[test]
fn death_and_privacy_say_what_the_agreed_record_says() {
    let read = remote_person();
    let mut agreed = read_back(&read);
    agreed
        .events
        .retain(|event| event.name != GwEventName::Person(write::PeventName::EpersBurial));
    agreed.dead = false;
    agreed.private = true;
    let written = outbound::person(&read, &agreed, &known(), &stored).unwrap();
    assert_eq!(written.death_type, write::DeathType::DontKnowIfDead as i32);
    assert_eq!(written.access, Some(write::Access::AccessPrivate as i32));
    // The empty death the plugin added goes back with it.
    assert!(written.pevents.iter().any(|event| {
        event.pevent_type == Some(write::PeventName::EpersDeath as i32) && event.date.is_none()
    }));
    assert_eq!(read_back(&written), agreed);
}

#[test]
fn other_names_go_back_to_their_geneweb_fields() {
    let read = remote_person();
    let mut agreed = read_back(&read);
    agreed
        .other_names
        .push(oxidgene_geneanet::sync::canonical::GwName {
            given: "Person_a".to_owned(),
            surname: "BRANCH_F".to_owned(),
        });
    agreed
        .other_names
        .push(oxidgene_geneanet::sync::canonical::GwName {
            given: "Nickname".to_owned(),
            surname: String::new(),
        });
    oxidgene_geneanet::sync::canonical::Canonical::normalize(&mut agreed);
    let written = outbound::person(&read, &agreed, &known(), &stored).unwrap();
    assert_eq!(written.firstname_aliases, vec!["Person_b".to_owned()]);
    assert_eq!(written.surname_aliases, vec!["BRANCH_F".to_owned()]);
    assert_eq!(written.aliases, vec!["Nickname".to_owned()]);
    assert_eq!(read_back(&written), agreed);
}

#[test]
fn a_date_goes_back_as_the_saisie_writes_it() {
    let between = GwDate::Dmy {
        calendar: write::Calendar::Julian,
        precision: write::Precision::Yearint,
        dmy: GwDmy {
            day: 0,
            month: 0,
            year: 1700,
        },
        dmy2: Some(GwDmy {
            day: 0,
            month: 0,
            year: 1710,
        }),
    };
    assert_eq!(remote::date(&outbound::date(&between)), Some(between));
    let text = GwDate::Text("in the spring".to_owned());
    assert_eq!(remote::date(&outbound::date(&text)), Some(text));
}

#[test]
fn a_family_keeps_its_spouses_and_names_a_new_child_by_index() {
    let spouse = |index: i32, lastname: &str, firstname: &str, sex: write::Sex| {
        let mut person = remote_person();
        person.index = index;
        person.lastname = lastname.to_owned();
        person.firstname = firstname.to_owned();
        person.sex = sex as i32;
        person
    };
    let read = write::Family {
        digest: String::new(),
        index: 5,
        fevents: vec![write::Fevent {
            fevent_type: Some(write::FeventName::EfamMarriage as i32),
            date: None,
            place: Some("Town A".to_owned()),
            reason: None,
            note: None,
            src: None,
            witnesses: Vec::new(),
            event_perso: None,
        }],
        fsources: None,
        origin_file: Some("origin".to_owned()),
        comment: None,
        father: spouse(7, "BRANCH_A", "Person_a", write::Sex::Male),
        mother: spouse(8, "BRANCH_B", "Person_c", write::Sex::Female),
        children: vec![link(9, "BRANCH_A", "Child_a", None)],
        old_witnesses: Vec::new(),
    };
    let mut agreed = remote::family(&read);
    agreed
        .children
        .push(GwRef("branch e|witness b|".to_owned()));
    agreed.notes = Some("A family note.".to_owned());
    let written = outbound::family(&read, &agreed, &known(), &stored).unwrap();
    assert_eq!(written.father, read.father);
    assert_eq!(written.origin_file.as_deref(), Some("origin"));
    assert_eq!(written.children[0], read.children[0]);
    assert_eq!(written.children[1].index, 21);
    assert_eq!(remote::family(&written), agreed);

    let mut respoused = remote::family(&read);
    respoused.mother = Some(GwRef("branch e|witness b|".to_owned()));
    assert!(outbound::family(&read, &respoused, &known(), &stored).is_err());
}
