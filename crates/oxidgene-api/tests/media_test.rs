//! Integration tests for media upload, serving and vignettes (Sprint F.1).
//!
//! Each test gets its own SQLite database and its own media directory, so an
//! upload in one cannot be observed by another, and nothing is left on disk.

use crate::common;

use std::io::Cursor;
use std::path::PathBuf;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use oxidgene_api::{AppState, build_router};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

use common::{send, setup_db};

// ── Harness ─────────────────────────────────────────────────────────

/// A media directory that removes itself when the test ends.
struct TempRoot(PathBuf);

impl TempRoot {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("oxidgene-media-test-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&path).expect("create media root");
        Self(path)
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A router, its media root, and a tree to hang media off.
struct Harness {
    app: axum::Router,
    db: sea_orm::DatabaseConnection,
    root: TempRoot,
    tree_id: Uuid,
}

impl Harness {
    /// The file the export job of the tree made with the options of
    /// `query` (`format=…` among them) writes, run by a worker over the
    /// harness's store.
    async fn exported(&self, query: &str) -> Vec<u8> {
        let worker = oxidgene_service::service::background_job::BackgroundJobWorker::new(
            self.db.clone(),
            std::sync::Arc::new(oxidgene_service::profile::ProfileService::new(
                self.db.clone(),
            )),
            std::sync::Arc::new(oxidgene_service::media::FsStore::new(&self.root.0)),
            "media-export-worker",
        );
        let (status, file) =
            common::export_job(&self.app, &worker, &self.tree_id.to_string(), query).await;
        assert_eq!(status["phase"], "completed", "{status}");
        file
    }
}

async fn setup() -> Harness {
    let db = setup_db().await;
    let root = TempRoot::new();
    let app = build_router(AppState::new(db.clone(), &root.0));

    let (status, tree) = send(
        &app,
        Method::POST,
        "/api/v1/trees",
        Some(json!({"name": "Test tree"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "tree setup failed: {tree}");
    let tree_id = Uuid::parse_str(tree["id"].as_str().unwrap()).unwrap();

    Harness {
        app,
        db,
        root,
        tree_id,
    }
}

/// Build a multipart body by hand — there is no multipart writer in the dev
/// dependencies, and the format is three lines of framing per part.
fn multipart(parts: &[(&str, Option<&str>, &[u8])]) -> (String, Vec<u8>) {
    let boundary = "----oxidgeneTestBoundary7MA4YWxkTrZu0gW";
    let mut body = Vec::new();
    for (name, file_name, content) in parts {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        match file_name {
            Some(file_name) => body.extend_from_slice(
                format!(
                    "Content-Disposition: form-data; name=\"{name}\"; filename=\"{file_name}\"\r\n\
                     Content-Type: application/octet-stream\r\n\r\n"
                )
                .as_bytes(),
            ),
            None => body.extend_from_slice(
                format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
            ),
        }
        body.extend_from_slice(content);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

/// Create an empty document, the container every set of bytes is a page of.
async fn new_document(app: &axum::Router, tree_id: Uuid, title: Option<&str>) -> String {
    let (status, document) = send(
        app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/media/document"),
        Some(json!({ "title": title })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "document setup failed: {document}"
    );
    document["id"].as_str().unwrap().to_string()
}

/// Upload a file as a page.
///
/// Every set of bytes is a page of a document, so a caller that names neither
/// a document nor an existing page to fill in gets a fresh single-page
/// document. Tests about a document's own behaviour pass their own
/// `document_id` part instead.
async fn upload(
    app: &axum::Router,
    tree_id: Uuid,
    parts: &[(&str, Option<&str>, &[u8])],
) -> (StatusCode, Value) {
    let named = parts
        .iter()
        .any(|(name, _, _)| *name == "document_id" || *name == "media_id");
    let document_id;
    let owned;
    let parts = if named {
        parts
    } else {
        document_id = new_document(app, tree_id, None).await;
        let mut all = parts.to_vec();
        all.push(("document_id", None, document_id.as_bytes()));
        owned = all;
        owned.as_slice()
    };
    let (content_type, body) = multipart(parts);
    let request = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/trees/{tree_id}/media/upload"))
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, value)
}

/// `GET uri` with `headers`, following a versioned asset's redirect to its
/// current version as a browser does (docs/architecture.md §4.3).
async fn raw(
    app: &axum::Router,
    uri: &str,
    headers: &[(header::HeaderName, &str)],
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let answer = raw_once(app, uri, headers).await;
    if answer.0 == StatusCode::TEMPORARY_REDIRECT {
        let location = answer.1[header::LOCATION].to_str().unwrap().to_string();
        return raw_once(app, &location, headers).await;
    }
    answer
}

/// One `GET uri` with `headers`, a redirect answered as it is.
async fn raw_once(
    app: &axum::Router,
    uri: &str,
    headers: &[(header::HeaderName, &str)],
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().method(Method::GET).uri(uri);
    for (name, value) in headers {
        builder = builder.header(name, *value);
    }
    let response = app
        .clone()
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let response_headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, response_headers, bytes.to_vec())
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut img = image::RgbImage::new(width, height);
    for (x, y, pixel) in img.enumerate_pixels_mut() {
        *pixel = image::Rgb([(x % 256) as u8, (y % 256) as u8, 90]);
    }
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

/// A fictitious two-page scanned PDF: page 1 paints an 800 × 600 JPEG,
/// page 2 is blank.
fn scanned_pdf() -> Vec<u8> {
    let mut jpeg = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::new(800, 600))
        .write_to(&mut jpeg, image::ImageFormat::Jpeg)
        .unwrap();
    let jpeg = jpeg.into_inner();
    common::pdf::build(
        &[
            common::pdf::Page {
                images: vec![common::pdf::Image::jpeg(&jpeg, 800, 600)],
                ..common::pdf::Page::default()
            },
            common::pdf::Page::default(),
        ],
        "",
    )
}

/// Exercise the URL capability and its HTTP representation with the same inputs.
async fn download_access(
    h: &Harness,
    tree_id: Uuid,
    id: &str,
    archive: bool,
    expected: StatusCode,
) -> (axum::http::HeaderMap, Vec<u8>) {
    let suffix = if archive { "archive" } else { "download" };
    let url = format!("/api/v1/trees/{tree_id}/media/{id}/{suffix}");
    let (status, headers, bytes) = raw(&h.app, &url, &[]).await;
    assert_eq!(status, expected, "{url}");
    #[cfg(feature = "graphql")]
    {
        let field = if archive {
            "mediaArchive"
        } else {
            "mediaDownload"
        };
        let (_, result) = send(
            &h.app,
            Method::POST,
            "/graphql",
            Some(json!({"query": format!(
                "{{ {field}(treeId: \"{tree_id}\", id: \"{id}\") {{ url }} }}"
            )})),
        )
        .await;
        if expected.is_success() {
            assert!(result.get("errors").is_none(), "{result}");
            assert_eq!(result["data"][field]["url"], url, "{result}");
        } else {
            assert!(
                result["errors"]
                    .as_array()
                    .is_some_and(|errors| !errors.is_empty()),
                "{result}"
            );
            assert!(result["data"][field].is_null(), "{result}");
        }
    }
    (headers, bytes)
}

#[tokio::test]
async fn single_media_downloads_are_attachments_while_files_remain_inline() {
    let h = setup().await;
    for (name, content_type, content) in [
        ("scan.png", "image/png", png(12, 10)),
        (
            "document.pdf",
            "application/pdf",
            b"%PDF-1.4\nexample\n".to_vec(),
        ),
    ] {
        let (status, page) = upload(&h.app, h.tree_id, &[("file", Some(name), &content)]).await;
        assert_eq!(status, StatusCode::CREATED, "{page}");
        let id = page["id"].as_str().unwrap();
        let (headers, bytes) = download_access(&h, h.tree_id, id, false, StatusCode::OK).await;
        assert_eq!(bytes, content);
        assert_eq!(headers[header::CONTENT_TYPE], content_type);
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert!(
            headers[header::CONTENT_DISPOSITION]
                .to_str()
                .unwrap()
                .starts_with("attachment;")
        );
        assert!(
            headers[header::CONTENT_DISPOSITION]
                .to_str()
                .unwrap()
                .contains(name)
        );

        let file_url = format!("/api/v1/trees/{}/media/{id}/file", h.tree_id);
        let (status, headers, bytes) = raw(&h.app, &file_url, &[]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(bytes, content);
        assert!(
            headers[header::CONTENT_DISPOSITION]
                .to_str()
                .unwrap()
                .starts_with("inline;")
        );
        assert_eq!(headers["x-content-type-options"], "nosniff");
        // Browsers' PDF viewers refuse a sandbox; everything else gets one.
        assert_eq!(
            headers.get("content-security-policy").is_some(),
            content_type != "application/pdf"
        );
        let (status, _, bytes) = raw(
            &h.app,
            &format!("/api/v1/trees/{}/media/{id}/download", h.tree_id),
            &[(header::IF_NONE_MATCH, "\"a-validator\"")],
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "explicit downloads always transfer the original"
        );
        assert_eq!(bytes, content);
    }
}

#[tokio::test]
async fn a_stored_file_keeps_the_type_its_bytes_were_sniffed_as() {
    let h = setup().await;
    let (_, media) = upload(&h.app, h.tree_id, &[("file", Some("scan.png"), &png(4, 4))]).await;
    let id = media["id"].as_str().unwrap();
    let url = format!("/api/v1/trees/{}/media/{id}", h.tree_id);

    // Relabelled, a crafted image would be served — and rendered — as a page.
    let (status, _) = send(
        &h.app,
        Method::PUT,
        &url,
        Some(serde_json::json!({ "mime_type": "text/html" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, headers, _) = raw(&h.app, &format!("{url}/file"), &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "image/png");
    assert_eq!(headers["content-security-policy"], "sandbox");
    assert_eq!(headers["x-content-type-options"], "nosniff");
}

#[tokio::test]
async fn document_downloads_are_complete_stored_zips_in_reading_order() {
    use std::io::Read;

    let h = setup().await;
    let doc = document(&h, "../../Example register.pdf").await;
    let mut ids = Vec::new();
    let contents = [png(12, 10), b"%PDF-1.4\nexample\n".to_vec()];
    for content in &contents {
        let (status, page) = upload(
            &h.app,
            h.tree_id,
            &[
                ("file", Some("same.bin"), content),
                ("document_id", None, doc.as_bytes()),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{page}");
        ids.push(page["id"].as_str().unwrap().to_string());
    }
    let (status, _) = send(
        &h.app,
        Method::PUT,
        &format!("/api/v1/trees/{}/media/{doc}/pages", h.tree_id),
        Some(json!({"page_ids": [ids[1], ids[0]]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (headers, bytes) = download_access(&h, h.tree_id, &doc, true, StatusCode::OK).await;
    assert_eq!(headers[header::CONTENT_TYPE], "application/zip");
    assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
    assert_eq!(headers[header::CONTENT_LENGTH], bytes.len().to_string());
    let disposition = headers[header::CONTENT_DISPOSITION].to_str().unwrap();
    assert!(disposition.starts_with("attachment;"), "{disposition}");
    assert!(
        disposition.contains("Example register.zip"),
        "{disposition}"
    );
    assert!(!disposition.contains("../"), "{disposition}");
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    assert_eq!(archive.len(), 2);
    for (index, expected) in contents.iter().rev().enumerate() {
        let mut entry = archive.by_index(index).unwrap();
        assert_eq!(entry.compression(), zip::CompressionMethod::Stored);
        assert_eq!(entry.name().unwrap(), format!("{:03}_same.bin", index + 1));
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        assert_eq!(&bytes, expected);
    }
}

#[tokio::test]
async fn media_downloads_reject_missing_foreign_and_deleted_records() {
    let h = setup().await;
    let doc = document(&h, "Example document").await;
    let id = add_page(&h, &doc, "page.png").await;
    let (_, other) = send(
        &h.app,
        Method::POST,
        "/api/v1/trees",
        Some(json!({"name": "Other test tree"})),
    )
    .await;
    let other_tree = Uuid::parse_str(other["id"].as_str().unwrap()).unwrap();
    for (archive, target) in [(false, &id), (true, &doc)] {
        download_access(&h, other_tree, target, archive, StatusCode::NOT_FOUND).await;
        download_access(
            &h,
            h.tree_id,
            &Uuid::now_v7().to_string(),
            archive,
            StatusCode::NOT_FOUND,
        )
        .await;
        download_access(
            &h,
            h.tree_id,
            "not-a-uuid",
            archive,
            StatusCode::BAD_REQUEST,
        )
        .await;
    }
    let (status, _) = send(
        &h.app,
        Method::DELETE,
        &format!("/api/v1/trees/{}/media/{doc}", h.tree_id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    download_access(&h, h.tree_id, &id, false, StatusCode::NOT_FOUND).await;
    download_access(&h, h.tree_id, &doc, true, StatusCode::NOT_FOUND).await;
}

#[tokio::test]
async fn media_downloads_never_fetch_remote_pages_or_skip_unheld_pages() {
    let h = setup().await;
    let doc = document(&h, "Example document").await;
    download_access(&h, h.tree_id, &doc, true, StatusCode::NOT_FOUND).await;
    download_access(&h, h.tree_id, &doc, false, StatusCode::NOT_FOUND).await;
    add_page(&h, &doc, "held.png").await;
    let (status, stub) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media", h.tree_id),
        Some(
            json!({"document_id": doc, "file_name": "missing", "file_path": "media/missing.png",
            "mime_type": "application/octet-stream", "file_size": 0}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{stub}");
    // A record naming a file nobody uploaded has neither bytes nor address:
    // there is nothing to put in the archive on its behalf.
    download_access(
        &h,
        h.tree_id,
        stub["id"].as_str().unwrap(),
        false,
        StatusCode::NOT_FOUND,
    )
    .await;
    download_access(&h, h.tree_id, &doc, true, StatusCode::NOT_FOUND).await;
}

#[tokio::test]
async fn a_remote_page_travels_in_the_archive_as_a_shortcut() {
    // We never fetch a remote file, so the archive cannot carry its bytes.
    // Leaving the page out would make a two-page document unzip to one, so the
    // address travels instead, as the `.url` file a double-click opens.
    let h = setup().await;
    let doc = document(&h, "Example document").await;
    add_page(&h, &doc, "held.png").await;
    let url = "https://archives.example.invalid/scan/42.jpg";
    let (status, remote) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media", h.tree_id),
        Some(json!({
            "document_id": doc,
            "file_name": "42.jpg",
            "mime_type": "",
            "file_path": url,
            "file_size": 0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{remote}");

    // The page alone is still not a download: there are no bytes here.
    download_access(
        &h,
        h.tree_id,
        remote["id"].as_str().unwrap(),
        false,
        StatusCode::NOT_FOUND,
    )
    .await;

    let (_, bytes) = download_access(&h, h.tree_id, &doc, true, StatusCode::OK).await;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let names = archive
        .file_names()
        .map(|name| name.unwrap().into_owned())
        .collect::<Vec<_>>();
    assert_eq!(names.len(), 2, "both pages are in the archive: {names:?}");
    let shortcut = names
        .iter()
        .find(|name| name.ends_with(".url"))
        .unwrap_or_else(|| panic!("no shortcut entry among {names:?}"))
        .clone();
    assert_eq!(shortcut, "002_42.jpg.url", "the reading order is preserved");
    let mut contents = String::new();
    std::io::Read::read_to_string(&mut archive.by_name(&shortcut).unwrap(), &mut contents).unwrap();
    assert_eq!(contents, format!("[InternetShortcut]\r\nURL={url}\r\n"));
}

#[tokio::test]
async fn media_downloads_report_storage_loss_instead_of_returning_partial_archives() {
    let h = setup().await;
    let doc = document(&h, "Example document").await;
    add_page(&h, &doc, "held.png").await;
    let (status, page) = upload(
        &h.app,
        h.tree_id,
        &[
            ("file", Some("lost.pdf"), b"%PDF-1.4\nexample\n"),
            ("document_id", None, doc.as_bytes()),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    std::fs::remove_file(h.root.0.join(page["storage_key"].as_str().unwrap())).unwrap();
    for (archive, id) in [(false, page["id"].as_str().unwrap()), (true, doc.as_str())] {
        let (headers, _) = download_access(
            &h,
            h.tree_id,
            id,
            archive,
            StatusCode::INTERNAL_SERVER_ERROR,
        )
        .await;
        assert_eq!(headers[header::CONTENT_TYPE], "application/json");
        assert!(!headers.contains_key(header::CONTENT_DISPOSITION));
    }
}

#[tokio::test]
async fn media_downloads_reject_cross_tree_storage_keys_and_page_rows() {
    use oxidgene_db::entities::media;
    use sea_orm::{ActiveModelTrait, ActiveValue::Set};

    let h = setup().await;
    let doc = document(&h, "Example document").await;
    let page = add_page(&h, &doc, "page.png").await;
    let (_, other) = send(
        &h.app,
        Method::POST,
        "/api/v1/trees",
        Some(json!({"name": "Other test tree"})),
    )
    .await;
    let other_tree = Uuid::parse_str(other["id"].as_str().unwrap()).unwrap();
    let (_, foreign) = upload(
        &h.app,
        other_tree,
        &[("file", Some("other.png"), &png(4, 4))],
    )
    .await;
    let page_id = Uuid::parse_str(&page).unwrap();
    // Simulate corrupt persisted references without weakening production writes.
    media::ActiveModel {
        id: Set(page_id),
        storage_key: Set(Some(foreign["storage_key"].as_str().unwrap().to_string())),
        ..Default::default()
    }
    .update(&h.db)
    .await
    .unwrap();
    download_access(&h, h.tree_id, &page, false, StatusCode::NOT_FOUND).await;
    download_access(&h, h.tree_id, &doc, true, StatusCode::NOT_FOUND).await;
    let (status, _, _) = raw(
        &h.app,
        &format!("/api/v1/trees/{}/media/{page}/file", h.tree_id),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    media::ActiveModel {
        id: Set(page_id),
        tree_id: Set(other_tree),
        ..Default::default()
    }
    .update(&h.db)
    .await
    .unwrap();
    download_access(&h, h.tree_id, &doc, true, StatusCode::NOT_FOUND).await;
}

#[tokio::test]
async fn media_downloads_reject_deleted_trees_before_purge() {
    use oxidgene_db::entities::tree;
    use sea_orm::{ActiveModelTrait, ActiveValue::Set};

    let h = setup().await;
    let doc = document(&h, "Example document").await;
    let page = add_page(&h, &doc, "page.png").await;
    // Keep the bytes and child rows in place to test the pre-purge window.
    tree::ActiveModel {
        id: Set(h.tree_id),
        deleted_at: Set(Some(chrono::Utc::now())),
        ..Default::default()
    }
    .update(&h.db)
    .await
    .unwrap();
    download_access(&h, h.tree_id, &page, false, StatusCode::NOT_FOUND).await;
    download_access(&h, h.tree_id, &doc, true, StatusCode::NOT_FOUND).await;
    let (status, _, _) = raw(
        &h.app,
        &format!("/api/v1/trees/{}/media/{page}/file", h.tree_id),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

// ── Upload ──────────────────────────────────────────────────────────

#[tokio::test]
async fn uploading_a_photo_creates_a_record_that_knows_its_own_shape() {
    let h = setup().await;
    let (status, media) = upload(
        &h.app,
        h.tree_id,
        &[
            ("file", Some("portrait.png"), &png(1200, 900)),
            ("title", None, b"Grandparents"),
            ("description", None, b"Taken in the garden"),
        ],
    )
    .await;

    assert_eq!(status, StatusCode::CREATED, "{media}");
    assert_eq!(media["file_name"], "portrait.png");
    assert_eq!(media["mime_type"], "image/png");
    assert_eq!(media["width"], 1200);
    assert_eq!(media["height"], 900);
    assert_eq!(media["page_count"], 1);
    assert_eq!(media["title"], "Grandparents");
    assert_eq!(media["description"], "Taken in the garden");
    assert_eq!(media["sha256"].as_str().unwrap().len(), 64);
    assert!(media["storage_key"].is_string());
    assert!(media["thumbnail_key"].is_string());
}

#[cfg(feature = "graphql")]
/// The files stored under `root` for tree `tree_id`.
fn stored_files(root: &std::path::Path, tree_id: Uuid) -> usize {
    fn count(directory: &std::path::Path) -> usize {
        std::fs::read_dir(directory).map_or(0, |entries| {
            entries
                .flatten()
                .map(|entry| {
                    let path = entry.path();
                    if path.is_dir() { count(&path) } else { 1 }
                })
                .sum()
        })
    }
    count(&root.join(tree_id.to_string()))
}

/// An upload into a record of another tree is not found, and stores no
/// byte — on both surfaces.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn an_upload_into_a_document_of_another_tree_stores_nothing() {
    let h = setup().await;
    let (_, other) = send(
        &h.app,
        Method::POST,
        "/api/v1/trees",
        Some(json!({ "name": "Elsewhere" })),
    )
    .await;
    let other_tree = Uuid::parse_str(other["id"].as_str().unwrap()).unwrap();
    let foreign = new_document(&h.app, other_tree, None).await;

    let (status, body) = upload(
        &h.app,
        h.tree_id,
        &[
            ("file", Some("photo.png"), &png(32, 32)),
            ("document_id", None, foreign.as_bytes()),
        ],
    )
    .await;

    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let response = upload_over_graphql(&h.app, h.tree_id, &foreign, &png(32, 32)).await;
    assert_eq!(common::gql_error_code(&response), "NOT_FOUND", "{response}");
    assert_eq!(stored_files(&h.root.0, h.tree_id), 0);
}

#[cfg(feature = "graphql")]
/// Upload `bytes` as a new page of `document_id` through GraphQL; the whole
/// response.
async fn upload_over_graphql(
    app: &axum::Router,
    tree_id: Uuid,
    document_id: &str,
    bytes: &[u8],
) -> Value {
    use base64::Engine as _;
    common::gql(
        app,
        "mutation($t: ID!, $d: String!, $c: String!) { uploadMediaFile(treeId: $t, input: { documentId: $d, fileName: \"photo.png\", contentBase64: $c }) { id } }",
        json!({
            "t": tree_id,
            "d": document_id,
            "c": base64::engine::general_purpose::STANDARD.encode(bytes),
        }),
    )
    .await
}

/// An upload whose rows cannot be written deletes the objects it stored —
/// on both surfaces.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn an_upload_whose_rows_fail_leaves_no_stored_object() {
    // The trigger that makes the write fail is SQLite's.
    let db = common::setup_sqlite_db().await;
    let root = TempRoot::new();
    let app = build_router(AppState::new(db.clone(), &root.0));
    let (_, tree) = send(
        &app,
        Method::POST,
        "/api/v1/trees",
        Some(json!({ "name": "Refusing" })),
    )
    .await;
    let tree_id = Uuid::parse_str(tree["id"].as_str().unwrap()).unwrap();
    let document = new_document(&app, tree_id, None).await;
    use sea_orm::ConnectionTrait as _;
    db.execute_unprepared(
        "CREATE TRIGGER refuse_page BEFORE INSERT ON media \
         WHEN NEW.parent_media_id IS NOT NULL BEGIN SELECT RAISE(ABORT, 'refused'); END",
    )
    .await
    .unwrap();

    let (status, body) = upload(
        &app,
        tree_id,
        &[
            ("file", Some("photo.png"), &png(48, 48)),
            ("document_id", None, document.as_bytes()),
        ],
    )
    .await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert_eq!(stored_files(&root.0, tree_id), 0);
    let response = upload_over_graphql(&app, tree_id, &document, &png(48, 48)).await;
    assert_eq!(
        common::gql_error_code(&response),
        "DATABASE_ERROR",
        "{response}"
    );
    assert_eq!(stored_files(&root.0, tree_id), 0);
}

#[tokio::test]
async fn the_uploaded_bytes_actually_land_under_the_media_root() {
    let h = setup().await;
    let content = png(64, 64);
    let (_, media) = upload(&h.app, h.tree_id, &[("file", Some("photo.png"), &content)]).await;

    let key = media["storage_key"].as_str().unwrap();
    let path = h.root.0.join(key);
    assert!(path.exists(), "nothing at {}", path.display());
    assert_eq!(std::fs::read(&path).unwrap(), content);
    assert!(
        key.starts_with(&h.tree_id.to_string()),
        "keys are scoped per tree: {key}"
    );
}

#[tokio::test]
async fn a_file_type_we_do_not_accept_is_refused() {
    let h = setup().await;
    let (status, body) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("payload.png"), b"\x7fELF\x02\x01\x01\x00")],
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "validation_error");
    assert!(
        !h.root.0.join(h.tree_id.to_string()).exists(),
        "a refused upload should leave nothing behind"
    );
}

#[tokio::test]
async fn a_form_without_a_file_part_is_refused() {
    let h = setup().await;
    let (status, body) = upload(&h.app, h.tree_id, &[("title", None, b"just a title")]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "validation_error");
}

#[tokio::test]
async fn the_same_photo_uploaded_twice_is_two_records_over_one_file() {
    let h = setup().await;
    let content = png(200, 200);

    let (_, first) = upload(&h.app, h.tree_id, &[("file", Some("census.png"), &content)]).await;
    let (_, second) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("census-again.png"), &content)],
    )
    .await;

    assert_ne!(first["id"], second["id"], "each upload is its own record");
    assert_eq!(
        first["storage_key"], second["storage_key"],
        "identical bytes should share one file"
    );
    assert_eq!(second["file_name"], "census-again.png");
}

#[tokio::test]
async fn bytes_can_be_attached_to_a_record_that_had_none() {
    let h = setup().await;

    // The state a GEDCOM import leaves behind: a name, a path, no file.
    let doc = new_document(&h.app, h.tree_id, None).await;
    let (status, stub) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media", h.tree_id),
        Some(json!({
            "document_id": doc,
            "file_name": "grandpere.jpg",
            "mime_type": "image/jpeg",
            "file_path": "D:\\Photos\\grandpere.jpg",
            "file_size": 0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{stub}");
    assert!(stub["storage_key"].is_null());

    let media_id = stub["id"].as_str().unwrap().to_string();
    let (status, filled) = upload(
        &h.app,
        h.tree_id,
        &[
            ("file", Some("grandpere.png"), &png(300, 400)),
            ("media_id", None, media_id.as_bytes()),
        ],
    )
    .await;

    assert_eq!(status, StatusCode::OK, "attaching updates, not creates");
    assert_eq!(filled["id"], media_id.as_str());
    assert!(filled["storage_key"].is_string());
    assert_eq!(filled["height"], 400);
    assert_eq!(
        filled["file_path"], "D:\\Photos\\grandpere.jpg",
        "the GEDCOM path is what export round-trips, so it survives"
    );
}

// ── Serving ─────────────────────────────────────────────────────────

#[tokio::test]
async fn a_stored_file_is_served_back_byte_for_byte() {
    let h = setup().await;
    let content = png(500, 250);
    let (_, media) = upload(&h.app, h.tree_id, &[("file", Some("acte.png"), &content)]).await;
    let id = media["id"].as_str().unwrap();

    let (status, headers, bytes) = raw(
        &h.app,
        &format!("/api/v1/trees/{}/media/{id}/file", h.tree_id),
        &[],
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, content);
    assert_eq!(headers[header::CONTENT_TYPE], "image/png");
    assert!(
        headers[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .contains("acte.png")
    );
}

/// Every picture of a medium is answered at its version, immutable, and
/// any other address of it is redirected there: no lifetime, no
/// revalidation (docs/architecture.md §4.3).
#[tokio::test]
async fn a_medium_is_immutable_at_its_version_and_redirected_to_it_otherwise() {
    let h = setup().await;
    let (_, media) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("photo.png"), &png(600, 600))],
    )
    .await;
    let id = media["id"].as_str().unwrap();
    let version = &media["sha256"].as_str().unwrap()[..16];
    for rendition in ["file", "thumbnail", "card"] {
        let base = format!("/api/v1/trees/{}/media/{id}/{rendition}", h.tree_id);
        let current = format!("{base}?v={version}");
        let (status, headers, bytes) = raw_once(&h.app, &current, &[]).await;
        assert_eq!(status, StatusCode::OK, "{rendition}");
        assert!(!bytes.is_empty(), "{rendition}");
        assert_eq!(
            headers[header::CACHE_CONTROL],
            "private, max-age=31536000, immutable",
            "{rendition}"
        );
        assert!(headers.get(header::ETAG).is_none(), "{rendition}");
        // A validator is not looked at: there is nothing to revalidate.
        let (status, _, again) =
            raw_once(&h.app, &current, &[(header::IF_NONE_MATCH, "\"x\"")]).await;
        assert_eq!((status, again), (StatusCode::OK, bytes), "{rendition}");

        for other in [
            base.clone(),
            format!("{base}?v=0000000000000000"),
            format!("{base}?v="),
        ] {
            let (status, headers, body) = raw_once(&h.app, &other, &[]).await;
            assert_eq!(status, StatusCode::TEMPORARY_REDIRECT, "{other}");
            assert_eq!(headers[header::LOCATION], current.as_str(), "{other}");
            assert_eq!(headers[header::CACHE_CONTROL], "no-store", "{other}");
            assert!(body.is_empty(), "{other}");
        }
    }
}

#[tokio::test]
async fn the_thumbnail_is_a_smaller_decodable_image() {
    let h = setup().await;
    let (_, media) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("large.png"), &png(2000, 1000))],
    )
    .await;
    let id = media["id"].as_str().unwrap();

    let (status, headers, bytes) = raw(
        &h.app,
        &format!("/api/v1/trees/{}/media/{id}/thumbnail", h.tree_id),
        &[],
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "image/jpeg");
    let thumb = image::load_from_memory(&bytes).expect("thumbnail decodes");
    assert!(thumb.width() <= 400 && thumb.height() <= 400, "not scaled");
    assert!(bytes.len() < png(2000, 1000).len(), "not actually smaller");
}

#[tokio::test]
async fn a_scanned_pdf_serves_a_thumbnail_of_its_scan_and_counts_its_pages() {
    let h = setup().await;
    let (status, media) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("acte.pdf"), &scanned_pdf())],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{media}");
    assert_eq!(media["mime_type"], "application/pdf");
    assert_eq!(media["page_count"], 2, "{media}");
    assert!(media["thumbnail_key"].is_string(), "{media}");
    assert!(
        media["width"].is_null(),
        "a document is not a picture: {media}"
    );
    let id = media["id"].as_str().unwrap();

    let (status, headers, bytes) = raw(
        &h.app,
        &format!("/api/v1/trees/{}/media/{id}/thumbnail", h.tree_id),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "image/jpeg");
    let thumb = image::load_from_memory(&bytes).expect("thumbnail decodes");
    assert_eq!((thumb.width(), thumb.height()), (400, 300));
}

#[tokio::test]
async fn a_pdf_with_no_scan_has_no_thumbnail_to_serve() {
    let h = setup().await;
    let (status, media) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("acte.pdf"), &common::pdf::text(3))],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{media}");
    assert!(media["thumbnail_key"].is_null());
    assert_eq!(media["page_count"], 3, "{media}");
    let id = media["id"].as_str().unwrap();

    let (status, _, _) = raw(
        &h.app,
        &format!("/api/v1/trees/{}/media/{id}/thumbnail", h.tree_id),
        &[],
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "the gallery falls back to an icon on this status alone"
    );
}

#[tokio::test]
async fn a_record_with_no_bytes_has_no_file_to_serve() {
    let h = setup().await;
    let (_, stub) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media", h.tree_id),
        Some(json!({
            "document_id": new_document(&h.app, h.tree_id, None).await,
            "file_name": "missing.jpg",
            "mime_type": "image/jpeg",
            "file_path": "media/missing.jpg",
            "file_size": 0
        })),
    )
    .await;
    let id = stub["id"].as_str().unwrap();

    let (status, _, _) = raw(
        &h.app,
        &format!("/api/v1/trees/{}/media/{id}/file", h.tree_id),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

// ── Vignettes ───────────────────────────────────────────────────────

/// The document a just-uploaded page belongs to.
///
/// A gallery lists documents and a link points at one; the page is where the
/// bytes and the crops live. Tests that attach a media to somebody want this,
/// tests that assert on the file itself want the page.
fn document_of(page: &Value) -> String {
    page["parent_media_id"]
        .as_str()
        .expect("an uploaded page belongs to a document")
        .to_string()
}

/// Upload a scan and return its id, for the vignette tests.
async fn scan(h: &Harness, width: u32, height: u32) -> String {
    let (_, media) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("register.png"), &png(width, height))],
    )
    .await;
    media["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn several_entries_on_one_page_are_several_vignettes_over_one_scan() {
    let h = setup().await;
    let media_id = scan(&h, 1000, 800).await;
    let base = format!("/api/v1/trees/{}", h.tree_id);

    for (index, y) in [0, 200, 400].iter().enumerate() {
        let (status, vignette) = send(
            &h.app,
            Method::POST,
            &format!("{base}/media/{media_id}/vignettes"),
            Some(json!({"x": 0, "y": y, "width": 1000, "height": 200,
                        "title": format!("entry {index}")})),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{vignette}");
    }

    let (status, listed) = send(
        &h.app,
        Method::GET,
        &format!("{base}/media/{media_id}/vignettes"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed.as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn a_crop_larger_than_its_scan_is_refused() {
    let h = setup().await;
    let media_id = scan(&h, 400, 300).await;

    let (status, body) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media/{media_id}/vignettes", h.tree_id),
        Some(json!({"x": 300, "y": 0, "width": 200, "height": 100})),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "validation_error");
    assert_eq!(body["message"], "The request is invalid");
    assert!(body.get("request_id").is_none());
}

#[tokio::test]
async fn a_vignette_serves_the_cropped_region_as_its_own_image() {
    let h = setup().await;
    let media_id = scan(&h, 800, 600).await;

    let (_, vignette) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media/{media_id}/vignettes", h.tree_id),
        Some(json!({"x": 100, "y": 50, "width": 320, "height": 240})),
    )
    .await;
    let id = vignette["id"].as_str().unwrap();

    let image = format!("/api/v1/trees/{}/vignettes/{id}/image", h.tree_id);
    let (status, headers, bytes) = raw(&h.app, &image, &[]).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "image/jpeg");
    let cropped = image::load_from_memory(&bytes).expect("crop decodes");
    assert_eq!((cropped.width(), cropped.height()), (320, 240));
    let before = common::current_address(&h.app, &image).await;

    // Moving the rectangle changes the picture, and so its address.
    let (status, _) = send(
        &h.app,
        Method::PUT,
        &format!("/api/v1/trees/{}/vignettes/{id}", h.tree_id),
        Some(json!({"x": 0, "y": 0, "width": 700, "height": 560})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, bytes) = raw(&h.app, &before, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_ne!(common::current_address(&h.app, &image).await, before);
    // A crop wider than a thumbnail is sent at thumbnail size.
    let cropped = image::load_from_memory(&bytes).expect("crop decodes");
    assert_eq!((cropped.width(), cropped.height()), (400, 320));
}

#[tokio::test]
async fn moving_a_vignette_re_checks_it_against_the_scan() {
    let h = setup().await;
    let media_id = scan(&h, 500, 500).await;
    let base = format!("/api/v1/trees/{}", h.tree_id);

    let (_, vignette) = send(
        &h.app,
        Method::POST,
        &format!("{base}/media/{media_id}/vignettes"),
        Some(json!({"x": 0, "y": 0, "width": 100, "height": 100})),
    )
    .await;
    let id = vignette["id"].as_str().unwrap();

    let (status, moved) = send(
        &h.app,
        Method::PUT,
        &format!("{base}/vignettes/{id}"),
        Some(json!({"x": 400, "y": 400, "width": 100, "height": 100})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["x"], 400);

    let (status, _) = send(
        &h.app,
        Method::PUT,
        &format!("{base}/vignettes/{id}"),
        Some(json!({"x": 450, "y": 450, "width": 100, "height": 100})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "that one hangs off the edge"
    );
}

#[tokio::test]
async fn half_a_rectangle_is_not_a_move() {
    let h = setup().await;
    let media_id = scan(&h, 500, 500).await;
    let base = format!("/api/v1/trees/{}", h.tree_id);

    let (_, vignette) = send(
        &h.app,
        Method::POST,
        &format!("{base}/media/{media_id}/vignettes"),
        Some(json!({"x": 0, "y": 0, "width": 100, "height": 100})),
    )
    .await;
    let id = vignette["id"].as_str().unwrap();

    let (status, body) = send(
        &h.app,
        Method::PUT,
        &format!("{base}/vignettes/{id}"),
        Some(json!({"width": 200})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn vignettes_can_be_listed_by_who_they_show() {
    let h = setup().await;
    let media_id = scan(&h, 600, 600).await;
    let base = format!("/api/v1/trees/{}", h.tree_id);

    let (status, person) = send(
        &h.app,
        Method::POST,
        &format!("{base}/persons"),
        Some(json!({"sex": "male"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{person}");
    let person_id = person["id"].as_str().unwrap().to_string();

    send(
        &h.app,
        Method::POST,
        &format!("{base}/media/{media_id}/vignettes"),
        Some(json!({"x": 0, "y": 0, "width": 100, "height": 100, "person_id": person_id})),
    )
    .await;
    send(
        &h.app,
        Method::POST,
        &format!("{base}/media/{media_id}/vignettes"),
        Some(json!({"x": 200, "y": 200, "width": 100, "height": 100})),
    )
    .await;

    let (status, listed) = send(
        &h.app,
        Method::GET,
        &format!("{base}/vignettes?person_id={person_id}"),
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        listed.as_array().unwrap().len(),
        1,
        "the unattributed one should not be listed: {listed}"
    );
}

#[tokio::test]
async fn listing_vignettes_without_a_filter_is_refused() {
    let h = setup().await;
    let (status, body) = send(
        &h.app,
        Method::GET,
        &format!("/api/v1/trees/{}/vignettes", h.tree_id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn deleting_a_vignette_leaves_the_scan_intact() {
    let h = setup().await;
    let media_id = scan(&h, 400, 400).await;
    let base = format!("/api/v1/trees/{}", h.tree_id);

    let (_, vignette) = send(
        &h.app,
        Method::POST,
        &format!("{base}/media/{media_id}/vignettes"),
        Some(json!({"x": 0, "y": 0, "width": 100, "height": 100})),
    )
    .await;
    let id = vignette["id"].as_str().unwrap();

    let (status, _) = send(
        &h.app,
        Method::DELETE,
        &format!("{base}/vignettes/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _, _) = raw(&h.app, &format!("{base}/media/{media_id}/file"), &[]).await;
    assert_eq!(status, StatusCode::OK, "the scan is untouched");
}

#[tokio::test]
async fn a_pdf_cannot_be_cropped() {
    let h = setup().await;
    let (_, media) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("acte.pdf"), &scanned_pdf())],
    )
    .await;
    assert!(
        media["thumbnail_key"].is_string(),
        "even with a thumbnail: {media}"
    );
    let media_id = media["id"].as_str().unwrap();
    let base = format!("/api/v1/trees/{}", h.tree_id);

    let (_, vignette) = send(
        &h.app,
        Method::POST,
        &format!("{base}/media/{media_id}/vignettes"),
        Some(json!({"x": 0, "y": 0, "width": 100, "height": 100})),
    )
    .await;
    let id = vignette["id"].as_str().unwrap();

    let (status, _, _) = raw(&h.app, &format!("{base}/vignettes/{id}/image"), &[]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "crops are raster-only");
}

// ── Tree purge ──────────────────────────────────────────────────────

#[tokio::test]
async fn deleting_an_isolated_media_removes_its_record_and_files() {
    let h = setup().await;
    let (_, media) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("isolated.png"), &png(300, 300))],
    )
    .await;
    let media_id = media["id"].as_str().unwrap();
    let storage_key = media["storage_key"].as_str().unwrap();
    let thumbnail_key = media["thumbnail_key"].as_str().unwrap();
    assert!(h.root.0.join(storage_key).exists());
    assert!(h.root.0.join(thumbnail_key).exists());

    let (status, _) = send(
        &h.app,
        Method::DELETE,
        &format!("/api/v1/trees/{}/media/{media_id}", h.tree_id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    assert!(!h.root.0.join(storage_key).exists());
    assert!(!h.root.0.join(thumbnail_key).exists());
    let (status, _) = send(
        &h.app,
        Method::GET,
        &format!("/api/v1/trees/{}/media/{media_id}", h.tree_id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn deleting_a_tree_takes_its_media_files_with_it() {
    let h = setup().await;
    let (_, media) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("photo.png"), &png(100, 100))],
    )
    .await;
    let key = media["storage_key"].as_str().unwrap().to_string();
    assert!(h.root.0.join(&key).exists());

    let (status, _) = send(
        &h.app,
        Method::DELETE,
        &format!("/api/v1/trees/{}", h.tree_id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // Purging is a background worker, so give it a moment to run.
    for _ in 0..50 {
        if !h.root.0.join(&key).exists() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    assert!(
        !h.root.0.join(&key).exists(),
        "a purged tree should not leave its scans on disk"
    );
}

// ── Gallery listing & profile photo (Sprint F.2) ────────────────────

/// Create a person and return its id.
async fn person(h: &Harness) -> String {
    let (status, person) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/persons", h.tree_id),
        Some(json!({"sex": "female"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{person}");
    person["id"].as_str().unwrap().to_string()
}

/// Upload a photo and attach it to `person_id`.
///
/// Returns (document id, page id, link id). The link names the document — that
/// is what a gallery lists — while a portrait names the page, because a
/// portrait is pixels and a document has none.
async fn attach_photo(h: &Harness, person_id: &str, name: &str) -> (String, String, String) {
    let (_, media) = upload(&h.app, h.tree_id, &[("file", Some(name), &png(240, 180))]).await;
    let media_id = document_of(&media);
    let page_id = media["id"].as_str().unwrap().to_string();

    let (status, link) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media-links", h.tree_id),
        Some(json!({"media_id": media_id, "person_id": person_id, "sort_order": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{link}");
    (media_id, page_id, link["id"].as_str().unwrap().to_string())
}

#[tokio::test]
async fn one_request_returns_a_person_gallery_with_everything_a_tile_needs() {
    let h = setup().await;
    let person_id = person(&h).await;
    let (media_id, _page, link_id) = attach_photo(&h, &person_id, "portrait.png").await;

    let (status, listed) = send(
        &h.app,
        Method::GET,
        &format!(
            "/api/v1/trees/{}/media-links?entity_type=person&entity_id={person_id}",
            h.tree_id
        ),
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let rows = listed.as_array().unwrap();
    assert_eq!(rows.len(), 1, "{listed}");
    let row = &rows[0];
    assert_eq!(row["link_id"], link_id.as_str());
    assert_eq!(row["id"], media_id.as_str(), "the media is flattened in");
    // A tile shows a document, so what it lists is the container: its type
    // says "document", and its one page is what supplies the picture.
    assert_eq!(row["mime_type"], oxidgene_core::types::DOCUMENT_MIME);
    assert!(row["parent_media_id"].is_null());
    assert_eq!(row["page_count"], 1);
}

#[tokio::test]
async fn a_gallery_does_not_show_another_persons_photos() {
    let h = setup().await;
    let a = person(&h).await;
    let b = person(&h).await;
    attach_photo(&h, &a, "a.png").await;

    let (_, listed) = send(
        &h.app,
        Method::GET,
        &format!(
            "/api/v1/trees/{}/media-links?entity_type=person&entity_id={b}",
            h.tree_id
        ),
        None,
    )
    .await;
    assert!(listed.as_array().unwrap().is_empty(), "{listed}");
}

#[tokio::test]
async fn a_deleted_media_leaves_the_gallery() {
    let h = setup().await;
    let person_id = person(&h).await;
    let (media_id, _page, _) = attach_photo(&h, &person_id, "photo.png").await;

    let (status, _) = send(
        &h.app,
        Method::DELETE,
        &format!("/api/v1/trees/{}/media/{media_id}", h.tree_id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (_, listed) = send(
        &h.app,
        Method::GET,
        &format!(
            "/api/v1/trees/{}/media-links?entity_type=person&entity_id={person_id}",
            h.tree_id
        ),
        None,
    )
    .await;
    assert!(
        listed.as_array().unwrap().is_empty(),
        "the link goes with the medium, and so does the tile: {listed}"
    );
}

#[tokio::test]
async fn choosing_a_portrait_replaces_the_previous_one() {
    let h = setup().await;
    let person_id = person(&h).await;
    // Chosen the way the gallery chooses: by the tile, which is a document.
    let (first_media, _page, _) = attach_photo(&h, &person_id, "first.png").await;
    let (second_media, second_page, _) = attach_photo(&h, &person_id, "second.png").await;
    let base = format!("/api/v1/trees/{}", h.tree_id);

    for media in [&first_media, &second_media] {
        let (status, body) = send(
            &h.app,
            Method::PUT,
            &format!("{base}/persons/{person_id}/portrait"),
            Some(json!({"media_id": media})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    // One column, so "at most one portrait" needs no clearing pass and cannot
    // be left half-done by a failure between two statements.
    let (_, portraits) = send(&h.app, Method::GET, &format!("{base}/portraits"), None).await;
    let rows = portraits.as_array().unwrap();
    assert_eq!(rows.len(), 1, "{portraits}");
    assert_eq!(rows[0]["person_id"], person_id.as_str());
    // What comes back is where the pixels are: a document holds none, so
    // reporting it would hand a card an id whose file does not exist.
    assert_eq!(rows[0]["media_id"], second_page.as_str(), "{portraits}");
}

/// Upload a scanned PDF and attach it to `person_id`; returns (document id,
/// page id).
async fn attach_pdf(h: &Harness, person_id: &str) -> (String, String) {
    let (_, media) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("acte.pdf"), &scanned_pdf())],
    )
    .await;
    assert!(media["thumbnail_key"].is_string(), "{media}");
    let document_id = document_of(&media);
    let (status, link) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media-links", h.tree_id),
        Some(json!({"media_id": document_id, "person_id": person_id, "sort_order": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{link}");
    (document_id, media["id"].as_str().unwrap().to_string())
}

/// A PDF is never a portrait, even with a thumbnail; the GraphQL twin is in
/// `graphql_test.rs`.
#[tokio::test]
async fn a_pdf_is_refused_as_a_portrait() {
    let h = setup().await;
    let person_id = person(&h).await;
    let (document_id, page_id) = attach_pdf(&h, &person_id).await;
    let base = format!("/api/v1/trees/{}", h.tree_id);

    for media_id in [&document_id, &page_id] {
        let (status, body) = send(
            &h.app,
            Method::PUT,
            &format!("{base}/persons/{person_id}/portrait"),
            Some(json!({"media_id": media_id})),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }

    // Beside a photograph the document stays a portrait, drawn from the
    // photograph.
    let photo = add_page(&h, &document_id, "photo.png").await;
    let (status, body) = send(
        &h.app,
        Method::PUT,
        &format!("{base}/persons/{person_id}/portrait"),
        Some(json!({"media_id": document_id})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, portraits) = send(&h.app, Method::GET, &format!("{base}/portraits"), None).await;
    assert_eq!(portraits[0]["media_id"], photo.as_str(), "{portraits}");
}

#[tokio::test]
async fn a_person_whose_only_medium_is_a_pdf_has_no_default_portrait() {
    let h = setup().await;
    let person_id = person(&h).await;
    attach_pdf(&h, &person_id).await;
    let base = format!("/api/v1/trees/{}", h.tree_id);

    let (_, portraits) = send(&h.app, Method::GET, &format!("{base}/portraits"), None).await;
    assert_eq!(portraits, json!([]), "{portraits}");
    let (status, images) = send(
        &h.app,
        Method::POST,
        &format!("{base}/portrait-images"),
        Some(json!({"person_ids": [person_id]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{images}");
    assert_eq!(images, json!([]), "{images}");
    // The projection's primary media follows the same rule.
    let (status, profile) = send(
        &h.app,
        Method::GET,
        &format!("{base}/profiles/{person_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{profile}");
    assert!(profile["primary_media"].is_null(), "{profile}");
}

/// A PDF's thumbnail previews its document like any page's, and the tile
/// says apart whether it may be a portrait; the GraphQL twin is in
/// `graphql_test.rs`.
#[tokio::test]
async fn a_pdf_document_draws_its_thumbnail_but_is_no_portrait() {
    let h = setup().await;
    let person_id = person(&h).await;
    let (pdf_only, pdf_page) = attach_pdf(&h, &person_id).await;
    let (mixed, mixed_pdf) = attach_pdf(&h, &person_id).await;
    let photo = add_page(&h, &mixed, "photo.png").await;
    let (status, text) = upload(
        &h.app,
        h.tree_id,
        &[(
            "file",
            Some("letter.pdf"),
            &common::pdf::build(
                &[common::pdf::Page {
                    text: true,
                    ..common::pdf::Page::default()
                }],
                "",
            ),
        )],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{text}");
    assert!(text["thumbnail_key"].is_null(), "{text}");
    let (text_document, text_page) = (document_of(&text), text["id"].as_str().unwrap().to_string());

    let (status, bundle) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/gallery-bundle", h.tree_id),
        Some(json!({"media_ids": [pdf_only, mixed, pdf_page, text_document], "vignette_ids": []})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{bundle}");
    // The tiles, their sources' versions left out: what each draws.
    let item = |id: &str| {
        let mut item = bundle["media"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["media_id"] == id)
            .cloned()
            .unwrap_or_else(|| panic!("{id} missing from {bundle}"));
        for preview in item["document_previews"].as_array_mut().unwrap() {
            preview.as_object_mut().unwrap().remove("version");
        }
        if let Some(source) = item["source"].as_object_mut() {
            source.remove("version");
        }
        item
    };
    // Drawn, never offered as a portrait, which a PDF never is.
    assert_eq!(
        item(&pdf_only)["document_previews"],
        json!([{ "kind": "thumbnail", "media_id": pdf_page }]),
        "{bundle}"
    );
    assert_eq!(item(&pdf_only)["portrayable"], json!(false), "{bundle}");
    assert!(item(&pdf_only)["pdf_page"].is_null(), "{bundle}");
    // Beside a photograph it is a portrait: choosing it resolves to that.
    assert_eq!(
        item(&mixed)["document_previews"],
        json!([
            { "kind": "thumbnail", "media_id": mixed_pdf },
            { "kind": "thumbnail", "media_id": photo },
        ]),
        "{bundle}"
    );
    assert_eq!(item(&mixed)["portrayable"], json!(true), "{bundle}");
    // The PDF page itself still serves its thumbnail.
    assert_eq!(
        item(&pdf_page)["source"],
        json!({ "kind": "thumbnail", "media_id": pdf_page }),
        "{bundle}"
    );
    assert_eq!(item(&pdf_page)["portrayable"], json!(false), "{bundle}");
    // A PDF of text has no thumbnail: its page is named for the client to
    // draw itself.
    assert_eq!(
        item(&text_document)["document_previews"],
        json!([]),
        "{bundle}"
    );
    assert_eq!(
        item(&text_document)["pdf_page"]["media_id"],
        json!(text_page),
        "{bundle}"
    );
    assert!(
        item(&text_document)["pdf_page"]["file_size"]
            .as_i64()
            .unwrap()
            > 0
    );
    assert_eq!(
        item(&text_document)["portrayable"],
        json!(false),
        "{bundle}"
    );
}

/// A portrait names a person, a media and a crop of the tree it is set in;
/// the GraphQL twin is in `graphql_test.rs`.
#[tokio::test]
async fn a_portrait_is_a_media_of_the_persons_own_tree() {
    let h = setup().await;
    let owner = person(&h).await;
    let (media_id, _page, _) = attach_photo(&h, &owner, "photo.png").await;
    let (_, other_tree) = send(
        &h.app,
        Method::POST,
        "/api/v1/trees",
        Some(json!({"name": "Other"})),
    )
    .await;
    let other_tree = other_tree["id"].as_str().unwrap().to_string();
    let (_, stranger) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{other_tree}/persons"),
        Some(json!({"sex": "male"})),
    )
    .await;
    let stranger = stranger["id"].as_str().unwrap();

    let (status, body) = send(
        &h.app,
        Method::PUT,
        &format!("/api/v1/trees/{other_tree}/persons/{stranger}/portrait"),
        Some(json!({"media_id": media_id})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    // Nor a person of another tree through this one.
    let (status, body) = send(
        &h.app,
        Method::PUT,
        &format!("/api/v1/trees/{}/persons/{stranger}/portrait", h.tree_id),
        Some(json!({"media_id": media_id})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn a_portrait_can_be_a_face_in_a_group_photograph() {
    let h = setup().await;
    let person_id = person(&h).await;
    let (_document_id, media_id, _) = attach_photo(&h, &person_id, "wedding.png").await;
    let base = format!("/api/v1/trees/{}", h.tree_id);

    // The portrait most people in an old family archive actually have: a
    // region of a larger scan, stored as coordinates rather than as a copy.
    let (status, vignette) = send(
        &h.app,
        Method::POST,
        &format!("{base}/media/{media_id}/vignettes"),
        Some(json!({"x": 10, "y": 10, "width": 30, "height": 30, "person_id": person_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{vignette}");

    let (status, body) = send(
        &h.app,
        Method::PUT,
        &format!("{base}/persons/{person_id}/portrait"),
        Some(json!({"vignette_id": vignette["id"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (_, portraits) = send(&h.app, Method::GET, &format!("{base}/portraits"), None).await;
    let row = &portraits.as_array().unwrap()[0];
    assert_eq!(row["vignette_id"], vignette["id"]);
    assert!(row["media_id"].is_null(), "one or the other, never both");
    // The crop resolves through the scan it is on, so a caller knows there
    // are rasterised bytes behind it without asking twice.
    assert_eq!(row["has_thumbnail"], true);
}

#[tokio::test]
async fn portrait_images_are_loaded_and_filtered_in_one_request() {
    let h = setup().await;
    let thumbnail_person = person(&h).await;
    let vignette_person = person(&h).await;
    let unselected_person = person(&h).await;
    let (_thumbnail_document, thumbnail_media_id, _) =
        attach_photo(&h, &thumbnail_person, "thumbnail.png").await;
    attach_photo(&h, &unselected_person, "unselected.png").await;
    let (_group_document, media_id, _) = attach_photo(&h, &vignette_person, "group.png").await;
    let base = format!("/api/v1/trees/{}", h.tree_id);

    let (status, vignette) = send(
        &h.app,
        Method::POST,
        &format!("{base}/media/{media_id}/vignettes"),
        Some(json!({
            "x": 10,
            "y": 10,
            "width": 30,
            "height": 30,
            "person_id": vignette_person
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{vignette}");
    let (status, selected) = send(
        &h.app,
        Method::PUT,
        &format!("{base}/persons/{vignette_person}/portrait"),
        Some(json!({"vignette_id": vignette["id"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{selected}");

    let (status, images) = send(
        &h.app,
        Method::POST,
        &format!("{base}/portrait-images"),
        Some(json!({"person_ids": [thumbnail_person, vignette_person]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{images}");
    let images = images.as_array().unwrap();
    assert_eq!(images.len(), 2, "{images:?}");
    // A picture we hold names the resource that serves it, never the bytes:
    // the client fetches each one and decides how to draw it.
    assert!(
        images.iter().all(|image| {
            matches!(
                image["source"]["kind"].as_str(),
                Some("thumbnail") | Some("crop")
            )
        }),
        "{images:?}"
    );
    assert!(
        images
            .iter()
            .all(|image| image["person_id"] != unselected_person)
    );

    let (status, bundle) = send(
        &h.app,
        Method::POST,
        &format!("{base}/gallery-bundle"),
        Some(json!({
            "media_ids": [thumbnail_media_id, media_id],
            "vignette_ids": [vignette["id"]]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{bundle}");
    assert_eq!(bundle["media"].as_array().unwrap().len(), 2, "{bundle}");
    assert_eq!(bundle["vignettes"].as_array().unwrap().len(), 1, "{bundle}");
    assert!(
        bundle["media"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["source"]["kind"] == "thumbnail"),
        "{bundle}"
    );
    assert_eq!(bundle["vignettes"][0]["source"]["kind"], "crop", "{bundle}");
}

#[tokio::test]
async fn a_portrait_can_be_cleared() {
    let h = setup().await;
    let person_id = person(&h).await;
    let (_document_id, page_id, _) = attach_photo(&h, &person_id, "photo.png").await;
    let media_id = page_id;
    let base = format!("/api/v1/trees/{}", h.tree_id);

    send(
        &h.app,
        Method::PUT,
        &format!("{base}/persons/{person_id}/portrait"),
        Some(json!({"media_id": media_id})),
    )
    .await;
    // Sending neither id is how "use the silhouette again" is said.
    let (status, cleared) = send(
        &h.app,
        Method::PUT,
        &format!("{base}/persons/{person_id}/portrait"),
        Some(json!({})),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{cleared}");
    assert!(cleared["portrait_media_id"].is_null());

    // Cleared means "no explicit choice", not "draw nothing": the fallback
    // takes over, exactly as it does for a person who never chose.
    let (_, portraits) = send(&h.app, Method::GET, &format!("{base}/portraits"), None).await;
    let rows = portraits.as_array().unwrap();
    assert_eq!(rows.len(), 1, "{portraits}");
    assert_eq!(rows[0]["media_id"], media_id.as_str());
}

#[tokio::test]
async fn a_portrait_is_a_media_or_a_crop_but_never_both() {
    let h = setup().await;
    let person_id = person(&h).await;
    let (_, media_id, _) = attach_photo(&h, &person_id, "photo.png").await;
    let base = format!("/api/v1/trees/{}", h.tree_id);

    let (status, vignette) = send(
        &h.app,
        Method::POST,
        &format!("{base}/media/{media_id}/vignettes"),
        Some(json!({"x": 0, "y": 0, "width": 20, "height": 20})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{vignette}");
    assert_eq!(vignette["media_id"], media_id);

    let (status, chosen) = send(
        &h.app,
        Method::PUT,
        &format!("{base}/persons/{person_id}/portrait"),
        Some(json!({"vignette_id": vignette["id"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{chosen}");

    // Refused rather than resolved: the model holds one answer, and silently
    // picking one of two would make the stored portrait differ from the one
    // that was asked for.
    let (status, body) = send(
        &h.app,
        Method::PUT,
        &format!("{base}/persons/{person_id}/portrait"),
        Some(json!({"media_id": media_id, "vignette_id": vignette["id"]})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    let (status, unchanged) = send(
        &h.app,
        Method::GET,
        &format!("{base}/persons/{person_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{unchanged}");
    assert_eq!(unchanged["portrait_vignette_id"], vignette["id"]);
    assert!(unchanged["portrait_media_id"].is_null());
}

#[tokio::test]
async fn an_unknown_entity_type_is_refused() {
    let h = setup().await;
    let (status, body) = send(
        &h.app,
        Method::GET,
        &format!(
            "/api/v1/trees/{}/media-links?entity_type=elephant&entity_id={}",
            h.tree_id, h.tree_id
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn the_unfiltered_list_is_still_the_tree_wide_one() {
    let h = setup().await;
    let person_id = person(&h).await;
    attach_photo(&h, &person_id, "photo.png").await;

    let (status, listed) = send(
        &h.app,
        Method::GET,
        &format!("/api/v1/trees/{}/media-links", h.tree_id),
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let rows = listed.as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0]["entity_type"], "person",
        "the pedigree canvas reads this shape: {listed}"
    );
}

#[tokio::test]
async fn detaching_a_media_leaves_the_file_alone() {
    let h = setup().await;
    let person_id = person(&h).await;
    let (_document_id, media_id, link_id) = attach_photo(&h, &person_id, "shared.png").await;
    let base = format!("/api/v1/trees/{}", h.tree_id);

    let (status, _) = send(
        &h.app,
        Method::DELETE,
        &format!("{base}/media-links/{link_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _, _) = raw(&h.app, &format!("{base}/media/{media_id}/file"), &[]).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the file may document three other people"
    );
}

// ── Multi-page documents (Sprint F.3) ───────────────────────────────

/// Create a document and return its id.
async fn document(h: &Harness, title: &str) -> String {
    let (status, doc) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media/document", h.tree_id),
        Some(json!({ "title": title })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{doc}");
    assert_eq!(
        doc["parent_media_id"],
        Value::Null,
        "a document has no parent"
    );
    assert_eq!(doc["page_count"], 0, "a new document has no pages yet");
    doc["id"].as_str().unwrap().to_string()
}

/// Upload an image as the next page of `document_id`.
async fn add_page(h: &Harness, document_id: &str, name: &str) -> String {
    let (status, page) = upload(
        &h.app,
        h.tree_id,
        &[
            ("file", Some(name), &png(300, 400)),
            ("document_id", None, document_id.as_bytes()),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    page["id"].as_str().unwrap().to_string()
}

async fn pages_of(h: &Harness, document_id: &str) -> Vec<Value> {
    let (status, pages) = send(
        &h.app,
        Method::GET,
        &format!("/api/v1/trees/{}/media/{document_id}/pages", h.tree_id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    pages.as_array().unwrap().clone()
}

#[tokio::test]
async fn pages_arrive_in_upload_order_and_count_themselves() {
    let h = setup().await;
    let doc = document(&h, "Parish register 1872").await;
    for name in ["p1.png", "p2.png", "p3.png"] {
        add_page(&h, &doc, name).await;
    }

    let pages = pages_of(&h, &doc).await;
    assert_eq!(pages.len(), 3);
    let names: Vec<&str> = pages
        .iter()
        .map(|p| p["file_name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["p1.png", "p2.png", "p3.png"]);
    let indexes: Vec<i64> = pages
        .iter()
        .map(|p| p["page_index"].as_i64().unwrap())
        .collect();
    assert_eq!(indexes, [0, 1, 2]);

    let (_, doc_row) = send(
        &h.app,
        Method::GET,
        &format!("/api/v1/trees/{}/media/{doc}", h.tree_id),
        None,
    )
    .await;
    assert_eq!(
        doc_row["page_count"], 3,
        "the count is derived, not guessed"
    );
}

#[tokio::test]
async fn a_page_held_by_somebody_else_counts_like_one_we_store() {
    let h = setup().await;
    let doc = document(&h, "Archive dossier").await;
    let (status, page) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media", h.tree_id),
        Some(json!({
            "document_id": doc,
            "file_name": "folio-3.jpg",
            "mime_type": "image/jpeg",
            "file_path": "https://archives.example.org/dossier/3.jpg",
            "file_size": 0,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    assert_eq!(page["parent_media_id"], doc);

    let (_, doc_row) = send(
        &h.app,
        Method::GET,
        &format!("/api/v1/trees/{}/media/{doc}", h.tree_id),
        None,
    )
    .await;
    assert_eq!(
        doc_row["page_count"], 1,
        "a linked page is a page, whoever serves its bytes"
    );
}

#[tokio::test]
async fn a_gallery_shows_the_document_not_its_pages() {
    let h = setup().await;
    let person_id = person(&h).await;
    let doc = document(&h, "Notarial act").await;
    add_page(&h, &doc, "a.png").await;
    add_page(&h, &doc, "b.png").await;

    send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media-links", h.tree_id),
        Some(json!({"media_id": doc, "person_id": person_id, "sort_order": 0})),
    )
    .await;

    let (_, listed) = send(
        &h.app,
        Method::GET,
        &format!(
            "/api/v1/trees/{}/media-links?entity_type=person&entity_id={person_id}",
            h.tree_id
        ),
        None,
    )
    .await;
    assert_eq!(
        listed.as_array().unwrap().len(),
        1,
        "a two-page act is one tile, not three: {listed}"
    );

    // The tree-wide media list must not show the pages loose either.
    let (_, all) = send(
        &h.app,
        Method::GET,
        &format!("/api/v1/trees/{}/media", h.tree_id),
        None,
    )
    .await;
    assert_eq!(all["edges"].as_array().unwrap().len(), 1, "{all}");
}

#[tokio::test]
async fn pages_can_be_reordered() {
    let h = setup().await;
    let doc = document(&h, "Register").await;
    let first = add_page(&h, &doc, "first.png").await;
    let second = add_page(&h, &doc, "second.png").await;

    let (status, reordered) = send(
        &h.app,
        Method::PUT,
        &format!("/api/v1/trees/{}/media/{doc}/pages", h.tree_id),
        Some(json!({ "page_ids": [second, first] })),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{reordered}");
    let names: Vec<&str> = reordered
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["file_name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["second.png", "first.png"]);
}

#[tokio::test]
async fn a_partial_page_order_is_refused() {
    let h = setup().await;
    let doc = document(&h, "Register").await;
    let first = add_page(&h, &doc, "a.png").await;
    add_page(&h, &doc, "b.png").await;

    let (status, body) = send(
        &h.app,
        Method::PUT,
        &format!("/api/v1/trees/{}/media/{doc}/pages", h.tree_id),
        Some(json!({ "page_ids": [first] })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "half an order would silently drop a page: {body}"
    );
}

#[tokio::test]
async fn removing_a_page_destroys_it_and_closes_the_gap() {
    let h = setup().await;
    let person_id = person(&h).await;
    let doc = document(&h, "Register").await;
    add_page(&h, &doc, "a.png").await;
    let middle = add_page(&h, &doc, "b.png").await;
    add_page(&h, &doc, "c.png").await;
    let base = format!("/api/v1/trees/{}", h.tree_id);
    send(
        &h.app,
        Method::POST,
        &format!("{base}/media-links"),
        Some(json!({"media_id": middle, "person_id": person_id, "sort_order": 0})),
    )
    .await;
    let (_, vignette) = send(
        &h.app,
        Method::POST,
        &format!("{base}/media/{middle}/vignettes"),
        Some(json!({"x": 10, "y": 10, "width": 50, "height": 60, "person_id": person_id})),
    )
    .await;
    send(
        &h.app,
        Method::PUT,
        &format!("{base}/persons/{person_id}/portrait"),
        Some(json!({"vignette_id": vignette["id"]})),
    )
    .await;

    let (status, removed) = send(
        &h.app,
        Method::DELETE,
        &format!("/api/v1/trees/{}/media/{doc}/pages/{middle}", h.tree_id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{removed}");

    let pages = pages_of(&h, &doc).await;
    let indexes: Vec<i64> = pages
        .iter()
        .map(|p| p["page_index"].as_i64().unwrap())
        .collect();
    assert_eq!(indexes, [0, 1], "page 3 of a 2-page document is not a page");

    // The page is gone, bytes included: a page belongs to a document, and a
    // page belonging to nothing is not a shape this model holds.
    let (status, _, _) = raw(
        &h.app,
        &format!("/api/v1/trees/{}/media/{middle}/file", h.tree_id),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (_, links) = send(
        &h.app,
        Method::GET,
        &format!("{base}/media-links?person_id={person_id}"),
        None,
    )
    .await;
    assert!(
        links.as_array().unwrap().is_empty(),
        "the removed page took its links with it: {links}"
    );
    let (_, vignettes) = send(
        &h.app,
        Method::GET,
        &format!("{base}/vignettes?person_id={person_id}"),
        None,
    )
    .await;
    assert!(vignettes.as_array().unwrap().is_empty(), "{vignettes}");
    let (_, person) = send(
        &h.app,
        Method::GET,
        &format!("{base}/persons/{person_id}"),
        None,
    )
    .await;
    assert!(person["portrait_media_id"].is_null(), "{person}");
    assert!(person["portrait_vignette_id"].is_null(), "{person}");
}

#[tokio::test]
async fn deleting_a_simple_media_removes_all_attachments_and_identifications() {
    let h = setup().await;
    let person_id = person(&h).await;
    let (media_id, _page, _) = attach_photo(&h, &person_id, "portrait.png").await;
    let base = format!("/api/v1/trees/{}", h.tree_id);
    let (_, vignette) = send(
        &h.app,
        Method::POST,
        &format!("{base}/media/{media_id}/vignettes"),
        Some(json!({"x": 10, "y": 10, "width": 50, "height": 60, "person_id": person_id})),
    )
    .await;
    send(
        &h.app,
        Method::PUT,
        &format!("{base}/persons/{person_id}/portrait"),
        Some(json!({"vignette_id": vignette["id"]})),
    )
    .await;

    let (status, _) = send(
        &h.app,
        Method::DELETE,
        &format!("{base}/media/{media_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (_, gallery) = send(
        &h.app,
        Method::GET,
        &format!("{base}/media-links?entity_type=person&entity_id={person_id}"),
        None,
    )
    .await;
    assert!(gallery.as_array().unwrap().is_empty(), "{gallery}");
    let (_, vignettes) = send(
        &h.app,
        Method::GET,
        &format!("{base}/vignettes?person_id={person_id}"),
        None,
    )
    .await;
    assert!(vignettes.as_array().unwrap().is_empty(), "{vignettes}");
}

// ── Media fields: date, place, URL, note ────────────────────────────

#[tokio::test]
async fn a_media_carries_a_date_with_its_qualifier_and_calendar() {
    let h = setup().await;
    let (_, media) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("portrait.png"), &png(200, 200))],
    )
    .await;
    let media_id = media["id"].as_str().unwrap();

    let (status, updated) = send(
        &h.app,
        Method::PUT,
        &format!("/api/v1/trees/{}/media/{media_id}", h.tree_id),
        Some(json!({
            "date_value": "1890",
            "date_qualifier": "about",
            "calendar": "gregorian",
            "description": "In the garden"
        })),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["date_value"], "1890");
    assert_eq!(updated["date_qualifier"], "about");
    assert_eq!(
        updated["date_sort"], "1890-01-01",
        "the server derives the sort key; the client never sends it"
    );
}

#[tokio::test]
async fn media_tags_are_put_and_taken_off_independently() {
    let h = setup().await;
    let (_, media) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("archive.png"), &png(200, 200))],
    )
    .await;
    let media_id = document_of(&media);

    let archives = tag_media(&h, &media_id, " archives ").await;
    assert_eq!(media_tag_labels(&h, &media_id).await, ["archives"]);
    let civil = tag_media(&h, &media_id, "Civil record").await;
    assert_eq!(
        media_tag_labels(&h, &media_id).await,
        ["archives", "Civil record"]
    );

    // Case folds: "ARCHIVES" is the tag already there, spelled as first entered.
    assert_eq!(tag_media(&h, &media_id, "ARCHIVES").await, archives);
    assert_eq!(
        media_tag_labels(&h, &media_id).await,
        ["archives", "Civil record"]
    );

    // Accents fold like case: "Église" and "EGLISE" are one tag.
    let church = tag_media(&h, &media_id, "Église").await;
    assert_eq!(tag_media(&h, &media_id, "EGLISE").await, church);
    assert_eq!(
        media_tag_labels(&h, &media_id).await,
        ["archives", "Civil record", "Église"]
    );

    // Taking one tag off leaves the others, and taking it off again is `204`.
    untag_media(&h, &media_id, &church).await;
    untag_media(&h, &media_id, &church).await;
    assert_eq!(
        media_tag_labels(&h, &media_id).await,
        ["archives", "Civil record"]
    );
    untag_media(&h, &media_id, &archives).await;
    assert_eq!(media_tag_labels(&h, &media_id).await, ["Civil record"]);
    assert_ne!(civil, archives);
}

#[tokio::test]
async fn a_record_with_no_bytes_can_be_repointed_at_a_url() {
    let h = setup().await;
    let doc = new_document(&h.app, h.tree_id, None).await;
    let (_, stub) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media", h.tree_id),
        Some(json!({
            "document_id": doc,
            "file_name": "unknown.jpg",
            "mime_type": "application/octet-stream",
            "file_path": "media/unknown.jpg",
            "file_size": 0
        })),
    )
    .await;
    let media_id = stub["id"].as_str().unwrap();

    let (status, updated) = send(
        &h.app,
        Method::PUT,
        &format!("/api/v1/trees/{}/media/{media_id}", h.tree_id),
        Some(json!({ "file_path": "https://archives.example.org/scan/42.jpg" })),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(
        updated["file_path"],
        "https://archives.example.org/scan/42.jpg"
    );
    assert_eq!(
        updated["mime_type"], "image/jpeg",
        "guessed from the URL, since we never fetch it"
    );
    assert_eq!(
        updated["file_name"], "42.jpg",
        "the caption follows the path when the path is all we have"
    );
}

#[tokio::test]
async fn a_document_tile_previews_a_page_we_only_have_a_url_for() {
    // We never fetch a remote file, so there is no thumbnail to send — but the
    // browser can draw it perfectly well from its own URL. Sending nothing
    // leaves an imported photograph showing a file icon in every gallery.
    let h = setup().await;
    let document = new_document(&h.app, h.tree_id, None).await;
    let url = "https://archives.example.invalid/scan/42.jpg";
    let (status, page) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media", h.tree_id),
        Some(json!({
            "document_id": document,
            "file_name": "42.jpg",
            "mime_type": "image/jpeg",
            "file_path": url,
            "file_size": 0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");

    let (status, bundle) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/gallery-bundle", h.tree_id),
        Some(json!({"media_ids": [document], "vignette_ids": []})),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{bundle}");
    assert_eq!(
        bundle["media"][0]["document_previews"],
        json!([{ "kind": "remote", "url": url }]),
        "the page's own address is what the tile draws: {bundle}"
    );
    assert!(
        bundle["media"][0]["source"].is_null(),
        "a document holds no bytes of its own: {bundle}"
    );
}

#[tokio::test]
async fn a_page_whose_url_names_no_extension_is_still_previewed() {
    // A CDN address ending in `=s64-c-mo` gives the MIME guess nothing to work
    // with, so the page is stored as `application/octet-stream`. Reading that
    // as "not a picture" would hide a photograph behind a file icon; the
    // browser fetching the bytes is the only reader that can identify them.
    let h = setup().await;
    let document = new_document(&h.app, h.tree_id, None).await;
    let url = "https://images.example.invalid/ogw/AF2bZyPortrait=s64-c-mo";
    let (status, page) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media", h.tree_id),
        Some(json!({
            "document_id": document,
            "file_name": "document",
            "mime_type": "",
            "file_path": url,
            "file_size": 0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    assert_eq!(page["mime_type"], "application/octet-stream", "{page}");

    let (status, bundle) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/gallery-bundle", h.tree_id),
        Some(json!({"media_ids": [document], "vignette_ids": []})),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{bundle}");
    assert_eq!(
        bundle["media"][0]["document_previews"],
        json!([{ "kind": "remote", "url": url }]),
        "an unidentified remote page is offered to the browser anyway: {bundle}"
    );
}

/// An uploaded picture gets a card rendition beside its thumbnail: the
/// picture covering a 132-pixel square, served for the media and, cut on
/// read, for a region of it.
#[tokio::test]
async fn a_picture_has_a_card_rendition_for_itself_and_its_regions() {
    let h = setup().await;
    let base = format!("/api/v1/trees/{}", h.tree_id);
    let (status, page) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("portrait.png"), &png(1600, 1200))],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    assert!(page["card_key"].is_string(), "{page}");
    let media_id = page["id"].as_str().unwrap().to_string();

    let (status, headers, card) = raw(&h.app, &format!("{base}/media/{media_id}/card"), &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "image/jpeg");
    let decoded = image::load_from_memory(&card).expect("the card decodes");
    assert_eq!((decoded.width(), decoded.height()), (176, 132));
    let (_, _, thumbnail) = raw(&h.app, &format!("{base}/media/{media_id}/thumbnail"), &[]).await;
    assert!(card.len() < thumbnail.len(), "the card is the lighter one");

    let (status, vignette) = send(
        &h.app,
        Method::POST,
        &format!("{base}/media/{media_id}/vignettes"),
        Some(json!({"x": 100, "y": 100, "width": 800, "height": 600})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{vignette}");
    let vignette_id = vignette["id"].as_str().unwrap().to_string();
    let (status, _, crop) = raw(&h.app, &format!("{base}/vignettes/{vignette_id}/card"), &[]).await;
    assert_eq!(status, StatusCode::OK);
    let decoded = image::load_from_memory(&crop).expect("the crop decodes");
    assert_eq!((decoded.width(), decoded.height()), (176, 132));
    let (_, _, image) = raw(
        &h.app,
        &format!("{base}/vignettes/{vignette_id}/image"),
        &[],
    )
    .await;
    assert_ne!(crop, image, "the two sizes are two pictures");
}

/// A picture stored without a card rendition is drawn at card size from its
/// thumbnail rather than not at all.
#[tokio::test]
async fn a_picture_without_a_card_rendition_falls_back_to_its_thumbnail() {
    let h = setup().await;
    let base = format!("/api/v1/trees/{}", h.tree_id);
    let (_, page) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("portrait.png"), &png(800, 600))],
    )
    .await;
    let media_id: Uuid = page["id"].as_str().unwrap().parse().unwrap();
    use sea_orm::{ActiveModelTrait as _, ActiveValue::Set};
    oxidgene_db::entities::media::ActiveModel {
        id: Set(media_id),
        card_key: Set(None),
        ..Default::default()
    }
    .update(&h.db)
    .await
    .unwrap();

    let (status, _, card) = raw(&h.app, &format!("{base}/media/{media_id}/card"), &[]).await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, thumbnail) = raw(&h.app, &format!("{base}/media/{media_id}/thumbnail"), &[]).await;
    assert_eq!(card, thumbnail);
}

/// The version of `source`, an image source as the API sends it.
fn version_of(source: &Value) -> String {
    source["version"]
        .as_str()
        .expect("a held source's version")
        .to_string()
}

/// Replacing a medium's file changes the address of each of its pictures in
/// every answer naming them, on both surfaces; the old address never serves
/// the new picture as immutable, it redirects to the new one, which does
/// (docs/architecture.md §4.3).
#[tokio::test]
async fn replacing_a_file_gives_its_pictures_new_addresses() {
    let h = setup().await;
    let base = format!("/api/v1/trees/{}", h.tree_id);
    let person_id = person(&h).await;
    let document = new_document(&h.app, h.tree_id, Some("Portrait")).await;
    let (_, page) = upload(
        &h.app,
        h.tree_id,
        &[
            ("file", Some("before.png"), &png(300, 200)),
            ("document_id", None, document.as_bytes()),
        ],
    )
    .await;
    let page_id = page["id"].as_str().unwrap().to_string();
    let (status, _) = send(
        &h.app,
        Method::POST,
        &format!("{base}/media-links"),
        Some(json!({ "media_id": document, "person_id": person_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = send(
        &h.app,
        Method::PUT,
        &format!("{base}/persons/{person_id}/portrait"),
        Some(json!({ "media_id": page_id })),
    )
    .await;
    assert!(status.is_success(), "{status}");

    // Every answer naming the picture, read once before and once after.
    let versions = || async {
        let (_, gallery) = send(
            &h.app,
            Method::POST,
            &format!("{base}/gallery-bundle"),
            Some(json!({ "media_ids": [document], "vignette_ids": [] })),
        )
        .await;
        let (_, portraits) = send(
            &h.app,
            Method::POST,
            &format!("{base}/portrait-images"),
            Some(json!({ "person_ids": [person_id] })),
        )
        .await;
        let (_, pedigree) = send(
            &h.app,
            Method::GET,
            &format!("{base}/pedigree/{person_id}?ancestor_depth=1&descendant_depth=0"),
            None,
        )
        .await;
        let (_, listed) = send(
            &h.app,
            Method::GET,
            &format!("{base}/media/{page_id}"),
            None,
        )
        .await;
        let found = vec![
            version_of(&gallery["media"][0]["document_previews"][0]),
            version_of(&portraits[0]["source"]),
            version_of(&pedigree["persons"][&person_id]["portrait"]["source"]),
            listed["sha256"].as_str().unwrap()[..16].to_string(),
        ];
        #[cfg(feature = "graphql")]
        let found = {
            let mut found = found;
            let query = format!(
                r#"{{ galleryBundle(treeId: "{}", mediaIds: ["{document}"], vignetteIds: []) {{
                    media {{ documentPreviews {{ version }} }} }} }}"#,
                h.tree_id
            );
            let (_, gql) = send(
                &h.app,
                Method::POST,
                "/graphql",
                Some(json!({ "query": query })),
            )
            .await;
            found.push(version_of(
                &gql["data"]["galleryBundle"]["media"][0]["documentPreviews"][0],
            ));
            found
        };
        found
    };
    let before = versions().await;
    let old = before[0].clone();
    assert!(before.iter().all(|version| *version == old), "{before:?}");
    let old_thumbnail = format!("{base}/media/{page_id}/thumbnail?v={old}");
    let (_, _, old_bytes) = raw_once(&h.app, &old_thumbnail, &[]).await;

    let (status, _) = upload(
        &h.app,
        h.tree_id,
        &[
            ("file", Some("after.png"), &png(200, 300)),
            ("media_id", None, page_id.as_bytes()),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let after = versions().await;
    let new = after[0].clone();
    assert_ne!(new, old);
    assert!(after.iter().all(|version| *version == new), "{after:?}");
    let (status, headers, body) = raw_once(&h.app, &old_thumbnail, &[]).await;
    assert_eq!(status, StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert!(body.is_empty(), "the old address holds no picture");
    let new_thumbnail = format!("{base}/media/{page_id}/thumbnail?v={new}");
    assert_eq!(headers[header::LOCATION], new_thumbnail.as_str());
    let (status, headers, new_bytes) = raw_once(&h.app, &new_thumbnail, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers[header::CACHE_CONTROL],
        "private, max-age=31536000, immutable"
    );
    assert_ne!(new_bytes, old_bytes);
}

/// A remote page carrying a region of somebody, ready to be read back.
///
/// Returns `(page_id, vignette_id, person_id)`. `measured` is what a browser
/// reported the picture's size to be — `None` leaves the page unmeasured, which
/// is a page whose regions cannot be placed.
async fn remote_identification(
    h: &Harness,
    url: &str,
    measured: Option<(i64, i64)>,
) -> (String, String, String) {
    let document = new_document(&h.app, h.tree_id, None).await;
    let (_, page) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media", h.tree_id),
        Some(json!({
            "document_id": document,
            "file_name": "7.jpg",
            "mime_type": "image/jpeg",
            "file_path": url,
            "file_size": 0
        })),
    )
    .await;
    let page_id = page["id"].as_str().unwrap().to_string();
    if let Some((width, height)) = measured {
        let (status, sized) = send(
            &h.app,
            Method::PUT,
            &format!("/api/v1/trees/{}/media/{page_id}", h.tree_id),
            Some(json!({"width": width, "height": height})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{sized}");
    }
    let person_id = person(h).await;
    let (status, vignette) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media/{page_id}/vignettes", h.tree_id),
        Some(json!({"x": 120, "y": 40, "width": 200, "height": 260, "person_id": person_id})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "a region may be drawn on a page we do not hold: {vignette}"
    );
    (
        page_id,
        vignette["id"].as_str().unwrap().to_string(),
        person_id,
    )
}

#[tokio::test]
async fn a_region_of_a_remote_page_travels_as_the_picture_and_the_rectangle() {
    // Somebody can be identified on a photograph we do not hold: the region and
    // its attribution are ours. Cutting it is not — that means re-decoding our
    // own copy — so the whole picture goes out with the rectangle to take from
    // it, and the client does the cutting.
    let h = setup().await;
    let url = "https://archives.example.invalid/group/7.jpg";
    let (_, vignette_id, person_id) = remote_identification(&h, url, Some((1600, 1200))).await;

    let (status, bundle) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/gallery-bundle", h.tree_id),
        Some(json!({"media_ids": [], "vignette_ids": [vignette_id]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{bundle}");
    assert_eq!(
        bundle["vignettes"][0]["source"],
        json!({ "kind": "remote", "url": url }),
        "{bundle}"
    );
    assert_eq!(
        bundle["vignettes"][0]["crop"],
        json!({"x": 120, "y": 40, "width": 200, "height": 260,
               "source_width": 1600, "source_height": 1200}),
        "{bundle}"
    );

    // The same region as somebody's portrait reaches every card the same way.
    let (status, portrait) = send(
        &h.app,
        Method::PUT,
        &format!("/api/v1/trees/{}/persons/{person_id}/portrait", h.tree_id),
        Some(json!({"vignette_id": vignette_id})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{portrait}");
    let (status, images) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/portrait-images", h.tree_id),
        Some(json!({"person_ids": [person_id]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{images}");
    assert_eq!(
        images[0]["source"],
        json!({ "kind": "remote", "url": url }),
        "{images}"
    );
    assert_eq!(images[0]["crop"]["source_width"], 1600, "{images}");
    assert_eq!(images[0]["crop"]["width"], 200, "{images}");
}

#[tokio::test]
async fn a_region_of_a_picture_nobody_measured_falls_back_to_the_whole_of_it() {
    // Without the size the rectangle was measured against there is no scale to
    // cut at. The whole picture is honest; a guess would put the box somewhere
    // it never was.
    let h = setup().await;
    let url = "https://archives.example.invalid/group/8.jpg";
    let (_, vignette_id, _) = remote_identification(&h, url, None).await;

    let (status, bundle) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/gallery-bundle", h.tree_id),
        Some(json!({"media_ids": [], "vignette_ids": [vignette_id]})),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{bundle}");
    assert_eq!(
        bundle["vignettes"][0]["source"],
        json!({ "kind": "remote", "url": url }),
        "{bundle}"
    );
    assert!(bundle["vignettes"][0]["crop"].is_null(), "{bundle}");
}

#[tokio::test]
async fn only_a_page_we_do_not_hold_is_told_how_big_it_is() {
    // Our own copy was decoded on upload; a caller's claim about its size is a
    // second answer that can only disagree with the first.
    let h = setup().await;
    let (_, media) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("ours.png"), &png(80, 80))],
    )
    .await;
    let media_id = media["id"].as_str().unwrap();
    let base = format!("/api/v1/trees/{}", h.tree_id);

    let (status, body) = send(
        &h.app,
        Method::PUT,
        &format!("{base}/media/{media_id}"),
        Some(json!({"width": 1600, "height": 1200})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    // Half a size is not a size, whoever sends it.
    let document = new_document(&h.app, h.tree_id, None).await;
    let (_, page) = send(
        &h.app,
        Method::POST,
        &format!("{base}/media"),
        Some(json!({
            "document_id": document,
            "file_name": "9.jpg",
            "mime_type": "image/jpeg",
            "file_path": "https://archives.example.invalid/9.jpg",
            "file_size": 0
        })),
    )
    .await;
    let page_id = page["id"].as_str().unwrap();
    let (status, body) = send(
        &h.app,
        Method::PUT,
        &format!("{base}/media/{page_id}"),
        Some(json!({"width": 1600})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn a_remote_page_that_is_not_a_picture_is_not_previewed() {
    // An `<img>` pointed at a PDF draws the broken-image glyph, which is worse
    // than the labelled icon the tile falls back to.
    let h = setup().await;
    let document = new_document(&h.app, h.tree_id, None).await;
    let (status, page) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media", h.tree_id),
        Some(json!({
            "document_id": document,
            "file_name": "register.pdf",
            "mime_type": "application/pdf",
            "file_path": "https://archives.example.invalid/register.pdf",
            "file_size": 0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");

    let (status, bundle) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/gallery-bundle", h.tree_id),
        Some(json!({"media_ids": [document], "vignette_ids": []})),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{bundle}");
    assert_eq!(
        bundle["media"][0]["document_previews"],
        json!([]),
        "{bundle}"
    );
}

#[tokio::test]
async fn a_stored_media_cannot_be_repointed_elsewhere() {
    let h = setup().await;
    let (_, media) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("ours.png"), &png(80, 80))],
    )
    .await;
    let media_id = media["id"].as_str().unwrap();

    let (status, body) = send(
        &h.app,
        Method::PUT,
        &format!("/api/v1/trees/{}/media/{media_id}", h.tree_id),
        Some(json!({ "file_path": "https://example.org/other.jpg" })),
    )
    .await;

    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "the GEDCOM export would then describe a file we are not serving: {body}"
    );
}

#[tokio::test]
async fn a_note_can_be_about_a_document_rather_than_a_person() {
    let h = setup().await;
    let (_, media) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("scan.png"), &png(100, 100))],
    )
    .await;
    let media_id = media["id"].as_str().unwrap();
    let base = format!("/api/v1/trees/{}", h.tree_id);

    let (status, note) = send(
        &h.app,
        Method::POST,
        &format!("{base}/notes"),
        Some(json!({
            "text": "The left-hand column is water-damaged.",
            "media_id": media_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{note}");

    let (_, listed) = send(
        &h.app,
        Method::GET,
        &format!("{base}/notes?media_id={media_id}"),
        None,
    )
    .await;
    assert_eq!(listed["edges"].as_array().unwrap().len(), 1, "{listed}");
}

#[tokio::test]
async fn a_crop_portrait_reaches_the_read_projection() {
    let h = setup().await;
    let person_id = person(&h).await;
    let (_, media_id, _) = attach_photo(&h, &person_id, "wedding.png").await;
    let base = format!("/api/v1/trees/{}", h.tree_id);

    let (status, vignette) = send(
        &h.app,
        Method::POST,
        &format!("{base}/media/{media_id}/vignettes"),
        Some(json!({
            "x": 10, "y": 10, "width": 30, "height": 30,
            "person_id": person_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{vignette}");
    assert_eq!(vignette["media_id"], media_id);
    let (status, chosen) = send(
        &h.app,
        Method::PUT,
        &format!("{base}/persons/{person_id}/portrait"),
        Some(json!({"vignette_id": vignette["id"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{chosen}");

    let (status, profile) = send(
        &h.app,
        Method::GET,
        &format!("{base}/profiles/{person_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{profile}");

    // The crop's own id travels, so a card asks for the cropped image rather
    // than the whole wedding party; the media id is the scan it sits on.
    let portrait = &profile["primary_media"];
    assert_eq!(portrait["vignette_id"], vignette["id"], "{profile}");
    assert_eq!(portrait["media_id"], media_id.as_str());
    assert!(portrait["title"].is_null());
}

#[tokio::test]
async fn the_projection_draws_the_portrait_that_was_chosen() {
    let h = setup().await;
    let person_id = person(&h).await;
    // Attached first, so it holds the lowest sort_order. The projection used
    // to take that one and ignore the stored choice entirely, so a person
    // could star a photograph and have their card go on drawing another.
    let (first, first_page, _) = attach_photo(&h, &person_id, "first.png").await;
    let (second, second_page, _) = attach_photo(&h, &person_id, "second.png").await;
    let base = format!("/api/v1/trees/{}", h.tree_id);

    send(
        &h.app,
        Method::PUT,
        &format!("{base}/persons/{person_id}/portrait"),
        Some(json!({"media_id": second})),
    )
    .await;

    let (_, profile) = send(
        &h.app,
        Method::GET,
        &format!("{base}/profiles/{person_id}"),
        None,
    )
    .await;
    // The chosen document, resolved to the page that holds its pixels — the
    // same rule the portrait query applies, so a card and an avatar cannot
    // disagree about the same person.
    assert_eq!(profile["primary_media"]["media_id"], second_page.as_str());
    assert_ne!(profile["primary_media"]["media_id"], first.as_str());
    assert_ne!(profile["primary_media"]["media_id"], first_page.as_str());
}

#[tokio::test]
async fn a_couple_and_a_document_each_carry_their_own_privacy() {
    let h = setup().await;
    let base = format!("/api/v1/trees/{}", h.tree_id);
    let (_, media) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("living.png"), &png(60, 60))],
    )
    .await;
    let media_id = media["id"].as_str().unwrap();
    let (_, family) = send(&h.app, Method::POST, &format!("{base}/families"), None).await;

    // Nothing enforces this yet — but the choice is stored, so classifying a
    // tree today does not have to be redone when enforcement arrives.
    let (status, updated) = send(
        &h.app,
        Method::PUT,
        &format!("{base}/media/{media_id}"),
        Some(json!({"privacy": "private"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["privacy"], "private");

    let (status, updated) = send(
        &h.app,
        Method::PUT,
        &format!("{base}/families/{}", family["id"].as_str().unwrap()),
        Some(json!({"privacy": "private"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["privacy"], "private");
}

#[tokio::test]
async fn a_couple_defaults_to_following_the_tree() {
    let h = setup().await;
    let base = format!("/api/v1/trees/{}", h.tree_id);
    let (_, family) = send(&h.app, Method::POST, &format!("{base}/families"), None).await;
    // Not `public`: a tree that has said nothing about a couple has not said
    // the couple may be published.
    assert_eq!(family["privacy"], "default");
}

#[tokio::test]
async fn a_tree_says_what_default_privacy_means_and_starts_public() {
    let h = setup().await;
    let base = format!("/api/v1/trees/{}", h.tree_id);

    // A record nobody classified is public: the contemporary rule, not the
    // default privacy, protects the living (docs/privacy.md §3.1).
    let (_, tree) = send(&h.app, Method::GET, &base, None).await;
    assert_eq!(tree["default_privacy"], "public");

    let (status, updated) = send(
        &h.app,
        Method::PUT,
        &base,
        Some(json!({"default_privacy": "private"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["default_privacy"], "private");

    // The tree's own setting is not a record's: one that has chosen keeps its
    // choice, which is the whole reason both fields exist.
    let (_, family) = send(&h.app, Method::POST, &format!("{base}/families"), None).await;
    assert_eq!(family["privacy"], "default");
}

#[tokio::test]
async fn a_person_who_chose_no_portrait_still_shows_one_of_their_photographs() {
    let h = setup().await;
    let person_id = person(&h).await;
    let (_first_document, first, _) = attach_photo(&h, &person_id, "first.png").await;
    attach_photo(&h, &person_id, "second.png").await;
    let base = format!("/api/v1/trees/{}", h.tree_id);

    // No import sets a portrait — neither GEDCOM nor a `.gw` says which of
    // somebody's pictures represents them — so without a fallback a freshly
    // imported tree draws silhouettes for everyone who has photographs.
    let (status, portraits) = send(&h.app, Method::GET, &format!("{base}/portraits"), None).await;
    assert_eq!(status, StatusCode::OK, "{portraits}");
    let rows = portraits.as_array().unwrap();
    assert_eq!(rows.len(), 1, "{portraits}");
    assert_eq!(
        rows[0]["media_id"],
        first.as_str(),
        "the first by sort order"
    );

    // And the projection agrees, or a card and an avatar disagree.
    let (_, profile) = send(
        &h.app,
        Method::GET,
        &format!("{base}/profiles/{person_id}"),
        None,
    )
    .await;
    assert_eq!(profile["primary_media"]["media_id"], first.as_str());
}

#[tokio::test]
async fn a_record_naming_a_file_nobody_uploaded_is_not_a_portrait_by_default() {
    let h = setup().await;
    let person_id = person(&h).await;
    let base = format!("/api/v1/trees/{}", h.tree_id);

    // A GEDCOM-imported row: a name, no bytes, nothing to draw. Falling back
    // to it would put a broken image on the card.
    let (_, media) = send(
        &h.app,
        Method::POST,
        &format!("{base}/media"),
        Some(json!({"file_name": "scan.jpg", "file_path": "C:\\Photos\\scan.jpg"})),
    )
    .await;
    send(
        &h.app,
        Method::POST,
        &format!("{base}/media-links"),
        Some(json!({"media_id": media["id"], "person_id": person_id, "sort_order": 0})),
    )
    .await;

    let (_, portraits) = send(&h.app, Method::GET, &format!("{base}/portraits"), None).await;
    assert!(portraits.as_array().unwrap().is_empty(), "{portraits}");
}

#[tokio::test]
async fn a_gedzip_round_trip_carries_photographs_and_identifications_into_the_new_tree() {
    let h = setup().await;
    let person_id = person(&h).await;
    let (media_id, page_id, _) = attach_photo(&h, &person_id, "portrait.png").await;
    let base = format!("/api/v1/trees/{}", h.tree_id);
    let (status, vignette) = send(
        &h.app,
        Method::POST,
        &format!("{base}/media/{page_id}/vignettes"),
        Some(json!({
            "x": 12,
            "y": 18,
            "width": 24,
            "height": 30,
            "person_id": person_id,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{vignette}");
    assert_eq!(vignette["media_id"], page_id);

    let archive = h.exported("format=gedzip").await;
    assert!(!archive.is_empty());

    // Import it back as a second tree. This is the whole promise of the
    // format: the pictures travel with the genealogy.
    let (status, imported) = send(
        &h.app,
        Method::POST,
        "/api/v1/trees",
        Some(json!({"name": "round trip"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{imported}");
    let new_tree = imported["id"].as_str().unwrap().to_string();

    let worker = oxidgene_service::service::background_job::BackgroundJobWorker::new(
        h.db.clone(),
        std::sync::Arc::new(oxidgene_service::profile::ProfileService::new(h.db.clone())),
        std::sync::Arc::new(oxidgene_service::media::FsStore::new(&h.root.0)),
        "media-test-worker",
    );
    let job = common::import_job(&h.app, &worker, &new_tree, "format=gedzip", archive).await;
    assert_eq!(job["phase"], "completed", "{job}");
    let summary = &job["result"];
    assert_eq!(summary["warnings"], json!([]), "{summary}");

    let (_, media) = send(
        &h.app,
        Method::GET,
        &format!("/api/v1/trees/{new_tree}/media"),
        None,
    )
    .await;
    let rows = media["edges"]
        .as_array()
        .unwrap_or_else(|| panic!("unexpected list shape: {media}"));
    assert_eq!(rows.len(), 1, "a gallery lists documents: {media}");
    let document_id = rows[0]["node"]["id"].as_str().expect("document id");
    assert_ne!(document_id, media_id);

    // The point: bytes, not just a record naming a file. They live on the
    // page, which is what the archive carried and what a crop is drawn on.
    let (_, pages) = send(
        &h.app,
        Method::GET,
        &format!("/api/v1/trees/{new_tree}/media/{document_id}/pages"),
        None,
    )
    .await;
    let pages = pages.as_array().expect("page list");
    assert_eq!(pages.len(), 1, "{pages:?}");
    let imported = &pages[0];
    assert!(
        imported["storage_key"].is_string(),
        "the photograph arrived without its bytes: {imported}"
    );
    assert!(imported["thumbnail_key"].is_string());
    assert_ne!(imported["id"], page_id.as_str(), "a new record, new tree");
    let imported_media_id = imported["id"].as_str().expect("media id");

    let (status, vignettes) = send(
        &h.app,
        Method::GET,
        &format!("/api/v1/trees/{new_tree}/media/{imported_media_id}/vignettes"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{vignettes}");
    let rows = vignettes.as_array().expect("vignette list");
    assert_eq!(rows.len(), 1, "{vignettes}");
    assert_eq!(rows[0]["media_id"], imported_media_id);
    assert_eq!(rows[0]["x"], 12);
    assert_eq!(rows[0]["y"], 18);
    assert_eq!(rows[0]["width"], 24);
    assert_eq!(rows[0]["height"], 30);
    assert!(rows[0]["person_id"].is_string(), "{vignettes}");
    assert_ne!(rows[0]["person_id"], person_id, "a new person, new tree");

    let (status, links) = send(
        &h.app,
        Method::GET,
        &format!("/api/v1/trees/{new_tree}/media-links?media_id={document_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{links}");
    let links = links.as_array().expect("media links");
    assert_eq!(links.len(), 1);
    assert_eq!(links[0]["media_id"], document_id);
    assert_eq!(links[0]["person_id"], rows[0]["person_id"]);
}

/// The entries of a GEDZIP, and the text of its `gedcom.ged`.
fn gedzip_entries(archive: &[u8]) -> (Vec<String>, String) {
    use std::io::Read as _;
    let mut zip = zip::ZipArchive::new(Cursor::new(archive)).expect("a ZIP archive");
    let names = zip
        .file_names()
        .map(|name| name.expect("a decodable entry name").into_owned())
        .collect();
    let mut gedcom = String::new();
    zip.by_name("gedcom.ged")
        .expect("the GEDCOM entry")
        .read_to_string(&mut gedcom)
        .unwrap();
    (names, gedcom)
}

#[tokio::test]
async fn a_gedzip_without_media_packs_no_file_and_still_imports() {
    let h = setup().await;
    let person_id = person(&h).await;
    let (_, page_id, _) = attach_photo(&h, &person_id, "portrait.png").await;
    let base = format!("/api/v1/trees/{}", h.tree_id);
    let (status, vignette) = send(
        &h.app,
        Method::POST,
        &format!("{base}/media/{page_id}/vignettes"),
        Some(json!({"x": 1, "y": 2, "width": 3, "height": 4, "person_id": person_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{vignette}");
    let worker = oxidgene_service::service::background_job::BackgroundJobWorker::new(
        h.db.clone(),
        std::sync::Arc::new(oxidgene_service::profile::ProfileService::new(h.db.clone())),
        std::sync::Arc::new(oxidgene_service::media::FsStore::new(&h.root.0)),
        "media-test-worker",
    );

    // The job keeps the choice until its worker packs the archive.
    let (status, started) = send(
        &h.app,
        Method::POST,
        &format!("{base}/export-jobs?include_media=false"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    let job_id = started["job_id"].as_str().expect("job id");
    assert!(worker.run_once().await.expect("runs the export job"));
    let (_, done) = send(
        &h.app,
        Method::GET,
        &format!("{base}/export-jobs/{job_id}"),
        None,
    )
    .await;
    assert_eq!(done["phase"], "completed", "{done}");
    assert!(
        done["warnings"].as_array().is_none_or(Vec::is_empty),
        "{done}"
    );
    let (status, _, archive) = raw(&h.app, done["download_url"].as_str().unwrap(), &[]).await;
    assert_eq!(status, StatusCode::OK);

    let (names, gedcom) = gedzip_entries(&archive);
    assert_eq!(names, ["gedcom.ged"], "no media file");
    assert!(!gedcom.contains("OBJE"), "{gedcom}");
    assert!(!gedcom.contains("_OXIDGENE"), "{gedcom}");

    // The archive imports cleanly, without a medium.
    let (_, imported) = send(
        &h.app,
        Method::POST,
        "/api/v1/trees",
        Some(json!({"name": "without media"})),
    )
    .await;
    let new_tree = imported["id"].as_str().unwrap().to_string();
    let job = common::import_job(&h.app, &worker, &new_tree, "format=gedzip", archive).await;
    assert_eq!(job["phase"], "completed", "{job}");
    assert_eq!(job["result"]["warnings"], json!([]), "{job}");
    assert_eq!(job["result"]["persons_count"], 1, "{job}");
    let (_, media) = send(
        &h.app,
        Method::GET,
        &format!("/api/v1/trees/{new_tree}/media"),
        None,
    )
    .await;
    assert_eq!(media["edges"], json!([]), "{media}");

    // By default the photograph travels.
    let complete = h.exported("format=gedzip").await;
    let (names, gedcom) = gedzip_entries(&complete);
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(gedcom.contains("OBJE"), "{gedcom}");
}

// ── Media library (Dictionary › Media) ──────────────────────────────

/// Create a person with a primary name and return its id.
async fn named_person(h: &Harness, given_names: &str, surname: &str) -> String {
    let id = person(h).await;
    let (status, name) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/persons/{id}/names", h.tree_id),
        Some(json!({
            "name_type": "birth",
            "given_names": given_names,
            "surname": surname,
            "is_primary": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{name}");
    id
}

async fn add_tag(h: &Harness, media_id: &str, tag: &str) {
    tag_media(h, media_id, tag).await;
}

/// The tag `label` of the tree, created or found, put on the media
/// `media_id`. Returns the tag's id.
async fn tag_media(h: &Harness, media_id: &str, label: &str) -> String {
    let (status, tag) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/tags", h.tree_id),
        Some(json!({ "label": label })),
    )
    .await;
    assert!(status.is_success(), "{tag}");
    let tag_id = tag["id"].as_str().unwrap().to_owned();
    let (status, body) = send(
        &h.app,
        Method::PUT,
        &format!(
            "/api/v1/trees/{}/tags/{tag_id}/records/media/{media_id}",
            h.tree_id
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    tag_id
}

/// Take the tag `tag_id` off the media `media_id`.
async fn untag_media(h: &Harness, media_id: &str, tag_id: &str) {
    let (status, body) = send(
        &h.app,
        Method::DELETE,
        &format!(
            "/api/v1/trees/{}/tags/{tag_id}/records/media/{media_id}",
            h.tree_id
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
}

/// The id of the tag `label` of the tree, created when it does not exist.
async fn tag_id(h: &Harness, label: &str) -> String {
    let (status, tag) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/tags", h.tree_id),
        Some(json!({ "label": label })),
    )
    .await;
    assert!(status.is_success(), "{tag}");
    tag["id"].as_str().unwrap().to_owned()
}

/// The labels of the tags the media carries, in order.
async fn media_tag_labels(h: &Harness, media_id: &str) -> Vec<String> {
    let (status, media) = send(
        &h.app,
        Method::GET,
        &format!("/api/v1/trees/{}/media/{media_id}", h.tree_id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{media}");
    media["tags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tag| tag["label"].as_str().unwrap().to_owned())
        .collect()
}

async fn link(h: &Harness, body: Value) {
    let (status, link) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media-links", h.tree_id),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{link}");
}

/// The titles of the documents a media-list query returns, in order.
async fn library_titles(h: &Harness, query: &str) -> Vec<String> {
    let (status, page) = send(
        &h.app,
        Method::GET,
        &format!("/api/v1/trees/{}/media?{query}", h.tree_id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{query}: {page}");
    let titles: Vec<String> = page["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| {
            edge["node"]["title"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(page["total_count"], titles.len(), "{query}: {page}");
    titles
}

/// Three documents: a census scan linked to a person, a parish PDF linked to
/// a dated event of another, and a photograph with a crop identifying that
/// other person. Returns their ids in that order.
async fn library_fixture(h: &Harness) -> [String; 3] {
    let first = named_person(h, "Élodie", "Fictive").await;
    let second = named_person(h, "Marc", "Exemple").await;
    [
        census_fixture(h, &first).await,
        parish_fixture(h, &second).await,
        photo_fixture(h, &second).await,
    ]
}

/// A census scan tagged twice and linked to `person`.
async fn census_fixture(h: &Harness, person: &str) -> String {
    let census = new_document(&h.app, h.tree_id, Some("Census sheet")).await;
    let (status, _) = upload(
        &h.app,
        h.tree_id,
        &[
            ("file", Some("sheet.png"), &png(40, 30)),
            ("document_id", None, census.as_bytes()),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, body) = send(
        &h.app,
        Method::PUT,
        &format!("/api/v1/trees/{}/media/{census}", h.tree_id),
        Some(json!({ "document_category": "census" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    add_tag(h, &census, "Village Alpha").await;
    add_tag(h, &census, "Survey").await;
    link(h, json!({ "media_id": census, "person_id": person })).await;
    census
}

/// A parish PDF linked to a dated baptism of `person`.
async fn parish_fixture(h: &Harness, person: &str) -> String {
    let parish = new_document(&h.app, h.tree_id, Some("Écrits de paroisse")).await;
    let (status, body) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media", h.tree_id),
        Some(json!({
            "document_id": parish,
            "file_name": "register.pdf",
            "mime_type": "application/pdf",
            "file_path": "register.pdf",
            "file_size": 0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    add_tag(h, &parish, "village alpha").await;
    let (status, event) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/events", h.tree_id),
        Some(json!({
            "event_type": "baptism",
            "person_id": person,
            "date_value": "12 MAR 1890"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{event}");
    link(h, json!({ "media_id": parish, "event_id": event["id"] })).await;
    parish
}

/// A photograph with a crop identifying `person`.
async fn photo_fixture(h: &Harness, person: &str) -> String {
    let photo = new_document(&h.app, h.tree_id, Some("Group photo")).await;
    let (_, page) = upload(
        &h.app,
        h.tree_id,
        &[
            ("file", Some("garden.png"), &png(80, 60)),
            ("document_id", None, photo.as_bytes()),
        ],
    )
    .await;
    add_tag(h, &photo, "Village Alpha").await;
    let (status, vignette) = send(
        &h.app,
        Method::POST,
        &format!(
            "/api/v1/trees/{}/media/{}/vignettes",
            h.tree_id,
            page["id"].as_str().unwrap()
        ),
        Some(json!({ "x": 0, "y": 0, "width": 20, "height": 20, "person_id": person })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{vignette}");
    photo
}

#[tokio::test]
async fn the_media_library_narrows_by_every_filter_and_combines_them() {
    let today = chrono::Utc::now().date_naive();
    let h = setup().await;
    let [census, _, _] = library_fixture(&h).await;
    let village = tag_id(&h, "Village Alpha").await;
    let survey = tag_id(&h, "Survey").await;

    let all = ["Census sheet", "Écrits de paroisse", "Group photo"];
    assert_eq!(library_titles(&h, "").await, all);
    assert_eq!(
        library_titles(&h, &format!("tag={village}")).await,
        all,
        "the documents carrying the tag"
    );
    assert_eq!(
        library_titles(&h, &format!("tag={survey}")).await,
        ["Census sheet"]
    );
    assert_eq!(library_titles(&h, "kind=pdf").await, ["Écrits de paroisse"]);
    assert_eq!(
        library_titles(&h, "kind=image").await,
        ["Census sheet", "Group photo"]
    );
    assert_eq!(
        library_titles(&h, "category=census").await,
        ["Census sheet"]
    );
    assert_eq!(
        library_titles(&h, "name=ECRITS").await,
        ["Écrits de paroisse"],
        "the name is folded"
    );
    assert_eq!(
        library_titles(&h, "name=garden").await,
        ["Group photo"],
        "a page's file name names its document"
    );
    assert_eq!(
        library_titles(&h, "linked_name=elodie%20fict").await,
        ["Census sheet"]
    );
    assert_eq!(
        library_titles(&h, "linked_name=exemple").await,
        ["Écrits de paroisse", "Group photo"],
        "through an event of theirs and through a crop"
    );
    assert_eq!(
        library_titles(&h, "event_from=1885&event_to=1895").await,
        ["Écrits de paroisse"]
    );
    assert!(library_titles(&h, "event_from=1891").await.is_empty());
    assert_eq!(
        library_titles(&h, &format!("added_from={today}")).await,
        all
    );
    let yesterday = today.pred_opt().unwrap();
    assert!(
        library_titles(&h, &format!("added_to={yesterday}"))
            .await
            .is_empty()
    );
    assert_eq!(
        library_titles(&h, &format!("tag={village}&kind=image&linked_name=exemple")).await,
        ["Group photo"],
        "filters combine with AND"
    );
    assert_eq!(
        library_titles(&h, &format!("tag={village}&tag={survey}")).await,
        ["Census sheet"],
        "a repeated tag keeps the documents carrying every one"
    );

    let (status, _) = send(
        &h.app,
        Method::GET,
        &format!(
            "/api/v1/trees/{}/media?event_from=1900&event_to=1800",
            h.tree_id
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a backwards range");

    // Pagination and usage counts under a filter.
    let (_, page) = send(
        &h.app,
        Method::GET,
        &format!("/api/v1/trees/{}/media?first=2&tag={village}", h.tree_id),
        None,
    )
    .await;
    assert_eq!(page["total_count"], 3, "{page}");
    assert_eq!(page["page_info"]["has_next_page"], true, "{page}");
    assert_eq!(page["edges"][0]["node"]["id"], census.as_str());
    assert_eq!(page["edges"][0]["node"]["usage_count"], 1);
    assert_eq!(page["edges"][1]["node"]["usage_count"], 1);
    let after = page["page_info"]["end_cursor"].as_str().unwrap();
    let (_, rest) = send(
        &h.app,
        Method::GET,
        &format!(
            "/api/v1/trees/{}/media?first=2&tag={village}&after={after}",
            h.tree_id
        ),
        None,
    )
    .await;
    assert_eq!(rest["edges"].as_array().unwrap().len(), 1, "{rest}");
    assert_eq!(rest["edges"][0]["node"]["title"], "Group photo");
    assert_eq!(
        rest["edges"][0]["node"]["usage_count"], 0,
        "a crop is not a link"
    );
    assert_eq!(rest["page_info"]["has_next_page"], false);

    // An offset jumps to the same page, as a numbered pager asks for it.
    let (status, jumped) = send(
        &h.app,
        Method::GET,
        &format!(
            "/api/v1/trees/{}/media?first=2&tag={village}&offset=2",
            h.tree_id
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{jumped}");
    assert_eq!(jumped["edges"], rest["edges"], "{jumped}");
    assert_eq!(jumped["total_count"], 3);
    assert_eq!(jumped["page_info"]["has_next_page"], false);
    let (_, beyond) = send(
        &h.app,
        Method::GET,
        &format!(
            "/api/v1/trees/{}/media?first=2&tag={village}&offset=9",
            h.tree_id
        ),
        None,
    )
    .await;
    assert_eq!(beyond["edges"], json!([]), "past the end: an empty page");
    let (status, _) = send(
        &h.app,
        Method::GET,
        &format!(
            "/api/v1/trees/{}/media?first=2&tag={village}&offset=2&after={after}",
            h.tree_id
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a cursor and an offset");
}

#[tokio::test]
async fn the_media_facets_count_what_the_tree_holds() {
    let h = setup().await;
    library_fixture(&h).await;

    let (status, facets) = send(
        &h.app,
        Method::GET,
        &format!("/api/v1/trees/{}/media/facets", h.tree_id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{facets}");
    assert_eq!(
        facet_counts(&facets),
        [("Survey".to_owned(), 1), ("Village Alpha".to_owned(), 3)],
        "one entry per tag, shown with its label"
    );
    assert_eq!(
        facets["kinds"],
        json!([{ "kind": "image", "count": 2 }, { "kind": "pdf", "count": 1 }])
    );
    assert_eq!(
        facets["categories"],
        json!([{ "category": "census", "count": 1 }])
    );

    // With tags selected, the tags are counted among the documents carrying
    // them all, so the cloud offers only what still narrows the selection.
    let survey = facets["tags"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tag| tag["label"] == "Survey")
        .expect("the Survey tag")["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (status, facets) = send(
        &h.app,
        Method::GET,
        &format!("/api/v1/trees/{}/media/facets?tag={survey}", h.tree_id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{facets}");
    assert_eq!(
        facet_counts(&facets),
        [("Survey".to_owned(), 1), ("Village Alpha".to_owned(), 1)]
    );
    assert_eq!(
        facets["kinds"],
        json!([{ "kind": "image", "count": 2 }, { "kind": "pdf", "count": 1 }]),
        "kinds still count the whole library"
    );
}

/// The `(label, count)` of each tag facet, in order.
fn facet_counts(facets: &Value) -> Vec<(String, i64)> {
    facets["tags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tag| {
            (
                tag["label"].as_str().unwrap().to_owned(),
                tag["count"].as_i64().unwrap(),
            )
        })
        .collect()
}

// ── Import receipts ─────────────────────────────────────────────────

#[cfg(feature = "graphql")]
/// The media records stored in tree `tree_id`, counted as a receipt counts
/// them.
async fn stored_media_counts(
    db: &sea_orm::DatabaseConnection,
    tree_id: &str,
) -> oxidgene_service::service::gedcom::MediaCounts {
    use oxidgene_db::entities::media;
    use sea_orm::{ColumnTrait as _, EntityTrait as _, QueryFilter as _};

    let rows = media::Entity::find()
        .filter(media::Column::TreeId.eq(Uuid::parse_str(tree_id).unwrap()))
        .all(db)
        .await
        .expect("lists the stored media");
    oxidgene_service::service::gedcom::MediaCounts::of_rows(
        rows.iter().map(|row| (row.id, row.parent_media_id)),
    )
}

/// GEDCOM, GEDZIP and GeneWeb imports report their media alike: images (a
/// record of one page) apart from documents and their pages, and exactly
/// what they stored, on both surfaces.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn every_import_receipt_counts_the_media_records_it_stored() {
    let h = setup().await;
    let person_id = person(&h).await;
    attach_photo(&h, &person_id, "portrait.png").await;
    let register = document(&h, "Fixture register").await;
    for name in ["p1.png", "p2.png"] {
        add_page(&h, &register, name).await;
    }
    let gedzip = h.exported("format=gedzip").await;
    let gedcom = h.exported("format=gedcom").await;
    let geneweb = b"encoding: utf-8\n\nfam BRANCH_A person_a.0 #image https://example.invalid/portrait.jpg + BRANCH_B person_b.0\n".to_vec();

    let worker = oxidgene_service::service::background_job::BackgroundJobWorker::new(
        h.db.clone(),
        std::sync::Arc::new(oxidgene_service::profile::ProfileService::new(h.db.clone())),
        std::sync::Arc::new(oxidgene_service::media::FsStore::new(&h.root.0)),
        "media-test-worker",
    );
    for (format, bytes) in [("gedzip", gedzip), ("gedcom", gedcom), ("geneweb", geneweb)] {
        let (status, tree) = send(
            &h.app,
            Method::POST,
            "/api/v1/trees",
            Some(json!({ "name": format!("Receipt {format}") })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{tree}");
        let tree_id = tree["id"].as_str().unwrap().to_string();
        let job = common::import_job(
            &h.app,
            &worker,
            &tree_id,
            &format!("format={format}"),
            bytes,
        )
        .await;
        assert_eq!(job["phase"], "completed", "{format}: {job}");

        let stored = stored_media_counts(&h.db, &tree_id).await;
        assert_ne!(stored, Default::default(), "{format} stores media");
        let receipt: oxidgene_service::service::gedcom::MediaCounts =
            serde_json::from_value(job["result"].clone()).expect("a receipt");
        assert_eq!(receipt, stored, "{format}: {job}");

        let job_id = job_id_of(&h, &tree_id).await;
        let data = common::gql_ok(
            &h.app,
            "query($t: ID!, $j: ID!) { importJobStatus(treeId: $t, jobId: $j) { result { imagesCount documentsCount documentPagesCount } } }",
            json!({ "t": tree_id, "j": job_id }),
        )
        .await;
        let gql = &data["importJobStatus"]["result"];
        for (rest_field, gql_field) in [
            ("images_count", "imagesCount"),
            ("documents_count", "documentsCount"),
            ("document_pages_count", "documentPagesCount"),
        ] {
            assert_eq!(
                job["result"][rest_field], gql[gql_field],
                "{format} {rest_field}"
            );
        }
    }
}

#[cfg(feature = "graphql")]
/// The id of the one import job of tree `tree_id`.
async fn job_id_of(h: &Harness, tree_id: &str) -> String {
    use oxidgene_db::entities::background_job;
    use sea_orm::{ColumnTrait as _, EntityTrait as _, QueryFilter as _};

    background_job::Entity::find()
        .filter(background_job::Column::TreeId.eq(Uuid::parse_str(tree_id).unwrap()))
        .one(&h.db)
        .await
        .expect("reads the jobs")
        .expect("the import job")
        .id
        .to_string()
}

#[tokio::test]
async fn a_remote_page_tile_draws_its_thumbnail_address() {
    // An archive's view weighs a megabyte; its own thumbnail a few kilobytes.
    // A page recorded with both is drawn from the thumbnail in every tile and
    // keeps the full picture for the viewer. The GraphQL twin is in
    // `graphql_test.rs`.
    let h = setup().await;
    let document = new_document(&h.app, h.tree_id, None).await;
    let url = "https://archives.example.invalid/iiif/view-5/full/max/0/default.jpg";
    let thumbnail = "https://archives.example.invalid/images/view-5_thumbnail.jpg";
    let (status, page) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media", h.tree_id),
        Some(json!({
            "document_id": document,
            "file_name": "default.jpg",
            "mime_type": "",
            "file_path": url,
            "file_size": 0,
            "thumbnail_url": thumbnail,
            "width": 3000,
            "height": 2000
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{page}");
    assert_eq!(page["thumbnail_url"], thumbnail);
    assert_eq!(
        (page["width"].clone(), page["height"].clone()),
        (json!(3000), json!(2000))
    );
    let page_id = page["id"].as_str().unwrap().to_string();

    let (status, bundle) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/gallery-bundle", h.tree_id),
        Some(json!({"media_ids": [document], "vignette_ids": []})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{bundle}");
    assert_eq!(
        bundle["media"][0]["document_previews"],
        json!([{ "kind": "remote", "url": thumbnail }]),
        "{bundle}"
    );

    // Repointing the page drops the thumbnail of the old address.
    let other = "https://archives.example.invalid/iiif/view-6/full/max/0/default.jpg";
    let (status, updated) = send(
        &h.app,
        Method::PUT,
        &format!("/api/v1/trees/{}/media/{page_id}", h.tree_id),
        Some(json!({ "file_path": other })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert!(updated["thumbnail_url"].is_null(), "{updated}");

    // Set again, then cleared with `null`.
    let (status, updated) = send(
        &h.app,
        Method::PUT,
        &format!("/api/v1/trees/{}/media/{page_id}", h.tree_id),
        Some(json!({ "thumbnail_url": thumbnail })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["thumbnail_url"], thumbnail);
    let (status, updated) = send(
        &h.app,
        Method::PUT,
        &format!("/api/v1/trees/{}/media/{page_id}", h.tree_id),
        Some(json!({ "thumbnail_url": null })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert!(updated["thumbnail_url"].is_null(), "{updated}");
}

#[tokio::test]
async fn a_thumbnail_address_is_a_web_address_of_a_remote_page() {
    let h = setup().await;
    let document = new_document(&h.app, h.tree_id, None).await;
    let create = |file_path: &str, thumbnail: &str| {
        json!({
            "document_id": document,
            "file_name": "page.jpg",
            "mime_type": "image/jpeg",
            "file_path": file_path,
            "file_size": 0,
            "thumbnail_url": thumbnail
        })
    };
    for body in [
        // Not a web address.
        create(
            "https://archives.example.invalid/7.jpg",
            "file:///tmp/7.jpg",
        ),
        create(
            "https://archives.example.invalid/7.jpg",
            "javascript:alert(1)",
        ),
        // A page that is no address has no thumbnail address either.
        create(
            "scans/7.jpg",
            "https://archives.example.invalid/7_thumb.jpg",
        ),
    ] {
        let (status, error) = send(
            &h.app,
            Method::POST,
            &format!("/api/v1/trees/{}/media", h.tree_id),
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
        assert_eq!(error["error"], "validation_error");
    }
    // Half a size is not a size.
    let (status, error) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media", h.tree_id),
        Some(json!({
            "document_id": document,
            "file_name": "page.jpg",
            "mime_type": "image/jpeg",
            "file_path": "https://archives.example.invalid/7.jpg",
            "file_size": 0,
            "width": 3000
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");

    // A stored page and a document have no thumbnail address.
    let stored = add_page(&h, &document, "scan.png").await;
    for id in [stored.as_str(), document.as_str()] {
        let (status, error) = send(
            &h.app,
            Method::PUT,
            &format!("/api/v1/trees/{}/media/{id}", h.tree_id),
            Some(json!({ "thumbnail_url": "https://archives.example.invalid/7_thumb.jpg" })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
        assert_eq!(error["error"], "validation_error");
    }
}

/// A region cut for an event reaches the person's page beside the event's
/// media, naming the document its page belongs to, so the page can show the
/// region instead of the whole document; a region of a deleted document does
/// not. The GraphQL twin is in `graphql_test.rs`.
#[tokio::test]
async fn a_region_cut_for_an_event_reaches_the_persons_page_with_its_document() {
    let h = setup().await;
    let base = format!("/api/v1/trees/{}", h.tree_id);
    let person_id = person(&h).await;
    let (status, event) = send(
        &h.app,
        Method::POST,
        &format!("{base}/events"),
        Some(json!({"event_type": "baptism", "person_id": person_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{event}");
    let event_id = event["id"].as_str().unwrap().to_string();

    let (_, page) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("register.png"), &png(600, 400))],
    )
    .await;
    let page_id = page["id"].as_str().unwrap().to_string();
    let document_id = document_of(&page);
    let (status, link) = send(
        &h.app,
        Method::POST,
        &format!("{base}/media-links"),
        Some(json!({"media_id": document_id, "event_id": event_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{link}");
    let (status, region) = send(
        &h.app,
        Method::POST,
        &format!("{base}/media/{page_id}/vignettes"),
        Some(json!({"x": 0, "y": 100, "width": 600, "height": 100, "event_id": event_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{region}");
    // A region of the same page cut for nobody's event stays out.
    send(
        &h.app,
        Method::POST,
        &format!("{base}/media/{page_id}/vignettes"),
        Some(json!({"x": 0, "y": 0, "width": 600, "height": 100})),
    )
    .await;

    let detail = format!("{base}/persons/{person_id}/detail-bundle");
    let (status, bundle) = send(&h.app, Method::GET, &detail, None).await;
    assert_eq!(status, StatusCode::OK);
    let regions = bundle["event_vignettes"].as_array().unwrap();
    assert_eq!(regions.len(), 1, "{bundle}");
    assert_eq!(regions[0]["id"], region["id"]);
    assert_eq!(regions[0]["event_id"], event_id.as_str());
    assert_eq!(regions[0]["media_id"], page_id.as_str());
    assert_eq!(regions[0]["document_id"], document_id.as_str());
    let pictures = bundle["gallery"]["vignettes"].as_array().unwrap();
    assert!(
        pictures
            .iter()
            .any(|item| item["vignette_id"] == region["id"]),
        "the page draws the region from its own gallery: {bundle}"
    );

    let (status, _) = send(
        &h.app,
        Method::DELETE,
        &format!("{base}/media/{document_id}"),
        None,
    )
    .await;
    assert!(status.is_success(), "{status}");
    let (_, bundle) = send(&h.app, Method::GET, &detail, None).await;
    assert_eq!(bundle["event_vignettes"], json!([]), "{bundle}");
}

// ── Intake limits (docs/api.md, Intake limits) ────────────────────────

/// A router and a worker over `db` and `root`, taking in within `limits`.
fn bounded(
    db: &sea_orm::DatabaseConnection,
    root: &TempRoot,
    limits: oxidgene_service::limits::IntakeLimits,
) -> (
    axum::Router,
    oxidgene_service::service::background_job::BackgroundJobWorker,
) {
    let app = build_router(AppState::new(db.clone(), &root.0).with_intake_limits(limits));
    let worker = oxidgene_service::service::background_job::BackgroundJobWorker::new(
        db.clone(),
        std::sync::Arc::new(oxidgene_service::profile::ProfileService::new(db.clone())),
        std::sync::Arc::new(oxidgene_service::media::FsStore::new(&root.0)),
        "intake-limits-test-worker",
    )
    .with_intake_limits(limits);
    (app, worker)
}

async fn new_tree(app: &axum::Router, name: &str) -> Uuid {
    let (status, tree) = send(
        app,
        Method::POST,
        "/api/v1/trees",
        Some(json!({ "name": name })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{tree}");
    Uuid::parse_str(tree["id"].as_str().unwrap()).unwrap()
}

/// A GEDZIP of one fictitious person and `pictures`, each named by an
/// `OBJE` record.
fn gedzip_with(pictures: &[Vec<u8>]) -> Vec<u8> {
    use std::io::Write as _;

    let mut gedcom =
        String::from("0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @I1@ INDI\n1 NAME person_a /BRANCH_A/\n");
    for index in 0..pictures.len() {
        gedcom.push_str(&format!("1 OBJE @O{index}@\n"));
    }
    for index in 0..pictures.len() {
        gedcom.push_str(&format!(
            "0 @O{index}@ OBJE\n1 FILE media/picture-{index}.png\n2 FORM image/png\n"
        ));
    }
    gedcom.push_str("0 TRLR\n");
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    archive.start_file("gedcom.ged", options).unwrap();
    archive.write_all(gedcom.as_bytes()).unwrap();
    for (index, picture) in pictures.iter().enumerate() {
        archive
            .start_file(format!("media/picture-{index}.png"), options)
            .unwrap();
        archive.write_all(picture).unwrap();
    }
    archive.finish().unwrap().into_inner()
}

/// The bytes of the files tree `tree_id` holds: what its quota counts.
async fn held_bytes(db: &sea_orm::DatabaseConnection, tree_id: Uuid) -> usize {
    let bytes = oxidgene_db::repo::MediaRepo::stored_bytes(db, tree_id)
        .await
        .expect("the tree's stored bytes");
    usize::try_from(bytes).unwrap()
}

/// A picture of noise, which no compression shrinks: `width` × `height`
/// pixels drawn from `seed`.
fn noise(width: u32, height: u32, seed: u32) -> Vec<u8> {
    let mut state = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
    let mut next = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 24) as u8
    };
    let mut img = image::RgbImage::new(width, height);
    for pixel in img.pixels_mut() {
        *pixel = image::Rgb([next(), next(), next()]);
    }
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

/// A tree's media stay within its quota on both surfaces: the file that
/// would pass it is refused and stored nowhere, a smaller one still fits,
/// and another tree has its own.
#[tokio::test]
async fn a_tree_past_its_media_quota_refuses_uploads_on_both_surfaces() {
    let db = setup_db().await;
    let root = TempRoot::new();
    let (first, second, small) = (png(96, 96), png(97, 97), png(8, 8));
    let limits = oxidgene_service::limits::IntakeLimits {
        // Room for the first picture and the small one, not for two.
        tree_media_bytes: Some((first.len() + small.len()) as u64),
        ..Default::default()
    };
    let (app, _) = bounded(&db, &root, limits);
    let tree_id = new_tree(&app, "quota").await;

    let (status, stored) = upload(&app, tree_id, &[("file", Some("first.png"), &first)]).await;
    assert_eq!(status, StatusCode::CREATED, "{stored}");
    // Its thumbnail is not a file of the tree, and is not counted.
    assert!(stored["thumbnail_key"].is_string(), "{stored}");
    assert_eq!(held_bytes(&db, tree_id).await, first.len());

    let (status, refused) = upload(&app, tree_id, &[("file", Some("second.png"), &second)]).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{refused}");
    assert_eq!(refused["error"], "quota_exceeded");

    #[cfg(feature = "graphql")]
    {
        use base64::Engine as _;

        let document = new_document(&app, tree_id, None).await;
        let answer = common::gql(
            &app,
            "mutation($tree: ID!, $input: UploadMediaFileInput!) { uploadMediaFile(treeId: $tree, input: $input) { id } }",
            json!({ "tree": tree_id.to_string(), "input": {
                "documentId": document,
                "fileName": "second.png",
                "contentBase64": base64::engine::general_purpose::STANDARD.encode(&second),
            }}),
        )
        .await;
        assert_eq!(
            common::gql_error_code(&answer),
            "QUOTA_EXCEEDED",
            "{answer}"
        );
    }
    assert_eq!(held_bytes(&db, tree_id).await, first.len());

    let (status, fits) = upload(&app, tree_id, &[("file", Some("small.png"), &small)]).await;
    assert_eq!(status, StatusCode::CREATED, "{fits}");
    assert_eq!(held_bytes(&db, tree_id).await, first.len() + small.len());

    let other = new_tree(&app, "another tree").await;
    let (status, own) = upload(&app, other, &[("file", Some("second.png"), &second)]).await;
    assert_eq!(status, StatusCode::CREATED, "{own}");
}

/// An archive whose media pass the tree's quota fails as a whole, with the
/// quota's code, and leaves nothing behind; within the quota it imports.
#[tokio::test]
async fn an_import_past_the_trees_media_quota_fails_and_keeps_nothing() {
    let db = setup_db().await;
    let root = TempRoot::new();
    let pictures = vec![png(96, 96), png(97, 97), png(98, 98)];
    let two = (pictures[0].len() + pictures[1].len()) as u64;
    let limits = oxidgene_service::limits::IntakeLimits {
        tree_media_bytes: Some(two),
        ..Default::default()
    };
    let (app, worker) = bounded(&db, &root, limits);

    let over = new_tree(&app, "over its quota").await;
    let job = common::import_job(
        &app,
        &worker,
        &over.to_string(),
        "format=gedzip",
        gedzip_with(&pictures),
    )
    .await;
    assert_eq!(job["phase"], "failed", "{job}");
    assert_eq!(job["error"], "quota_exceeded", "{job}");
    assert_eq!(held_bytes(&db, over).await, 0);
    let (_, persons) = send(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{over}/persons"),
        None,
    )
    .await;
    assert_eq!(persons["total_count"], 0, "{persons}");

    let within = new_tree(&app, "within its quota").await;
    let job = common::import_job(
        &app,
        &worker,
        &within.to_string(),
        "format=gedzip",
        gedzip_with(&pictures[..2]),
    )
    .await;
    assert_eq!(job["phase"], "completed", "{job}");
    assert_eq!(
        held_bytes(&db, within).await,
        pictures[0].len() + pictures[1].len()
    );
}

/// A genealogy text past its bound is refused as it uploads, an archive
/// is not held to that bound, and one whose `gedcom.ged` inflates past it,
/// or that holds too many files, fails its job as too large.
#[tokio::test]
async fn import_sources_are_bounded_by_what_they_are() {
    use std::io::Write as _;

    let db = setup_db().await;
    let root = TempRoot::new();
    let limits = oxidgene_service::limits::IntakeLimits {
        genealogy_bytes: 64 * 1024,
        archive_entries: 4,
        ..Default::default()
    };
    let (app, worker) = bounded(&db, &root, limits);
    let tree_id = new_tree(&app, "bounded").await.to_string();
    let padded = |bytes: usize| {
        let mut text = String::from("0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @I1@ INDI\n");
        while text.len() < bytes {
            text.push_str(&format!("1 NOTE {}\n", "a".repeat(120)));
        }
        text.push_str("0 TRLR\n");
        text
    };
    let start = |query: &'static str, body: Vec<u8>| {
        let app = app.clone();
        let uri = format!("/api/v1/trees/{tree_id}/import-jobs?{query}");
        async move {
            let response = app
                .oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri(uri)
                        .header(header::CONTENT_TYPE, "application/octet-stream")
                        .body(Body::from(body))
                        .unwrap(),
                )
                .await
                .unwrap();
            let status = response.status();
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            (
                status,
                serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null),
            )
        }
    };

    // A text over the bound: refused while it streams, on both formats.
    for query in ["format=gedcom", "format=geneweb"] {
        let (status, refused) = start(query, padded(80 * 1024).into_bytes()).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{query}: {refused}");
        assert_eq!(refused["error"], "payload_too_large", "{query}");
    }

    // The same text deflated in an archive is a few hundred bytes: the
    // upload passes, and the job refuses it as it inflates.
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let deflated = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    archive.start_file("gedcom.ged", deflated).unwrap();
    archive.write_all(padded(80 * 1024).as_bytes()).unwrap();
    let bomb = archive.finish().unwrap().into_inner();
    assert!(bomb.len() < 4 * 1024, "{} bytes", bomb.len());
    let job = common::import_job(&app, &worker, &tree_id, "format=gedzip", bomb).await;
    assert_eq!(job["phase"], "failed", "{job}");
    assert_eq!(job["error"], "payload_too_large", "{job}");

    // More files than the archive may hold.
    let crowded = gedzip_with(&[png(8, 8), png(9, 9), png(10, 10), png(11, 11)]);
    let job = common::import_job(&app, &worker, &tree_id, "format=gedzip", crowded).await;
    assert_eq!(job["phase"], "failed", "{job}");
    assert_eq!(job["error"], "payload_too_large", "{job}");

    // An archive larger than the bound on a text, its media included,
    // imports: only its `gedcom.ged` is held to that bound.
    let heavy = gedzip_with(&[noise(160, 160, 1), noise(160, 160, 2)]);
    assert!(heavy.len() > 64 * 1024, "{} bytes", heavy.len());
    let job = common::import_job(&app, &worker, &tree_id, "format=gedzip", heavy).await;
    assert_eq!(job["phase"], "completed", "{job}");
}

/// A tree's trusted media hosts (docs/cross-cutting.md §7.2): none on a new
/// tree; the owner's update replaces the list, stored as lowercase hosts,
/// sorted, each once; `POST trusted-media-hosts` adds one; an entry naming
/// no host, or a private or local one, is refused and changes nothing. The
/// GraphQL twin is in `graphql_test.rs`.
#[tokio::test]
async fn trusted_media_hosts_are_a_tree_setting_set_whole_or_one_at_a_time() {
    let h = setup().await;
    let tree = format!("/api/v1/trees/{}", h.tree_id);
    let trust = format!("{tree}/trusted-media-hosts");
    let (_, read) = send(&h.app, Method::GET, &tree, None).await;
    assert_eq!(read["trusted_media_hosts"], json!([]));

    let (status, set) = send(
        &h.app,
        Method::PUT,
        &tree,
        Some(json!({ "trusted_media_hosts": [
            "Media.Example.org",
            "https://archives.example.org/scan/42.jpg",
            "archives.example.org"
        ] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{set}");
    assert_eq!(
        set["trusted_media_hosts"],
        json!(["archives.example.org", "media.example.org"])
    );

    let all = json!([
        "archives.example.org",
        "media.example.org",
        "photos.example.net"
    ]);
    for host in [
        "Photos.Example.net",
        "https://photos.example.net/album/3.jpg",
    ] {
        let (status, added) =
            send(&h.app, Method::POST, &trust, Some(json!({ "host": host }))).await;
        assert_eq!(status, StatusCode::OK, "{host}: {added}");
        assert_eq!(added["trusted_media_hosts"], all, "{host}");
    }

    for refused in [
        "",
        "not a host",
        "localhost",
        "nas.local",
        "192.168.1.10",
        "0x7f.1",
        "[::1]",
    ] {
        let (status, body) = send(
            &h.app,
            Method::POST,
            &trust,
            Some(json!({ "host": refused })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}: {body}");
        assert_eq!(body["error"], "validation_error", "{refused}");
        let (status, body) = send(
            &h.app,
            Method::PUT,
            &tree,
            Some(json!({ "trusted_media_hosts": ["archives.example.org", refused] })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}: {body}");
    }
    let (_, read) = send(&h.app, Method::GET, &tree, None).await;
    assert_eq!(read["trusted_media_hosts"], all);

    // More hosts than a list holds.
    let many: Vec<String> = (0..257)
        .map(|index| format!("host{index}.example.org"))
        .collect();
    let (status, body) = send(
        &h.app,
        Method::PUT,
        &tree,
        Some(json!({ "trusted_media_hosts": many })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    // The owner removes a host by sending the list without it.
    let (status, kept) = send(
        &h.app,
        Method::PUT,
        &tree,
        Some(json!({ "trusted_media_hosts": ["archives.example.org"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{kept}");
    assert_eq!(kept["trusted_media_hosts"], json!(["archives.example.org"]));
}

/// The trusted media hosts of tree `tree_id`.
async fn trusted_hosts(app: &axum::Router, tree_id: Uuid) -> Value {
    let (status, tree) = send(app, Method::GET, &format!("/api/v1/trees/{tree_id}"), None).await;
    assert_eq!(status, StatusCode::OK, "{tree}");
    tree["trusted_media_hosts"].clone()
}

/// Whoever adds an address themselves vouches for its host: a page created
/// as an address, a page repointed, a thumbnail address given. A file that
/// brings an address trusts nothing, and a private address is recorded
/// without being trusted. The GraphQL twin is in `graphql_test.rs`.
#[tokio::test]
async fn an_address_somebody_adds_is_trusted_and_one_a_file_brings_is_not() {
    let db = setup_db().await;
    let app = common::app_on(db.clone());
    let tree = common::new_tree(&app, "Imported").await;
    let tree_id = Uuid::parse_str(&tree).unwrap();
    let media = format!("/api/v1/trees/{tree}/media");

    // An import: its remote `OBJE.FILE` is recorded, and nothing trusted.
    let gedcom = "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n2 FORM LINEAGE-LINKED\n1 CHAR UTF-8\n\
        0 @I1@ INDI\n1 NAME Child_1 /BRANCH_A/\n1 OBJE @M1@\n\
        0 @M1@ OBJE\n1 FILE https://tracker.example.org/pixel.gif\n2 FORM gif\n\
        0 TRLR\n";
    common::import_gedcom(&app, &db, &tree, gedcom).await;
    let (_, library) = send(&app, Method::GET, &media, None).await;
    let imported = library["edges"][0]["node"]["id"].clone();
    let (status, bundle) = send(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree}/gallery-bundle"),
        Some(json!({ "media_ids": [imported], "vignette_ids": [] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{bundle}");
    assert_eq!(
        bundle["media"][0]["document_previews"],
        json!([{ "kind": "remote", "url": "https://tracker.example.org/pixel.gif" }]),
        "the import recorded the address, which a tile would draw: {bundle}"
    );
    assert_eq!(trusted_hosts(&app, tree_id).await, json!([]));

    // A page somebody adds as an address, with its thumbnail on another host.
    let document = new_document(&app, tree_id, None).await;
    let page = |file_path: &str, thumbnail: Option<&str>| {
        json!({
            "document_id": document,
            "file_name": "7.jpg",
            "mime_type": "image/jpeg",
            "file_path": file_path,
            "file_size": 0,
            "thumbnail_url": thumbnail,
        })
    };
    let (status, created) = send(
        &app,
        Method::POST,
        &media,
        Some(page(
            "https://Archives.Example.org/view/7.jpg",
            Some("https://thumbs.example.org/view/7.jpg"),
        )),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let page_id = created["id"].as_str().unwrap().to_string();
    assert_eq!(
        trusted_hosts(&app, tree_id).await,
        json!(["archives.example.org", "thumbs.example.org"])
    );

    // A private address is a page like another, and never a trusted host.
    let (status, private) = send(
        &app,
        Method::POST,
        &media,
        Some(page("http://192.168.1.10/camera.jpg", None)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{private}");
    assert_eq!(
        trusted_hosts(&app, tree_id).await,
        json!(["archives.example.org", "thumbs.example.org"])
    );

    // Repointing the page trusts where it now points; another change of
    // the page trusts nothing more.
    let (status, moved) = send(
        &app,
        Method::PUT,
        &format!("{media}/{page_id}"),
        Some(json!({ "file_path": "https://media.example.net/7.jpg" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    let (status, titled) = send(
        &app,
        Method::PUT,
        &format!("{media}/{page_id}"),
        Some(json!({ "title": "Register, view 7" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{titled}");
    assert_eq!(
        trusted_hosts(&app, tree_id).await,
        json!([
            "archives.example.org",
            "media.example.net",
            "thumbs.example.org"
        ])
    );

    // Only what an update gives is vouched for: once the owner removed
    // every host, a thumbnail address given trusts its own host, and the
    // page's address left as it was, or sent again unchanged, trusts none.
    let (status, cleared) = send(
        &app,
        Method::PUT,
        &format!("/api/v1/trees/{tree}"),
        Some(json!({ "trusted_media_hosts": [] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cleared}");
    for body in [
        json!({ "thumbnail_url": "https://covers.example.net/7.jpg" }),
        json!({
            "file_path": "https://media.example.net/7.jpg",
            "thumbnail_url": "https://covers.example.net/7.jpg"
        }),
    ] {
        let (status, updated) =
            send(&app, Method::PUT, &format!("{media}/{page_id}"), Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{updated}");
    }
    assert_eq!(
        trusted_hosts(&app, tree_id).await,
        json!(["covers.example.net"])
    );
}

// ── JPEG XL ─────────────────────────────────────────────────────────

/// A JPEG XL is a picture like any other, whichever surface uploads it: its
/// type read from its bytes, its size from its header, its thumbnail and
/// card drawn (docs/architecture.md §4.4).
#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_jpeg_xl_is_accepted_measured_and_thumbnailed_on_both_surfaces() {
    use base64::Engine as _;
    let h = setup().await;
    let scan = common::jxl::in_container(&common::jxl::rgb(900, 600));
    let (status, media) = upload(&h.app, h.tree_id, &[("file", Some("register.jxl"), &scan)]).await;
    assert_eq!(status, StatusCode::CREATED, "{media}");
    assert_eq!(media["mime_type"], "image/jxl");
    assert_eq!(
        (&media["width"], &media["height"]),
        (&json!(900), &json!(600))
    );
    assert!(media["storage_key"].as_str().unwrap().ends_with(".jxl"));
    let id = media["id"].as_str().unwrap();
    for rendition in ["thumbnail", "card"] {
        let address = format!("/api/v1/trees/{}/media/{id}/{rendition}", h.tree_id);
        let (status, headers, bytes) = raw(&h.app, &address, &[]).await;
        assert_eq!(status, StatusCode::OK, "{rendition}");
        assert_eq!(headers[header::CONTENT_TYPE], "image/jpeg", "{rendition}");
        image::load_from_memory(&bytes).expect("a rendition any client decodes");
    }

    let document_id = new_document(&h.app, h.tree_id, None).await;
    let response = common::gql(
        &h.app,
        "mutation($t: ID!, $d: String!, $c: String!) { uploadMediaFile(treeId: $t, input: { documentId: $d, fileName: \"register.jxl\", contentBase64: $c }) { mimeType width height thumbnailKey } }",
        json!({
            "t": h.tree_id,
            "d": document_id,
            "c": base64::engine::general_purpose::STANDARD.encode(common::jxl::rgb(300, 200)),
        }),
    )
    .await;
    let page = &response["data"]["uploadMediaFile"];
    assert_eq!(page["mimeType"], "image/jxl", "{response}");
    assert_eq!(
        (&page["width"], &page["height"]),
        (&json!(300), &json!(200))
    );
    assert!(page["thumbnailKey"].is_string(), "{response}");
}

/// The original goes to a client that names `image/jxl` in its `Accept`;
/// any other is sent the picture re-encoded, at full size, at the same
/// immutable address, and both answers vary on `Accept`.
#[tokio::test]
async fn a_jpeg_xl_is_served_as_it_is_only_to_a_client_that_decodes_it() {
    let h = setup().await;
    let scan = common::jxl::rgb(640, 480);
    let (_, media) = upload(&h.app, h.tree_id, &[("file", Some("act.jxl"), &scan)]).await;
    let id = media["id"].as_str().unwrap();
    let address = format!("/api/v1/trees/{}/media/{id}/file", h.tree_id);
    let varies_on_accept = |headers: &axum::http::HeaderMap| {
        headers
            .get_all(header::VARY)
            .iter()
            .any(|value| value.to_str().unwrap().contains("Accept"))
    };

    let decodes = [(
        header::ACCEPT,
        "image/jxl,image/avif,image/webp,image/apng,image/svg+xml,image/*,*/*;q=0.8",
    )];
    let (status, headers, bytes) = raw(&h.app, &address, &decodes).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "image/jxl");
    assert_eq!(bytes, scan);
    assert!(varies_on_accept(&headers));

    for accept in [
        Some("image/avif,image/webp,image/apng,image/svg+xml,image/*,*/*;q=0.8"),
        None,
    ] {
        let sent: Vec<_> = accept
            .map(|value| (header::ACCEPT, value))
            .into_iter()
            .collect();
        let (status, headers, bytes) = raw(&h.app, &address, &sent).await;
        assert_eq!(status, StatusCode::OK, "{accept:?}");
        assert_eq!(headers[header::CONTENT_TYPE], "image/jpeg", "{accept:?}");
        assert_eq!(
            headers[header::CACHE_CONTROL],
            "private, max-age=31536000, immutable"
        );
        assert!(varies_on_accept(&headers), "{accept:?}");
        let disposition = headers[header::CONTENT_DISPOSITION].to_str().unwrap();
        assert!(disposition.contains("act.jpg"), "{disposition}");
        let shown = image::load_from_memory(&bytes).expect("a JPEG any client decodes");
        assert_eq!((shown.width(), shown.height()), (640, 480));
    }

    // A transparent one is sent as PNG, which keeps its transparency.
    let (_, media) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("seal.jxl"), &common::jxl::rgba(64, 64, 30))],
    )
    .await;
    let address = format!(
        "/api/v1/trees/{}/media/{}/file",
        h.tree_id,
        media["id"].as_str().unwrap()
    );
    let (_, headers, _) = raw(&h.app, &address, &[]).await;
    assert_eq!(headers[header::CONTENT_TYPE], "image/png");

    // The download is the original, whatever the client.
    let (status, headers, bytes) = raw(
        &h.app,
        &format!("/api/v1/trees/{}/media/{id}/download", h.tree_id),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "image/jxl");
    assert_eq!(bytes, scan);
}

/// The JPEG XL the browser suite uploads (`e2e/fixtures/register.jxl`) is
/// the one these tests generate, a 320 × 240 gradient in the container:
/// committed only because the suite has no JPEG XL encoder of its own.
#[test]
fn the_browser_suites_jpeg_xl_is_the_generated_gradient() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../e2e/fixtures/register.jxl");
    let committed = std::fs::read(&path).expect("the browser suite's fixture");
    assert!(
        committed == common::jxl::in_container(&common::jxl::rgb(320, 240)),
        "regenerate {} from common::jxl",
        path.display()
    );
}

/// A region identified on a JPEG XL is cut like one on any other picture.
#[tokio::test]
async fn a_vignette_of_a_jpeg_xl_serves_its_region() {
    let h = setup().await;
    let (_, media) = upload(
        &h.app,
        h.tree_id,
        &[("file", Some("group.jxl"), &common::jxl::rgb(800, 600))],
    )
    .await;
    let media_id = media["id"].as_str().unwrap();
    let (status, vignette) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media/{media_id}/vignettes", h.tree_id),
        Some(json!({"x": 100, "y": 50, "width": 320, "height": 240})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{vignette}");
    let id = vignette["id"].as_str().unwrap();
    let (status, headers, bytes) = raw(
        &h.app,
        &format!("/api/v1/trees/{}/vignettes/{id}/image", h.tree_id),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "image/jpeg");
    let cropped = image::load_from_memory(&bytes).expect("crop decodes");
    assert_eq!((cropped.width(), cropped.height()), (320, 240));
}

/// A JPEG XL travels in a GEDZIP as itself — its entry named `.jxl`, its
/// `FORM` its media type — and comes back from one as a held picture.
#[tokio::test]
async fn a_jpeg_xl_round_trips_through_a_gedzip() {
    let h = setup().await;
    let person_id = person(&h).await;
    let scan = common::jxl::rgb(240, 180);
    let (_, media) = upload(&h.app, h.tree_id, &[("file", Some("portrait.jxl"), &scan)]).await;
    let (status, link) = send(
        &h.app,
        Method::POST,
        &format!("/api/v1/trees/{}/media-links", h.tree_id),
        Some(json!({"media_id": document_of(&media), "person_id": person_id, "sort_order": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{link}");

    let archive = h.exported("format=gedzip").await;
    let (names, gedcom) = gedzip_entries(&archive);
    let entry = format!("media/{}.jxl", media["id"].as_str().unwrap());
    assert!(names.contains(&entry), "{names:?}");
    assert!(gedcom.contains("FORM image/jxl"), "{gedcom}");

    let (_, imported) = send(
        &h.app,
        Method::POST,
        "/api/v1/trees",
        Some(json!({"name": "round trip"})),
    )
    .await;
    let new_tree = imported["id"].as_str().unwrap().to_string();
    let worker = oxidgene_service::service::background_job::BackgroundJobWorker::new(
        h.db.clone(),
        std::sync::Arc::new(oxidgene_service::profile::ProfileService::new(h.db.clone())),
        std::sync::Arc::new(oxidgene_service::media::FsStore::new(&h.root.0)),
        "media-test-worker",
    );
    let job = common::import_job(&h.app, &worker, &new_tree, "format=gedzip", archive).await;
    assert_eq!(job["phase"], "completed", "{job}");
    let (_, listed) = send(
        &h.app,
        Method::GET,
        &format!("/api/v1/trees/{new_tree}/media"),
        None,
    )
    .await;
    let document_id = listed["edges"][0]["node"]["id"]
        .as_str()
        .expect("a document");
    let (_, pages) = send(
        &h.app,
        Method::GET,
        &format!("/api/v1/trees/{new_tree}/media/{document_id}/pages"),
        None,
    )
    .await;
    let page = &pages[0];
    assert_eq!(page["mime_type"], "image/jxl", "{page}");
    assert_eq!(
        (&page["width"], &page["height"]),
        (&json!(240), &json!(180))
    );
    assert!(page["thumbnail_key"].is_string(), "{page}");
    let id = page["id"].as_str().unwrap();
    let (_, _, bytes) = raw(
        &h.app,
        &format!("/api/v1/trees/{new_tree}/media/{id}/download"),
        &[],
    )
    .await;
    assert_eq!(bytes, scan, "the bytes come back as they left");
}
