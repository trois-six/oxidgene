//! What the pages read in one answer, on REST and GraphQL alike: portraits
//! and SOSA marks riding with pedigrees and search rows, the default
//! pedigree, the couple bundle, the media viewer's bundle, the home page's
//! batched recent persons, the dictionary's inline source list and the base
//! map's cache validator.
//!
//! The tree is the fictitious family-blocks fixture: block 0's root,
//! "Anchor", is the SOSA root, with parents, grandparents, two siblings and
//! a wife.

use crate::common;

use axum::http::{Method, StatusCode, header};
#[cfg(feature = "graphql")]
use common::populated::{png, upload_page};
use common::{all_profiles, family_blocks_tree, ok, setup_db};
#[cfg(feature = "graphql")]
use common::{gql_ok, send};
use serde_json::{Value, json};

#[cfg(feature = "graphql")]
/// A person of the fixture by given name; their id.
fn person(profiles: &[Value], given: &str) -> String {
    profiles
        .iter()
        .find(|p| p["primary_name"]["given_names"] == given)
        .unwrap_or_else(|| panic!("no {given}"))["person_id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// A remote picture as `person_id`'s portrait; its page id.
async fn remote_portrait(app: &axum::Router, tree: &str, person_id: &str) -> String {
    let document = ok(
        app,
        Method::POST,
        &format!("/api/v1/trees/{tree}/media/document"),
        Some(json!({ "title": "Portrait" })),
    )
    .await;
    let page = ok(
        app,
        Method::POST,
        &format!("/api/v1/trees/{tree}/media"),
        Some(json!({
            "document_id": document["id"],
            "file_name": "portrait.jpg",
            "mime_type": "image/jpeg",
            "file_path": "https://archives.example.invalid/portrait.jpg",
            "file_size": 0
        })),
    )
    .await;
    let page_id = page["id"].as_str().unwrap().to_string();
    ok(
        app,
        Method::PUT,
        &format!("/api/v1/trees/{tree}/persons/{person_id}/portrait"),
        Some(json!({ "media_id": page_id })),
    )
    .await;
    page_id
}

struct Fixture {
    app: axum::Router,
    tree: String,
    anchor: String,
    profiles: Vec<Value>,
}

async fn fixture() -> Fixture {
    let db = setup_db().await;
    let app = common::app_on(db.clone());
    let (tree, anchor) = family_blocks_tree(&app, &db, 2).await;
    let profiles = all_profiles(&app, &tree).await;
    Fixture {
        app,
        tree,
        anchor,
        profiles,
    }
}

#[cfg(feature = "graphql")]
const PORTRAIT_URL: &str = "https://archives.example.invalid/portrait.jpg";

#[cfg(feature = "graphql")]
#[tokio::test]
async fn pedigree_nodes_carry_their_portrait_and_sosa_mark() {
    let f = fixture().await;
    assert_eq!(person(&f.profiles, "Anchor"), f.anchor);
    remote_portrait(&f.app, &f.tree, &f.anchor).await;

    let pedigree = ok(
        &f.app,
        Method::GET,
        &format!(
            "/api/v1/trees/{}/pedigree/{}?ancestor_depth=2&descendant_depth=1",
            f.tree, f.anchor
        ),
        None,
    )
    .await;
    let nodes = pedigree["persons"].as_object().unwrap();
    let anchor = &nodes[&f.anchor];
    assert_eq!(anchor["sosa_ancestor"], true);
    assert_eq!(anchor["portrait"]["source"]["kind"], "remote");
    assert_eq!(anchor["portrait"]["source"]["url"], PORTRAIT_URL);
    let ancestors = nodes
        .values()
        .filter(|node| node["sosa_ancestor"] == true)
        .count();
    // The anchor, two parents, four grandparents.
    assert_eq!(ancestors, 7, "{pedigree}");
    assert!(
        nodes
            .values()
            .filter(|node| node["person_id"] != f.anchor.as_str())
            .all(|node| node.get("portrait").is_none()),
        "{pedigree}"
    );

    let data = gql_ok(
        &f.app,
        r#"query($t: ID!, $r: ID!) { pedigree(treeId: $t, rootPersonId: $r, ancestorDepth: 2, descendantDepth: 1) {
            nodes { personId sosaAncestor portrait { source { kind url } } } } }"#,
        json!({ "t": f.tree, "r": f.anchor }),
    )
    .await;
    let nodes = data["pedigree"]["nodes"].as_array().unwrap();
    let anchor = nodes
        .iter()
        .find(|n| n["personId"] == f.anchor.as_str())
        .unwrap();
    assert_eq!(anchor["sosaAncestor"], true);
    assert_eq!(anchor["portrait"]["source"]["url"], PORTRAIT_URL);
    assert_eq!(
        nodes.iter().filter(|n| n["sosaAncestor"] == true).count(),
        7
    );
}

