//! Every declared saisie message on the wire, against hand-written
//! expectations (docs/geneanet-sync.md §3).
//!
//! Each message is encoded with every field set, and the fields its bytes
//! carry — number and wire type, in order — are compared with the ones the
//! plugin's `.proto` gives it, written out here by hand (`3V` is field 3 as
//! a varint, `5L` field 5 length-delimited). A mistyped number or type in a
//! declaration fails here, without the `.proto` files, which the opt-in
//! `proto_pin` reads from a clone.

use oxidgene_geneanet::sync::proto::{read, write};
use prost::Message;

/// Reads one varint, and what follows it.
fn varint(bytes: &[u8]) -> (u64, &[u8]) {
    let mut value = 0u64;
    for (at, byte) in bytes.iter().enumerate() {
        value |= u64::from(byte & 0x7F) << (7 * at);
        if byte & 0x80 == 0 {
            return (value, &bytes[at + 1..]);
        }
    }
    panic!("a truncated varint");
}

/// The top-level fields of a message's bytes, as `<number><V|L>`.
fn fields(message: &impl Message) -> String {
    let bytes = message.encode_to_vec();
    let mut rest = bytes.as_slice();
    let mut out = Vec::new();
    while !rest.is_empty() {
        let (key, after) = varint(rest);
        let (number, wire) = (key >> 3, key & 7);
        rest = match wire {
            0 => varint(after).1,
            2 => {
                let (length, after) = varint(after);
                &after[usize::try_from(length).unwrap()..]
            }
            other => panic!("unexpected wire type {other}"),
        };
        out.push(format!("{number}{}", if wire == 0 { 'V' } else { 'L' }));
    }
    out.join(" ")
}

fn text() -> String {
    "x".to_owned()
}

fn dmy() -> write::Dmy {
    write::Dmy {
        day: Some(1),
        month: Some(2),
        year: Some(-1),
        delta: Some(3),
    }
}

fn date() -> write::Date {
    write::Date {
        cal: Some(1),
        prec: Some(1),
        dmy: Some(dmy()),
        dmy2: Some(dmy()),
        text: Some(text()),
    }
}

fn reference() -> write::PersonReference {
    write::PersonReference {
        n: text(),
        p: text(),
        oc: 1,
    }
}

fn simple_person() -> write::SimplePerson {
    write::SimplePerson {
        index: 1,
        sex: 1,
        lastname: text(),
        firstname: text(),
        birth_short_date: Some(text()),
        birth_place: Some(text()),
        death_short_date: Some(text()),
        death_place: Some(text()),
        image: Some(text()),
        sosa: 1,
        reference: reference(),
        access: 1,
        visible_for_visitors: 1,
    }
}

fn link() -> write::PersonLink {
    write::PersonLink {
        create_link: 1,
        index: 1,
        sex: 1,
        lastname: text(),
        firstname: text(),
        occ: Some(1),
        dates: Some(text()),
    }
}

fn witness() -> write::Witness {
    write::Witness {
        witness_type: 1,
        person: Some(link()),
        witness_note: Some(text()),
    }
}

fn pevent() -> write::Pevent {
    write::Pevent {
        pevent_type: Some(1),
        date: Some(date()),
        place: Some(text()),
        reason: Some(text()),
        note: Some(text()),
        src: Some(text()),
        witnesses: vec![witness()],
        event_perso: Some(text()),
    }
}

fn fevent() -> write::Fevent {
    write::Fevent {
        fevent_type: Some(1),
        date: Some(date()),
        place: Some(text()),
        reason: Some(text()),
        note: Some(text()),
        src: Some(text()),
        witnesses: vec![witness()],
        event_perso: Some(text()),
    }
}

fn person() -> write::Person {
    write::Person {
        digest: text(),
        create_link: 1,
        index: 1,
        sex: 1,
        lastname: text(),
        firstname: text(),
        occ: Some(1),
        public_name: Some(text()),
        aliases: vec![text()],
        qualifiers: vec![text()],
        firstname_aliases: vec![text()],
        surname_aliases: vec![text()],
        image: Some(text()),
        death_type: 1,
        occupation: Some(text()),
        psources: Some(text()),
        notes: Some(text()),
        titles: vec![write::Title {
            name: Some(text()),
            title: Some(text()),
            fief: Some(text()),
            date_begin: Some(date()),
            date_end: Some(date()),
            nth: Some(1),
        }],
        pevents: vec![pevent()],
        related: vec![1],
        rparents: vec![write::RelationParent {
            rpt_type: 1,
            person: Some(link()),
            source: Some(text()),
        }],
        access: Some(1),
        parents: Some(1),
        families: vec![1],
        is_contemporary: true,
        name_is_hidden: true,
        name_is_restricted: true,
        father: Some(simple_person()),
        mother: Some(simple_person()),
    }
}

