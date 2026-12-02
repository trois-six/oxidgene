//! The memory an export job holds on a large generated tree.
//!
//! An export reads the tree a page of rows at a time while it writes the
//! file (docs/architecture.md §6.2): its peak must not follow the tree's
//! size. Each run imports one [`population`] of
//! `OXIDGENE_EXPORT_MEMORY_PERSONS` persons the way the desktop does (an
//! upload, the worker's job, a SQLite file with its read pool), then runs
//! the export jobs of [`EXPORTS`] one after the other and reports, for
//! each, its time and the process's peak resident memory while it ran.
//! It fails over [`PEAK_BUDGET_MIB`] in a release build.
//!
//! Opt-in: `just export-memory` runs it for 100,000 persons, `just
//! export-memory 300000` for more (docs/development.md §2.1). A run without
//! the variable skips itself.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode};
use oxidgene_api::{AppState, build_router};
use oxidgene_service::service::background_job::BackgroundJobWorker;
use oxidgene_service::service::gedcom::{
    ExportOutput, ExportPaging, ExportPrivacy, ExportReading, export_choices, plan_export,
    write_export,
};
use serde_json::json;
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;

use crate::common::measure::{self, Cost, PhaseMemory, measured};
use crate::common::population;
use crate::common::{import_job, new_tree, offline, ok, send, setup_file_db};

/// The exports measured, by the name each is reported under: a `.ged` for
/// any 5.5.1 importer, a GEDZIP, and a `.ged` leaving out the contemporary
/// and private persons, whose cut reads the tree's links first.
const EXPORTS: &[(&str, &str)] = &[
    ("ged", "format=gedcom"),
    ("gedzip", "format=gedzip"),
    (
        "ged, private left out",
        "format=gedcom&leave_out_private=true",
    ),
];

/// The most resident memory the process may reach while an export of
/// 100,000 persons read by pages runs, in MiB, in a release build: about a
/// seventh above the highest measured, 244 MiB for the `.ged` leaving out
/// the private persons, whose cut keeps the skeleton of the tree's links
/// (140 MiB for the `.ged`, 135 MiB for the GEDZIP). Read whole, the tree
/// takes 1,083 MiB.
const PEAK_BUDGET_MIB: u64 = 280;

/// Deletes the run's directory, whatever the outcome.
struct WorkDir(PathBuf);

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "imports a generated tree of OXIDGENE_EXPORT_MEMORY_PERSONS persons and measures its exports: run by `just export-memory`"]
async fn an_export_holds_a_page_of_the_tree_at_a_time() {
    let Some(persons) = std::env::var("OXIDGENE_EXPORT_MEMORY_PERSONS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
    else {
        eprintln!("[export-memory] OXIDGENE_EXPORT_MEMORY_PERSONS is unset: skipped");
        return;
    };
    // As every binary's `main` does first.
    oxidgene_service::memory::tune();
    tracing_subscriber::registry()
        .with(PhaseMemory::new(
            "export-memory",
            &["export.job", "export.load", "export.serialize"],
        ))
        .init();
    let work = WorkDir(
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("export-memory-{persons}")),
    );
    let _ = std::fs::remove_dir_all(&work.0);
    std::fs::create_dir_all(&work.0).unwrap();

    let source = work.0.join("population.ged");
    let file = std::io::BufWriter::new(std::fs::File::create(&source).unwrap());
    let written = population::write_gedcom(file, persons).expect("writes the population");
    assert_eq!(written.persons, persons);

    let connections = setup_file_db(&work.0).await;
    let db = connections.writer.clone();
    let state = offline(AppState::new(connections, work.0.join("media")));
    let worker = BackgroundJobWorker::new(
        db.clone(),
        Arc::clone(&state.profiles),
        Arc::clone(&state.media),
        "export-memory",
    );
    let app = build_router(state);
    let tree = ok(
        &app,
        Method::POST,
        "/api/v1/trees",
        Some(json!({ "name": "Large" })),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    import(&app, &worker, &tree, &source).await;
    eprintln!(
        "[export-memory] {persons} persons imported: RSS {} MiB",
        measure::status_mib("VmRSS:")
    );

    let mut over = Vec::new();
    for (name, query) in EXPORTS {
        let cost = export_job(&app, &worker, &tree, name, query).await;
        if cost.peak_mib > PEAK_BUDGET_MIB && persons <= 100_000 && !cfg!(debug_assertions) {
            over.push(format!("{name}: {} MiB", cost.peak_mib));
        }
    }

    // The same tree read whole, as a tree a tree-wide read takes whole is:
    // the cost the paged read is compared with.
    let ((), cost) = measured(async {
        let paging = ExportPaging::new(ExportReading::Whole);
        let choices = export_choices(None, None, None).unwrap();
        let tree_id = tree.parse().unwrap();
        let plan = Box::pin(plan_export(
            &db,
            tree_id,
            choices,
            None,
            false,
            ExportPrivacy::default(),
            paging,
        ))
        .await
        .expect("plans the export");
        let output = ExportOutput::Ged {
            path: work.0.join("whole.ged"),
        };
        write_export(Arc::new(plan), output)
            .await
            .expect("writes the export");
    })
    .await;
    report("ged, the tree read whole", &cost);
    oxidgene_service::memory::release_free_memory();

    // A tree a tenth of the size, which a tree-wide read takes whole.
    let small = persons / 10;
    let small_source = work.0.join("small.ged");
    let file = std::io::BufWriter::new(std::fs::File::create(&small_source).unwrap());
    population::write_gedcom(file, small).expect("writes the small population");
    let small_tree = new_tree(&app, "Small").await;
    import(&app, &worker, &small_tree, &small_source).await;
    let name = format!("ged, {small} persons");
    export_job(&app, &worker, &small_tree, &name, "format=gedcom").await;
    assert!(over.is_empty(), "over budget:\n{}", over.join("\n"));
}

/// Import the GEDCOM file at `source` into `tree`.
async fn import(app: &Router, worker: &BackgroundJobWorker, tree: &str, source: &Path) {
    let gedcom = std::fs::read(source).unwrap();
    let imported = import_job(app, worker, tree, "format=gedcom", gedcom).await;
    assert_eq!(imported["phase"], "completed", "{imported}");
    oxidgene_service::memory::release_free_memory();
}

/// Run the export of `tree` with the options of `query` as a job, measured
/// and reported as `name`.
async fn export_job(
    app: &Router,
    worker: &BackgroundJobWorker,
    tree: &str,
    name: &str,
    query: &str,
) -> Cost {
    let (status, started) = send(
        app,
        Method::POST,
        &format!("/api/v1/trees/{tree}/export-jobs?{query}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    let worker = worker.clone();
    let ((), cost) = measured(async move {
        assert!(worker.run_once().await.expect("runs the export"), "no job");
    })
    .await;
    let job = started["job_id"].as_str().unwrap();
    let done = ok(
        app,
        Method::GET,
        &format!("/api/v1/trees/{tree}/export-jobs/{job}"),
        None,
    )
    .await;
    assert_eq!(done["phase"], "completed", "{done}");
    report(name, &cost);
    oxidgene_service::memory::release_free_memory();
    cost
}

fn report(name: &str, cost: &Cost) {
    eprintln!(
        "[export-memory] {name}: {:.2} s ({:.2} s of processor), peak RSS {} MiB, \
         RSS after {} MiB, {} statements",
        cost.seconds, cost.cpu_seconds, cost.peak_mib, cost.after_mib, cost.statements
    );
}
