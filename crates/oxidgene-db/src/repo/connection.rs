//! Database connection and migration utilities.

use oxidgene_core::error::OxidGeneError;
use sea_orm::sqlx::Connection as _;
use sea_orm::sqlx::sqlite::{SqliteAutoVacuum, SqliteJournalMode, SqliteSynchronous};
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseBackend, DatabaseConnection,
    DatabaseTransaction, DbErr, Statement, TransactionTrait,
};
use sea_orm_migration::MigratorTrait;
use std::time::Duration;
use tracing::{info, warn};

use super::safety::{MigrationError, SchemaState, record_schema, schema_state};
use crate::Migrator;

/// How long a SQLite connection waits for the lock another connection
/// holds before its statement fails as busy: the desktop application and an
/// MCP session write the same file (docs/mcp.md §4.5), and a write
/// transaction waits this long for the other's to end
/// (`repo::begin_write`). SQLx's own default, set explicitly so that it is
/// ours to change and to document.
pub const SQLITE_BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// How long a request waits for a connection of the pool before it fails,
/// unless [`DatabaseSettings::acquire_timeout`] says otherwise: under
/// SQLite, for the single writer another write holds — an import, for its
/// whole transaction. SQLx's own default, set explicitly. A request that
/// waited in vain is answered as busy, to be sent again
/// (docs/cross-cutting.md §4.2).
pub const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(30);

/// The pool and session limits a process connects with
/// (docs/quickstart.md, Server configuration: `OXIDGENE_DB_*`).
///
/// The pool's size and the three session timeouts apply to PostgreSQL: a
/// SQLite database has one writer whatever the size asked, and waits for a
/// lock as [`SQLITE_BUSY_TIMEOUT`] says. A timeout of `None` sets no limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DatabaseSettings {
    /// The most connections the PostgreSQL pool opens.
    pub max_connections: u32,
    /// How long a request waits for a connection of the pool.
    pub acquire_timeout: Duration,
    /// PostgreSQL's `statement_timeout`: a statement running longer is
    /// cancelled.
    pub statement_timeout: Option<Duration>,
    /// PostgreSQL's `lock_timeout`: a statement waiting longer for a lock —
    /// a tree's, another writer holding it — fails as busy.
    pub lock_timeout: Option<Duration>,
    /// PostgreSQL's `idle_in_transaction_session_timeout`: a session left
    /// idle inside a transaction longer is ended, and its locks released.
    pub idle_in_transaction_timeout: Option<Duration>,
}

impl DatabaseSettings {
    /// What a process answering requests connects with: a request's
    /// statement is short, and one that waits half a minute for a tree
    /// another writer holds is better answered as busy.
    pub const fn server() -> Self {
        Self {
            max_connections: 10,
            acquire_timeout: ACQUIRE_TIMEOUT,
            statement_timeout: Some(Duration::from_secs(120)),
            lock_timeout: Some(Duration::from_secs(30)),
            idle_in_transaction_timeout: Some(Duration::from_secs(300)),
        }
    }

    /// What a process running jobs connects with: an import's transaction
    /// lasts as long as the import, computes between its statements, and
    /// may wait for a writer of its tree.
    pub const fn worker() -> Self {
        Self {
            max_connections: 10,
            acquire_timeout: ACQUIRE_TIMEOUT,
            statement_timeout: None,
            lock_timeout: Some(Duration::from_secs(300)),
            idle_in_transaction_timeout: None,
        }
    }

