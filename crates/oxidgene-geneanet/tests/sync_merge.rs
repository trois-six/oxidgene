//! The three-way merge, every row of §8.1, lists, conflicts and their
//! settling, and renames (docs/geneanet-sync.md §6.3, §8).

use oxidgene_geneanet::key::RemoteKey;
use oxidgene_geneanet::sync::canonical::{
    GwDate, GwDmy, GwEvent, GwEventName, GwFamily, GwPerson, GwRef, GwWitness,
};
use oxidgene_geneanet::sync::merge::{
    self, ChangeKind, Outcome, Resolution, Side, merge, merge_read, unchanged_since_base,
};
use oxidgene_geneanet::sync::proto::write::{Calendar, PeventName, Precision, Sex, WitnessType};
use oxidgene_geneanet::sync::remote;
use oxidgene_geneanet::sync::rename::{Candidate, Neighbours, Renamed, alike, match_renames};
use serde_json::json;

use crate::sync_fixtures::remote_person;

fn base() -> GwPerson {
    remote::person(&remote_person())
}

fn year(year: i32) -> Option<GwDate> {
    Some(GwDate::Dmy {
        calendar: Calendar::Gregorian,
        precision: Precision::Sure,
        dmy: GwDmy {
            day: 0,
            month: 0,
            year,
        },
        dmy2: None,
    })
}

fn residence(place: &str, at: i32) -> GwEvent {
    GwEvent {
        name: GwEventName::Person(PeventName::EpersResidence),
        date: year(at),
        place: Some(place.to_owned()),
        note: None,
        source: None,
        witnesses: Vec::new(),
    }
}

fn paths(merged: &merge::RecordMerge<GwPerson>) -> Vec<(String, ChangeKind)> {
    merged
        .changes
        .iter()
        .map(|c| (c.path.clone(), c.kind))
        .collect()
}

#[test]
fn nothing_changed_is_unchanged() {
    let b = base();
    let merged = merge(Some(&b), Some(&b), Some(&b));
    assert_eq!(merged.outcome, Outcome::Unchanged);
    assert!(merged.changes.is_empty());
    let agreed = merged.resolve(&Resolution::default()).unwrap();
    assert_eq!(agreed.record, Some(b));
    assert!(!agreed.write_local && !agreed.write_remote);
}

#[test]
fn a_local_change_is_sent_to_geneanet() {
    let b = base();
    let mut l = b.clone();
    l.occupation = Some("Joiner".to_owned());
    let merged = merge(Some(&b), Some(&l), Some(&b));
    assert_eq!(merged.outcome, Outcome::TakeLocal);
    assert_eq!(
        paths(&merged),
        [("occupation".to_owned(), ChangeKind::TakeLocal)]
    );
    assert_eq!(merged.changes[0].base, json!("Carpenter"));
    assert_eq!(merged.changes[0].local, json!("Joiner"));
    let agreed = merged.resolve(&Resolution::default()).unwrap();
    assert_eq!(agreed.record, Some(l));
    assert!(!agreed.write_local && agreed.write_remote);
}

#[test]
fn a_remote_change_is_applied_to_oxidgene() {
    let b = base();
    let mut r = b.clone();
    r.events[0].place = Some("Town C".to_owned());
    let merged = merge(Some(&b), Some(&b), Some(&r));
    assert_eq!(merged.outcome, Outcome::TakeRemote);
    assert_eq!(
        paths(&merged),
        [(
            "events[EPERS_BIRTH#0].place".to_owned(),
            ChangeKind::TakeRemote
        )]
    );
    let agreed = merged.resolve(&Resolution::default()).unwrap();
    assert_eq!(agreed.record, Some(r));
    assert!(agreed.write_local && !agreed.write_remote);
}