fn family() -> write::Family {
    write::Family {
        digest: text(),
        index: 1,
        fevents: vec![fevent()],
        fsources: Some(text()),
        origin_file: Some(text()),
        comment: Some(text()),
        father: person(),
        mother: person(),
        children: vec![link()],
        old_witnesses: vec![1],
    }
}

fn edit_family() -> write::EditFamily {
    write::EditFamily {
        person_lastname: text(),
        person_firstname: text(),
        family: family(),
    }
}

#[test]
fn the_dates_fields_are_those_of_the_contract() {
    assert_eq!(fields(&dmy()), "1V 2V 3V 4V");
    // `year` is a `sint32`: -1 zigzags to 1, one byte, where an `int32`
    // would take ten.
    let year = write::Dmy {
        year: Some(-1),
        ..write::Dmy::default()
    };
    assert_eq!(year.encode_to_vec(), [0x18, 0x01]);
    assert_eq!(fields(&date()), "1V 2V 3L 4L 5L");
}

#[test]
fn the_persons_fields_are_those_of_the_contract() {
    assert_eq!(
        fields(&person()),
        "1L 2V 3V 4V 5L 6L 7V 8L 9L 10L 11L 12L 13L 14V 15L 16L 17L 18L 19L 20V 21L 22V 23V \
         24V 25V 26V 27V 28L 29L"
    );
    assert_eq!(fields(&person().titles[0]), "1L 2L 3L 4L 5L 6V");
    assert_eq!(fields(&person().rparents[0]), "1V 2L 3L");
    assert_eq!(
        fields(&simple_person()),
        "1V 2V 3L 4L 5L 6L 7L 8L 9L 10V 11L 12V 13V"
    );
    assert_eq!(fields(&reference()), "1L 2L 3V");
    assert_eq!(fields(&link()), "1V 2V 3V 4L 5L 6V 7L");
}

#[test]
fn the_events_fields_are_those_of_the_contract() {
    assert_eq!(fields(&pevent()), "1V 2L 3L 4L 5L 6L 7L 8L");
    assert_eq!(fields(&fevent()), "1V 2L 3L 4L 5L 6L 7L 8L");
    assert_eq!(fields(&witness()), "1V 2L 3L");
}

#[test]
fn the_families_fields_are_those_of_the_contract() {
    assert_eq!(fields(&family()), "1L 2V 3L 4L 5L 6L 7L 8L 9L 10V");
    assert_eq!(fields(&edit_family()), "1L 2L 3L");
    let spouse = write::FamilySpouse {
        index_family: 1,
        index_person: 1,
        sex: 1,
        lastname: text(),
        firstname: text(),
        dates: Some(text()),
        image: Some(text()),
        sosa: 1,
    };
    assert_eq!(fields(&spouse), "1V 2V 3V 4L 5L 6L 7L 8V");
    let listed = write::EditFamilyRequest {
        spouses: vec![spouse],
        first_family: Some(edit_family()),
    };
    assert_eq!(fields(&listed), "1L 2L");
}

#[test]
fn the_requests_and_config_fields_are_those_of_the_contract() {
    assert_eq!(fields(&write::IndexPerson { index: 1 }), "1V");
    let both = write::IndexPersonAndFamily {
        index_person: 1,
        index_family: 1,
    };
    assert_eq!(fields(&both), "1V 2V");
    let families = write::AddChildRequest {
        index: 1,
        index_family: Some(1),
        sex: Some(1),
    };
    assert_eq!(fields(&families), "1V 2V 3V");
    let config = write::Config {
        gwf_place_format: text(),
        gwf_place_format_placeholder: text(),
    };
    assert_eq!(fields(&config), "13L 14L");
}