    /// The session parameters PostgreSQL is given at connection, in
    /// milliseconds; `0` sets no limit.
    #[cfg(feature = "postgres")]
    fn session_parameters(&self) -> [(&'static str, String); 3] {
        let millis = |timeout: Option<Duration>| {
            timeout.map_or(0, |timeout| timeout.as_millis()).to_string()
        };
        [
            ("statement_timeout", millis(self.statement_timeout)),
            ("lock_timeout", millis(self.lock_timeout)),
            (
                "idle_in_transaction_session_timeout",
                millis(self.idle_in_transaction_timeout),
            ),
        ]
    }
}

impl Default for DatabaseSettings {
    /// [`Self::server`].
    fn default() -> Self {
        Self::server()
    }
}

/// Connect to a database using the provided URL.
///
/// # Supported URLs
/// - `sqlite::memory:` — in-memory SQLite (for tests)
/// - `sqlite://path/to/db.sqlite` — file-based SQLite
/// - `postgres://user:pass@host/db` — PostgreSQL
///
/// SQLite connections open in write-ahead-log mode with `synchronous=NORMAL`.
///
/// In the default `journal_mode=delete`, a write transaction takes an
/// EXCLUSIVE lock on the whole file, so a long delete blocks *readers* too and
/// the entire app goes unresponsive — not just the mutation. WAL lets readers
/// proceed against the last committed snapshot while a writer works.
///
/// `synchronous=FULL`, the default, flushes the log to disk on every commit,
/// and every mutation here commits: an import or a projection refresh pays one
/// `fsync` per transaction. Under WAL, `NORMAL` syncs at checkpoints instead.
/// The database stays consistent through any crash; what a power loss can cost
/// is the last few commits, never the file. Both pragmas are set per
/// connection, so every connection in the pool gets them. In-memory databases
/// have no log and silently keep their `memory` journal.
///
/// The busy timeout ([`SQLITE_BUSY_TIMEOUT`]) and the pool's acquire timeout
/// ([`ACQUIRE_TIMEOUT`]) are set explicitly on both backends' pools.
///
/// `auto_vacuum=INCREMENTAL` lets [`erase_deleted_content`] give the pages a
/// purge frees back to the file system without rewriting the file. SQLite
/// records it in the file only when it is set before the first table, so it
/// takes effect on the databases this call creates; on an older file it
/// changes nothing until a `VACUUM` (see [`run_migrations`]'s reclaiming
/// pass).
pub async fn connect(database_url: &str) -> Result<DatabaseConnection, DbErr> {
    connect_with(database_url, &DatabaseSettings::default()).await
}

/// [`connect`], with the pool and session limits `settings` gives.
pub async fn connect_with(
    database_url: &str,
    settings: &DatabaseSettings,
) -> Result<DatabaseConnection, DbErr> {
    let mut opts = ConnectOptions::new(database_url);
    opts.sqlx_logging(false);
    // SeaORM records the parameterized statement; bound values remain separate.
    opts.record_stmt_in_spans(true);
    opts.acquire_timeout(settings.acquire_timeout);
    // SQLite keeps SeaORM's single writer: a second one would only wait.
    if !database_url.starts_with("sqlite:") {
        opts.max_connections(settings.max_connections);
    }
    opts.map_sqlx_sqlite_opts(|sqlite| {
        sqlite
            .auto_vacuum(SqliteAutoVacuum::Incremental)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(SQLITE_BUSY_TIMEOUT)
    });
    // SQLx times every pool acquisition; at `trace` it reports the time as a
    // `sqlx::pool::acquire` event, which OpenTelemetry export turns into the
    // connection wait-time metric. SeaORM's spans include that wait without
    // separating it, and a transaction waits before its `begin` span opens.
    // No console filter short of `trace` shows these events.
    opts.map_sqlx_sqlite_pool_opts(|pool| pool.acquire_time_level(log::LevelFilter::Trace));
    #[cfg(feature = "postgres")]
    {
        opts.map_sqlx_postgres_pool_opts(|pool| pool.acquire_time_level(log::LevelFilter::Trace));
        let session = settings.session_parameters();
        opts.map_sqlx_postgres_opts(move |postgres| postgres.options(session.clone()));
    }
    let db = Database::connect(opts).await?;
    info!("Connected to database");
    Ok(db)
}

/// How many read-only connections a file-backed SQLite database gets.
///
/// In write-ahead-log mode a reader waits neither for the writer nor for the
/// other readers. A page fires a handful of requests at once; four serve
/// them side by side without holding many file handles.
const READ_POOL_SIZE: u32 = 4;

/// The connections a server works with: one writer, and what read-only
/// requests use.
///
/// A SQLite database has a single writer: SeaORM's SQLite pool holds one
/// connection, and every write, with the projection refresh in its
/// transaction, waits its turn for it — a second writing connection would
/// fail with `SQLITE_BUSY` instead of waiting. A file-backed database adds a
/// pool of read-only connections ([`connect_read_pool`]), so that a read is
/// answered while an import holds the writer for its whole transaction.
/// Elsewhere both are the same pool: an in-memory database cannot be shared
/// between connections, and PostgreSQL's pool already reads concurrently.
#[derive(Debug, Clone)]
pub struct Connections {
    /// Every write and projection refresh goes through it.
    pub writer: DatabaseConnection,
    /// What a request that only reads uses: the read pool, or the writer.
    pub reader: DatabaseConnection,
}

impl From<DatabaseConnection> for Connections {
    /// One pool for both reads and writes.
    fn from(db: DatabaseConnection) -> Self {
        Self {
            reader: db.clone(),
            writer: db,
        }
    }
}

impl Connections {
    /// `writer`, with the read pool of `database_url` when it is a
    /// file-backed SQLite database. Call once the schema is migrated: the
    /// readers cannot create the file nor change it.
    pub async fn with_read_pool(
        writer: DatabaseConnection,
        database_url: &str,
    ) -> Result<Self, DbErr> {
        let reader = connect_read_pool(database_url).await?;
        Ok(Self {
            reader: reader.unwrap_or_else(|| writer.clone()),
            writer,
        })
    }
}

/// Open the read-only pool of a file-backed SQLite database; `None` for an
/// in-memory database or PostgreSQL (see [`Connections`]).
///
/// Its connections open the file read-only, so a write routed to them by
/// mistake fails instead of competing with the writer. They do not set the
/// journal mode: write-ahead logging is a property of the file, which the
/// writer's [`connect`] has already set.
pub async fn connect_read_pool(database_url: &str) -> Result<Option<DatabaseConnection>, DbErr> {
    if !is_file_backed_sqlite(database_url) {
        return Ok(None);
    }
    let mut opts = ConnectOptions::new(database_url);
    opts.sqlx_logging(false);
    opts.record_stmt_in_spans(true);
    opts.max_connections(READ_POOL_SIZE);
    opts.acquire_timeout(ACQUIRE_TIMEOUT);
    opts.map_sqlx_sqlite_opts(|sqlite| {
        sqlite
            .read_only(true)
            .create_if_missing(false)
            .busy_timeout(SQLITE_BUSY_TIMEOUT)
    });
    opts.map_sqlx_sqlite_pool_opts(|pool| pool.acquire_time_level(log::LevelFilter::Trace));
    let reader = Database::connect(opts).await?;
    info!(
        connections = READ_POOL_SIZE,
        "Opened read-only database pool"
    );
    Ok(Some(reader))
}

/// Whether `database_url` names a SQLite database in a file, which is not
/// `sqlite::memory:` nor opened with `mode=memory`.
fn is_file_backed_sqlite(database_url: &str) -> bool {
    database_url.starts_with("sqlite:")
        && !database_url.contains(":memory:")
        && !database_url.contains("mode=memory")
}

/// Bring the database to this build's schema: [`schema_state`], which
/// refuses a SQLite file whose schema this build does not know, then
/// [`apply_migrations`].
///
/// Spanned as `startup.migrate`: it runs before any request, and without a
/// span of its own each of its statements would be a trace by itself.
#[tracing::instrument(name = "startup.migrate", skip_all)]
pub async fn run_migrations(db: &DatabaseConnection) -> Result<(), MigrationError> {
    let state = schema_state(db).await?;
    apply_migrations(db, state).await
}

/// Apply the pending migrations to `db`, which [`schema_state`] found in
/// `state`: the second step of [`run_migrations`], for a caller with
/// something to do between the two — the desktop, which copies the file
/// before a migration changes it. A SQLite database records the digest of
/// the schema it is left with.
pub async fn apply_migrations(
    db: &DatabaseConnection,
    state: SchemaState,
) -> Result<(), MigrationError> {
    migrate(db).await?;
    if state != SchemaState::Unchecked {
        record_schema(db).await?;
    }
    info!("Migrations applied successfully");
    reclaim_free_pages(db).await;
    optimize_statistics(db).await;
    Ok(())
}

/// The class of the PostgreSQL advisory lock a process holds while it
/// migrates a schema: an arbitrary constant, "Oxid" in ASCII, that no other
/// use of advisory locks in the database shares. The lock's second key is
/// the schema's name, hashed: two schemas of one database migrate side by
/// side.
const MIGRATION_LOCK: i32 = 0x4f78_6964;

/// Apply the pending migrations, one process at a time.
///
/// The server and the worker each migrate at start, and a deployment starts
/// several replicas of both at once: two of them creating the same table
/// would fail one. Under PostgreSQL the migrations run in one transaction
/// that first takes an advisory lock, so the second process waits for the
/// first to commit and then finds nothing left to apply. That transaction
/// lifts the session's timeouts: a migration may run, and wait, longer than
/// a request. SQLite has one writer, and a file one process to migrate it.
async fn migrate(db: &DatabaseConnection) -> Result<(), DbErr> {
    if db.get_database_backend() != DatabaseBackend::Postgres {
        return Migrator::up(db, None).await;
    }
    let txn = db.begin().await?;
    txn.execute_unprepared(
        "SET LOCAL statement_timeout = 0; SET LOCAL lock_timeout = 0; \
         SET LOCAL idle_in_transaction_session_timeout = 0",
    )
    .await?;
    txn.execute_unprepared(&format!(
        "SELECT pg_advisory_xact_lock({MIGRATION_LOCK}, hashtext(current_schema()))"
    ))
    .await?;
    Migrator::up(&txn, None).await?;
    txn.commit().await
}

/// Refresh SQLite's query-planner statistics after a bulk load.
///
/// Without statistics SQLite cannot tell a selective index from an
/// unselective one, and it gets the most common query shape here wrong:
/// `tree_id = ? AND person_id IN (…)` is answered from the tree index —
/// reading every row of the tree — instead of one primary-key lookup per id.
/// On a 41 000-person tree that made each 500-person projection read take
/// 70 ms instead of 1, and a nine-generation pedigree most of a second.
///
/// A full `ANALYZE`: a sampled one caps the rows it counts per key, which is
/// exactly the estimate that has to be right, and on a 170 000-event database
/// the full pass takes about a tenth of a second — nothing beside the import
/// that calls it. Callers run it after their last bulk write: statistics
/// gathered before it describe the tables without its rows.
///
/// `ANALYZE` loads the statistics it gathers into its own connection only:
/// another connection keeps planning with those it loaded with the schema
/// until it reloads the schema. A connection of the read pool opened before
/// an import would plan with the empty database's — none — for as long as it
/// lives: a kinship's ancestry reads, `tree_id = ? AND person_id IN (…)`
/// over the family links, took seconds on such a connection of a
/// 100,000-person tree instead of a millisecond. So the schema version moves
/// one up with the statistics: at the caller's commit, every connection, of
/// this process or another, reloads the schema and the statistics with it
/// before its next statement, and replans the statements it keeps prepared.
///
/// PostgreSQL keeps its own statistics: autovacuum re-analyzes a table once a
/// tenth of its rows have changed, which every import exceeds, within its
/// one-minute nap. Best effort: a failure leaves the previous statistics in
/// place.
pub async fn refresh_statistics(db: &impl ConnectionTrait) {
    if db.get_database_backend() != DatabaseBackend::Sqlite {
        return;
    }
    if let Err(error) = analyze(db).await {
        warn!(error, "could not refresh query planner statistics");
    }
}

/// `ANALYZE`, then [`move_schema_version`]; the step that failed, as the
/// log names it. Once `ANALYZE` succeeded, a failure leaves the other
/// connections with the statistics they had.
async fn analyze(db: &impl ConnectionTrait) -> Result<(), &'static str> {
    db.execute_unprepared("ANALYZE")
        .await
        .map_err(|_| "sqlite_analyze")?;
    move_schema_version(db)
        .await
        .map_err(|_| "sqlite_schema_version")
}

