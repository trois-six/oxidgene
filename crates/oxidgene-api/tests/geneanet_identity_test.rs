//! The Geneanet identities an import records, and how they follow their
//! records (docs/geneanet-sync.md §4, docs/data-model.md, Geneanet
//! synchronisation), on SQLite and, under `just test-postgres`, PostgreSQL.
//!
//! A Geneanet import records each person's GeneWeb key and what each
//! medium, page, link and identification box is on Geneanet; a `.gw` file
//! import records the persons' keys; a `.ged` records nothing. Deleting a
//! record deletes its identities, a merge moves them onto the person kept,
//! and a duplicated tree has none.
//!
//! All data is fictitious.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode};
use base64::Engine as _;
use oxidgene_api::{AppState, build_router};
use oxidgene_db::repo::{FamilySpouseRepo, GeneanetIdentity, GeneanetRecord, GeneanetRepo};
use oxidgene_db::sea_orm::DatabaseConnection;
use oxidgene_service::service::background_job::BackgroundJobWorker;
use serde_json::json;
use uuid::Uuid;

use crate::common::populated::png;
use crate::common::{import_job, ok, send, setup_db};

/// Three persons, one of them of occurrence 2, and a marriage.
const FAMILY_GW: &str = "encoding: utf-8\n\n\
fam BRANCH_A person_a.0 +1/5/1925 BRANCH_B person_b.0\n\
beg\n\
- h person_c.2\n\
end\n";

/// The keys of [`FAMILY_GW`]'s persons, as Geneanet folds them.
const KEYS: [&str; 3] = [
    "branch a|person a|",
    "branch b|person b|",
    "branch a|person c|2",
];

/// A router and its worker over a fresh database, with one tree.
struct Fixture {
    db: DatabaseConnection,
    app: Router,
    worker: BackgroundJobWorker,
    tree: String,
    _media: tempfile::TempDir,
}

impl Fixture {
    async fn new() -> Self {
        let db = setup_db().await;
        let media = tempfile::tempdir().expect("a media root");
        let state = AppState::new(db.clone(), media.path()).with_local_file_access();
        let worker = BackgroundJobWorker::new(
            state.db.clone(),
            Arc::clone(&state.profiles),
            Arc::clone(&state.media),
            "geneanet-identity-worker",
        );
        let app = build_router(state);
        let tree = ok(
            &app,
            Method::POST,
            "/api/v1/trees",
            Some(json!({ "name": "Identities" })),
        )
        .await["id"]
            .as_str()
            .expect("a tree id")
            .to_owned();
        Self {
            db,
            app,
            worker,
            tree,
            _media: media,
        }
    }

    fn uri(&self, path: &str) -> String {
        format!("/api/v1/trees/{}{path}", self.tree)
    }

    fn tree_id(&self) -> Uuid {
        self.tree.parse().expect("a tree id")
    }

    async fn identities(&self) -> Vec<GeneanetIdentity> {
        GeneanetRepo::identities_in_tree(&self.db, self.tree_id())
            .await
            .expect("lists identities")
    }

    async fn delete(&self, path: &str) {
        let (status, body) = send(&self.app, Method::DELETE, &self.uri(path), None).await;
        assert!(status.is_success(), "DELETE {path}: {status} {body}");
    }

    /// Import `gw` as a plain GeneWeb file ("A file").
    async fn import_gw(&self, gw: &str) {
        let status = import_job(
            &self.app,
            &self.worker,
            &self.tree,
            "format=geneweb&filename=family.gw",
            gw.as_bytes().to_vec(),
        )
        .await;
        assert_eq!(status["phase"], "completed", "import: {status}");
    }

    /// Import [`FAMILY_GW`] from Geneanet, with three deposits: a photograph
    /// of `person_a`, boxed; a two-page document whose second page names
    /// `person_b` and whose first names somebody outside the tree; and a
    /// wedding photograph naming both spouses with their marriage.
    async fn import_geneanet(&self, scratch: &std::path::Path) {
        self.import_geneanet_named(&self.tree, scratch, "family.gw")
            .await;
    }

