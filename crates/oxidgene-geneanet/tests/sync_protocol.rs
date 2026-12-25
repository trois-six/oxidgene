//! The saisie calls, their messages on the wire and the window's scripts
//! and replies (docs/geneanet-sync.md §3).

use oxidgene_geneanet::key::RemoteKey;
use oxidgene_geneanet::model::FacePosition;
use oxidgene_geneanet::script::{HistoryFeed, SyncReply, ipc_history, ipc_media_at, ipc_saisie};
use oxidgene_geneanet::sync::media;
use oxidgene_geneanet::sync::proto::{read, write};
use oxidgene_geneanet::sync::request::{self, Base, Mode};
use prost::Message;

use crate::sync_fixtures::remote_person;

fn base() -> Base {
    Base {
        name: "base_a".to_owned(),
        lang: "fr".to_owned(),
        sosa_reference: Some(1),
    }
}

#[test]
fn a_call_body_reads_back_as_its_message() {
    let call = base().read_family(140, 3);
    let bytes = request::body_bytes(&call.body).expect("a form body");
    let message = write::IndexPersonAndFamily::decode(bytes.as_slice()).expect("decodes");
    assert_eq!((message.index_person, message.index_family), (140, 3));
    assert_eq!(
        request::encode(&message),
        request::body_bytes("data=%2508%258C%2501%2510%2503").unwrap()
    );
    assert_eq!(request::body_bytes("nodata"), None);
    assert_eq!(request::body_bytes("data=%G0"), None);
    assert_eq!(request::body_bytes("data=%25G0"), None);
}

#[test]
fn reading_a_person_posts_its_index_as_the_website_does() {
    // The website's own call for `Index{index = 140}` sends
    // `data=%2508%258C%2501` (docs/geneanet-sync.md §3): field 1, varint
    // 140, percent-encoded twice.
    let call = base().read_person(140);
    assert_eq!(call.mode, Mode::EditPerson);
    assert_eq!(
        call.url,
        "/setup/api/index.php?sourcename=base_a&type=w&lang=fr&iz=1&arbre=edit_person"
    );
    assert_eq!(call.body, "data=%2508%258C%2501");
}

#[test]
fn every_mode_is_named_as_the_proxy_takes_it() {
    let names = [
        (Mode::EditPerson, "edit_person"),
        (Mode::EditFamily, "edit_family"),
        (Mode::EditFamilyRequest, "edit_family_request"),
        (Mode::GraphTreeV2, "graph_v2"),
        (Mode::GetConfig, "get_config"),
        (Mode::EditPersonOk, "edit_person_ok"),
        (Mode::EditFamilyOk, "edit_family_ok"),
        (Mode::AddFamilyOk, "add_family_ok"),
        (Mode::AddChildOk, "add_child_ok"),
        (Mode::AddParentsOk, "add_parents_ok"),
        (Mode::DelPersonOk, "del_person_ok"),
        (Mode::DelFamilyOk, "del_family_ok"),
    ];
    for (mode, arbre) in names {
        assert_eq!(mode.arbre(), arbre);
        assert_eq!(mode.writes(), arbre.ends_with("_ok"));
    }
    let without_reference = Base {
        sosa_reference: None,
        ..base()
    };
    assert!(!without_reference.read_config().url.contains("iz="));
    assert_eq!(without_reference.read_config().body, "data=");
}

#[test]
fn a_family_is_read_through_one_of_its_spouses() {
    let call = base().read_family(7, 5);
    assert!(call.url.ends_with("&arbre=edit_family"));
    // index_person = 7 (field 1), index_family = 5 (field 2).
    assert_eq!(call.body, "data=%2508%2507%2510%2505");
}

#[test]
fn deletions_name_their_record_as_the_website_does() {
    // del_family_ok: index_person 140 (field 1), index_family 3 (field 2);
    // del_person_ok: index 140.
    let family = base().delete_family(140, 3);
    assert!(family.url.ends_with("&arbre=del_family_ok"));
    assert_eq!(family.body, "data=%2508%258C%2501%2510%2503");
    let person = base().delete_person(140);
    assert!(person.url.ends_with("&arbre=del_person_ok"));
    assert_eq!(person.body, "data=%2508%258C%2501");
}

#[test]
fn a_family_is_written_through_one_of_its_spouses() {
    let family = write::Family {
        index: 3,
        ..write::Family::default()
    };
    let call = base().write_family(140, family);
    assert!(call.url.ends_with("&arbre=edit_family_ok"));
    let bytes = request::body_bytes(&call.body).unwrap();
    let request = write::EditFamilyOk::decode(bytes.as_slice()).unwrap();
    assert_eq!((request.index_person, request.family.index), (140, 3));
}