/// Add one to SQLite's schema version, as any change of the schema does:
/// what makes the other connections reload the schema, and the statistics
/// with it, before their next statement. The schema itself is unchanged.
///
/// Read and written in the caller's write transaction, which every caller
/// of [`refresh_statistics`] holds, so no other write moves it in between.
async fn move_schema_version(db: &impl ConnectionTrait) -> Result<(), DbErr> {
    let version: i64 = db
        .query_one_raw(Statement::from_string(
            DatabaseBackend::Sqlite,
            "PRAGMA schema_version",
        ))
        .await?
        .ok_or_else(|| DbErr::RecordNotFound("PRAGMA schema_version".to_owned()))?
        .try_get_by_index(0)?;
    db.execute_unprepared(&format!("PRAGMA schema_version = {}", version + 1))
        .await?;
    Ok(())
}

/// Free the prepared statements SQLite's writer keeps.
///
/// SQLx keeps the last hundred statements of a connection prepared. An
/// import's insert hundreds of rows each, so the writer would hold tens of
/// megabytes of them until other statements took their place: a caller that
/// ends a bulk write frees them, and the next statements are prepared again
/// in microseconds.
///
/// `db` is the writer's pool, which holds one connection: this waits its
/// turn for it, as a write does. Nothing on PostgreSQL, which keeps its
/// statements on its side. Best effort: a failure leaves the statements
/// where they were and is logged.
pub async fn release_prepared_statements(db: &DatabaseConnection) {
    if db.get_database_backend() != DatabaseBackend::Sqlite {
        return;
    }
    let freed = match db.get_sqlite_connection_pool().acquire().await {
        Ok(mut writer) => writer.clear_cached_statements().await,
        Err(error) => Err(error),
    };
    if freed.is_err() {
        warn!(
            error = "sqlite_clear_statements",
            "could not free the prepared statements"
        );
    }
}

