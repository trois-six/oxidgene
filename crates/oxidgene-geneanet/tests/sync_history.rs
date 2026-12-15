//! Reading the two histories back to their cursors, and the records their
//! new entries name (docs/geneanet-sync.md §6.2).

use chrono::{NaiveDate, NaiveDateTime};
use oxidgene_geneanet::key::RemoteKey;
use oxidgene_geneanet::sync::history::{
    Cursor, EditEntry, EditKind, ExportName, MediaEntry, MediaKind, Page, Scan, Step,
    cursor_before, export_name, group_edits, group_media, link_cursor, since_day,
};
use serde_json::json;

fn at(text: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S").unwrap()
}

/// An edit history entry of a person, `date` with its offset.
fn edit(kind: i64, date: &str, p: &str, exists: bool) -> serde_json::Value {
    json!({
        "modification_type": kind,
        "editor": "account-a",
        "date": date,
        "person": {
            "n": "branch a", "p": p, "oc": 0,
            "firstname": "Given", "lastname": "BRANCH_A",
            "exists": exists, "has_history": true,
            "birth_year": 1850, "death_year": 1920
        }
    })
}

fn page(elements: Vec<serde_json::Value>, total: u64) -> Page<EditEntry> {
    serde_json::from_value(json!({ "elements": elements, "total_elements": total })).unwrap()
}

#[test]
fn an_edit_entry_reads_its_date_in_utc_and_keeps_an_unknown_kind() {
    let entries = page(
        vec![
            edit(2, "2026-01-01T10:00:00+01:00", "person a", true),
            edit(99, "2026-07-01T10:00:00+02:00", "person b", true),
        ],
        2,
    );
    assert_eq!(entries.elements[0].date, at("2026-01-01 09:00:00"));
    assert_eq!(
        entries.elements[0].modification_type,
        EditKind::PersonModified
    );
    assert_eq!(entries.elements[1].date, at("2026-07-01 08:00:00"));
    assert_eq!(entries.elements[1].modification_type, EditKind::Other(99));
}

#[test]
fn a_media_entry_keeps_its_local_time_as_written() {
    let page: Page<MediaEntry> = serde_json::from_value(json!({
        "elements": [{
            "modification_type": "ADD_MEDIA_PORTRAIT",
            "editor": "account-a",
            "date": "2026-01-01 10:00:00",
            "person": {"n": "branch a", "p": "person a", "oc": "1", "ref": "branch a|person a|1",
                       "firstname": "Person", "lastname": "BRANCH_A", "spouses": []}
        }, {
            "modification_type": "ADD_SOMETHING_NEW",
            "editor": "account-a",
            "date": "2026-01-01 09:00:00",
            "person": {"n": "branch a", "p": "person b"}
        }]
    }))
    .unwrap();
    assert_eq!(page.elements[0].date, at("2026-01-01 10:00:00"));
    assert_eq!(
        page.elements[0].modification_type,
        MediaKind::AddMediaPortrait
    );
    assert_eq!(
        page.elements[1].modification_type,
        MediaKind::Other("ADD_SOMETHING_NEW".to_owned())
    );
    let persons = group_media(&page.elements);
    assert_eq!(
        persons,
        [
            RemoteKey::folded("branch a", "person a", 1),
            RemoteKey::folded("branch a", "person b", 0)
        ]
    );
}

/// Feeds pages until the scan is done.
fn scan(
    cursor: Option<Cursor>,
    limit: u32,
    pages: Vec<Page<EditEntry>>,
) -> (Vec<String>, Option<Cursor>, usize) {
    let mut scan = Scan::new(cursor, limit);
    assert_eq!(scan.first(), Step::Next { offset: 0 });
    let mut read = 0;
    for (number, page) in pages.into_iter().enumerate() {
        read += 1;
        match scan.feed(page) {
            Step::Next { offset } => assert_eq!(offset, limit * (number as u32 + 1)),
            Step::Done => break,
        }
    }
    let scanned = scan.finish();
    let keys = scanned
        .entries
        .iter()
        .map(|e| e.person.as_ref().unwrap().p.clone())
        .collect();
    (keys, scanned.cursor, read)
}

