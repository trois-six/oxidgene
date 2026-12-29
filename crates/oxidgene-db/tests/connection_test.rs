//! The PostgreSQL pool's session limits and the migrations of processes
//! starting together, which need PostgreSQL: on SQLite they end at once;
//! and the query planner statistics the connections to a SQLite file plan
//! with. All data is fictitious.

use std::time::Duration;

use oxidgene_core::enums::{ChildType, Sex, SpouseRole};
use oxidgene_core::error::{DatabaseErrorKind, OxidGeneError};
use oxidgene_db::migration::SCHEMA_DIGESTS;
use oxidgene_db::repo::{
    DatabaseSettings, FamilyChildRepo, FamilyRepo, FamilySpouseRepo, PersonRepo, TreeRepo,
    begin_tree_write, connect, connect_with, refresh_statistics, release_prepared_statements,
    run_migrations,
};
use sea_orm::sqlx::Connection as _;
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, Statement, TransactionTrait};
use uuid::Uuid;

use crate::common::fresh_postgres_schema;

/// What `SHOW parameter` answers on a connection of `db`.
async fn shown(db: &DatabaseConnection, parameter: &str) -> String {
    db.query_one_raw(Statement::from_string(
        DbBackend::Postgres,
        format!("SHOW {parameter}"),
    ))
    .await
    .expect("SHOW")
    .expect("a row")
    .try_get_by_index::<String>(0)
    .expect("a value")
}

/// The settings a process connects with are the session's, on every
/// connection of the pool, beside the options the URL already carried.
#[tokio::test]
async fn a_postgres_session_takes_the_limits_it_was_connected_with() {
    let Some(url) = fresh_postgres_schema().await else {
        return;
    };
    let settings = DatabaseSettings {
        max_connections: 2,
        acquire_timeout: Duration::from_secs(5),
        statement_timeout: Some(Duration::from_secs(7)),
        lock_timeout: Some(Duration::from_millis(1500)),
        idle_in_transaction_timeout: None,
    };
    let db = connect_with(&url, &settings).await.expect("connect");
    // Two statements at once: both connections of the pool.
    let (first, second) = tokio::join!(
        shown(&db, "statement_timeout"),
        shown(&db, "statement_timeout")
    );
    assert_eq!((first.as_str(), second.as_str()), ("7s", "7s"));
    assert_eq!(shown(&db, "lock_timeout").await, "1500ms");
    assert_eq!(shown(&db, "idle_in_transaction_session_timeout").await, "0");
    assert!(
        shown(&db, "search_path").await.starts_with("test_"),
        "the URL's own options are kept"
    );
}

/// A writer that waits for a tree past its lock timeout is refused as
/// busy, which the API answers as retryable.
#[tokio::test]
async fn a_writer_waiting_past_the_lock_timeout_is_refused_as_busy() {
    let Some(url) = fresh_postgres_schema().await else {
        return;
    };
    let patient = connect_with(&url, &DatabaseSettings::worker())
        .await
        .expect("connect");
    run_migrations(&patient).await.expect("migrations");
    let tree_id = Uuid::now_v7();
    TreeRepo::create(&patient, tree_id, "Fictional tree".into(), None)
        .await
        .expect("tree");
    let hasty = connect_with(
        &url,
        &DatabaseSettings {
            lock_timeout: Some(Duration::from_millis(200)),
            ..DatabaseSettings::server()
        },
    )
    .await
    .expect("connect");

    let holder = begin_tree_write(&patient, tree_id)
        .await
        .expect("the tree's lock");
    let refused = begin_tree_write(&hasty, tree_id).await;
    assert!(
        matches!(&refused, Err(OxidGeneError::Database(error)) if error.kind() == DatabaseErrorKind::Busy),
        "{:?}",
        refused.map(drop)
    );
    holder.rollback().await.expect("rollback");
    begin_tree_write(&hasty, tree_id)
        .await
        .expect("the tree is free again")
        .rollback()
        .await
        .expect("rollback");
}

/// Replicas starting together each migrate: the first does, the others
/// wait for it and find nothing left to apply.
#[tokio::test]
async fn processes_starting_together_migrate_one_after_the_other() {
    let Some(url) = fresh_postgres_schema().await else {
        return;
    };
    let starts: Vec<_> = (0..4)
        .map(|_| {
            let url = url.clone();
            tokio::spawn(async move {
                let db = connect_with(&url, &DatabaseSettings::server())
                    .await
                    .expect("connect");
                run_migrations(&db).await
            })
        })
        .collect();
    for start in starts {
        start.await.expect("joined").expect("migrated");
    }

    let db = connect_with(&url, &DatabaseSettings::server())
        .await
        .expect("connect");
    let applied = db
        .query_one_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT COUNT(*) FROM seaql_migrations",
        ))
        .await
        .expect("count")
        .expect("a row")
        .try_get_by_index::<i64>(0)
        .expect("a count");
    assert_eq!(
        usize::try_from(applied).expect("a count"),
        SCHEMA_DIGESTS.len(),
        "each migration, applied once"
    );
}