/// Let SQLite re-analyze, at startup, the tables whose statistics have
/// drifted.
///
/// Imports refresh the statistics themselves ([`refresh_statistics`]), but
/// ordinary writes accumulate too — every edit adds an audit entry, and most
/// a record version — and a table whose recorded row count is far from its real
/// one gets planned as if it were still that size. `PRAGMA optimize` with
/// `0x10000` checks every table, not only the ones this connection queried,
/// and analyzes only those whose size changed markedly since their last
/// `ANALYZE`, so a start with current statistics costs nothing. Best effort.
async fn optimize_statistics(db: &DatabaseConnection) {
    if db.get_database_backend() != DatabaseBackend::Sqlite {
        return;
    }
    if db
        .execute_unprepared("PRAGMA optimize = 0x10002")
        .await
        .is_err()
    {
        warn!(
            error = "sqlite_optimize",
            "could not refresh drifted query planner statistics"
        );
    }
}

/// A transaction whose deletions SQLite overwrites with zeros.
///
/// SQLite only unlinks a deleted row: its bytes stay in the page it freed
/// until something overwrites them, readable by anyone who opens the file.
/// After a tree's purge that is a whole genealogy. `PRAGMA secure_delete`
/// zeroes them at delete time, so the cost is that of what is deleted, not
/// of the file. It is a property of the connection, not of the transaction:
/// the transaction is what keeps every statement on the connection it was
/// set on, and [`Self::finish`] puts the previous value back before that
/// connection returns to the pool, so other writes keep deleting at full
/// speed. It does not reach the write-ahead log's older frames: see
/// [`erase_deleted_content`]. PostgreSQL has no equivalent; there this is
/// a plain transaction.
#[derive(Debug)]
pub struct ErasingTransaction {
    txn: DatabaseTransaction,
    /// `secure_delete` as it was before, on SQLite.
    previous: Option<i32>,
}