#[test]
fn the_scan_stops_at_the_first_entry_older_than_the_cursor() {
    let cursor = Cursor {
        at: at("2026-01-01 09:00:00"),
        count: 1,
    };
    let (new, next, read) = scan(
        Some(cursor),
        3,
        vec![page(
            vec![
                edit(2, "2026-01-02T10:00:00+01:00", "person c", true),
                edit(2, "2026-01-01T10:00:00+01:00", "person b", true),
                edit(2, "2025-12-31T10:00:00+01:00", "person a", true),
            ],
            50,
        )],
    );
    assert_eq!(new, ["person c"]);
    assert_eq!(read, 1);
    assert_eq!(
        next,
        Some(Cursor {
            at: at("2026-01-02 09:00:00"),
            count: 1
        })
    );
}

#[test]
fn entries_of_the_cursors_second_past_its_count_are_new() {
    // The last sync read two entries of 09:00:00 UTC; a third came the same
    // second, and stands first.
    let cursor = Cursor {
        at: at("2026-01-01 09:00:00"),
        count: 2,
    };
    let (new, next, _) = scan(
        Some(cursor),
        25,
        vec![page(
            vec![
                edit(2, "2026-01-01T10:00:00+01:00", "person c", true),
                edit(2, "2026-01-01T10:00:00+01:00", "person b", true),
                edit(2, "2026-01-01T10:00:00+01:00", "person a", true),
                edit(2, "2026-01-01T09:59:59+01:00", "person z", true),
            ],
            4,
        )],
    );
    assert_eq!(new, ["person c"]);
    assert_eq!(
        next,
        Some(Cursor {
            at: cursor.at,
            count: 3
        })
    );
}

#[test]
fn nothing_new_keeps_the_cursor() {
    let cursor = Cursor {
        at: at("2026-01-01 09:00:00"),
        count: 1,
    };
    let (new, next, _) = scan(
        Some(cursor),
        25,
        vec![page(
            vec![edit(2, "2026-01-01T10:00:00+01:00", "person a", true)],
            1,
        )],
    );
    assert!(new.is_empty());
    assert_eq!(next, Some(cursor));
}

#[test]
fn a_full_page_of_new_entries_asks_for_the_next() {
    let cursor = Cursor {
        at: at("2026-01-01 09:00:00"),
        count: 1,
    };
    let (new, next, read) = scan(
        Some(cursor),
        2,
        vec![
            page(
                vec![
                    edit(2, "2026-01-03T10:00:00+01:00", "person d", true),
                    edit(2, "2026-01-02T10:00:00+01:00", "person c", true),
                ],
                10,
            ),
            page(
                vec![
                    edit(2, "2026-01-01T10:00:00+01:00", "person b", true),
                    edit(2, "2025-12-31T10:00:00+01:00", "person a", true),
                ],
                10,
            ),
        ],
    );
    assert_eq!(read, 2);
    assert_eq!(new, ["person d", "person c"]);
    assert_eq!(next.unwrap().at, at("2026-01-03 09:00:00"));
}

#[test]
fn the_cursors_second_split_across_two_pages() {
    // Three entries of the cursor's second, the boundary of the pages
    // between them; the last sync read one.
    let cursor = Cursor {
        at: at("2026-01-01 09:00:00"),
        count: 1,
    };
    let (new, next, read) = scan(
        Some(cursor),
        2,
        vec![
            page(
                vec![
                    edit(2, "2026-01-01T10:00:00+01:00", "person c", true),
                    edit(2, "2026-01-01T10:00:00+01:00", "person b", true),
                ],
                5,
            ),
            page(
                vec![
                    edit(2, "2026-01-01T10:00:00+01:00", "person a", true),
                    edit(2, "2025-12-31T10:00:00+01:00", "person z", true),
                ],
                5,
            ),
        ],
    );
    assert_eq!(read, 2);
    assert_eq!(new, ["person c", "person b"]);
    assert_eq!(
        next,
        Some(Cursor {
            at: cursor.at,
            count: 3
        })
    );
}

