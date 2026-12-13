//! The `.gw` writer against the importer: a file imported, written and
//! imported again is the same tree, and writing is a fixed point.

use std::collections::HashMap;

use oxidgene_core::types::{Event, PersonName};
use oxidgene_core::{EventType, NameType, Sex};
use uuid::Uuid;

use super::*;
use crate::ImportResult;
use crate::geneweb::{GwKey, import_geneweb, write_gedcom};

/// A fictitious tree using most of what a `.gw` file says.
const FIXTURE: &str = "\
encoding: utf-8
gwplus

fam Alder Bruno #nick Bru #occu Carpenter,_joiner #src Parish_register + #nm Birch Clara {Clarisse} #salias Byrch
wit m: Cedar David
src Civil_record_12
comm A first comment line
comm and a second one
fevt
#marr 12/5/1850 #p Townville #s Act_7
wit m: Cedar David
wit f: #offi Elm Emma
note Marriage note
#div 1860J
#enga ~1849 #p Townville
end fevt
beg
- m Felix 3/4/1851 #bp Townville k1914 #dp Front
- f Gina.1 ~1853 #buri 1900 #rp Townville
- Hugo de_la_Fontaine
end

fam Cedar David [Lord_Northshire:baron:Northshire:1840:1850:2] #apriv + Elm Emma [*:countess:Westmarch::1860:]
beg
- f Anna #occu Weaver
end

fam Alder Felix + ? ?

fam Elm Gwen + #nsckm ff Birch Hana
fevt
#pacs 2001 #p Seaport
#sep 2010
end fevt

pevt Alder Bruno
#birt <1820 #p Village_A #c none
note Born in the old house
#deat 1880..1882 #p Townville
#bapt ?1821 #p Village_A
wit m: #godp Cedar David
wit f: #reli Elm Emma
wit #info Dunmore Ivo
wit #atte Alder Hugo
wit #ment Birch Clara
wit #othe Cedar Anna
#resi 1850|1851
#occu 1870 #p Mill
#Probate 1881
#educ 1830
#cens 0(around_the_war)
#natu 12/3/8F
#circ 1/1/5600H
end pevt

pevt Birch Clara
#birt -50 #p Old_town
#crem 1890
end pevt

pevt Dunmore Ivo #occu Sailor #apubl
#birt 1830 #p Port_B
end pevt

pevt Alder Gina
#birt 1855
end pevt

rel Alder Felix #m
beg
- godp fath: Cedar David
- godp moth: Elm Emma
- reco fath: Dunmore Ivo
end

rel Cedar Anna #f
beg
- adop: Alder Bruno + Birch Clara
- fost moth: Elm Emma
end

rel Dunmore Ivo #m
beg
end

rel Elm Gwen #f
beg
end

notes Alder Bruno
beg
First line of the notes.
Second line with <b>bold</b> & more.
end notes
";

/// A `.gw` file imported, with each person's key.
fn import(gw: &str) -> (ImportResult, HashMap<Uuid, GwKey>) {
    let mut sink = Vec::new();
    let keys = write_gedcom(gw.as_bytes(), "t.gw", &mut sink)
        .expect("the file converts")
        .keys;
    let result = import_geneweb(gw.as_bytes(), "t.gw", Uuid::now_v7()).expect("the file imports");
    assert_eq!(
        result.persons.len(),
        keys.len(),
        "every person has a key: {:?}",
        result.warnings
    );
    let keys = result
        .persons
        .iter()
        .zip(keys)
        .map(|(p, k)| (p.id, k))
        .collect();
    (result, keys)
}

fn records(result: &ImportResult) -> ExportRecords<'_> {
    ExportRecords {
        persons: &result.persons,
        person_names: &result.person_names,
        families: &result.families,
        family_spouses: &result.family_spouses,
        family_children: &result.family_children,
        events: &result.events,
        event_witnesses: &result.event_witnesses,
        places: &result.places,
        sources: &result.sources,
        repositories: &result.repositories,
        source_repositories: &result.source_repositories,
        citations: &result.citations,
        media: &result.media,
        media_links: &result.media_links,
        vignettes: &result.vignettes,
        notes: &result.notes,
        gedcom_kept: &[],
        withheld_persons: &[],
    }
}

fn write(result: &ImportResult, keys: &HashMap<Uuid, GwKey>) -> GenewebExport {
    export_geneweb(&records(result), keys)
}