impl ErasingTransaction {
    /// Open the transaction on `db`'s writer: a write transaction
    /// (`repo::begin_write`).
    pub async fn begin(db: &DatabaseConnection) -> Result<Self, OxidGeneError> {
        let txn = crate::repo::begin_write(db).await?;
        let previous = match txn.get_database_backend() {
            DatabaseBackend::Sqlite => Some(set_secure_delete(&txn, 1).await?),
            _ => None,
        };
        Ok(Self { txn, previous })
    }

    /// The transaction to delete through.
    pub fn connection(&self) -> &DatabaseTransaction {
        &self.txn
    }

    /// Restore `secure_delete`, then commit when `outcome` — what was done
    /// through [`Self::connection`] — succeeded, or roll back.
    pub async fn finish<T>(self, outcome: Result<T, OxidGeneError>) -> Result<T, OxidGeneError> {
        if let Some(previous) = self.previous {
            // Not transactional: restored before a rollback as well.
            set_secure_delete(&self.txn, previous).await?;
        }
        let value = outcome?;
        self.txn.commit().await.map_err(crate::repo::db_err)?;
        Ok(value)
    }
}

/// Set `secure_delete` on `txn`'s connection to `value`; the value it had.
async fn set_secure_delete(txn: &DatabaseTransaction, value: i32) -> Result<i32, OxidGeneError> {
    let previous = txn
        .query_one_raw(Statement::from_string(
            DatabaseBackend::Sqlite,
            "PRAGMA secure_delete",
        ))
        .await
        .map_err(crate::repo::db_err)?
        .and_then(|row| row.try_get::<i32>("", "secure_delete").ok())
        .unwrap_or(0);
    txn.execute_unprepared(&format!("PRAGMA secure_delete = {value}"))
        .await
        .map_err(crate::repo::db_err)?;
    Ok(previous)
}