    /// [`Self::import_geneanet`] into tree `tree`, the export named
    /// `file_name`; the import's summary.
    async fn import_geneanet_named(
        &self,
        tree: &str,
        scratch: &std::path::Path,
        file_name: &str,
    ) -> serde_json::Value {
        let uri = |path: &str| format!("/api/v1/trees/{tree}{path}");
        let mut fetched = serde_json::Map::new();
        let mut url = |view: u32| {
            let url = format!("https://example.invalid/view{view}/normal.png");
            let path = scratch.join(format!("view{view}.png"));
            std::fs::write(&path, png(60, 40)).expect("writes a rendition");
            fetched.insert(url.clone(), json!(path));
            url
        };
        // Each spouse's reference carries the marriage.
        let wedding = [
            (301, "person_a", "BRANCH_A", KEYS[0]),
            (302, "person_b", "BRANCH_B", KEYS[1]),
        ]
        .map(|(id, firstname, lastname, key)| {
            json!({
                "id": id, "firstname": firstname, "lastname": lastname,
                "reference_extra_geneweb": {"ref": key},
                "event": {"id": 9, "name": "gw_event_marriage", "date": "1925-05-01"},
            })
        });
        let collection = json!({
            "deposits": [
                {"id": 1, "views": [{"id": 10, "page": 1, "files": {"normal": url(10)}}]},
                {"id": 2, "views": [
                    {"id": 20, "page": 1, "files": {"normal": url(20)}},
                    {"id": 21, "page": 2, "files": {"normal": url(21)}},
                ]},
                {"id": 3, "views": [{"id": 30, "page": 1, "files": {"normal": url(30)}}]},
            ],
            "references": [{
                "id": 101,
                "deposit": {"id": 1, "views": [{"id": 10}]},
                "firstname": "person_a", "lastname": "BRANCH_A",
                "reference_extra_geneweb": {"ref": KEYS[0]},
                "face": {"position": {"x1": 10, "y1": 10, "x2": 50, "y2": 60}},
            }],
            "view_references": {
                "2:20": [{"id": 202, "firstname": "person_x", "lastname": "BRANCH_X"}],
                "2:21": [{
                    "id": 201, "firstname": "person_b", "lastname": "BRANCH_B",
                    "reference_extra_geneweb": {"ref": KEYS[1]},
                }],
                "3:30": wedding,
            },
        });
        let started = ok(
            &self.app,
            Method::POST,
            &uri("/geneanet/import"),
            Some(json!({
                "gw_base64": base64::engine::general_purpose::STANDARD.encode(FAMILY_GW),
                "file_name": file_name,
                "collection": collection.to_string(),
                "archive_paths": [],
                "fetched": fetched,
                "media_fidelity": "renditions",
            })),
        )
        .await;
        let job = started["job_id"].as_str().expect("a job id");
        assert!(self.worker.run_once().await.expect("runs the import"));
        let status = ok(
            &self.app,
            Method::GET,
            &uri(&format!("/import-jobs/{job}")),
            None,
        )
        .await;
        assert_eq!(status["phase"], "completed", "import: {status}");
        assert!(
            status["geneanet_result"]["skipped"]
                .as_array()
                .is_none_or(Vec::is_empty),
            "{status}"
        );
        status["geneanet_result"].clone()
    }
}

/// What an identity says, its record reduced to its kind.
fn shape(identity: &GeneanetIdentity) -> (&'static str, Option<i64>, Option<i64>, Option<i64>) {
    let kind = match identity.record {
        GeneanetRecord::Person(_) => "person",
        GeneanetRecord::Family(_) => "family",
        GeneanetRecord::Media(_) => "media",
        GeneanetRecord::MediaLink(_) => "link",
        GeneanetRecord::Vignette(_) => "vignette",
    };
    (
        kind,
        identity.deposit_id,
        identity.view_id,
        identity.reference_id,
    )
}

/// The record of the one identity whose reference is `reference`, of the
/// kind `kind` picks out.
fn record_of(
    identities: &[GeneanetIdentity],
    reference: i64,
    kind: fn(GeneanetRecord) -> Option<Uuid>,
) -> Uuid {
    let found: Vec<Uuid> = identities
        .iter()
        .filter(|identity| identity.reference_id == Some(reference))
        .filter_map(|identity| kind(identity.record))
        .collect();
    let [record] = found.as_slice() else {
        panic!("one record for reference {reference}: {found:?}");
    };
    *record
}

fn link(record: GeneanetRecord) -> Option<Uuid> {
    match record {
        GeneanetRecord::MediaLink(id) => Some(id),
        _ => None,
    }
}

fn vignette(record: GeneanetRecord) -> Option<Uuid> {
    match record {
        GeneanetRecord::Vignette(id) => Some(id),
        _ => None,
    }
}