#[test]
fn a_key_is_resolved_with_one_generation_each_way() {
    let key = RemoteKey::named("BRANCH_A", "Person_a", 2).unwrap();
    let call = base().resolve_key(&key);
    assert!(call.url.ends_with("&arbre=graph_v2"));
    let bytes = request::body_bytes(&call.body).unwrap();
    let params = read::GraphTreeParams::decode(bytes.as_slice()).unwrap();
    assert_eq!(params.identifier_person.n.as_deref(), Some("branch a"));
    assert_eq!(params.identifier_person.p.as_deref(), Some("person a"));
    assert_eq!(params.identifier_person.oc, Some(2));
    assert_eq!(params.identifier_person.index, None);
    assert_eq!((params.nb_asc, params.nb_desc), (Some(2), Some(2)));
}

#[test]
fn a_percent_byte_before_hex_digits_survives_the_second_decoding() {
    // A string 37 bytes long that starts with `AB` holds `%`, `A`, `B`:
    // encoded once, the server's second decoding would read them as one
    // byte.
    let bytes = [0x25, b'A', b'B'];
    let data = request::form_data(&bytes);
    assert_eq!(data, "%2525AB");
    assert_eq!(
        request::body_bytes(&format!("data={data}")),
        Some(bytes.to_vec())
    );
}

#[test]
fn hand_written_bytes_decode_as_a_person() {
    // digest "d" (1), create_link LINK (2), index 7 (3), sex FEMALE (4),
    // lastname "A" (5), firstname "B" (6), occ 1 (7), death_type DEAD (14),
    // families [5] (24, unpacked), is_contemporary true (25), and the two
    // name booleans false (26, 27).
    let bytes = [
        0x0A, 0x01, b'd', // 1: digest
        0x10, 0x01, // 2: create_link
        0x18, 0x07, // 3: index
        0x20, 0x01, // 4: sex
        0x2A, 0x01, b'A', // 5: lastname
        0x32, 0x01, b'B', // 6: firstname
        0x38, 0x01, // 7: occ
        0x70, 0x01, // 14: death_type
        0xC0, 0x01, 0x05, // 24: families
        0xC8, 0x01, 0x01, // 25: is_contemporary
        0xD0, 0x01, 0x00, // 26: name_is_hidden
        0xD8, 0x01, 0x00, // 27: name_is_restricted
    ];
    let person: write::Person = request::decode(&bytes).unwrap();
    assert_eq!(person.digest, "d");
    assert_eq!(person.index, 7);
    assert_eq!(person.sex, write::Sex::Female as i32);
    assert_eq!(
        (person.lastname.as_str(), person.firstname.as_str()),
        ("A", "B")
    );
    assert_eq!(person.occ, Some(1));
    assert_eq!(person.death_type, write::DeathType::Dead as i32);
    assert_eq!(person.families, [5]);
    assert!(person.is_contemporary);
    // The access left out reads as the `.proto`'s default.
    assert_eq!(person.access(), write::Access::AccessIftitles);
    // Encoding writes the same bytes back: same numbers, same wire types,
    // the repeated integers unpacked as proto2 writes them.
    let mut again = person.clone();
    again.access = None;
    assert_eq!(again.encode_to_vec(), bytes);
}

#[test]
fn a_person_survives_encoding_and_decoding() {
    let person = remote_person();
    let decoded: write::Person = request::decode(&person.encode_to_vec()).unwrap();
    assert_eq!(decoded, person);
}

#[test]
fn a_family_answer_decodes_with_its_spouses_whole() {
    let mut mother = remote_person();
    mother.index = 8;
    mother.firstname = "Person_c".to_owned();
    mother.sex = write::Sex::Female as i32;
    let family = write::EditFamily {
        person_lastname: "BRANCH_A".to_owned(),
        person_firstname: "Person_a".to_owned(),
        family: write::Family {
            digest: String::new(),
            index: 5,
            fevents: vec![write::Fevent {
                fevent_type: Some(write::FeventName::EfamMarriage as i32),
                date: Some(crate::sync_fixtures::date(
                    1,
                    6,
                    1875,
                    write::Precision::Sure,
                )),
                place: Some("Town B".to_owned()),
                reason: None,
                note: None,
                src: None,
                witnesses: Vec::new(),
                event_perso: None,
            }],
            fsources: None,
            origin_file: Some("base_a.gw".to_owned()),
            comment: None,
            father: remote_person(),
            mother,
            children: vec![crate::sync_fixtures::link(9, "BRANCH_A", "Child_a", None)],
            old_witnesses: Vec::new(),
        },
    };
    let decoded: write::EditFamily = request::decode(&family.encode_to_vec()).unwrap();
    assert_eq!(decoded, family);
    assert_eq!(decoded.family.mother.digest.len(), 32);
}