/// Erase from the SQLite file what rows deleted in an [`ErasingTransaction`]
/// leave behind, and give the pages they freed back to the file system.
///
/// The transaction zeroed the deleted bytes in their pages, but the
/// write-ahead log can still hold earlier versions of those pages, in frames a
/// checkpoint copied without erasing: a `TRUNCATE` checkpoint empties the
/// log file. Before it, `PRAGMA incremental_vacuum` moves the free pages to
/// the end of the file and cuts them off, which the checkpoint then
/// applies — a cost proportional to the pages freed, where a `VACUUM`
/// rewrites the whole file. That takes `auto_vacuum=INCREMENTAL`, which
/// [`connect`] sets on the databases it creates; in an older file the
/// vacuum does nothing and the zeroed pages stay, as free pages.
///
/// Run after the purge's last erasing transaction. Best effort: on failure
/// the free pages stay until the next purge or the next start's reclaiming
/// pass. PostgreSQL reuses the space of
/// deleted rows through autovacuum and has no equivalent short of
/// `VACUUM FULL`.
pub async fn erase_deleted_content(db: &DatabaseConnection) {
    if db.get_database_backend() != DatabaseBackend::Sqlite {
        return;
    }
    for step in [
        "PRAGMA incremental_vacuum",
        "PRAGMA wal_checkpoint(TRUNCATE)",
    ] {
        if db.execute_unprepared(step).await.is_err() {
            warn!(
                error = "sqlite_erase",
                "could not release the purged pages of the database file"
            );
            return;
        }
    }
}

/// Number of free 4 KiB pages past which a SQLite file is worth rewriting.
/// 5,000 pages is about 20 MB, above the churn of ordinary use.
const VACUUM_THRESHOLD_PAGES: i64 = 5_000;