/// The person each key names.
fn person_keys(identities: &[GeneanetIdentity]) -> Vec<(Uuid, String)> {
    identities
        .iter()
        .filter_map(|identity| match identity.record {
            GeneanetRecord::Person(id) => Some((id, identity.remote_key.clone()?)),
            _ => None,
        })
        .collect()
}

fn person_of(identities: &[GeneanetIdentity], key: &str) -> Uuid {
    person_keys(identities)
        .into_iter()
        .find_map(|(id, found)| (found == key).then_some(id))
        .unwrap_or_else(|| panic!("no person keyed {key}"))
}

#[tokio::test]
async fn a_geneanet_import_records_every_identity() {
    let fixture = Fixture::new().await;
    let scratch = tempfile::tempdir().expect("a scratch directory");
    fixture.import_geneanet(scratch.path()).await;
    let identities = fixture.identities().await;

    // Each person of the `.gw` by their key, and nobody else: the person
    // created for the identification outside the tree has no GeneWeb key.
    let keys: BTreeSet<String> = person_keys(&identities)
        .into_iter()
        .map(|(_, key)| key)
        .collect();
    assert_eq!(keys, KEYS.iter().map(|key| (*key).to_owned()).collect());
    assert!(
        identities
            .iter()
            .all(|identity| identity.remote_index.is_none()),
        "a `.gw` carries no index"
    );

    let media: BTreeSet<_> = identities
        .iter()
        .filter(|identity| !matches!(identity.record, GeneanetRecord::Person(_)))
        .map(shape)
        .collect();
    let expected = BTreeSet::from([
        // The photograph: its document, its page, the box and the link.
        ("media", Some(1), None, None),
        ("media", Some(1), Some(10), None),
        ("vignette", Some(1), Some(10), Some(101)),
        ("link", Some(1), Some(10), Some(101)),
        // The document, its two pages, and the link of each reference.
        ("media", Some(2), None, None),
        ("media", Some(2), Some(20), None),
        ("media", Some(2), Some(21), None),
        ("link", Some(2), Some(20), Some(202)),
        ("link", Some(2), Some(21), Some(201)),
        // The wedding photograph and the couple's link, which stands for
        // both spouses' references. Its link to the marriage has none.
        ("media", Some(3), None, None),
        ("media", Some(3), Some(30), None),
        ("link", Some(3), Some(30), Some(301)),
        ("link", Some(3), Some(30), Some(302)),
    ]);
    assert_eq!(media, expected);
    assert_eq!(identities.len(), KEYS.len() + expected.len());
    assert_eq!(
        record_of(&identities, 301, link),
        record_of(&identities, 302, link),
        "one link, the couple's"
    );

    // The tree is not linked: the export's name is not Geneanet's, which
    // gives the base and the day.
    let link = GeneanetRepo::link(&fixture.db, fixture.tree_id())
        .await
        .expect("reads the link");
    assert!(link.is_none());
}