#[test]
fn the_writes_fields_are_those_of_the_contract() {
    let status = write::ModificationStatus {
        is_base_updated: true,
        base_warnings: vec![text()],
        index_person: Some(1),
        lastname: text(),
        firstname: text(),
        occ: Some(1),
        index_family: Some(1),
        lastname_str: Some(text()),
        firstname_str: Some(text()),
        n: Some(text()),
        p: Some(text()),
        base_miscs: vec![text()],
    };
    assert_eq!(fields(&status), "1V 2L 3V 4L 5L 6V 7V 9L 10L 11L 12L 13L");
    let edited = write::EditFamilyOk {
        index_person: 1,
        family: family(),
    };
    assert_eq!(fields(&edited), "1V 2L");
    let added = write::AddFamilyOk {
        index_person: -1,
        family: family(),
    };
    assert_eq!(fields(&added), "1V 2L");
    let child = write::AddChildOk {
        index_person: 1,
        index_family: 1,
        new_family: true,
        child: person(),
    };
    assert_eq!(fields(&child), "1V 2V 3V 4L");
    let parents = write::AddParentsOk {
        index_person: 1,
        family: family(),
    };
    assert_eq!(fields(&parents), "1V 2L");
}

#[test]
fn a_refused_write_reads_as_its_reason() {
    // is_base_updated false (1), one warning (2), index 7 (3), names (4, 5):
    // what a write from a stale digest answers.
    let bytes = [
        0x08, 0x00, 0x12, 0x07, b'c', b'h', b'a', b'n', b'g', b'e', b'd', 0x18, 0x07, 0x22, 0x01,
        b'A', 0x2a, 0x01, b'B',
    ];
    let status = write::ModificationStatus::decode(bytes.as_slice()).unwrap();
    assert!(!status.is_base_updated);
    assert_eq!(status.base_warnings, ["changed"]);
    assert_eq!(status.index_person, Some(7));
}

#[test]
fn the_graphs_fields_are_those_of_the_contract() {
    let identifier = read::IdentifierPerson {
        index: Some(1),
        n: Some(text()),
        p: Some(text()),
        oc: Some(1),
        track_visit: Some(true),
    };
    assert_eq!(fields(&identifier), "1V 2L 3L 4V 5V");
    let params = read::GraphTreeParams {
        identifier_person: identifier,
        nb_asc: Some(1),
        nb_desc: Some(1),
        indexz: Some(1),
    };
    assert_eq!(fields(&params), "1L 2V 3V 4V");
    let tree = read::PersonTree {
        index: 1,
        sex: 1,
        lastname: text(),
        firstname: text(),
        n: text(),
        p: text(),
        occ: 1,
        dates: Some(text()),
        image: Some(text()),
        sosa: 1,
        has_more_infos: true,
        baseprefix: text(),
        name_is_hidden: true,
        name_is_restricted: true,
    };
    assert_eq!(
        fields(&tree),
        "1V 2V 3L 4L 5L 6L 7V 8L 9L 10V 11V 12L 13V 14V"
    );
    let node = read::Node {
        id: 1,
        person: tree,
        ifam: Some(1),
    };
    assert_eq!(fields(&node), "1V 2L 3V");
    let edge = read::Edge {
        from_node: 1,
        to_node: 1,
    };
    assert_eq!(fields(&edge), "1V 2V");
    let graph = read::GraphTree {
        nodes_asc: vec![node.clone()],
        edges_asc: vec![edge.clone()],
        nodes_desc: vec![node.clone()],
        edges_desc: vec![edge],
        nodes_siblings: vec![node.clone()],
        nodes_siblings_before: vec![node.clone()],
        nodes_siblings_after: vec![node],
    };
    assert_eq!(fields(&graph), "1L 2L 3L 4L 5L 6L 7L");
}

#[test]
fn the_enums_values_are_those_of_the_contract() {
    // The values a gap or an out-of-order declaration would shift.
    assert_eq!(write::PeventName::EpersWill as i32, 49);
    assert_eq!(write::PeventName::EpersAdoption as i32, 51);
    assert_eq!(write::FeventName::EfamResidence as i32, 11);
    assert_eq!(write::WitnessType::WitnessOther as i32, 7);
    assert_eq!(write::RelationParentType::RptFosterParentMother as i32, 9);
    assert_eq!(write::Precision::Yearint as i32, 6);
    assert_eq!(write::Calendar::Islamic as i32, 4);
    assert_eq!(write::DeathType::OfCourseDead as i32, 5);
    assert_eq!(write::Access::AccessPrivate as i32, 2);
    assert_eq!(write::Sosa::NoSosa as i32, 2);
    assert_eq!(read::Sosa::NoSosa as i32, 2);
    assert_eq!(read::Sex::Unknown as i32, 2);
}