/// A tree as lines that compare whatever the ids and the order of the rows:
/// each person by their key, each family by its spouses' and children's.
fn describe(result: &ImportResult, keys: &HashMap<Uuid, GwKey>) -> Vec<String> {
    let key = |person: Uuid| {
        keys.get(&person).map_or_else(
            || "unkeyed".to_owned(),
            |k| format!("{}|{}|{}", k.surname, k.first_name, k.occ),
        )
    };
    let place = |id: Option<Uuid>| {
        id.and_then(|id| result.places.iter().find(|p| p.id == id))
            .map(|p| p.name.clone())
    };
    let notes = |of: &dyn Fn(&oxidgene_core::types::Note) -> bool| {
        let mut texts: Vec<String> = result
            .notes
            .iter()
            .filter(|n| of(n))
            .map(|n| n.text.trim().to_owned())
            .collect();
        texts.sort();
        texts
    };
    let citations = |of: &dyn Fn(&oxidgene_core::types::Citation) -> bool| {
        let mut texts: Vec<String> = result
            .citations
            .iter()
            .filter(|c| of(c))
            .map(|c| {
                let title = result
                    .sources
                    .iter()
                    .find(|s| s.id == c.source_id)
                    .map(|s| s.title.clone());
                format!("{title:?} {:?}", c.page)
            })
            .collect();
        texts.sort();
        texts
    };
    let event = |e: &Event| {
        let mut witnesses: Vec<String> = result
            .event_witnesses
            .iter()
            .filter(|w| w.event_id == e.id)
            .map(|w| format!("{} as {:?}", key(w.person_id), w.relation))
            .collect();
        witnesses.sort();
        format!(
            "{:?} {:?} {:?} {:?} {:?} {:?} at {:?} cause {:?} desc {:?} notes {:?} sources {:?} witnesses {:?}",
            e.event_type,
            e.date_qualifier,
            e.calendar,
            e.date_value,
            e.date_value2,
            e.date_sort,
            place(e.place_id),
            e.cause,
            e.description,
            notes(&|n| n.event_id == Some(e.id)),
            citations(&|c| c.event_id == Some(e.id)),
            witnesses,
        )
    };
    let mut lines = Vec::new();
    for person in &result.persons {
        let mut names: Vec<String> = result
            .person_names
            .iter()
            .filter(|n| n.person_id == person.id)
            .map(|n: &PersonName| {
                format!(
                    "{:?} {:?} {:?} {:?} {:?} primary {}",
                    n.name_type,
                    n.given_names,
                    n.surname_prefix,
                    n.surname,
                    n.nickname,
                    n.is_primary
                )
            })
            .collect();
        names.sort();
        let mut events: Vec<String> = result
            .events
            .iter()
            .filter(|e| e.person_id == Some(person.id) && e.family_id.is_none())
            .map(|e| {
                let related = e.related_family_id.map(|f| family_label(result, f, &key));
                format!("{} related {related:?}", event(e))
            })
            .collect();
        events.sort();
        lines.push(format!(
            "person {} {:?} {:?} names {names:?} events {events:?} notes {:?} sources {:?}",
            key(person.id),
            person.sex,
            person.privacy,
            notes(&|n| n.person_id == Some(person.id) && n.event_id.is_none()),
            citations(&|c| c.person_id == Some(person.id) && c.event_id.is_none()),
        ));
    }
    for family in &result.families {
        let mut events: Vec<String> = result
            .events
            .iter()
            .filter(|e| e.family_id == Some(family.id))
            .map(&event)
            .collect();
        events.sort();
        lines.push(format!(
            "family {} events {events:?} notes {:?} sources {:?}",
            family_label(result, family.id, &key),
            notes(&|n| n.family_id == Some(family.id) && n.event_id.is_none()),
            citations(&|c| c.family_id == Some(family.id) && c.event_id.is_none()),
        ));
    }
    lines.sort();
    lines
}

/// A family by its spouses, with their roles, and its children, with how
/// each is the family's.
fn family_label(result: &ImportResult, family: Uuid, key: &dyn Fn(Uuid) -> String) -> String {
    let mut spouses: Vec<String> = result
        .family_spouses
        .iter()
        .filter(|s| s.family_id == family)
        .map(|s| format!("{} {:?}", key(s.person_id), s.role))
        .collect();
    spouses.sort();
    let mut children: Vec<String> = result
        .family_children
        .iter()
        .filter(|c| c.family_id == family)
        .map(|c| format!("{} {:?}", key(c.person_id), c.child_type))
        .collect();
    children.sort();
    format!("{spouses:?} children {children:?}")
}