/// A Geneanet import of an export that bears Geneanet's name links the tree
/// at once (docs/geneanet-sync.md §5): its base and its day, from which the
/// first sync reads Geneanet's histories, each person of the export the
/// person the import wrote, the person identified outside the tree kept
/// local. Another tree imported from the same Geneanet tree is not linked.
#[tokio::test]
async fn a_geneanet_import_of_a_geneanet_export_links_the_tree() {
    let fixture = Fixture::new().await;
    let scratch = tempfile::tempdir().expect("a scratch directory");
    let summary = fixture
        .import_geneanet_named(&fixture.tree, scratch.path(), "base_a_2026-03-14.gw")
        .await;
    assert_eq!(summary["linked"], true, "{summary}");
    let link = GeneanetRepo::link(&fixture.db, fixture.tree_id())
        .await
        .expect("reads the link")
        .expect("linked");
    assert_eq!(link.base, "base_a");
    let cursor = |cursor: Option<oxidgene_db::repo::HistoryCursor>| {
        cursor.map(|c| (c.at.to_string(), c.count))
    };
    assert_eq!(
        cursor(link.editing_cursor),
        Some(("2026-03-13 22:00:00".to_owned(), 0))
    );
    assert_eq!(
        cursor(link.media_cursor),
        Some(("2026-03-14 00:00:00".to_owned(), 0))
    );
    assert_eq!(link.local_cursor, None);
    assert_eq!(link.synced_at, None);

    // Nobody created, nobody waiting: the person outside the tree is kept
    // local, every other person holds their key.
    let identities = fixture.identities().await;
    let persons: Vec<&GeneanetIdentity> = identities
        .iter()
        .filter(|identity| matches!(identity.record, GeneanetRecord::Person(_)))
        .collect();
    assert_eq!(persons.len(), KEYS.len() + 1, "{persons:?}");
    assert_eq!(
        persons
            .iter()
            .filter(|identity| identity.remote_key.is_none())
            .map(|identity| identity.local_only)
            .collect::<Vec<_>>(),
        [true]
    );
    let status = ok(
        &fixture.app,
        Method::GET,
        &fixture.uri("/geneanet/sync"),
        None,
    )
    .await;
    assert_eq!(status["linked"], true, "{status}");
    assert_eq!(status["waiting"], 0, "{status}");
    let bases = GeneanetRepo::base_of_tree(&fixture.db, fixture.tree_id())
        .await
        .expect("reads the base");
    assert_eq!(bases.len(), KEYS.len() + 1, "{bases:?}");
    assert!(bases.iter().all(|row| row.remote_record.is_none()));

    // The account's Geneanet tree is this tree's: another import of it
    // links nothing.
    let other = ok(
        &fixture.app,
        Method::POST,
        "/api/v1/trees",
        Some(json!({ "name": "Again" })),
    )
    .await["id"]
        .as_str()
        .expect("a tree id")
        .to_owned();
    let summary = fixture
        .import_geneanet_named(&other, scratch.path(), "base_a_2026-03-15.gw")
        .await;
    assert_eq!(summary["linked"], false, "{summary}");
    let other: Uuid = other.parse().expect("a tree id");
    assert!(
        GeneanetRepo::link(&fixture.db, other)
            .await
            .expect("reads the link")
            .is_none()
    );
}

#[tokio::test]
async fn deleting_a_record_deletes_its_identities() {
    let fixture = Fixture::new().await;
    let scratch = tempfile::tempdir().expect("a scratch directory");
    fixture.import_geneanet(scratch.path()).await;
    let identities = fixture.identities().await;

    let boxed = record_of(&identities, 101, vignette);
    fixture.delete(&format!("/vignettes/{boxed}")).await;
    let link = record_of(&identities, 201, self::link);
    fixture.delete(&format!("/media-links/{link}")).await;
    let person = person_of(&identities, KEYS[2]);
    fixture.delete(&format!("/persons/{person}")).await;

    let left = fixture.identities().await;
    assert_eq!(left.len(), identities.len() - 3);
    for gone in [
        GeneanetRecord::Vignette(boxed),
        GeneanetRecord::MediaLink(link),
        GeneanetRecord::Person(person),
    ] {
        assert!(
            left.iter().all(|identity| identity.record != gone),
            "{gone:?} kept an identity"
        );
    }

    // A document goes with its pages and links, and their identities.
    let document = left
        .iter()
        .find_map(|identity| match identity.record {
            GeneanetRecord::Media(id)
                if identity.deposit_id == Some(2) && identity.view_id.is_none() =>
            {
                Some(id)
            }
            _ => None,
        })
        .expect("the document's identity");
    fixture.delete(&format!("/media/{document}")).await;
    let left = fixture.identities().await;
    assert!(
        left.iter().all(|identity| identity.deposit_id != Some(2)),
        "{left:?}"
    );

    // A family's identities go with it, as every record's do.
    let family = FamilySpouseRepo::list_by_person(&fixture.db, person_of(&left, KEYS[0]))
        .await
        .expect("lists the person's unions")[0]
        .family_id;
    GeneanetRepo::insert_identities(
        &fixture.db,
        vec![GeneanetIdentity {
            remote_index: Some(4),
            ..GeneanetIdentity::new(fixture.tree_id(), GeneanetRecord::Family(family))
        }],
    )
    .await
    .expect("records a family's identity");
    fixture.delete(&format!("/families/{family}")).await;
    let families = GeneanetRepo::identities_of(&fixture.db, GeneanetRecord::Family(family))
        .await
        .expect("lists the family's identities");
    assert!(families.is_empty());
}