#[test]
fn the_same_change_on_both_sides_moves_the_base_only() {
    let b = base();
    let mut both = b.clone();
    both.notes = Some("Rewritten.".to_owned());
    let merged = merge(Some(&b), Some(&both), Some(&both));
    assert_eq!(merged.outcome, Outcome::BothSame);
    assert_eq!(merged.changes[0].kind, ChangeKind::BothSame);
    let agreed = merged.resolve(&Resolution::default()).unwrap();
    assert_eq!(agreed.record, Some(both));
    assert!(!agreed.write_local && !agreed.write_remote);
}

#[test]
fn changes_to_different_fields_merge() {
    let b = base();
    let mut l = b.clone();
    l.occupation = Some("Joiner".to_owned());
    let mut r = b.clone();
    r.sources = Some("Census B".to_owned());
    let merged = merge(Some(&b), Some(&l), Some(&r));
    assert_eq!(merged.outcome, Outcome::Merged);
    let agreed = merged.resolve(&Resolution::default()).unwrap();
    let record = agreed.record.unwrap();
    assert_eq!(record.occupation.as_deref(), Some("Joiner"));
    assert_eq!(record.sources.as_deref(), Some("Census B"));
    assert!(agreed.write_local && agreed.write_remote);
}

#[test]
fn different_changes_of_one_field_conflict_until_settled() {
    let b = base();
    let mut l = b.clone();
    l.notes = Some("Local text.".to_owned());
    let mut r = b.clone();
    r.notes = Some("Remote text.".to_owned());
    r.occupation = Some("Joiner".to_owned());
    let merged = merge(Some(&b), Some(&l), Some(&r));
    assert_eq!(merged.outcome, Outcome::Conflict);
    let conflicts: Vec<_> = merged.conflicts().collect();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].path, "notes");
    assert_eq!(conflicts[0].local, json!("Local text."));
    assert_eq!(conflicts[0].remote, json!("Remote text."));

    let error = merged.resolve(&Resolution::default()).unwrap_err();
    assert!(error.to_string().contains("notes"), "{error}");

    let mut keep_local = Resolution::default();
    keep_local.fields.insert("notes".to_owned(), Side::Local);
    let agreed = merged.resolve(&keep_local).unwrap();
    let record = agreed.record.unwrap();
    // The conflict is settled as chosen, the other change still applies.
    assert_eq!(record.notes.as_deref(), Some("Local text."));
    assert_eq!(record.occupation.as_deref(), Some("Joiner"));
    assert!(agreed.write_local && agreed.write_remote);
}

#[test]
fn a_whole_sync_turned_one_way_keeps_that_side() {
    // §8.3: every change of one direction turned into its opposite.
    let b = base();
    let mut l = b.clone();
    l.occupation = Some("Joiner".to_owned());
    let mut r = b.clone();
    r.notes = Some("Remote text.".to_owned());
    let merged = merge(Some(&b), Some(&l), Some(&r));

    let local = merged.resolve(&Resolution::whole(Side::Local)).unwrap();
    assert_eq!(local.record, Some(l));
    assert!(!local.write_local && local.write_remote);

    let remote = merged.resolve(&Resolution::whole(Side::Remote)).unwrap();
    assert_eq!(remote.record, Some(r));
    assert!(remote.write_local && !remote.write_remote);
}

#[test]
fn a_record_created_on_one_side_is_created_on_the_other() {
    let person = base();
    let local_only = merge(None, Some(&person), None);
    assert_eq!(local_only.outcome, Outcome::TakeLocal);
    assert_eq!(local_only.changes[0].path, "");
    let agreed = local_only.resolve(&Resolution::default()).unwrap();
    assert!(agreed.write_remote && !agreed.write_local);

    let remote_only = merge(None, None, Some(&person));
    assert_eq!(remote_only.outcome, Outcome::TakeRemote);
}

#[test]
fn a_deletion_against_an_unchanged_record_is_a_deletion() {
    let b = base();
    let deleted_here = merge(Some(&b), None, Some(&b));
    assert_eq!(deleted_here.outcome, Outcome::TakeLocal);
    let agreed = deleted_here.resolve(&Resolution::default()).unwrap();
    assert_eq!(agreed.record, None);
    assert!(agreed.write_remote);

    let deleted_there = merge(Some(&b), Some(&b), None);
    assert_eq!(deleted_there.outcome, Outcome::TakeRemote);

    let deleted_both = merge(Some(&b), None, None);
    assert_eq!(deleted_both.outcome, Outcome::BothSame);
}