/// Reclaim unused SQLite space at startup, outside transactions.
///
/// A file in incremental auto-vacuum mode gives its free pages back with
/// `PRAGMA incremental_vacuum`, at the cost of those pages alone. An older
/// file is rewritten by `VACUUM`, and only past a free-page threshold so
/// that ordinary starts do not copy it; as [`connect`] set
/// `auto_vacuum=INCREMENTAL` on the connection, that rewrite also switches
/// the file to incremental mode.
async fn reclaim_free_pages(db: &DatabaseConnection) {
    if db.get_database_backend() != DatabaseBackend::Sqlite {
        return;
    }
    if is_incremental(db).await {
        if db
            .execute_unprepared("PRAGMA incremental_vacuum")
            .await
            .is_err()
        {
            warn_vacuum_failed();
        }
        return;
    }
    let Some(free_pages) = free_page_count(db).await else {
        return;
    };
    if free_pages < VACUUM_THRESHOLD_PAGES {
        return;
    }
    info!(free_pages, "reclaiming free database pages (VACUUM)");
    vacuum(db).await;
}

/// Whether the SQLite file is in incremental auto-vacuum mode (2).
async fn is_incremental(db: &DatabaseConnection) -> bool {
    matches!(
        db.query_one_raw(Statement::from_string(
            DatabaseBackend::Sqlite,
            "PRAGMA auto_vacuum",
        ))
        .await,
        Ok(Some(row)) if row.try_get::<i32>("", "auto_vacuum").ok() == Some(2)
    )
}

/// The number of free pages in the SQLite file, or `None` when it cannot be
/// read.
async fn free_page_count(db: &DatabaseConnection) -> Option<i64> {
    match db
        .query_one_raw(Statement::from_string(
            DatabaseBackend::Sqlite,
            "PRAGMA freelist_count",
        ))
        .await
    {
        Ok(Some(row)) => Some(row.try_get::<i32>("", "freelist_count").unwrap_or(0) as i64),
        _ => None,
    }
}

/// Rewrite the SQLite file without its free pages, logging the outcome.
async fn vacuum(db: &DatabaseConnection) {
    match db
        .execute_raw(Statement::from_string(DatabaseBackend::Sqlite, "VACUUM"))
        .await
    {
        Ok(_) => info!("database file compacted"),
        Err(_) => warn_vacuum_failed(),
    }
}

/// Not fatal: the database is correct, just larger than it needs to be.
///
/// Its own function because each `tracing` macro expands to several
/// branches, and two of them in one function exceed the complexity limit.
fn warn_vacuum_failed() {
    warn!(
        error = "sqlite_vacuum",
        "could not reclaim free pages; database file stays at its current size"
    );
}