/// SQLite takes the settings too, and keeps its single writer.
#[tokio::test]
async fn a_sqlite_database_connects_with_any_settings() {
    let db = connect_with(
        "sqlite::memory:",
        &DatabaseSettings {
            max_connections: 8,
            ..DatabaseSettings::worker()
        },
    )
    .await
    .expect("connect");
    run_migrations(&db).await.expect("migrations");
    // An in-memory database shared by two connections would be two
    // databases: the tree written is the tree read.
    let tree_id = Uuid::now_v7();
    TreeRepo::create(&db, tree_id, "Fictional tree".into(), None)
        .await
        .expect("tree");
    let (first, second) = tokio::join!(TreeRepo::get(&db, tree_id), TreeRepo::get(&db, tree_id));
    assert!(first.is_ok() && second.is_ok());
}

/// A kinship's ancestry read: the child links of two persons in a tree.
const ANCESTRY_READ: &str = "SELECT fc.family_id FROM family_child fc \
                             JOIN family f ON f.id = fc.family_id \
                             WHERE f.tree_id = ?1 AND fc.person_id IN (?2, ?3)";

/// Run [`ANCESTRY_READ`] for `children` in tree `tree_id` on a connection of
/// `db`: what checks the connection's schema against the file's, and
/// reloads it when the schema version moved.
async fn read_ancestry(db: &DatabaseConnection, tree_id: Uuid, children: [Uuid; 2]) {
    db.query_all_raw(Statement::from_sql_and_values(
        DbBackend::Sqlite,
        ANCESTRY_READ,
        [tree_id.into(), children[0].into(), children[1].into()],
    ))
    .await
    .expect("the read");
}

/// The plan a connection of `db` makes of [`ANCESTRY_READ`] once it has run
/// it. `EXPLAIN` reads no table: it plans with whatever schema and
/// statistics the connection holds, and is asked once, as a prepared
/// statement kept and run again would give the plan it was prepared with.
async fn ancestry_plan(db: &DatabaseConnection, tree_id: Uuid, children: [Uuid; 2]) -> String {
    read_ancestry(db, tree_id, children).await;
    let rows = db
        .query_all_raw(Statement::from_sql_and_values(
            DbBackend::Sqlite,
            format!("EXPLAIN QUERY PLAN {ANCESTRY_READ}"),
            [tree_id.into(), children[0].into(), children[1].into()],
        ))
        .await
        .expect("a plan");
    rows.iter()
        .map(|row| row.try_get_by_index::<String>(3).expect("a step"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A connection to a SQLite file plans with the statistics another
/// connection's write transaction gathered once it commits, though it
/// loaded the schema before: a connection of the read pool opened before an
/// import, as one of another process. `ANALYZE` loads them into its own
/// connection only: such a connection walked every family of the tree for
/// each person of the list, and a kinship's ancestry reads took seconds on
/// a tree of 100,000 persons.
#[tokio::test]
async fn a_connection_plans_with_the_statistics_gathered_after_it_opened() {
    let directory = std::env::temp_dir().join(format!("oxidgene-plans-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&directory).expect("directory");
    let url = format!("sqlite://{}?mode=rwc", directory.join("plans.db").display());
    let writer = connect(&url).await.expect("connect");
    run_migrations(&writer).await.expect("migrations");
    let tree_id = Uuid::now_v7();
    TreeRepo::create(&writer, tree_id, "Fictional tree".into(), None)
        .await
        .expect("tree");
    let mut children = Vec::new();
    for _ in 0..200 {
        let family_id = Uuid::now_v7();
        FamilyRepo::create(&writer, family_id, tree_id)
            .await
            .expect("family");
        for (order, role) in [(0, SpouseRole::Husband), (1, SpouseRole::Wife)] {
            let spouse = PersonRepo::create(&writer, Uuid::now_v7(), tree_id, Sex::Unknown)
                .await
                .expect("spouse");
            FamilySpouseRepo::create(&writer, Uuid::now_v7(), family_id, spouse.id, role, order)
                .await
                .expect("spouse link");
            let child = PersonRepo::create(&writer, Uuid::now_v7(), tree_id, Sex::Unknown)
                .await
                .expect("child");
            FamilyChildRepo::create(
                &writer,
                Uuid::now_v7(),
                family_id,
                child.id,
                ChildType::Biological,
                order,
            )
            .await
            .expect("child link");
            children.push(child.id);
        }
    }
    let children = [children[0], children[1]];
    // A pool of one connection, so that every statement below runs on the
    // one that loads the schema now, with statistics that know nothing of
    // the families.
    let other = connect(&url).await.expect("another connection");
    read_ancestry(&other, tree_id, children).await;

    let txn = writer.begin().await.expect("a transaction");
    refresh_statistics(&txn).await;
    txn.commit().await.expect("commit");

    let plan = ancestry_plan(&other, tree_id, children).await;
    let _ = std::fs::remove_dir_all(&directory);
    assert!(
        plan.starts_with("SEARCH fc USING INDEX idx_family_child_person_id"),
        "the child links are read by person, not the tree's families one by one:\n{plan}"
    );
}

/// The statements a bulk write left prepared are freed, and the connection
/// still answers.
#[tokio::test]
async fn the_prepared_statements_of_the_sqlite_writer_are_released() {
    let db = connect("sqlite::memory:").await.expect("connects");
    run_migrations(&db).await.expect("migrates");
    let cached = async || {
        db.get_sqlite_connection_pool()
            .acquire()
            .await
            .expect("a connection")
            .cached_statements_size()
    };
    TreeRepo::list_purgeable(&db).await.expect("reads");
    assert!(cached().await > 0, "a statement read once stays prepared");
    release_prepared_statements(&db).await;
    assert_eq!(cached().await, 0);
    TreeRepo::list_purgeable(&db).await.expect("reads again");
}
