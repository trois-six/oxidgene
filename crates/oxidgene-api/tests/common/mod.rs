//! What the integration tests share: a fresh database, a router over it, and
//! a JSON request against that router.

pub mod canary;
pub mod capture;
// Shared with the unit tests of `oxidgene-service`'s `media`.
#[path = "../../../oxidgene-service/src/media/test_jxl.rs"]
pub mod jxl;
pub mod measure;
#[cfg(feature = "auth")]
pub mod oidc;
// Shared with the unit tests of `oxidgene-service`'s `media`, which alone
// write a locked PDF.
#[expect(
    dead_code,
    reason = "`pdf::locked` serves the unit tests of `media` only"
)]
#[path = "../../../oxidgene-service/src/media/test_pdf.rs"]
pub mod pdf;
pub mod populated;
pub mod population;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use std::sync::Arc;

use oxidgene_api::{AppState, build_router};
use oxidgene_archives::platform::BoxFuture;
use oxidgene_archives::{FetchError, PortalEndpoint, PortalFetch, PortalTransport};
use oxidgene_db::repo::{Connections, connect, run_migrations};
use oxidgene_db::sea_orm::DatabaseConnection;
use oxidgene_service::media::FsStore;
use oxidgene_service::profile::ProfileService;
use oxidgene_service::service::archive::ArchivePortals;
use oxidgene_service::service::background_job::BackgroundJobWorker;
use serde_json::Value;
use tower::ServiceExt;

/// A migrated, empty database: in-memory SQLite, or a schema of its own in
/// the disposable PostgreSQL database `OXIDGENE_TEST_POSTGRES_URL` names
/// (`just test-postgres`, docs/development.md §2.7).
///
/// The functional suite runs on both: the web deployments use PostgreSQL,
/// and SQL that only SQLite accepts fails there alone.
pub async fn setup_db() -> DatabaseConnection {
    match std::env::var("OXIDGENE_TEST_POSTGRES_URL") {
        Ok(url) => setup_postgres_db(&url).await,
        Err(_) => setup_sqlite_db().await,
    }
}

/// A migrated, empty in-memory SQLite database, whatever the run: for the
/// tests that read SQLite's own catalogue or planner statistics.
pub async fn setup_sqlite_db() -> DatabaseConnection {
    let db = connect("sqlite::memory:")
        .await
        .expect("connect to in-memory SQLite");
    run_migrations(&db).await.expect("migrations");
    db
}

/// A migrated, empty schema of its own in the PostgreSQL database at `url`:
/// nextest runs each test in a process of its own, all at once, against the
/// one database.
async fn setup_postgres_db(url: &str) -> DatabaseConnection {
    use oxidgene_db::sea_orm::ConnectionTrait;
    let schema = format!("test_{}", uuid::Uuid::now_v7().simple());
    connect(url)
        .await
        .expect("connect to OXIDGENE_TEST_POSTGRES_URL")
        .execute_unprepared(&format!("CREATE SCHEMA {schema}"))
        .await
        .expect("create the test's schema");
    let separator = if url.contains('?') { '&' } else { '?' };
    let db = connect(&format!(
        "{url}{separator}options=-c%20search_path%3D{schema}"
    ))
    .await
    .expect("connect to the test's schema");
    run_migrations(&db).await.expect("migrations");
    db
}

/// Where [`app_on`] keeps media and staged job inputs.
///
/// A throwaway directory: `AppState` needs a root and it must not be the
/// developer's.
pub fn test_media_root() -> std::path::PathBuf {
    std::env::temp_dir().join("oxidgene-test-media")
}

/// The API router over `db`.
pub fn app_on(db: DatabaseConnection) -> Router {
    build_router(offline(AppState::new(db, test_media_root())))
}

/// A transport that reaches no portal: every connection fails as
/// unreachable. The tests never contact an archive portal, whatever titles
/// their sources carry.
pub struct NoPortal;

impl PortalTransport for NoPortal {
    fn is_browser(&self) -> bool {
        false
    }

    fn connect<'a>(
        &'a self,
        _endpoint: &'a PortalEndpoint,
    ) -> BoxFuture<'a, Result<Box<dyn PortalFetch + 'a>, FetchError>> {
        Box::pin(async { Err(FetchError::Network) })
    }
}