#[test]
fn an_html_page_is_not_a_message() {
    let page = b"<!DOCTYPE html><html><body>Forbidden</body></html>";
    assert!(request::decode::<write::Person>(page).is_err());
}

#[test]
fn a_graph_gives_every_index_the_person_first() {
    let node = |id, index, n: &str, p: &str, ifam| read::Node {
        id,
        person: read::PersonTree {
            index,
            sex: read::Sex::Unknown as i32,
            lastname: String::new(),
            firstname: String::new(),
            n: n.to_owned(),
            p: p.to_owned(),
            occ: 0,
            dates: None,
            image: None,
            sosa: read::Sosa::NoSosa as i32,
            has_more_infos: false,
            baseprefix: "base_a".to_owned(),
            name_is_hidden: false,
            name_is_restricted: false,
        },
        ifam,
    };
    let graph = read::GraphTree {
        nodes_asc: vec![
            node(1, 7, "branch a", "person a", None),
            node(2, 3, "branch a", "father a", None),
        ],
        edges_asc: Vec::new(),
        nodes_desc: vec![
            node(3, 8, "branch b", "person c", Some(5)),
            node(4, 9, "", "", Some(5)),
        ],
        edges_desc: Vec::new(),
        nodes_siblings: Vec::new(),
        nodes_siblings_before: Vec::new(),
        nodes_siblings_after: Vec::new(),
    };
    let decoded: read::GraphTree = request::decode(&graph.encode_to_vec()).unwrap();
    let located = request::indexes(&decoded);
    assert_eq!(located.len(), 4);
    assert_eq!(located[0].index, 7);
    assert_eq!(
        located[0].key.as_ref().unwrap().to_string(),
        "branch a|person a|"
    );
    assert_eq!(located[2].family_index, Some(5));
    // A hidden name has no key: only its index tells it apart.
    assert_eq!(located[3].key, None);
}

