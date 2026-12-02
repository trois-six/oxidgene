//! Exports written a page of rows at a time (docs/architecture.md §6.2).
//!
//! A fictitious tree with families, sources held at a repository,
//! citations, inline and shared notes, witnesses, media (a document of two
//! pages, a crop used as a portrait, a picture at a web address), tags, a
//! private person, a contemporary one and GEDCOM the import kept is
//! exported read in pages and read whole: the files are the same bytes,
//! for every destination that streams and for the GEDZIP, with and without
//! the privacy options; and a page size of two reads the persons two at a
//! time, once.

use std::sync::Arc;

use axum::Router;
use axum::http::Method;
use oxidgene_db::sea_orm::DatabaseConnection;
use oxidgene_service::service::background_job::BackgroundJobWorker;
use oxidgene_service::service::gedcom::{
    ExportOutput, ExportPaging, ExportPrivacy, ExportReading, export_choices, plan_export,
    write_export,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::common::capture::global_capture;
use crate::common::populated::{png, upload_page};
use crate::common::{all_profiles, app_on, import_job, new_tree, ok, setup_db, worker_on};

/// The fictitious GEDCOM the tree is imported from: ten persons over three
/// generations, a source held at a repository, a shared note, a witness of
/// a birth and of a marriage, a private person, a contemporary one, a
/// picture at a web address and a structure OxidGene has no field for.
const GEDCOM: &str = "0 HEAD\n\
1 GEDC\n\
2 VERS 5.5.1\n\
2 FORM LINEAGE-LINKED\n\
1 CHAR UTF-8\n\
0 @I1@ INDI\n\
1 NAME Albin /Thornvale/\n\
1 NAME Albin /Thornvell/\n\
2 TYPE aka\n\
1 SEX M\n\
1 BIRT\n\
2 DATE 12 MAR 1801\n\
2 PLAC Brackwater, Northshire\n\
2 SOUR @S1@\n\
3 PAGE folio 12\n\
1 DEAT\n\
2 DATE 1870\n\
1 OCCU Cooper\n\
1 NOTE @N1@\n\
1 _MILESTONE first cooper of the parish\n\
1 OBJE @M1@\n\
1 FAMS @F1@\n\
0 @I2@ INDI\n\
1 NAME Berenice /Quillon/\n\
1 SEX F\n\
1 BIRT\n\
2 DATE ABT 1805\n\
2 PLAC Brackwater, Northshire\n\
1 BURI\n\
2 DATE 1880\n\
1 NOTE @N1@\n\
1 NOTE An inline note about Berenice.\n\
1 FAMS @F1@\n\
0 @I3@ INDI\n\
1 NAME Cedric /Thornvale/\n\
1 SEX M\n\
1 BIRT\n\
2 DATE 1830\n\
2 PLAC Fennick, Northshire\n\
1 DEAT\n\
2 DATE 1899\n\
1 ASSO @I4@\n\
2 RELA Godfather\n\
1 FAMC @F1@\n\
1 FAMS @F2@\n\
0 @I4@ INDI\n\
1 NAME Dorian /Wexmoor/\n\
1 SEX M\n\
1 BIRT\n\
2 DATE 1800\n\
1 DEAT\n\
2 DATE 1860\n\
1 ASSO @F1@\n\
2 RELA Witness\n\
0 @I5@ INDI\n\
1 NAME Elsabet /Marrow/\n\
1 SEX F\n\
1 BIRT\n\
2 DATE 1832\n\
1 DEAT\n\
2 DATE 1901\n\
1 FAMS @F2@\n\
0 @I6@ INDI\n\
1 NAME Fenwick /Thornvale/\n\
1 SEX M\n\
1 RESN privacy\n\
1 BIRT\n\
2 DATE 1855\n\
2 SOUR @S1@\n\
3 PAGE folio 40\n\
1 DEAT\n\
2 DATE 1920\n\
1 NOTE Kept to the family.\n\
1 FAMC @F2@\n\
1 FAMS @F3@\n\
0 @I7@ INDI\n\
1 NAME Gwendolyn /Thornvale/\n\
1 SEX F\n\
1 BIRT\n\
2 DATE 1858\n\
1 DEAT\n\
2 DATE 1930\n\
1 FAMC @F2@\n\
0 @I8@ INDI\n\
1 NAME Hesper /Lockley/\n\
1 SEX F\n\
1 BIRT\n\
2 DATE 1860\n\
1 DEAT\n\
2 DATE 1925\n\
1 FAMS @F3@\n\
0 @I9@ INDI\n\
1 NAME Ignatius /Thornvale/\n\
1 SEX M\n\
1 BIRT\n\
2 DATE 1885\n\
1 DEAT\n\
2 DATE 1950\n\
1 FAMC @F3@\n\
0 @I10@ INDI\n\
1 NAME Jessamy /Thornvale/\n\
1 SEX F\n\
1 BIRT\n\
2 DATE 2001\n\
2 PLAC Fennick, Northshire\n\
1 FAMC @F3@\n\
0 @F1@ FAM\n\
1 HUSB @I1@\n\
1 WIFE @I2@\n\
1 CHIL @I3@\n\
1 MARR\n\
2 DATE 1828\n\
2 PLAC Brackwater, Northshire\n\
2 SOUR @S1@\n\
3 PAGE folio 30\n\
0 @F2@ FAM\n\
1 HUSB @I3@\n\
1 WIFE @I5@\n\
1 CHIL @I6@\n\
1 CHIL @I7@\n\
1 MARR\n\
2 DATE 1852\n\
0 @F3@ FAM\n\
1 HUSB @I6@\n\
1 WIFE @I8@\n\
1 CHIL @I9@\n\
1 CHIL @I10@\n\
1 NOTE A family note.\n\
0 @S1@ SOUR\n\
1 TITL Register of Brackwater\n\
1 AUTH Parish clerk\n\
1 REPO @R1@\n\
2 CALN BW-1\n\
0 @R1@ REPO\n\
1 NAME Northshire Archives\n\
0 @N1@ NOTE A note two persons share.\n\
0 @M1@ OBJE\n\
1 FILE https://example.org/thornvale.png\n\
2 FORM png\n\
0 TRLR\n";

/// The fixture: the tree imported from [`GEDCOM`], then given a document
/// of two pages linked to its first person, a crop of the first page as
/// that person's portrait, a tag on the person and the document, and the
/// first person as the tree's "Who am I?".
async fn streamed_tree(app: &Router, worker: &BackgroundJobWorker) -> String {
    let tree = new_tree(app, "Streamed").await;
    let status = import_job(app, worker, &tree, "format=gedcom", GEDCOM).await;
    assert_eq!(status["phase"], "completed", "import failed: {status}");
    let profiles = all_profiles(app, &tree).await;
    let person = |given: &str| -> String {
        profiles
            .iter()
            .find(|p| p["primary_name"]["given_names"] == given)
            .and_then(|p| p["person_id"].as_str())
            .unwrap_or_else(|| panic!("no {given}"))
            .to_owned()
    };
    let albin = person("Albin");
    let path = |rest: &str| format!("/api/v1/trees/{tree}{rest}");
    let created = |value: Value| value["id"].as_str().unwrap().to_owned();
    let document = created(
        ok(
            app,
            Method::POST,
            &path("/media/document"),
            Some(json!({ "title": "Fictitious ledger" })),
        )
        .await,
    );
    let page = created(upload_page(app, &tree, &document, &png(64, 48)).await);
    upload_page(app, &tree, &document, &png(40, 30)).await;
    ok(
        app,
        Method::POST,
        &path("/media-links"),
        Some(json!({ "media_id": document, "person_id": albin })),
    )
    .await;
    let vignette = created(
        ok(
            app,
            Method::POST,
            &path(&format!("/media/{page}/vignettes")),
            Some(json!({ "x": 2, "y": 2, "width": 20, "height": 20, "person_id": albin })),
        )
        .await,
    );
    ok(
        app,
        Method::PUT,
        &path(&format!("/persons/{albin}/portrait")),
        Some(json!({ "vignette_id": vignette })),
    )
    .await;
    let tag = created(
        ok(
            app,
            Method::POST,
            &path("/tags"),
            Some(json!({ "label": "fictitious" })),
        )
        .await,
    );
    for (kind, record) in [("media", document.as_str()), ("person", albin.as_str())] {
        ok(
            app,
            Method::PUT,
            &path(&format!("/tags/{tag}/records/{kind}/{record}")),
            Some(json!({})),
        )
        .await;
    }
    ok(
        app,
        Method::PUT,
        &format!("/api/v1/trees/{tree}"),
        Some(json!({ "self_person_id": albin })),
    )
    .await;
    tree
}

/// One export of the fixture: its options, and how it reads the tree.
#[derive(Clone, Copy)]
struct Export {
    destination: &'static str,
    gedzip: bool,
    notes_and_sources: bool,
    private_left_out: bool,
    /// Read by pages, two records a page, rather than whole.
    paged: bool,
}

impl Export {
    fn new(destination: &'static str) -> Self {
        Self {
            destination,
            gedzip: false,
            notes_and_sources: true,
            private_left_out: false,
            paged: true,
        }
    }

    /// The export of the tree read whole, as a small tree is.
    fn whole(self) -> Self {
        Self {
            paged: false,
            ..self
        }
    }
}

/// What an export wrote: the `.ged`, or the `gedcom.ged` of the GEDZIP and
/// the media it packs; whether it streamed; its warnings and report.
#[derive(Debug, PartialEq)]
struct Written {
    text: Vec<u8>,
    media: Vec<(String, String)>,
    streamed: bool,
    warnings: Vec<String>,
    report: String,
}

async fn run(db: &DatabaseConnection, tree: &str, export: Export) -> Written {
    let tree: Uuid = tree.parse().unwrap();
    let choices = export_choices(
        Some(export.destination),
        Some(export.notes_and_sources),
        None,
    )
    .unwrap();
    let privacy = ExportPrivacy {
        leave_out_private: export.private_left_out,
        ..ExportPrivacy::default()
    };
    let dir = tempfile::tempdir().unwrap();
    let paging = if export.paged {
        ExportPaging {
            reading: ExportReading::Paged {
                scratch: dir.path().to_path_buf(),
            },
            page_size: 2,
        }
    } else {
        ExportPaging::new(ExportReading::Whole)
    };
    let plan = plan_export(db, tree, choices, None, export.gedzip, privacy, paging)
        .await
        .expect("plans the export");
    let path = dir.path().join("export");
    let output = if export.gedzip {
        ExportOutput::Gedzip {
            path: path.clone(),
            spill: dir.path().join("spill"),
        }
    } else {
        ExportOutput::Ged { path: path.clone() }
    };
    let mut exported = write_export(Arc::new(plan), output)
        .await
        .expect("writes the export");
    assert!(
        !dir.path().join("pages").exists(),
        "the spools of the pages are removed"
    );
    let text = match exported.archive.take() {
        Some(archive) => {
            archive.finish().unwrap();
            let mut archive = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
            let mut text = Vec::new();
            std::io::Read::read_to_end(&mut archive.by_name("gedcom.ged").unwrap(), &mut text)
                .unwrap();
            text
        }
        None => std::fs::read(&path).unwrap(),
    };
    Written {
        text,
        media: exported.media_files,
        streamed: exported.streamed,
        warnings: exported.warnings,
        report: format!("{:?}", exported.report),
    }
}

/// The fixture in a fresh database.
async fn fixture() -> (DatabaseConnection, Router, String) {
    let db = setup_db().await;
    let app = app_on(db.clone());
    let tree = streamed_tree(&app, &worker_on(&db)).await;
    (db, app, tree)
}

/// Show the tree's hidden persons as `display` says.
async fn display(app: &Router, tree: &str, display: &str) {
    ok(
        app,
        Method::PUT,
        &format!("/api/v1/trees/{tree}"),
        Some(json!({ "hidden_display": display })),
    )
    .await;
}

/// Export `export` read two records a page (streamed when `streams`), then
/// the tree read whole, and require the same bytes, warnings and report,
/// and no spool left behind.
async fn assert_same(db: &DatabaseConnection, tree: &str, export: Export, streams: bool) {
    let paged = run(db, tree, export).await;
    let whole = run(db, tree, export.whole()).await;
    assert_eq!(paged.streamed, streams, "{}", export.destination);
    assert!(!whole.streamed);
    assert_eq!(
        String::from_utf8_lossy(&paged.text),
        String::from_utf8_lossy(&whole.text),
        "{} (GEDZIP: {}, private left out: {})",
        export.destination,
        export.gedzip,
        export.private_left_out
    );
    assert_eq!(
        paged,
        Written {
            streamed: streams,
            ..whole
        }
    );
}

#[tokio::test]
async fn a_streamed_ged_is_the_bytes_of_the_whole_one() {
    let (db, _, tree) = fixture().await;
    for destination in ["generic-551", "familysearch"] {
        assert_same(&db, &tree, Export::new(destination), true).await;
    }
    let without_notes = Export {
        notes_and_sources: false,
        ..Export::new("generic-551")
    };
    assert_same(&db, &tree, without_notes, true).await;
    // Geneanet's folds read other records than the one they fold, and a
    // GEDCOM 7.0 destination converts the 5.5.1 records the export builds:
    // their exports are the pages collected into one dataset.
    for destination in ["geneanet", "generic-70"] {
        assert_same(&db, &tree, Export::new(destination), false).await;
    }
}

#[tokio::test]
async fn a_streamed_gedzip_is_the_bytes_of_the_whole_one() {
    let (db, _, tree) = fixture().await;
    let gedzip = Export {
        gedzip: true,
        ..Export::new("generic-551")
    };
    assert_same(&db, &tree, gedzip, true).await;
}

#[tokio::test]
async fn private_persons_are_left_out_alike_streamed_and_whole() {
    let (db, app, tree) = fixture().await;
    for shown in ["stub", "initials", "hidden"] {
        display(&app, &tree, shown).await;
        for gedzip in [false, true] {
            let export = Export {
                gedzip,
                private_left_out: true,
                ..Export::new("generic-551")
            };
            assert_same(&db, &tree, export, true).await;
        }
    }
}

#[tokio::test]
async fn an_export_reads_its_persons_two_at_a_time() {
    let capture = global_capture();
    let (db, _, tree) = fixture().await;
    capture.take();
    let written = run(&db, &tree, Export::new("generic-551")).await;
    assert!(written.streamed);
    let persons_pages = capture
        .take()
        .iter()
        .filter(|c| c.field == "export.part" && c.value == "individuals")
        .count();
    // Ten persons two at a time, read once: the writer takes the pages the
    // survey spooled.
    assert_eq!(persons_pages, 5);
    let individuals = String::from_utf8_lossy(&written.text)
        .lines()
        .filter(|line| line.starts_with("0 @I") && line.ends_with(" INDI"))
        .count();
    assert_eq!(individuals, 10);
}