#[test]
fn the_end_of_the_history_ends_the_scan() {
    let cursor = Cursor {
        at: at("2020-01-01 00:00:00"),
        count: 1,
    };
    let (new, _, read) = scan(
        Some(cursor),
        2,
        vec![page(
            vec![
                edit(1, "2026-01-02T10:00:00+01:00", "person b", true),
                edit(1, "2026-01-01T10:00:00+01:00", "person a", true),
            ],
            2,
        )],
    );
    assert_eq!(read, 1, "the total says there is no second page");
    assert_eq!(new, ["person b", "person a"]);
}

#[test]
fn the_offset_is_compared_in_utc_across_a_change_of_time() {
    // 02:30+02:00 (summer time, 00:30 UTC) is before 02:10+01:00 (winter
    // time, 01:10 UTC) though its local time is later.
    let cursor = Cursor {
        at: at("2026-10-25 00:30:00"),
        count: 1,
    };
    let (new, next, _) = scan(
        Some(cursor),
        25,
        vec![page(
            vec![
                edit(2, "2026-10-25T02:10:00+01:00", "person b", true),
                edit(2, "2026-10-25T02:30:00+02:00", "person a", true),
            ],
            2,
        )],
    );
    assert_eq!(new, ["person b"]);
    assert_eq!(next.unwrap().at, at("2026-10-25 01:10:00"));
}

#[test]
fn without_a_cursor_the_scan_only_sets_one() {
    let (new, next, read) = scan(
        None,
        2,
        vec![
            page(
                vec![
                    edit(2, "2026-01-01T10:00:00+01:00", "person c", true),
                    edit(2, "2026-01-01T10:00:00+01:00", "person b", true),
                ],
                5,
            ),
            page(
                vec![
                    edit(2, "2026-01-01T10:00:00+01:00", "person a", true),
                    edit(2, "2025-01-01T10:00:00+01:00", "person z", true),
                ],
                5,
            ),
        ],
    );
    assert!(new.is_empty());
    assert_eq!(
        read, 2,
        "the newest second's entries run onto the second page"
    );
    assert_eq!(
        next,
        Some(Cursor {
            at: at("2026-01-01 09:00:00"),
            count: 3
        })
    );
}

#[test]
fn the_new_entries_group_into_the_records_to_read() {
    let known = |key: &RemoteKey| {
        ["person a", "person b", "person c", "person d", "person e"].contains(&key.p.as_str())
    };
    let mut entries = page(
        vec![
            edit(2, "2026-01-05T10:00:00+01:00", "person a", true),
            edit(8, "2026-01-05T09:00:00+01:00", "person b", true),
            edit(3, "2026-01-05T08:00:00+01:00", "person c", false),
            edit(2, "2026-01-05T07:00:00+01:00", "person d", false),
            edit(4, "2026-01-05T06:00:00+01:00", "person e", true),
            edit(1, "2026-01-05T05:00:00+01:00", "person f", true),
            edit(2, "2026-01-05T04:00:00+01:00", "person a", true),
            edit(1, "2026-01-05T03:00:00+01:00", "person g", false),
            edit(99, "2026-01-05T02:00:00+01:00", "person a", true),
        ],
        20,
    )
    .elements;
    entries.extend(
        page(
            vec![json!({
                "modification_type": 15,
                "editor": "account-a",
                "date": "2026-01-05T01:00:00+01:00"
            })],
            1,
        )
        .elements,
    );
    let changes = group_edits(&entries, known);
    let keys = |list: &[RemoteKey]| list.iter().map(|k| k.p.clone()).collect::<Vec<_>>();
    assert_eq!(keys(&changes.persons), ["person a", "person e", "person f"]);
    assert_eq!(keys(&changes.families), ["person b"]);
    assert_eq!(keys(&changes.deleted), ["person c"]);
    assert_eq!(keys(&changes.vanished), ["person d"]);
    assert_eq!(keys(&changes.merged), ["person e"]);
    // Person g was created and is gone again: nothing to read.
    assert_eq!(keys(&changes.unknown), ["person f"]);
    assert!(changes.strings.places);
    assert!(!changes.strings.notes && !changes.strings.sources);
    assert!(changes.strings.any());
}