#[test]
fn a_deletion_against_a_change_is_a_conflict() {
    let b = base();
    let mut r = b.clone();
    r.occupation = Some("Joiner".to_owned());
    let merged = merge(Some(&b), None, Some(&r));
    assert_eq!(merged.outcome, Outcome::Conflict);
    assert_eq!(merged.conflicts().next().unwrap().path, "");

    let mut restore = Resolution::default();
    restore.fields.insert(String::new(), Side::Remote);
    let agreed = merged.resolve(&restore).unwrap();
    assert_eq!(agreed.record, Some(r));
    assert!(agreed.write_local);
}

#[test]
fn records_created_alike_on_both_sides_agree() {
    // Without a base, the same record on both sides only becomes the base.
    let person = base();
    let merged = merge(None, Some(&person), Some(&person));
    assert_eq!(merged.outcome, Outcome::BothSame);
    let agreed = merged.resolve(&Resolution::default()).unwrap();
    assert!(!agreed.write_local && !agreed.write_remote);
}

#[test]
fn an_event_added_on_each_side_is_kept_from_both() {
    let b = base();
    let mut l = b.clone();
    l.events.push(residence("Town D", 1880));
    let mut r = b.clone();
    r.events.push(residence("Town E", 1890));
    let merged = merge(Some(&b), Some(&l), Some(&r));
    assert_eq!(merged.outcome, Outcome::Merged);
    assert_eq!(
        paths(&merged),
        [
            (
                "events[EPERS_RESIDENCE+0]".to_owned(),
                ChangeKind::TakeLocal
            ),
            (
                "events[EPERS_RESIDENCE+1]".to_owned(),
                ChangeKind::TakeRemote
            ),
        ]
    );
    let record = merged
        .resolve(&Resolution::default())
        .unwrap()
        .record
        .unwrap();
    let residences: Vec<_> = record
        .events
        .iter()
        .filter(|e| e.name == GwEventName::Person(PeventName::EpersResidence))
        .map(|e| e.place.clone().unwrap())
        .collect();
    assert_eq!(residences, ["Town D", "Town E"]);
}

#[test]
fn the_same_event_added_on_both_sides_is_one() {
    let b = base();
    let mut both = b.clone();
    both.events.push(residence("Town D", 1880));
    let mut r = both.clone();
    r.events.last_mut().unwrap().note = Some("Remote note.".to_owned());
    // Added alike on both sides and then given a note on Geneanet: one
    // event, and the note is a conflict against no base.
    let merged = merge(Some(&b), Some(&both), Some(&r));
    assert_eq!(merged.conflicts().count(), 1);
    assert_eq!(
        merged.conflicts().next().unwrap().path,
        "events[EPERS_RESIDENCE+0].note"
    );
}

#[test]
fn a_removed_event_is_matched_by_its_date_and_place() {
    // Two residences in the base; OxidGene removes the first and Geneanet
    // moves the second's date. The rank alone would pair the wrong ones.
    let mut b = base();
    b.events.push(residence("Town D", 1880));
    b.events.push(residence("Town E", 1890));
    let mut l = b.clone();
    l.events.retain(|e| e.place.as_deref() != Some("Town D"));
    let mut r = b.clone();
    r.events
        .iter_mut()
        .find(|e| e.place.as_deref() == Some("Town E"))
        .unwrap()
        .date = year(1891);
    let merged = merge(Some(&b), Some(&l), Some(&r));
    assert_eq!(
        paths(&merged),
        [
            (
                "events[EPERS_RESIDENCE#0]".to_owned(),
                ChangeKind::TakeLocal
            ),
            (
                "events[EPERS_RESIDENCE#1].date".to_owned(),
                ChangeKind::TakeRemote
            ),
        ]
    );
    let record = merged
        .resolve(&Resolution::default())
        .unwrap()
        .record
        .unwrap();
    let residences: Vec<_> = record
        .events
        .iter()
        .filter(|e| e.name == GwEventName::Person(PeventName::EpersResidence))
        .collect();
    assert_eq!(residences.len(), 1);
    assert_eq!(residences[0].date, year(1891));
}