/// `state` resolving archive citations over [`NoPortal`].
pub fn offline(state: AppState) -> AppState {
    state.with_archive_portals(ArchivePortals::with_transport(Arc::new(NoPortal)))
}

/// A background job worker over `db` and the media root of [`app_on`].
///
/// No worker runs on its own in these tests: one runs a job only when a
/// test asks it to, so a queued job stays queued until then.
pub fn worker_on(db: &DatabaseConnection) -> BackgroundJobWorker {
    BackgroundJobWorker::new(
        db.clone(),
        Arc::new(ProfileService::new(db.clone())),
        Arc::new(FsStore::new(test_media_root())),
        "test-worker",
    )
}

/// Import `bytes` into `tree_id` the way a client does: upload them as an
/// import job (`query` is the job's query string, `format=…` and an
/// optional `filename=…`), have `worker` run it, and return the job's final
/// status, `completed` with its summary in `result` or `failed` with its
/// `error`.
pub async fn import_job(
    app: &Router,
    worker: &BackgroundJobWorker,
    tree_id: &str,
    query: &str,
    bytes: impl Into<Vec<u8>>,
) -> Value {
    let request = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/trees/{tree_id}/import-jobs?{query}"))
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(Body::from(bytes.into()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let started: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    assert_eq!(
        status,
        StatusCode::ACCEPTED,
        "import job not started: {started}"
    );
    let job_id = started["job_id"].as_str().expect("job id").to_owned();
    assert!(worker.run_once().await.expect("runs the import job"));
    ok(
        app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/import-jobs/{job_id}"),
        None,
    )
    .await
}

/// [`import_job`] of GEDCOM text into `tree_id` of the [`app_on`] router
/// over `db`, which must complete; the import's summary.
pub async fn import_gedcom(
    app: &Router,
    db: &DatabaseConnection,
    tree_id: &str,
    gedcom: &str,
) -> Value {
    let status = import_job(
        app,
        &worker_on(db),
        tree_id,
        "format=gedcom",
        gedcom.as_bytes().to_vec(),
    )
    .await;
    assert_eq!(status["phase"], "completed", "import failed: {status}");
    status["result"].clone()
}

/// Export `tree_id` the way a client does: queue an export job (`query` is
/// its query string, `format=…` and the export's options), have `worker`
/// run it, and return the job's final status with the file it wrote, empty
/// unless it completed.
pub async fn export_job(
    app: &Router,
    worker: &BackgroundJobWorker,
    tree_id: &str,
    query: &str,
) -> (Value, Vec<u8>) {
    let (status, started) = send(
        app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/export-jobs?{query}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "export refused: {started}");
    let job = started["job_id"].as_str().expect("a job id").to_owned();
    assert!(
        worker.run_once().await.expect("runs the job"),
        "no job to run"
    );
    let status = ok(
        app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/export-jobs/{job}"),
        None,
    )
    .await;
    let file = match status["download_url"].as_str() {
        Some(url) => {
            let (code, bytes) = send_bytes(app, url).await;
            assert_eq!(code, StatusCode::OK, "download refused");
            bytes
        }
        None => Vec::new(),
    };
    (status, file)
}

/// The `.ged` export of `tree_id` made with the options of `query`, as a
/// client gets it from its job: `{ "gedcom", "warnings", "report" }`.
pub async fn export_gedcom(
    app: &Router,
    db: &DatabaseConnection,
    tree_id: &str,
    query: &str,
) -> Value {
    let query = if query.is_empty() {
        "format=gedcom".to_string()
    } else {
        format!("format=gedcom&{query}")
    };
    let (status, file) = export_job(app, &worker_on(db), tree_id, &query).await;
    assert_eq!(status["phase"], "completed", "export failed: {status}");
    serde_json::json!({
        "gedcom": String::from_utf8(file).expect("a UTF-8 GEDCOM"),
        "warnings": status["warnings"].as_array().cloned().unwrap_or_default(),
        "report": status["report"].clone(),
    })
}

#[cfg(feature = "graphql")]
/// The `.ged` export of `tree_id` queued through GraphQL's `startExportJob`
/// with the field arguments `arguments` (`, leaveOutPrivate: true`), as a
/// client gets it once the worker ran it: `{ "gedcom", "warnings",
/// "report" }`, as [`export_gedcom`] gives REST's.
pub async fn gql_export_gedcom(
    app: &Router,
    db: &DatabaseConnection,
    tree_id: &str,
    arguments: &str,
) -> Value {
    let started = gql_ok(
        app,
        &format!(
            r#"mutation {{ startExportJob(treeId: "{tree_id}", format: "gedcom"{arguments}) {{ jobId }} }}"#
        ),
        Value::Null,
    )
    .await;
    let job = started["startExportJob"]["jobId"]
        .as_str()
        .expect("a job id");
    assert!(
        worker_on(db).run_once().await.expect("runs the job"),
        "no job to run"
    );
    let status = gql_ok(
        app,
        &format!(
            r#"{{ exportJobStatus(treeId: "{tree_id}", jobId: "{job}") {{ phase downloadUrl warnings report {{ destination losses {{ kind record detail }} limits {{ record detail }} }} }} }}"#
        ),
        Value::Null,
    )
    .await;
    let status = &status["exportJobStatus"];
    assert_eq!(status["phase"], "completed", "export failed: {status}");
    let (code, bytes) = send_bytes(app, status["downloadUrl"].as_str().expect("a link")).await;
    assert_eq!(code, StatusCode::OK, "download refused");
    serde_json::json!({
        "gedcom": String::from_utf8(bytes).expect("a UTF-8 GEDCOM"),
        "warnings": status["warnings"].clone(),
        "report": status["report"].clone(),
    })
}

/// The GEDZIP export of `tree_id` made with the options of `query`, as a
/// client downloads it from its job.
pub async fn export_gedzip(
    app: &Router,
    db: &DatabaseConnection,
    tree_id: &str,
    query: &str,
) -> Vec<u8> {
    let (status, file) = export_job(app, &worker_on(db), tree_id, query).await;
    assert_eq!(status["phase"], "completed", "export failed: {status}");
    file
}

/// A migrated, empty SQLite database in a file of `directory`, with its
/// read-only pool: what the desktop application runs on.
pub async fn setup_file_db(directory: &std::path::Path) -> Connections {
    let url = format!(
        "sqlite://{}?mode=rwc",
        directory.join("oxidgene.db").display()
    );
    let writer = connect(&url).await.expect("connect to SQLite file");
    run_migrations(&writer).await.expect("migrations");
    Connections::with_read_pool(writer, &url)
        .await
        .expect("read pool")
}

/// The API router over a fresh database.
///
/// A SQLite file with its read pool, as on the desktop, so that every
/// scenario goes through the split the application runs with: a write
/// routed to the read-only pool by mistake fails here. The directory lives
/// as long as the router. Under `OXIDGENE_TEST_POSTGRES_URL`, a schema of
/// its own in that database (see [`setup_db`]), one pool for reads and
/// writes, as on the server.
pub async fn setup_app() -> Router {
    if let Ok(url) = std::env::var("OXIDGENE_TEST_POSTGRES_URL") {
        return build_router(offline(AppState::new(
            setup_postgres_db(&url).await,
            test_media_root(),
        )));
    }
    let directory = tempfile::tempdir().expect("database directory");
    let connections = setup_file_db(directory.path()).await;
    build_router(offline(AppState::new(
        connections,
        std::env::temp_dir().join("oxidgene-test-media"),
    )))
    .layer(axum::Extension(std::sync::Arc::new(directory)))
}

/// Send `body` as JSON and return the status with the JSON answer, or
/// `Value::Null` when the answer is empty or not JSON.
pub async fn send(
    app: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let body = match body {
        Some(json) => Body::from(serde_json::to_vec(&json).unwrap()),
        None => Body::empty(),
    };
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(body)
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// `GET uri`: the status and the raw answer, for the routes answering bytes.
/// A versioned asset's redirect to its current version is followed, as a
/// browser does (docs/architecture.md §4.3).
pub async fn send_bytes(app: &Router, uri: &str) -> (StatusCode, Vec<u8>) {
    let (status, location, bytes) = get_once(app, uri).await;
    match location {
        Some(location) if status == StatusCode::TEMPORARY_REDIRECT => {
            let (status, _, bytes) = get_once(app, &location).await;
            (status, bytes)
        }
        _ => (status, bytes),
    }
}

/// The address `uri` names now: its current version's when the route
/// redirects there, `uri` itself otherwise.
pub async fn current_address(app: &Router, uri: &str) -> String {
    match get_once(app, uri).await {
        (StatusCode::TEMPORARY_REDIRECT, Some(location), _) => location,
        _ => uri.to_string(),
    }
}

/// One `GET uri`: its status, its `Location` and its body.
async fn get_once(app: &Router, uri: &str) -> (StatusCode, Option<String>, Vec<u8>) {
    let request = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let location = response
        .headers()
        .get(header::LOCATION)
        .map(|value| value.to_str().unwrap().to_string());
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, location, bytes.to_vec())
}

/// The files of the crops stored of vignette `vignette_id` under media root
/// `root`, sorted.
pub fn stored_crops(root: &std::path::Path, vignette_id: &str) -> Vec<std::path::PathBuf> {
    let mut found: Vec<std::path::PathBuf> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|tree| tree.path().join("crops").join(vignette_id))
        .flat_map(|directory| std::fs::read_dir(directory).into_iter().flatten().flatten())
        .map(|file| file.path())
        .collect();
    found.sort();
    found
}

/// [`send`], requiring a success status; the JSON answer.
pub async fn ok(app: &Router, method: Method, uri: &str, body: Option<Value>) -> Value {
    let (status, json) = send(app, method, uri, body).await;
    assert!(status.is_success(), "{uri}: {status} {json}");
    json
}

/// Every person projection of `tree`, read page by page from
/// `GET /profiles`.
pub async fn all_profiles(app: &Router, tree: &str) -> Vec<Value> {
    let mut profiles = Vec::new();
    let mut after: Option<String> = None;
    loop {
        let cursor = after
            .as_deref()
            .map(|cursor| format!("&after={cursor}"))
            .unwrap_or_default();
        let page = ok(
            app,
            Method::GET,
            &format!("/api/v1/trees/{tree}/profiles?first=100{cursor}"),
            None,
        )
        .await;
        profiles.extend(
            page["edges"]
                .as_array()
                .expect("a connection")
                .iter()
                .map(|edge| edge["node"].clone()),
        );
        if page["page_info"]["has_next_page"] != true {
            return profiles;
        }
        after = page["page_info"]["end_cursor"].as_str().map(str::to_string);
    }
}

/// Run a GraphQL operation; the whole response, data and errors alike.
pub async fn gql(app: &Router, query: &str, variables: Value) -> Value {
    let body = serde_json::json!({ "query": query, "variables": variables });
    let (status, json) = send(app, Method::POST, "/graphql", Some(body)).await;
    assert_eq!(status, StatusCode::OK, "GraphQL transport failed: {json}");
    json
}

/// The `data` of a GraphQL response that must have succeeded.
pub async fn gql_ok(app: &Router, query: &str, variables: Value) -> Value {
    let json = gql(app, query, variables).await;
    assert!(json.get("errors").is_none(), "GraphQL errors: {json}");
    json["data"].clone()
}

/// The `extensions.code` of the first error of a GraphQL response, which must
/// have failed.
pub fn gql_error_code(response: &Value) -> String {
    response["errors"][0]["extensions"]["code"]
        .as_str()
        .unwrap_or_else(|| panic!("expected a GraphQL error: {response}"))
        .to_string()
}

/// A new tree named `name`; its id.
pub async fn new_tree(app: &Router, name: &str) -> String {
    ok(
        app,
        Method::POST,
        "/api/v1/trees",
        Some(serde_json::json!({ "name": name })),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// A new person of unknown sex in `tree_id`; its id.
pub async fn new_person(app: &Router, tree_id: &str) -> String {
    ok(
        app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/persons"),
        Some(serde_json::json!({ "sex": "unknown" })),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

// ── Generated trees ─────────────────────────────────────────────────────

const SURNAMES: [&str; 7] = [
    "Ashdown",
    "Birchley",
    "Coldwell",
    "Dunmore",
    "Elmsworth",
    "Fernhill",
    "Greywood",
];
const MEN: [&str; 4] = ["Arthur", "Bernard", "Cyril", "Dorian"];
const WOMEN: [&str; 4] = ["Alice", "Beatrice", "Clara", "Delia"];
const PLACES: [&str; 5] = [
    "Northfield",
    "Southmere",
    "Eastbrook",
    "Westford",
    "Millbury",
];

/// One person of a family block: (sex, surname offset, generation).
const BLOCK: [(char, usize, i32); 10] = [
    ('M', 0, 0), // 0 the block's root
    ('M', 0, 1), // 1 father
    ('F', 1, 1), // 2 mother
    ('M', 0, 2), // 3 paternal grandfather
    ('F', 2, 2), // 4 paternal grandmother
    ('M', 1, 2), // 5 maternal grandfather
    ('F', 3, 2), // 6 maternal grandmother
    ('F', 0, 0), // 7 sister
    ('M', 0, 0), // 8 brother
    ('F', 4, 0), // 9 wife
];

/// The block's families: (husband, wife, children).
const FAMILIES: [(usize, usize, &[usize]); 4] =
    [(1, 2, &[0, 7, 8]), (3, 4, &[1]), (5, 6, &[2]), (0, 9, &[])];

/// A fictitious GEDCOM of `blocks` unrelated three-generation families, ten
/// persons each, drawing on small pools of names and places so that a larger
/// tree repeats them as a real one does. Block 0's root is named "Anchor"
/// so the tests can find it.
pub fn family_blocks_gedcom(blocks: usize) -> String {
    let mut out =
        String::from("0 HEAD\n1 GEDC\n2 VERS 5.5.1\n2 FORM LINEAGE-LINKED\n1 CHAR UTF-8\n");
    for b in 0..blocks {
        out += &format!("0 @S{b}@ SOUR\n1 TITL Parish register {b}\n");
        for (k, &(sex, surname, generation)) in BLOCK.iter().enumerate() {
            let given = match (b, k, sex) {
                (0, 0, _) => "Anchor",
                (_, _, 'M') => MEN[(b + k) % MEN.len()],
                _ => WOMEN[(b + k) % WOMEN.len()],
            };
            let surname = SURNAMES[(b + surname) % SURNAMES.len()];
            // Four blocks a year: a larger tree reaches further back, as a
            // real one grown by its research does.
            let year = 1900 - 30 * generation - (b / 4) as i32;
            let place = PLACES[(b + k) % PLACES.len()];
            out += &format!(
                "0 @I{b}_{k}@ INDI\n1 NAME {given} /{surname}/\n1 SEX {sex}\n\
                 1 BIRT\n2 DATE {year}\n2 PLAC {place}, Shire\n2 SOUR @S{b}@\n"
            );
            if generation == 1 {
                out += "1 OCCU Weaver\n";
            }
            if generation == 2 {
                out += &format!("1 DEAT\n2 DATE {}\n", year + 60);
            }
            for (f, &(husband, wife, children)) in FAMILIES.iter().enumerate() {
                if husband == k || wife == k {
                    out += &format!("1 FAMS @F{b}_{f}@\n");
                }
                if children.contains(&k) {
                    out += &format!("1 FAMC @F{b}_{f}@\n");
                }
            }
        }
        for (f, &(husband, wife, children)) in FAMILIES.iter().enumerate() {
            out += &format!("0 @F{b}_{f}@ FAM\n1 HUSB @I{b}_{husband}@\n1 WIFE @I{b}_{wife}@\n");
            for child in children {
                out += &format!("1 CHIL @I{b}_{child}@\n");
            }
            out += &format!("1 MARR\n2 DATE 18{:02}\n2 PLAC Northfield, Shire\n", 50 + f);
        }
    }
    out + "0 TRLR\n"
}

/// A tree of [`family_blocks_gedcom`]`(blocks)`, with block 0's root as its SOSA root,
/// in the [`app_on`] router over `db`; the tree's id and that root's.
pub async fn family_blocks_tree(
    app: &Router,
    db: &DatabaseConnection,
    blocks: usize,
) -> (String, String) {
    let tree = ok(
        app,
        Method::POST,
        "/api/v1/trees",
        Some(serde_json::json!({ "name": "Scaling" })),
    )
    .await;
    let tree_id = tree["id"].as_str().unwrap().to_owned();
    import_gedcom(app, db, &tree_id, &family_blocks_gedcom(blocks)).await;
    let profiles = all_profiles(app, &tree_id).await;
    let anchor = profiles
        .iter()
        .find(|p| p["primary_name"]["given_names"] == "Anchor")
        .expect("block 0's root")["person_id"]
        .as_str()
        .unwrap()
        .to_owned();
    ok(
        app,
        Method::PUT,
        &format!("/api/v1/trees/{tree_id}"),
        Some(serde_json::json!({ "sosa_root_person_id": anchor })),
    )
    .await;
    (tree_id, anchor)
}