#[tokio::test]
async fn a_merge_moves_the_identities_onto_the_person_kept() {
    let fixture = Fixture::new().await;
    // Two namesakes, told apart by their occurrence.
    fixture
        .import_gw(
            "encoding: utf-8\n\n\
             fam BRANCH_A person_a.0 + BRANCH_B person_b.0\n\n\
             fam BRANCH_A person_a.1 + BRANCH_C person_c.0\n",
        )
        .await;
    let identities = fixture.identities().await;
    let kept = person_of(&identities, "branch a|person a|");
    let duplicate = person_of(&identities, "branch a|person a|1");

    // Both linked to one medium, each link standing for a reference: the
    // merge drops the duplicate's link, whose reference the kept one takes.
    let document = ok(
        &fixture.app,
        Method::POST,
        &fixture.uri("/media/document"),
        Some(json!({ "title": "Fictitious scan" })),
    )
    .await["id"]
        .as_str()
        .expect("a document")
        .parse::<Uuid>()
        .expect("a media id");
    let mut links = Vec::new();
    for (person, reference) in [(kept, 1), (duplicate, 2)] {
        let link: Uuid = ok(
            &fixture.app,
            Method::POST,
            &fixture.uri("/media-links"),
            Some(json!({ "media_id": document, "person_id": person })),
        )
        .await["id"]
            .as_str()
            .expect("a link")
            .parse()
            .expect("a link id");
        links.push(GeneanetIdentity {
            deposit_id: Some(9),
            view_id: Some(90),
            reference_id: Some(reference),
            ..GeneanetIdentity::new(fixture.tree_id(), GeneanetRecord::MediaLink(link))
        });
    }
    let kept_link = links[0].record;
    GeneanetRepo::insert_identities(&fixture.db, links)
        .await
        .expect("records the links' identities");

    ok(
        &fixture.app,
        Method::POST,
        &fixture.uri(&format!("/persons/{kept}/merge")),
        Some(json!({ "duplicate_id": duplicate })),
    )
    .await;

    let held: BTreeSet<Option<String>> =
        GeneanetRepo::identities_of(&fixture.db, GeneanetRecord::Person(kept))
            .await
            .expect("lists the kept person's identities")
            .into_iter()
            .map(|identity| identity.remote_key)
            .collect();
    assert_eq!(
        held,
        BTreeSet::from([
            Some("branch a|person a|".to_owned()),
            Some("branch a|person a|1".to_owned()),
        ])
    );
    let references: BTreeSet<Option<i64>> = GeneanetRepo::identities_of(&fixture.db, kept_link)
        .await
        .expect("lists the kept link's identities")
        .into_iter()
        .map(|identity| identity.reference_id)
        .collect();
    assert_eq!(references, BTreeSet::from([Some(1), Some(2)]));
    // Moved, none lost: the four persons' keys and the two references.
    assert_eq!(fixture.identities().await.len(), 6);
}

#[tokio::test]
async fn a_gedcom_import_and_a_duplicated_tree_record_no_identity() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    let identities = fixture.identities().await;
    assert_eq!(person_keys(&identities).len(), KEYS.len());

    // The copy is made through GEDCOM, which carries no occurrence: it is
    // linked to nothing on Geneanet.
    let (status, copy) = send(
        &fixture.app,
        Method::POST,
        &fixture.uri("/duplicate"),
        Some(json!({ "name": "Copy" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{copy}");
    let copy: Uuid = copy["id"]
        .as_str()
        .expect("the copy's id")
        .parse()
        .expect("a tree id");
    let copied = GeneanetRepo::identities_in_tree(&fixture.db, copy)
        .await
        .expect("lists the copy's identities");
    assert!(copied.is_empty(), "{copied:?}");
    assert_eq!(fixture.identities().await, identities);

    // A `.ged` names nobody on Geneanet either.
    let other = ok(
        &fixture.app,
        Method::POST,
        "/api/v1/trees",
        Some(json!({ "name": "From GEDCOM" })),
    )
    .await["id"]
        .as_str()
        .expect("a tree id")
        .to_owned();
    let status = import_job(
        &fixture.app,
        &fixture.worker,
        &other,
        "format=gedcom",
        "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n1 CHAR UTF-8\n\
         0 @I1@ INDI\n1 NAME person_a /BRANCH_A/\n0 TRLR\n",
    )
    .await;
    assert_eq!(status["phase"], "completed", "import: {status}");
    let from_gedcom =
        GeneanetRepo::identities_in_tree(&fixture.db, other.parse().expect("a tree id"))
            .await
            .expect("lists identities");
    assert!(from_gedcom.is_empty());
}