#[test]
fn a_date_is_compared_whole() {
    let b = base();
    let mut l = b.clone();
    l.events[0].date = year(1851);
    let mut r = b.clone();
    r.events[0].date = year(1849);
    let merged = merge(Some(&b), Some(&l), Some(&r));
    assert_eq!(
        merged
            .conflicts()
            .map(|c| c.path.clone())
            .collect::<Vec<_>>(),
        ["events[EPERS_BIRTH#0].date"]
    );
}

#[test]
fn a_witness_removed_on_one_side_and_another_added_on_the_other() {
    let b = base();
    let mut l = b.clone();
    l.events[0].witnesses.clear();
    let mut r = b.clone();
    r.events[0].witnesses.push(GwWitness {
        kind: WitnessType::WitnessInformant,
        person: GwRef("branch h|witness c|".to_owned()),
    });
    let merged = merge(Some(&b), Some(&l), Some(&r));
    assert_eq!(merged.outcome, Outcome::Merged);
    let record = merged
        .resolve(&Resolution::default())
        .unwrap()
        .record
        .unwrap();
    assert_eq!(
        record.events[0].witnesses,
        [GwWitness {
            kind: WitnessType::WitnessInformant,
            person: GwRef("branch h|witness c|".to_owned()),
        }]
    );
}

fn family(children: &[&str]) -> GwFamily {
    GwFamily {
        father: Some(GwRef("branch a|person a|".to_owned())),
        mother: Some(GwRef("branch b|person c|".to_owned())),
        children: children.iter().map(|c| GwRef((*c).to_owned())).collect(),
        events: Vec::new(),
        notes: None,
        sources: None,
    }
}

fn children(record: &GwFamily) -> Vec<&str> {
    record.children.iter().map(|c| c.0.as_str()).collect()
}

#[test]
fn children_inserted_and_deleted_on_either_side_keep_their_places() {
    let b = family(&["a", "b", "c"]);
    let l = family(&["a", "x", "b", "c"]);
    let r = family(&["a", "b"]);
    let merged = merge(Some(&b), Some(&l), Some(&r));
    assert_eq!(merged.outcome, Outcome::Merged);
    let record = merged
        .resolve(&Resolution::default())
        .unwrap()
        .record
        .unwrap();
    assert_eq!(children(&record), ["a", "x", "b"]);
}

#[test]
fn children_reordered_on_one_side_take_that_order() {
    let b = family(&["a", "b", "c"]);
    let l = family(&["c", "a", "b"]);
    let r = family(&["a", "b", "c", "d"]);
    let merged = merge(Some(&b), Some(&l), Some(&r));
    let kinds: Vec<_> = merged
        .changes
        .iter()
        .map(|c| (c.path.as_str(), c.kind))
        .collect();
    assert!(
        kinds.contains(&("children.order", ChangeKind::TakeLocal)),
        "{kinds:?}"
    );
    let record = merged
        .resolve(&Resolution::default())
        .unwrap()
        .record
        .unwrap();
    assert_eq!(children(&record), ["c", "a", "b", "d"]);
}

#[test]
fn children_reordered_differently_conflict() {
    let b = family(&["a", "b", "c"]);
    let l = family(&["c", "b", "a"]);
    let r = family(&["b", "a", "c"]);
    let merged = merge(Some(&b), Some(&l), Some(&r));
    let conflict = merged.conflicts().next().unwrap();
    assert_eq!(conflict.path, "children.order");
    assert_eq!(conflict.remote, json!(["b", "a", "c"]));
    let mut keep_remote = Resolution::default();
    keep_remote
        .fields
        .insert("children.order".to_owned(), Side::Remote);
    let record = merged.resolve(&keep_remote).unwrap().record.unwrap();
    assert_eq!(children(&record), ["b", "a", "c"]);
}