#[test]
fn a_postponed_entry_is_read_again_from_the_cursor_before_it() {
    // Newest first: two entries of 10:00:05, one of 10:00:03; the stored
    // cursor had read one entry of 10:00:03 already.
    let entries = page(
        vec![
            edit(2, "2026-01-01T10:00:05+00:00", "person a", true),
            edit(2, "2026-01-01T10:00:05+00:00", "person b", true),
            edit(2, "2026-01-01T10:00:03+00:00", "person c", true),
        ],
        3,
    )
    .elements;
    let stored = Some(Cursor {
        at: at("2026-01-01 10:00:03"),
        count: 1,
    });
    // Postponing person a: of 10:00:05, only person b is older and read.
    assert_eq!(
        cursor_before(&entries, 0, stored),
        Some(Cursor {
            at: at("2026-01-01 10:00:05"),
            count: 1
        })
    );
    // Postponing person c: the stored cursor's own entry stays read.
    let back = cursor_before(&entries, 2, stored).unwrap();
    assert_eq!(
        back,
        Cursor {
            at: at("2026-01-01 10:00:03"),
            count: 1
        }
    );
    // Fed the same history again, a walk from it finds the three entries.
    let mut scan = Scan::new(Some(back), 25);
    let mut history = entries.clone();
    history.push(EditEntry {
        date: at("2026-01-01 10:00:03"),
        ..entries[2].clone()
    });
    scan.feed(Page {
        elements: history,
        total_elements: Some(4),
    });
    assert_eq!(scan.finish().entries.len(), 3);
    // Past the end, the stored cursor stands.
    assert_eq!(cursor_before(&entries, 9, stored), stored);
}

#[test]
fn an_export_name_gives_its_base_and_day() {
    let day = NaiveDate::from_ymd_opt(2026, 3, 14).unwrap();
    let named = |base: &str| {
        Some(ExportName {
            base: base.to_owned(),
            day,
        })
    };
    assert_eq!(export_name("base_a_2026-03-14.gw"), named("base_a"));
    assert_eq!(export_name("base-a_2026-03-14.GW"), named("base-a"));
    assert_eq!(export_name("base_a_2026-03-14 (2).gw"), named("base_a"));
    for other in [
        "base_a.gw",
        "base_a_2026-13-14.gw",
        "_2026-03-14.gw",
        "base a_2026-03-14.gw",
        "base_a_2026-03-14.ged",
        "base_a_2026-03-14 (b).gw",
        "gw",
    ] {
        assert_eq!(export_name(other), None, "{other}");
    }
}