/// Roll back all migrations on the given database connection.
pub async fn rollback_migrations(db: &DatabaseConnection) -> Result<(), DbErr> {
    Migrator::down(db, None).await?;
    info!("Migrations rolled back successfully");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use tracing::field::{Field, Visit};
    use tracing_subscriber::Layer;
    use tracing_subscriber::layer::{Context, SubscriberExt as _};
    use uuid::Uuid;

    use super::*;

    /// The `acquired_after_secs` of every pool timing event.
    #[derive(Clone, Default)]
    struct AcquireTimes(Arc<Mutex<Vec<f64>>>);

    impl Visit for AcquireTimes {
        fn record_f64(&mut self, field: &Field, value: f64) {
            if field.name() == "acquired_after_secs" {
                self.0.lock().expect("capture lock").push(value);
            }
        }

        fn record_debug(&mut self, _field: &Field, _value: &dyn std::fmt::Debug) {}
    }

    impl<S: tracing::Subscriber> Layer<S> for AcquireTimes {
        fn on_event(&self, event: &tracing::Event<'_>, _context: Context<'_, S>) {
            if event.metadata().target() == "sqlx::pool::acquire" {
                event.record(&mut self.clone());
            }
        }
    }

    /// A dispatcher that stays registered for the whole test binary.
    ///
    /// tracing-core keeps one interest per callsite for the whole process, and
    /// `set_default` only rebuilds it for the callsites already registered. The
    /// sqlx acquisition callsite is first reached by whichever test connects
    /// first, possibly on a thread without a subscriber. When this test's
    /// thread-local subscriber is the only dispatcher registered, tracing-core
    /// takes a fast path that judges that first registration against the
    /// registering thread's own default, which is none, so the callsite is
    /// cached as `never` and this test never sees its events. A second live
    /// dispatcher makes tracing-core judge every registration against the
    /// shared, lock-protected dispatcher list instead.
    fn second_dispatcher() -> &'static tracing::Dispatch {
        static SECOND: std::sync::OnceLock<tracing::Dispatch> = std::sync::OnceLock::new();
        SECOND.get_or_init(|| tracing::Dispatch::new(tracing_subscriber::registry()))
    }

    #[tokio::test]
    async fn every_pool_acquisition_reports_its_wait() {
        let _second = second_dispatcher();
        let times = AcquireTimes::default();
        let _guard =
            tracing::subscriber::set_default(tracing_subscriber::registry().with(times.clone()));

        let db = connect("sqlite::memory:")
            .await
            .expect("in-memory database");
        db.execute_raw(Statement::from_string(DatabaseBackend::Sqlite, "SELECT 1"))
            .await
            .expect("query runs");

        assert!(
            !times.0.lock().expect("capture lock").is_empty(),
            "no acquisition timing event"
        );
    }

    #[test]
    fn only_a_sqlite_file_gets_a_read_pool() {
        assert!(is_file_backed_sqlite("sqlite:///data/oxidgene.db?mode=rwc"));
        assert!(is_file_backed_sqlite("sqlite://oxidgene.db"));
        assert!(!is_file_backed_sqlite("sqlite::memory:"));
        assert!(!is_file_backed_sqlite("sqlite://:memory:"));
        assert!(!is_file_backed_sqlite(
            "sqlite://shared?mode=memory&cache=shared"
        ));
        assert!(!is_file_backed_sqlite("postgres://user@localhost/oxidgene"));
    }

    /// The read pool sees what the writer committed, reads while the writer
    /// holds a write transaction, and cannot write.
    #[tokio::test]
    async fn the_read_pool_reads_beside_the_writer_and_never_writes() {
        let directory = std::env::temp_dir().join(format!("oxidgene-read-pool-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&directory).expect("directory");
        let url = format!(
            "sqlite://{}?mode=rwc",
            directory.join("fixture.db").display()
        );
        let writer = connect(&url).await.expect("writer");
        writer
            .execute_unprepared(
                "CREATE TABLE fixture (value INTEGER); INSERT INTO fixture VALUES (1)",
            )
            .await
            .expect("schema");
        let connections = Connections::with_read_pool(writer, &url)
            .await
            .expect("read pool");
        let count = |db: &DatabaseConnection| {
            let db = db.clone();
            async move {
                db.query_one_raw(Statement::from_string(
                    DatabaseBackend::Sqlite,
                    "SELECT COUNT(*) AS count FROM fixture",
                ))
                .await
                .expect("read")
                .expect("row")
                .try_get::<i64>("", "count")
                .expect("count")
            }
        };

        let txn = connections.writer.begin().await.expect("begin");
        txn.execute_unprepared("INSERT INTO fixture VALUES (2)")
            .await
            .expect("write");
        let read = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            count(&connections.reader),
        )
        .await
        .expect("a read does not wait for the writer");
        assert_eq!(read, 1, "the last committed state");
        txn.commit().await.expect("commit");
        assert_eq!(count(&connections.reader).await, 2);

        assert!(
            connections
                .reader
                .execute_unprepared("INSERT INTO fixture VALUES (3)")
                .await
                .is_err(),
            "the read pool is read-only"
        );
        drop(connections);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[tokio::test]
    async fn an_in_memory_database_shares_one_pool() {
        let db = connect("sqlite::memory:")
            .await
            .expect("in-memory database");
        let connections = Connections::with_read_pool(db, "sqlite::memory:")
            .await
            .expect("no read pool");
        connections
            .writer
            .execute_unprepared("CREATE TABLE fixture (value INTEGER)")
            .await
            .expect("schema");
        // The same database: a separate in-memory connection would not see it.
        connections
            .reader
            .execute_unprepared("SELECT value FROM fixture")
            .await
            .expect("the reader is the writer's pool");
    }
}