#[test]
fn a_digest_equal_to_the_bases_is_no_remote_change() {
    // The sync's own write, read back: Geneanet's record may render a
    // string otherwise, but its digest is the base's.
    let b = base();
    let mut read = b.clone();
    read.sources = Some("Census A, rendered otherwise".to_owned());
    let digest = Some("0123456789abcdef0123456789abcdef");
    assert!(unchanged_since_base(digest, digest));
    assert!(!unchanged_since_base(Some(""), Some("")));
    assert!(!unchanged_since_base(None, digest));
    let merged = merge_read(Some(&b), digest, Some(&b), Some(&read), digest);
    assert_eq!(merged.outcome, Outcome::Unchanged);
    let changed = merge_read(Some(&b), digest, Some(&b), Some(&read), Some("ffff"));
    assert_eq!(changed.outcome, Outcome::TakeRemote);
}

fn key(p: &str) -> RemoteKey {
    RemoteKey::folded("branch a", p, 0)
}

#[test]
fn a_rename_is_found_by_its_index() {
    let person = base();
    let gone = [Candidate {
        key: key("person a"),
        index: Some(7),
        person: &person,
        neighbours: Neighbours::default(),
    }];
    let new = [
        Candidate {
            key: key("person z"),
            index: Some(8),
            person: &person,
            neighbours: Neighbours::default(),
        },
        Candidate {
            key: key("person renamed"),
            index: Some(7),
            person: &person,
            neighbours: Neighbours::default(),
        },
    ];
    assert_eq!(
        match_renames(&gone, &new),
        [Renamed::Matched {
            gone: key("person a"),
            new: key("person renamed")
        }]
    );
}

#[test]
fn a_rename_after_a_rebuild_is_found_by_its_place_among_the_families() {
    let person = base();
    let mut other = base();
    other.events.clear();
    let around = Neighbours {
        parents: vec![GwRef("branch a|father a|".to_owned())],
        spouses: vec![GwRef("branch b|person c|".to_owned())],
        children: Vec::new(),
    };
    let gone = [Candidate {
        key: key("person a"),
        index: None,
        person: &person,
        neighbours: around.clone(),
    }];
    let new = |p: &str, record, neighbours| Candidate {
        key: key(p),
        index: Some(40),
        person: record,
        neighbours,
    };
    // The same place and dates: matched.
    let one = [
        new("person renamed", &person, around.clone()),
        new("person other", &other, around.clone()),
    ];
    assert_eq!(
        match_renames(&gone, &one),
        [Renamed::Matched {
            gone: key("person a"),
            new: key("person renamed")
        }]
    );
    // Two that fit alike: offered to the reader.
    let two = [
        new("person b", &person, around.clone()),
        new("person c", &person, around.clone()),
    ];
    assert!(matches!(
        &match_renames(&gone, &two)[..],
        [Renamed::Ambiguous { candidates, .. }] if candidates.len() == 2
    ));
    // Nobody around: no guess.
    assert!(match_renames(&gone, &[new("person b", &person, Neighbours::default())]).is_empty());
}

#[test]
fn two_records_are_alike_by_sex_and_life_dates_alone() {
    let person = base();
    let mut renamed = base();
    renamed.first_name = "person renamed".to_owned();
    assert!(alike(&person, &renamed), "the names do not count");
    let mut undated = base();
    undated.events.clear();
    assert!(!alike(&person, &undated));
    assert!(alike(&undated, &undated.clone()));
    let mut other_sex = base();
    other_sex.sex = if person.sex == Sex::Male {
        Sex::Female
    } else {
        Sex::Male
    };
    assert!(!alike(&person, &other_sex));
}