#[test]
fn a_link_reads_again_from_the_day_of_an_older_export() {
    let (editing, media) = since_day(NaiveDate::from_ymd_opt(2026, 3, 14).unwrap());
    assert_eq!(
        editing,
        Cursor {
            at: at("2026-03-13 22:00:00"),
            count: 0
        }
    );
    assert_eq!(
        media,
        Cursor {
            at: at("2026-03-14 00:00:00"),
            count: 0
        }
    );

    let newest = Cursor {
        at: at("2026-03-15 09:00:00"),
        count: 2,
    };
    assert_eq!(link_cursor(Some(newest), Some(editing)), Some(editing));
    // An export of the day of the newest entry or later: nothing to read
    // again before the newest entry.
    let later = Cursor {
        at: at("2026-03-16 00:00:00"),
        count: 0,
    };
    assert_eq!(link_cursor(Some(newest), Some(later)), Some(newest));
    assert_eq!(link_cursor(Some(newest), None), Some(newest));
    assert_eq!(link_cursor(None, Some(editing)), Some(editing));
    assert_eq!(link_cursor(None, None), None);

    // The first sync then reads every entry of the export's day on.
    let mut scan = Scan::new(Some(editing), 25);
    let step = scan.feed(page(
        vec![
            edit(2, "2026-03-15T10:00:00+01:00", "person a", true),
            edit(2, "2026-03-14T00:30:00+01:00", "person b", true),
            edit(2, "2026-03-13T22:00:00+01:00", "person c", true),
        ],
        3,
    ));
    assert_eq!(step, Step::Done);
    let read: Vec<String> = scan
        .finish()
        .entries
        .iter()
        .filter_map(|entry| entry.person.as_ref().map(|p| p.p.clone()))
        .collect();
    assert_eq!(read, ["person a", "person b"]);
}

#[test]
fn the_outline_of_protobuf_bytes_names_fields_and_lengths_only() {
    use oxidgene_geneanet::sync::proto::read;
    use oxidgene_geneanet::sync::request::{encode, wire_outline};
    let graph = read::GraphTree {
        nodes_asc: vec![read::Node {
            id: 300,
            person: read::PersonTree {
                index: 7,
                lastname: "Branch".to_owned(),
                ..read::PersonTree::default()
            },
            ifam: None,
        }],
        ..read::GraphTree::default()
    };
    let bytes = encode(&graph);
    let outline = wire_outline(&bytes, 400);
    assert!(outline.starts_with("1:{1:v 2:{1:v 2:v 3:6u "), "{outline}");
    assert!(!outline.contains("Branch"));
    // A length past the end of its message is marked, and the walk stops.
    let mut cut = bytes.clone();
    cut.truncate(bytes.len() - 3);
    assert!(
        wire_outline(&cut, 400).contains('!'),
        "{}",
        wire_outline(&cut, 400)
    );
}

/// A graph whose bytes went through a text conversion, Latin-1 or
/// Windows-1252 read and UTF-8 written, decodes again once undone.
#[test]
fn an_answer_converted_to_text_decodes_once_the_conversion_is_undone() {
    use oxidgene_geneanet::sync::proto::read;
    use oxidgene_geneanet::sync::request::{decode, encode, undo_text_conversion};
    let graph = read::GraphTree {
        nodes_asc: vec![read::Node {
            id: -4_611_686_018_427_387_904,
            person: read::PersonTree {
                index: 123_456,
                lastname: "BRANCHÉ".repeat(20),
                firstname: "Person Ä".to_owned(),
                ..read::PersonTree::default()
            },
            ifam: Some(987_654),
        }],
        ..read::GraphTree::default()
    };
    let bytes = encode(&graph);
    let latin1: String = bytes.iter().map(|b| char::from(*b)).collect();
    assert!(decode::<read::GraphTree>(latin1.as_bytes()).is_err());
    let undone = undo_text_conversion(latin1.as_bytes()).expect("undone");
    assert_eq!(decode::<read::GraphTree>(&undone).unwrap(), graph);

    // Windows-1252 writes 0x80-0x9F as other characters.
    let cp1252: String = bytes
        .iter()
        .map(|b| match b {
            0x80 => '\u{20ac}',
            0x93 => '\u{201c}',
            0x9f => '\u{0178}',
            other => char::from(*other),
        })
        .collect();
    let undone = undo_text_conversion(cp1252.as_bytes()).expect("undone");
    assert_eq!(undone, bytes);
    // Bytes that are no text, and text that lost bytes, are left alone.
    assert_eq!(undo_text_conversion(&[0xff, 0x01]), None);
    assert_eq!(undo_text_conversion("a\u{fffd}b".as_bytes()), None);
}