/// `pedigree` without what may differ between two assemblies of the same
/// window: when it was built, and the order spouses were met in.
fn comparable(mut pedigree: Value) -> Value {
    pedigree.as_object_mut().unwrap().remove("built_at");
    for family in pedigree["families"].as_object_mut().unwrap().values_mut() {
        family["spouse_ids"]
            .as_array_mut()
            .unwrap()
            .sort_by_key(Value::to_string);
    }
    pedigree
}

/// A batch of pedigrees shares its walks and reads between its roots, whose
/// windows overlap here — parents, siblings, spouses — and still gives each
/// root what it gets asked alone: request order kept, a root asked twice
/// answered twice, a deleted root and another tree's person left out.
#[tokio::test]
async fn a_batch_of_pedigrees_draws_each_as_alone() {
    let f = fixture().await;
    remote_portrait(&f.app, &f.tree, &f.anchor).await;
    let other_tree = common::new_tree(&f.app, "Other").await;
    let stranger = common::new_person(&f.app, &other_tree).await;
    let deleted = common::new_person(&f.app, &f.tree).await;
    let tree = |path: &str| format!("/api/v1/trees/{}{path}", f.tree);
    ok(
        &f.app,
        Method::DELETE,
        &tree(&format!("/persons/{deleted}")),
        None,
    )
    .await;

    let persons: Vec<String> = f
        .profiles
        .iter()
        .map(|p| p["person_id"].as_str().unwrap().to_string())
        .collect();
    let mut roots = persons.clone();
    roots.insert(3, deleted);
    roots.insert(5, stranger);
    roots.push(f.anchor.clone());
    for (up, down) in [(2, 1), (5, 3), (0, 0)] {
        let batch = ok(
            &f.app,
            Method::POST,
            &tree("/pedigrees"),
            Some(
                json!({ "root_person_ids": roots, "ancestor_depth": up, "descendant_depth": down }),
            ),
        )
        .await;
        let batch = batch.as_array().unwrap();
        let answered: Vec<&str> = batch
            .iter()
            .map(|entry| entry["root_person_id"].as_str().unwrap())
            .collect();
        let expected: Vec<&str> = persons
            .iter()
            .chain([&f.anchor])
            .map(String::as_str)
            .collect();
        assert_eq!(answered, expected, "depth {up}/{down}");
        for entry in batch {
            let root = entry["root_person_id"].as_str().unwrap();
            let alone = ok(
                &f.app,
                Method::GET,
                &tree(&format!(
                    "/pedigree/{root}?ancestor_depth={up}&descendant_depth={down}"
                )),
                None,
            )
            .await;
            assert_eq!(
                comparable(entry["pedigree"].clone()),
                comparable(alone),
                "{root} at depth {up}/{down}"
            );
        }
    }
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn the_default_pedigree_is_drawn_around_the_sosa_root() {
    let f = fixture().await;
    let pedigree = ok(
        &f.app,
        Method::GET,
        &format!(
            "/api/v1/trees/{}/pedigree?ancestor_depth=1&descendant_depth=0",
            f.tree
        ),
        None,
    )
    .await;
    assert_eq!(pedigree["root_person_id"], f.anchor);
    let data = gql_ok(
        &f.app,
        r#"query($t: ID!) { pedigree(treeId: $t, ancestorDepth: 1, descendantDepth: 0) { rootPersonId } }"#,
        json!({ "t": f.tree }),
    )
    .await;
    assert_eq!(data["pedigree"]["rootPersonId"], f.anchor);

    // A tree without anyone has no pedigree.
    let empty = common::new_tree(&f.app, "Empty").await;
    let (status, body) = send(
        &f.app,
        Method::GET,
        &format!("/api/v1/trees/{empty}/pedigree?ancestor_depth=1&descendant_depth=0"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let response = common::gql(
        &f.app,
        r#"query($t: ID!) { pedigree(treeId: $t, ancestorDepth: 1, descendantDepth: 0) { rootPersonId } }"#,
        json!({ "t": empty }),
    )
    .await;
    assert_eq!(common::gql_error_code(&response), "NOT_FOUND");
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn search_rows_carry_their_portrait() {
    let f = fixture().await;
    remote_portrait(&f.app, &f.tree, &f.anchor).await;
    let found = ok(
        &f.app,
        Method::GET,
        &format!("/api/v1/trees/{}/persons/search?q=Anchor", f.tree),
        None,
    )
    .await;
    let row = &found["entries"][0];
    assert_eq!(row["person_id"], f.anchor);
    assert_eq!(row["portrait"]["source"]["url"], PORTRAIT_URL);
    let data = gql_ok(
        &f.app,
        r#"query($t: ID!) { searchPersons(treeId: $t, query: "Anchor") { entries { personId portrait { source { url } } } } }"#,
        json!({ "t": f.tree }),
    )
    .await;
    assert_eq!(
        data["searchPersons"]["entries"][0]["portrait"]["source"]["url"],
        PORTRAIT_URL
    );
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_person_bundle_carries_the_portrait_and_the_sosa_marks() {
    let f = fixture().await;
    remote_portrait(&f.app, &f.tree, &f.anchor).await;
    let bundle = ok(
        &f.app,
        Method::GET,
        &format!(
            "/api/v1/trees/{}/persons/{}/detail-bundle",
            f.tree, f.anchor
        ),
        None,
    )
    .await;
    assert_eq!(bundle["portrait"]["source"]["url"], PORTRAIT_URL);
    // The anchor and both parents are in the bundle and marked; the
    // siblings and the wife are in it and are not.
    let marked = bundle["sosa_ancestor_ids"].as_array().unwrap();
    assert_eq!(marked.len(), 3, "{marked:?}");
    assert!(marked.contains(&json!(f.anchor)));
    assert!(bundle["persons"].as_array().unwrap().len() > 3);

    let data = gql_ok(
        &f.app,
        r#"query($t: ID!, $p: ID!) { personDetailBundle(treeId: $t, personId: $p) { sosaAncestorIds portrait { source { url } } } }"#,
        json!({ "t": f.tree, "p": f.anchor }),
    )
    .await;
    assert_eq!(
        data["personDetailBundle"]["sosaAncestorIds"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        data["personDetailBundle"]["portrait"]["source"]["url"],
        PORTRAIT_URL
    );
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_couple_bundle_holds_the_family_its_spouses_notes_and_media() {
    let f = fixture().await;
    let anchor_profile = f
        .profiles
        .iter()
        .find(|p| p["person_id"] == f.anchor.as_str())
        .unwrap();
    let family = anchor_profile["families_as_spouse"][0]["family_id"]
        .as_str()
        .unwrap()
        .to_string();
    for (owner, text) in [
        ("family_id", "About the couple"),
        ("person_id", "About him"),
    ] {
        let id = if owner == "family_id" {
            &family
        } else {
            &f.anchor
        };
        ok(
            &f.app,
            Method::POST,
            &format!("/api/v1/trees/{}/notes", f.tree),
            Some(json!({ owner: id, "text": text })),
        )
        .await;
    }
    let document = ok(
        &f.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media/document", f.tree),
        Some(json!({ "title": "Wedding" })),
    )
    .await;
    ok(
        &f.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media-links", f.tree),
        Some(json!({ "media_id": document["id"], "family_id": family })),
    )
    .await;

    let bundle = ok(
        &f.app,
        Method::GET,
        &format!("/api/v1/trees/{}/families/{family}/detail-bundle", f.tree),
        None,
    )
    .await;
    assert_eq!(bundle["family"]["id"], family);
    let spouses = bundle["spouses"].as_array().unwrap();
    assert_eq!(spouses.len(), 2);
    let persons = bundle["persons"].as_array().unwrap();
    assert_eq!(persons.len(), 2);
    for (spouse, person) in spouses.iter().zip(persons) {
        assert!(
            person["persons"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["id"] == spouse["person_id"])
        );
    }
    let notes: Vec<&str> = bundle["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|note| note["text"].as_str().unwrap())
        .collect();
    assert_eq!(notes, ["About the couple", "About him"]);
    assert_eq!(bundle["media"][0]["id"], document["id"]);
    assert_eq!(bundle["gallery"]["media"][0]["media_id"], document["id"]);

    let data = gql_ok(
        &f.app,
        r#"query($t: ID!, $f: ID!) { coupleDetailBundle(treeId: $t, familyId: $f) {
            family { id } spouses { personId } persons { sosaNumber } notes { text } media { media { id } } } }"#,
        json!({ "t": f.tree, "f": family }),
    )
    .await;
    let couple = &data["coupleDetailBundle"];
    assert_eq!(couple["family"]["id"], family);
    assert_eq!(couple["persons"].as_array().unwrap().len(), 2);
    assert_eq!(couple["notes"].as_array().unwrap().len(), 2);
    assert_eq!(couple["media"][0]["media"]["id"], document["id"]);

    // A family of another tree, or none, is not found on either surface.
    let missing = uuid::Uuid::now_v7();
    let (status, _) = send(
        &f.app,
        Method::GET,
        &format!("/api/v1/trees/{}/families/{missing}/detail-bundle", f.tree),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let response = common::gql(
        &f.app,
        r#"query($t: ID!, $f: ID!) { coupleDetailBundle(treeId: $t, familyId: $f) { family { id } } }"#,
        json!({ "t": f.tree, "f": missing }),
    )
    .await;
    assert_eq!(common::gql_error_code(&response), "NOT_FOUND");
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_media_viewer_bundle_holds_the_document_its_page_and_their_relations() {
    let f = fixture().await;
    let t = |path: &str| format!("/api/v1/trees/{}{path}", f.tree);
    let anchor_profile = f
        .profiles
        .iter()
        .find(|p| p["person_id"] == f.anchor.as_str())
        .unwrap();
    let family = anchor_profile["families_as_spouse"][0]["family_id"]
        .as_str()
        .unwrap()
        .to_string();
    let others: Vec<String> = f
        .profiles
        .iter()
        .map(|p| p["person_id"].as_str().unwrap().to_string())
        .filter(|id| *id != f.anchor)
        .take(2)
        .collect();
    let (named, identified) = (&others[0], &others[1]);
    let document = ok(
        &f.app,
        Method::POST,
        &t("/media/document"),
        Some(json!({ "title": "Register" })),
    )
    .await;
    let document = document["id"].as_str().unwrap().to_string();
    let first = upload_page(&f.app, &f.tree, &document, &png(64, 48)).await;
    let second = upload_page(&f.app, &f.tree, &document, &png(64, 48)).await;
    let second = second["id"].as_str().unwrap().to_string();
    for (media, text) in [(&document, "Water-damaged"), (&second, "Folio two")] {
        let note = json!({ "media_id": media, "text": text });
        ok(&f.app, Method::POST, &t("/notes"), Some(note)).await;
    }
    for (media, owner, id) in [
        (&document, "person_id", &f.anchor),
        (&document, "family_id", &family),
        (&second, "person_id", named),
    ] {
        let link = json!({ "media_id": media, owner: id });
        ok(&f.app, Method::POST, &t("/media-links"), Some(link)).await;
    }
    let crop = json!({ "x": 2, "y": 2, "width": 20, "height": 20, "person_id": identified });
    let vignettes = t(&format!("/media/{second}/vignettes"));
    let vignette = ok(&f.app, Method::POST, &vignettes, Some(crop)).await;
    let viewer_of = |media: &str, query: &str| t(&format!("/media/{media}/viewer-bundle{query}"));

    // Opened on the document: its first page, which holds nothing of its own.
    let bundle = ok(&f.app, Method::GET, &viewer_of(&document, ""), None).await;
    assert_eq!(bundle["media"]["id"], document.as_str());
    assert_eq!(bundle["page"], 0);
    let pages: Vec<&Value> = bundle["pages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|page| &page["id"])
        .collect();
    assert_eq!(pages, [&first["id"], &json!(second)]);
    assert_eq!(bundle["note"]["text"], "Water-damaged");
    assert!(bundle["page_note"].is_null());
    assert_eq!(bundle["links"].as_array().unwrap().len(), 2);
    assert!(bundle["vignettes"].as_array().unwrap().is_empty());

    // Opened on its second page, the document opens there: the page's
    // transcript, links, region and the names they all mention come along.
    let bundle = ok(&f.app, Method::GET, &viewer_of(&second, ""), None).await;
    assert_eq!(bundle["media"]["id"], document.as_str());
    assert_eq!(bundle["page"], 1);
    assert_eq!(bundle["page_note"]["text"], "Folio two");
    assert_eq!(bundle["links"].as_array().unwrap().len(), 3);
    assert_eq!(bundle["vignettes"][0]["id"], vignette["id"]);
    let named_ids: std::collections::HashSet<&str> = bundle["labels"]["names"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name["person_id"].as_str().unwrap())
        .collect();
    for id in [&f.anchor, named, identified] {
        assert!(named_ids.contains(id.as_str()), "{id} is named");
    }
    assert_eq!(bundle["labels"]["spouses"].as_array().unwrap().len(), 2);
    let persons = bundle["persons"].as_array().unwrap();
    assert_eq!(persons.len(), 2, "the attached persons, not the identified");
    assert!(persons.iter().all(|person| person["sex"].is_string()));
    assert_eq!(bundle["gallery"]["media"][0]["media_id"], second.as_str());
    assert_eq!(
        bundle["gallery"]["vignettes"][0]["vignette_id"],
        vignette["id"]
    );

    // A page asked for past the last is the last.
    let clamped = ok(&f.app, Method::GET, &viewer_of(&document, "?page=9"), None).await;
    assert_eq!(clamped["page"], 1);
    assert_eq!(clamped["page_note"]["text"], "Folio two");

    let data = gql_ok(
        &f.app,
        r#"query($t: ID!, $m: ID!) { mediaViewerBundle(treeId: $t, mediaId: $m, page: 1) {
            media { id } pages { id } page note { text } pageNote { text } place { id }
            links { mediaId } vignettes { id } labels { names { personId } spouses { personId } }
            persons { personId sex portrait { crop { x } } }
            gallery { media { mediaId } vignettes { vignetteId } } } }"#,
        json!({ "t": f.tree, "m": document }),
    )
    .await;
    let viewer = &data["mediaViewerBundle"];
    assert_eq!(viewer["media"]["id"], document.as_str());
    assert_eq!(viewer["page"], 1);
    assert_eq!(viewer["note"]["text"], "Water-damaged");
    assert_eq!(viewer["pageNote"]["text"], "Folio two");
    assert_eq!(viewer["links"].as_array().unwrap().len(), 3);
    assert_eq!(viewer["vignettes"][0]["id"], vignette["id"]);
    assert_eq!(viewer["persons"].as_array().unwrap().len(), 2);
    assert_eq!(
        viewer["gallery"]["vignettes"][0]["vignetteId"],
        vignette["id"]
    );

    // A media of another tree, or none, is not found on either surface.
    let other = common::new_tree(&f.app, "Other").await;
    let missing = uuid::Uuid::now_v7().to_string();
    for (tree, media) in [(&other, &document), (&f.tree, &missing)] {
        let (status, _) = send(
            &f.app,
            Method::GET,
            &format!("/api/v1/trees/{tree}/media/{media}/viewer-bundle"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let response = common::gql(
            &f.app,
            r#"query($t: ID!, $m: ID!) { mediaViewerBundle(treeId: $t, mediaId: $m) { page } }"#,
            json!({ "t": tree, "m": media }),
        )
        .await;
        assert_eq!(common::gql_error_code(&response), "NOT_FOUND");
    }
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn the_recent_persons_of_several_trees_come_in_one_answer() {
    let f = fixture().await;
    let other = common::new_tree(&f.app, "Other").await;
    let someone = common::new_person(&f.app, &other).await;
    let gone = common::new_tree(&f.app, "Gone").await;
    ok(
        &f.app,
        Method::DELETE,
        &format!("/api/v1/trees/{gone}"),
        None,
    )
    .await;
    ok(
        &f.app,
        Method::PUT,
        &format!("/api/v1/trees/{}/persons/{}", f.tree, f.anchor),
        Some(json!({ "sex": "male" })),
    )
    .await;

    let batch = ok(
        &f.app,
        Method::GET,
        &format!(
            "/api/v1/trees/recent-persons?tree_ids={},{gone},{other}&limit=3",
            f.tree
        ),
        None,
    )
    .await;
    let trees = batch.as_array().unwrap();
    assert_eq!(trees.len(), 2, "the deleted tree is left out: {batch}");
    assert_eq!(trees[0]["tree_id"], f.tree);
    assert_eq!(trees[0]["persons"][0]["person_id"], f.anchor);
    assert_eq!(trees[1]["tree_id"], other);
    assert_eq!(trees[1]["persons"][0]["person_id"], someone);

    let (status, _) = send(
        &f.app,
        Method::GET,
        "/api/v1/trees/recent-persons?tree_ids=not-an-id",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let data = gql_ok(
        &f.app,
        r#"query($ids: [ID!]!) { recentPersonsOfTrees(treeIds: $ids, limit: 3) { treeId persons { personId } } }"#,
        json!({ "ids": [f.tree, gone, other] }),
    )
    .await;
    let trees = data["recentPersonsOfTrees"].as_array().unwrap();
    assert_eq!(trees.len(), 2);
    assert_eq!(trees[0]["persons"][0]["personId"], f.anchor);
}

/// The home page asks the recent persons of every tree of its list, up to a
/// page of 100: the batch takes as many, and refuses one more on both
/// surfaces.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn the_recent_persons_batch_takes_a_whole_page_of_trees() {
    let f = fixture().await;
    let page: Vec<String> = (0..100).map(|_| uuid::Uuid::now_v7().to_string()).collect();
    let (status, _) = send(
        &f.app,
        Method::GET,
        &format!(
            "/api/v1/trees/recent-persons?tree_ids={}&limit=3",
            page.join(",")
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let data = gql_ok(
        &f.app,
        r#"query($ids: [ID!]!) { recentPersonsOfTrees(treeIds: $ids, limit: 3) { treeId } }"#,
        json!({ "ids": page }),
    )
    .await;
    assert!(data["recentPersonsOfTrees"].as_array().unwrap().is_empty());

    let mut over = page.clone();
    over.push(uuid::Uuid::now_v7().to_string());
    let (status, _) = send(
        &f.app,
        Method::GET,
        &format!(
            "/api/v1/trees/recent-persons?tree_ids={}&limit=3",
            over.join(",")
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let response = common::gql(
        &f.app,
        r#"query($ids: [ID!]!) { recentPersonsOfTrees(treeIds: $ids, limit: 3) { treeId } }"#,
        json!({ "ids": over }),
    )
    .await;
    assert_eq!(common::gql_error_code(&response), "VALIDATION_ERROR");
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn the_last_source_level_comes_with_its_sources() {
    let f = fixture().await;
    let level = ok(
        &f.app,
        Method::GET,
        &format!("/api/v1/trees/{}/dictionary/sources/groups", f.tree),
        None,
    )
    .await;
    assert!(level["groups"].as_array().unwrap().is_empty(), "{level}");
    let titles: Vec<&str> = level["sources"]
        .as_array()
        .expect("the sources come with the last level")
        .iter()
        .map(|entry| entry["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["Parish register 0", "Parish register 1"]);
    // The same entries as the plain list, their repositories included.
    assert!(level["sources"][0]["repositories"].is_array(), "{level}");

    let data = gql_ok(
        &f.app,
        r#"query($t: ID!) { dictionarySourceDrill(treeId: $t) { groups { label } sources { count repositories source { title } } } }"#,
        json!({ "t": f.tree }),
    )
    .await;
    let sources = data["dictionarySourceDrill"]["sources"].as_array().unwrap();
    assert_eq!(sources.len(), 2);
    assert!(sources[0]["repositories"].is_array(), "{data}");
}

/// The base map is versioned by a digest of the embedded file: kept by
/// anyone for a year at its version, redirected there from any other
/// (docs/architecture.md §4.3).
#[tokio::test]
async fn the_base_map_is_immutable_at_its_version() {
    let db = setup_db().await;
    let app = common::app_on(db);
    let request = |uri: &str| {
        axum::http::Request::builder()
            .uri(uri)
            .body(axum::body::Body::empty())
            .unwrap()
    };
    use tower::ServiceExt as _;
    let response = app
        .clone()
        .oneshot(request("/api/v1/reference/basemap"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let current = response.headers()[header::LOCATION]
        .to_str()
        .unwrap()
        .to_string();
    let version = current
        .strip_prefix("/api/v1/reference/basemap?v=")
        .unwrap();
    assert_eq!(version, oxidgene_service::reference::basemap_version());
    assert_eq!(version.len(), 16);
    let response = app.oneshot(request(&current)).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "public, max-age=31536000, immutable"
    );
    assert!(response.headers().get(header::ETAG).is_none());
}

#[cfg(feature = "graphql")]
/// A source cited for an event of `person_id`, held at a repository under a
/// call number and with a remote page linked to it.
async fn held_source(app: &axum::Router, tree: &str, person_id: &str) {
    held_source_at(
        app,
        tree,
        person_id,
        "https://archives.example.invalid/ark:/99999/a1/v4",
    )
    .await;
}

#[cfg(feature = "graphql")]
/// [`held_source`], its remote page stored as `file_path`.
async fn held_source_at(app: &axum::Router, tree: &str, person_id: &str, file_path: &str) {
    let post = |path: String, body: Value| async move {
        ok(app, Method::POST, &path, Some(body)).await["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let source = post(
        format!("/api/v1/trees/{tree}/sources"),
        json!({ "title": "Registres paroissiaux" }),
    )
    .await;
    let repository = post(
        format!("/api/v1/trees/{tree}/repositories"),
        json!({ "name": "Archives de l'Exampleshire", "website": "https://archives.example.invalid" }),
    )
    .await;
    post(
        format!("/api/v1/trees/{tree}/sources/{source}/repositories"),
        json!({ "repository_id": repository, "call_number": "4 E 99" }),
    )
    .await;
    let event = post(
        format!("/api/v1/trees/{tree}/events"),
        json!({ "event_type": "baptism", "date_value": "1750", "person_id": person_id }),
    )
    .await;
    post(
        format!("/api/v1/trees/{tree}/citations"),
        json!({ "source_id": source, "event_id": event, "page": "vue 4" }),
    )
    .await;
    let document = post(
        format!("/api/v1/trees/{tree}/media/document"),
        json!({ "title": "4 E 99, vue 4" }),
    )
    .await;
    post(
        format!("/api/v1/trees/{tree}/media"),
        json!({
            "document_id": document,
            "file_name": "view.jpg",
            "mime_type": "image/jpeg",
            "file_path": file_path,
            "file_size": 0
        }),
    )
    .await;
    post(
        format!("/api/v1/trees/{tree}/media-links"),
        json!({ "media_id": document, "source_id": source }),
    )
    .await;
}

/// A remote page stored with surrounding blanks is still a remote page: it
/// is offered, trimmed, among the addresses that recognize archive
/// citations — on both surfaces.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_remote_page_stored_with_blanks_is_still_a_source_address() {
    let f = fixture().await;
    held_source_at(
        &f.app,
        &f.tree,
        &f.anchor,
        "  https://archives.example.invalid/ark:/99999/a1/v7 ",
    )
    .await;
    let bundle = ok(
        &f.app,
        Method::GET,
        &format!(
            "/api/v1/trees/{}/persons/{}/detail-bundle",
            f.tree, f.anchor
        ),
        None,
    )
    .await;
    assert_eq!(
        bundle["source_links"][0]["url"], "https://archives.example.invalid/ark:/99999/a1/v7",
        "{bundle}"
    );

    let data = gql_ok(
        &f.app,
        r#"query($t: ID!, $p: ID!) { personDetailBundle(treeId: $t, personId: $p) {
            sourceLinks { url } } }"#,
        json!({ "t": f.tree, "p": f.anchor }),
    )
    .await;
    assert_eq!(
        data["personDetailBundle"]["sourceLinks"][0]["url"],
        bundle["source_links"][0]["url"]
    );
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_person_bundle_carries_what_recognizes_archive_citations() {
    let f = fixture().await;
    held_source(&f.app, &f.tree, &f.anchor).await;
    let bundle = ok(
        &f.app,
        Method::GET,
        &format!(
            "/api/v1/trees/{}/persons/{}/detail-bundle",
            f.tree, f.anchor
        ),
        None,
    )
    .await;
    let holding = &bundle["source_holdings"][0];
    assert_eq!(holding["name"], "Archives de l'Exampleshire");
    assert_eq!(holding["call_number"], "4 E 99");
    assert_eq!(holding["website"], "https://archives.example.invalid");
    assert_eq!(
        bundle["source_links"][0]["url"],
        "https://archives.example.invalid/ark:/99999/a1/v4"
    );
    let cited = bundle["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|source| source["title"] == "Registres paroissiaux")
        .expect("the cited source");
    assert_eq!(holding["source_id"], cited["id"]);
    assert_eq!(bundle["source_links"][0]["source_id"], cited["id"]);

    let data = gql_ok(
        &f.app,
        r#"query($t: ID!, $p: ID!) { personDetailBundle(treeId: $t, personId: $p) {
            sourceHoldings { sourceId name callNumber website } sourceLinks { sourceId url } } }"#,
        json!({ "t": f.tree, "p": f.anchor }),
    )
    .await;
    let gql = &data["personDetailBundle"];
    assert_eq!(gql["sourceHoldings"][0]["name"], holding["name"]);
    assert_eq!(
        gql["sourceHoldings"][0]["callNumber"],
        holding["call_number"]
    );
    assert_eq!(gql["sourceHoldings"][0]["sourceId"], holding["source_id"]);
    assert_eq!(
        gql["sourceLinks"][0]["url"],
        bundle["source_links"][0]["url"]
    );
}