#[test]
fn the_saisie_script_posts_the_call_paced_and_answers_in_base64() {
    let call = base().read_person(140);
    let script = ipc_saisie(42, &call);
    assert!(script.contains("method: 'POST'"));
    assert!(script.contains("X-Requested-With"));
    assert!(script.contains("application/x-www-form-urlencoded"));
    assert!(script.contains("credentials: 'same-origin'"));
    assert!(script.contains(r#""data=%2508%258C%2501""#));
    assert!(script.contains("kind: 'saisie', id: 42"));
    // Paced in the page: one request at a time, a second apart.
    assert!(script.contains("window.__oxidgeneSync"));
    assert!(script.contains("state.last + 1000"));
    assert!(script.contains("encode(answer.bytes)"));
}

#[test]
fn the_history_script_reads_one_page_paced() {
    let script = ipc_history(3, HistoryFeed::Media, "base_a", 25, 50);
    assert!(script.contains(r#""/my-tree/api/history/media?basename=base_a&limit=25&offset=50""#));
    assert!(script.contains("kind: 'history', id: 3"));
    assert!(script.contains("state.last + 1000"));
    assert!(!script.contains("method: 'POST'"));
    let editing = ipc_history(4, HistoryFeed::Editing, "base_a", 25, 0);
    assert!(editing.contains("/my-tree/api/history/editing?basename=base_a"));
}

#[test]
fn the_window_replies_parse_into_bytes_or_an_error() {
    let ok: SyncReply =
        serde_json::from_str(r#"{"kind":"saisie","id":42,"status":200,"data":"CIwB"}"#).unwrap();
    let SyncReply::Saisie(answer) = ok else {
        panic!("a saisie reply");
    };
    assert_eq!(answer.id, 42);
    assert_eq!(answer.bytes().unwrap(), [0x08, 0x8C, 0x01]);

    let refused: SyncReply =
        serde_json::from_str(r#"{"kind":"history","id":3,"status":403,"error":"HTTP 403"}"#)
            .unwrap();
    let SyncReply::History(answer) = refused else {
        panic!("a history reply");
    };
    assert!(answer.data().unwrap_err().to_string().contains("HTTP 403"));
}

#[test]
fn an_upload_is_private_and_carries_its_pages_in_order() {
    let page = |name: &str| (name.to_owned(), "image/png".to_owned(), "AAAA".to_owned());
    let call = media::upload("Letter", None, vec![page("a.png"), page("b.png")]);
    assert_eq!(call.url, "/media/api/deposits");
    assert_eq!(call.form.method, "POST");
    let private = ("deposit[private]".to_owned(), "1".to_owned());
    assert!(call.form.fields.contains(&private), "{call:?}");
    let files: Vec<(&str, &str)> = call
        .form
        .files
        .iter()
        .map(|file| (file.field.as_str(), file.name.as_str()))
        .collect();
    assert_eq!(
        files,
        [
            ("deposit[views][0][uploadedFile]", "a.png"),
            ("deposit[views][1][uploadedFile]", "b.png"),
        ]
    );
}

#[test]
fn a_reference_carries_its_person_and_its_box_in_whole_percentages() {
    let person = media::Referenced {
        first_name: "Person A",
        surname: "Branch A",
        key: "branch a|person a|0",
        public: false,
    };
    let face = FacePosition {
        x1: 10.4,
        y1: 20.6,
        x2: 30.0,
        y2: 140.0,
    };
    let call = media::link(5, 50, &person, Some(&face));
    assert_eq!(call.url, "/media/api/deposits/5/views/50/references");
    let value = |name: &str| {
        let field = call.form.fields.iter().find(|(field, _)| field == name);
        field.map(|(_, value)| value.as_str())
    };
    assert_eq!(
        value("reference[geneweb][ref]"),
        Some("branch a|person a|0")
    );
    assert_eq!(value("reference[geneweb][public]"), Some("0"));
    assert_eq!(value("reference[face][position][x1]"), Some("10"));
    assert_eq!(value("reference[face][position][y1]"), Some("21"));
    assert_eq!(value("reference[face][position][y2]"), Some("100"));
}

#[test]
fn the_media_script_sends_to_the_media_api_alone() {
    let form = serde_json::to_string(&media::delete_deposit(5).form).unwrap();
    let script = ipc_media_at(7, "/media/api/deposits/5", &form);
    assert!(script.contains(r#"const url = "/media/api/deposits/5""#));
    assert!(script.contains("kind: 'media', id: 7"));
    assert!(script.contains("window.__oxidgeneSync"));
    for elsewhere in ["https://example.com/", "/media/api/../account"] {
        let script = ipc_media_at(7, elsewhere, &form);
        assert!(script.contains(r#"const url = """#), "{elsewhere}");
        assert!(!script.contains(elsewhere));
    }
}

/// What Geneanet says of a write it refuses is read out of its answer,
/// wherever the form's errors are.
#[test]
fn a_refusal_says_why() {
    use oxidgene_geneanet::sync::media::refusal;
    let nested = r#"{"code":400,"message":"Validation Failed","errors":{"children":
        {"title":{"errors":["Too long"]},"type":[],"views":{"children":[{"errors":["Too long"]}]}}}}"#;
    let said = refusal(nested).unwrap();
    assert!(
        said.contains("Validation Failed") && said.contains("Too long"),
        "{said}"
    );
    assert_eq!(said.matches("Too long").count(), 1);
    assert_eq!(refusal(r#"{"code":400}"#), None);
    assert_eq!(refusal("<html>Bad request</html>"), None);
    assert_eq!(refusal(""), None);
    let long = format!(r#"{{"message":"{}"}}"#, "é".repeat(900));
    assert_eq!(refusal(&long).unwrap().chars().count(), 300);
}

/// Geneanet refuses a long title: it is sent without its middle, its end
/// whole, cut between words.
#[test]
fn a_long_title_is_sent_without_its_middle() {
    use oxidgene_geneanet::sync::media::{short_title, upload};
    let act = "AD00 - Town A - Parish-of-Saint-A-and-Saint-B - BMS - 1700-1710 - 1MI 100 R2 - vue 12d/345";
    let short = short_title(act);
    assert_eq!(
        short,
        "AD00 - Town A … BMS - 1700-1710 - 1MI 100 R2 - vue 12d/345"
    );
    assert_eq!(short_title("Group picture"), "Group picture");
    let exact = "é".repeat(70);
    assert_eq!(short_title(&exact), exact);
    for long in [
        "é".repeat(71),
        "a ".repeat(200),
        "word ".repeat(40),
        act.repeat(3),
    ] {
        let short = short_title(&long);
        assert!(
            short.chars().count() <= 70 && short.contains('…'),
            "{short}"
        );
    }
    let sent = upload(act, None, Vec::new()).form.fields;
    assert!(
        sent.contains(&("deposit[title]".to_owned(), short)),
        "{sent:?}"
    );
}

/// A deposit has the type of Geneanet's that its document's category is, one
/// Geneanet's own list holds.
#[test]
fn a_deposit_has_the_type_of_its_category() {
    use oxidgene_core::enums::DocumentCategory as Category;
    use oxidgene_geneanet::sync::media::{deposit_type, upload};
    assert_eq!(deposit_type(Some(Category::CivilRecord)), "etat_civil");
    assert_eq!(deposit_type(Some(Category::ParishRecord)), "etat_civil");
    assert_eq!(
        deposit_type(Some(Category::MilitaryArchive)),
        "doc_militaire"
    );
    assert_eq!(deposit_type(None), "autres");
    let sent = upload("Act", Some(Category::Census), Vec::new())
        .form
        .fields;
    assert!(sent.contains(&("deposit[type]".to_owned(), "recensement".to_owned())));
}