/// The tree a file imports, and the tree its export imports.
fn round_trip(gw: &str) -> (Vec<String>, Vec<String>, String) {
    let (first, keys) = import(gw);
    let exported = write(&first, &keys);
    let (second, second_keys) = import(&exported.text);
    (
        describe(&first, &keys),
        describe(&second, &second_keys),
        exported.text,
    )
}

fn assert_same(first: &[String], second: &[String], text: &str) {
    if first != second {
        let only_first: Vec<_> = first.iter().filter(|l| !second.contains(l)).collect();
        let only_second: Vec<_> = second.iter().filter(|l| !first.contains(l)).collect();
        panic!(
            "the trees differ\n--- first only:\n{}\n--- second only:\n{}\n--- written:\n{text}",
            only_first
                .iter()
                .map(|l| l.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            only_second
                .iter()
                .map(|l| l.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
}

#[test]
fn a_tree_imported_from_a_gw_file_is_the_tree_its_export_imports() {
    let (first, second, text) = round_trip(FIXTURE);
    assert_same(&first, &second, &text);
}

#[test]
fn writing_is_a_fixed_point() {
    let (first, keys) = import(FIXTURE);
    let once = write(&first, &keys).text;
    let (second, second_keys) = import(&once);
    let twice = write(&second, &second_keys).text;
    assert_eq!(once, twice);
}

#[test]
fn the_file_declares_utf8_and_the_extended_syntax() {
    let (first, keys) = import(FIXTURE);
    let text = write(&first, &keys).text;
    assert!(text.starts_with("encoding: utf-8\ngwplus\n"), "{text}");
}

#[test]
fn every_person_keeps_the_key_given_and_homonyms_their_occurrences() {
    let (first, mut keys) = import(FIXTURE);
    // A key Geneanet knows a person by: kept exactly, occurrence included.
    let felix = keys
        .iter()
        .find(|(_, k)| k.first_name == "Felix")
        .map(|(id, _)| *id)
        .expect("Felix");
    keys.insert(
        felix,
        GwKey {
            surname: "Alder".into(),
            first_name: "Felix".into(),
            occ: 7,
        },
    );
    let text = write(&first, &keys).text;
    let (_, second_keys) = import(&text);
    let mut written: Vec<(String, String, u32)> = second_keys
        .values()
        .map(|k| (k.surname.clone(), k.first_name.clone(), k.occ))
        .collect();
    written.sort();
    assert!(
        written.contains(&("Alder".into(), "Felix".into(), 7)),
        "{written:?}"
    );
    assert!(
        written.contains(&("Alder".into(), "Gina".into(), 0)),
        "{written:?}"
    );
    assert!(
        written.contains(&("Alder".into(), "Gina".into(), 1)),
        "{written:?}"
    );
}

/// A tree of one person, one event of each type, read back.
#[test]
fn every_event_type_comes_back_as_itself() {
    let gw = "encoding: utf-8\ngwplus\n\nfam Alder Bruno + Birch Clara\n";
    let (mut tree, keys) = import(gw);
    let person = tree.persons[0].id;
    let family = tree.families[0].id;
    let template = Event {
        id: Uuid::now_v7(),
        tree_id: tree.tree_id,
        event_type: EventType::Birth,
        date_value: Some("1850".into()),
        date_sort: None,
        date_qualifier: oxidgene_core::DateQualifier::Exact,
        date_value2: None,
        calendar: oxidgene_core::Calendar::Gregorian,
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
        created_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
    };
    let individual: Vec<EventType> = PERSON_TAGS
        .iter()
        .chain(CUSTOM_TAGS)
        .map(|(t, _)| *t)
        .filter(|t| *t != EventType::Adoption)
        .collect();
    for event_type in &individual {
        tree.events.push(Event {
            id: Uuid::now_v7(),
            event_type: *event_type,
            person_id: Some(person),
            ..template.clone()
        });
    }
    for (event_type, _) in FAMILY_TAGS {
        tree.events.push(Event {
            id: Uuid::now_v7(),
            event_type: *event_type,
            person_id: None,
            family_id: Some(family),
            ..template.clone()
        });
    }
    let text = write(&tree, &keys).text;
    let (second, _) = import(&text);
    let mut person_types: Vec<String> = second
        .events
        .iter()
        .filter(|e| e.family_id.is_none())
        .map(|e| format!("{:?} {:?}", e.event_type, e.description))
        .collect();
    person_types.sort();
    let mut expected: Vec<String> = individual.iter().map(|t| format!("{t:?} None")).collect();
    expected.sort();
    assert_eq!(person_types, expected, "{text}");
    let mut family_types: Vec<EventType> = second
        .events
        .iter()
        .filter(|e| e.family_id.is_some())
        .map(|e| e.event_type)
        .collect();
    family_types.sort_by_key(|t| format!("{t:?}"));
    let mut expected: Vec<EventType> = FAMILY_TAGS.iter().map(|(t, _)| *t).collect();
    expected.sort_by_key(|t| format!("{t:?}"));
    assert_eq!(family_types, expected, "{text}");
}

#[test]
fn names_that_do_not_start_as_names_are_led_by_a_space() {
    assert_eq!(name_token("'t Hooft", false), "_'t_Hooft");
    assert_eq!(name_token("1er", true), "_1er");
    assert_eq!(name_token("1er", false), "1er");
    assert_eq!(name_token("?", true), "?");
    assert_eq!(name_token("Jean_Pierre", false), "Jean\\_Pierre");
    assert_eq!(
        first_name_token(&GwKey {
            surname: "Alder".into(),
            first_name: "St. 2".into(),
            occ: 0,
        }),
        "St._2"
    );
    assert_eq!(
        first_name_token(&GwKey {
            surname: "Alder".into(),
            first_name: "Louis.2".into(),
            occ: 0,
        }),
        "Louis.2.0"
    );
}

#[test]
fn a_person_s_sex_survives_a_father_s_slot_and_isolation() {
    let (first, keys) = import(FIXTURE);
    let text = write(&first, &keys).text;
    let (second, second_keys) = import(&text);
    let sex_of = |name: &str, tree: &ImportResult, keys: &HashMap<Uuid, GwKey>| {
        let id = keys
            .iter()
            .find(|(_, k)| k.first_name == name)
            .map(|(id, _)| *id)
            .expect("the person");
        tree.persons.iter().find(|p| p.id == id).map(|p| p.sex)
    };
    assert_eq!(sex_of("Gwen", &second, &second_keys), Some(Sex::Female));
    assert_eq!(sex_of("Ivo", &second, &second_keys), Some(Sex::Male));
    assert_eq!(sex_of("Gwen", &first, &keys), Some(Sex::Female));
}

#[test]
fn a_byname_and_aliases_come_back() {
    let (first, keys) = import(FIXTURE);
    let text = write(&first, &keys).text;
    let (second, _) = import(&text);
    let has = |tree: &ImportResult, kind: NameType, given: Option<&str>, surname: Option<&str>| {
        tree.person_names.iter().any(|n| {
            n.name_type == kind
                && n.given_names.as_deref() == given
                && n.full_surname().as_deref() == surname
        })
    };
    assert!(has(
        &second,
        NameType::AlsoKnownAs,
        Some("Clarisse"),
        Some("Birch")
    ));
    assert!(has(
        &second,
        NameType::AlsoKnownAs,
        Some("Clara"),
        Some("Byrch")
    ));
    assert!(
        second
            .person_names
            .iter()
            .any(|n| n.nickname.as_deref() == Some("Bru"))
    );
}

#[test]
fn what_a_gw_file_cannot_hold_is_reported() {
    let gw = "encoding: utf-8\ngwplus\n\nfam Alder Bruno + Birch Clara\nbeg\n- m Felix\nend\n";
    let (mut tree, keys) = import(gw);
    for child in &mut tree.family_children {
        child.child_type = oxidgene_core::ChildType::Step;
    }
    let mut married = tree.person_names[0].clone();
    married.id = Uuid::now_v7();
    married.name_type = NameType::Married;
    married.is_primary = false;
    married.surname = Some("Wedd".into());
    tree.person_names.push(married);
    let exported = write(&tree, &keys);
    let said = exported.warnings.join("\n");
    assert!(said.contains("step children"), "{said}");
    assert!(said.contains("name types"), "{said}");
}
