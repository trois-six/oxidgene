//! What keeps a SQLite database file safe to open and possible to recover:
//! the identity of its schema, a copy of the file, and a check of its
//! integrity (docs/architecture.md §8.4).
//!
//! **Schema identity.** A migration that shipped is never edited: the
//! digest of the schema each one leaves is kept with it
//! ([`crate::migration::SCHEMA_DIGESTS`]). A file records the digest of the
//! last migration it was given ([`record_schema`]), and an existing one is
//! opened only when the digest it recorded is that of a migration applied
//! to it ([`schema_state`]): a file made by an unreleased edit of a
//! migration, or by a later version, is refused before anything is written
//! to it. PostgreSQL databases are not checked.
//!
//! **Copies and checks.** [`snapshot_into`] writes a consistent copy of the
//! database with `VACUUM INTO`, and [`check_integrity`] runs `PRAGMA
//! quick_check` and `PRAGMA foreign_key_check`. When and where is the
//! caller's policy (`oxidgene_service::backup`).

use std::path::Path;

use sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, DbErr, Statement};
use sea_orm_migration::MigratorTrait;
use sha2::{Digest, Sha256};

use crate::Migrator;
use crate::migration::SCHEMA_DIGESTS;

/// The key of the schema's digest in `schema_meta`.
const SCHEMA_DIGEST: &str = "schema_digest";

/// Why a database could not be brought to this build's schema.
#[derive(Debug)]
pub enum MigrationError {
    /// A statement failed.
    Database(DbErr),
    /// The database file holds a schema no migration of this build leaves:
    /// one of a later version, or one that never shipped
    /// (docs/architecture.md §8.4).
    SchemaMismatch,
}

impl std::fmt::Display for MigrationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(error) => write!(f, "{error}"),
            Self::SchemaMismatch => {
                f.write_str("the database was created with another schema than this version's")
            }
        }
    }
}

impl std::error::Error for MigrationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(error) => Some(error),
            Self::SchemaMismatch => None,
        }
    }
}

impl From<DbErr> for MigrationError {
    fn from(error: DbErr) -> Self {
        Self::Database(error)
    }
}

/// What a database holds before this run migrates it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaState {
    /// No migration was ever applied: this run creates the schema.
    Fresh,
    /// A SQLite file that already holds this build's schema, or an earlier
    /// one with `pending` migrations to apply.
    Existing { pending: bool },
    /// A PostgreSQL database: its schema's identity is not checked, and
    /// whether it is new is the migrator's to find under its lock.
    Unchecked,
}

/// The digest of the schema of SQLite database `db`: the SHA-256, in
/// hexadecimal, of every object of `sqlite_master` — its kind, name, table
/// and the SQL that created it — in name order. SQLite's own tables
/// (`sqlite_stat1`, `sqlite_sequence`) come and go with use and are left
/// out.
pub async fn schema_digest(db: &impl ConnectionTrait) -> Result<String, DbErr> {
    let rows = db
        .query_all_raw(Statement::from_string(
            DatabaseBackend::Sqlite,
            "SELECT type, name, tbl_name, COALESCE(sql, '') AS sql FROM sqlite_master \
             WHERE name NOT LIKE 'sqlite_%' ORDER BY type, name",
        ))
        .await?;
    let mut hasher = Sha256::new();
    for row in rows {
        for column in ["type", "name", "tbl_name", "sql"] {
            hasher.update(row.try_get::<String>("", column)?.as_bytes());
            hasher.update([0]);
        }
    }
    let mut digest = String::with_capacity(64);
    for byte in hasher.finalize() {
        use std::fmt::Write as _;
        let _ = write!(digest, "{byte:02x}");
    }
    Ok(digest)
}

/// The names of the migrations applied to SQLite database `db`, none for a
/// new file. Read as they are: the migrator fails on a name it does not
/// know, which a later version's file holds.
async fn applied_migrations(db: &DatabaseConnection) -> Result<Vec<String>, DbErr> {
    let recorded = db
        .query_one_raw(Statement::from_string(
            DatabaseBackend::Sqlite,
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'seaql_migrations'",
        ))
        .await?;
    if recorded.is_none() {
        return Ok(Vec::new());
    }
    db.query_all_raw(Statement::from_string(
        DatabaseBackend::Sqlite,
        "SELECT version FROM seaql_migrations ORDER BY version",
    ))
    .await?
    .iter()
    .map(|row| row.try_get::<String>("", "version"))
    .collect()
}

/// Whether a file that was given the migrations `applied` and recorded the
/// digest `recorded` holds a schema of `known`, the migrations of this
/// build and the digest each leaves. The digest may be that of any applied
/// migration: a run that stopped between a migration and its record left
/// the one before.
fn is_known(applied: &[String], recorded: Option<&str>, known: &[(&str, &str)]) -> bool {
    let digest_of = |name: &String| {
        let found = known.iter().find(|(migration, _)| migration == name);
        found.map(|(_, digest)| *digest)
    };
    let digests: Option<Vec<&str>> = applied.iter().map(digest_of).collect();
    digests.is_some_and(|digests| recorded.is_some_and(|digest| digests.contains(&digest)))
}

/// The digest `db` recorded, if it recorded one. A file
/// that predates the record has no `schema_meta`: the query fails, which is
/// as much a mismatch as another digest.
async fn recorded_digest(db: &DatabaseConnection) -> Option<String> {
    db.query_one_raw(Statement::from_sql_and_values(
        DatabaseBackend::Sqlite,
        "SELECT value FROM schema_meta WHERE key = ?",
        [SCHEMA_DIGEST.into()],
    ))
    .await
    .ok()
    .flatten()
    .and_then(|row| row.try_get::<String>("", "value").ok())
}

/// What `db` holds, before it is migrated: see [`SchemaState`].
///
/// # Errors
///
/// [`MigrationError::SchemaMismatch`] for a SQLite file whose schema no
/// migration of this build leaves.
pub async fn schema_state(db: &DatabaseConnection) -> Result<SchemaState, MigrationError> {
    if db.get_database_backend() != DatabaseBackend::Sqlite {
        return Ok(SchemaState::Unchecked);
    }
    let applied = applied_migrations(db).await?;
    if applied.is_empty() {
        return Ok(SchemaState::Fresh);
    }
    if !is_known(
        &applied,
        recorded_digest(db).await.as_deref(),
        SCHEMA_DIGESTS,
    ) {
        return Err(MigrationError::SchemaMismatch);
    }
    let pending = !Migrator::get_pending_migrations(db).await?.is_empty();
    Ok(SchemaState::Existing { pending })
}

/// Record in SQLite database `db`, just migrated, the digest of this
/// build's schema.
pub(crate) async fn record_schema(db: &DatabaseConnection) -> Result<(), DbErr> {
    let Some((_, digest)) = SCHEMA_DIGESTS.last() else {
        return Ok(());
    };
    if recorded_digest(db).await.as_deref() == Some(*digest) {
        return Ok(());
    }
    db.execute_raw(Statement::from_sql_and_values(
        DatabaseBackend::Sqlite,
        "INSERT INTO schema_meta (key, value) VALUES (?, ?) \
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        [SCHEMA_DIGEST.into(), (*digest).into()],
    ))
    .await?;
    Ok(())
}

/// The dangling references an integrity report lists at most: their count
/// is kept whole, but a file a tool filled with them would fill the log.
pub const MAX_LISTED_DANGLING: usize = 20;

/// What `PRAGMA quick_check` and `PRAGMA foreign_key_check` found. The
/// damage is counted only, its messages naming values; the dangling
/// references are named by table, row id and parent table, which hold
/// nothing of the genealogy.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IntegrityReport {
    /// The problems `quick_check` reported in the file's pages and indexes.
    pub damaged: usize,
    /// The rows naming a row that does not exist.
    pub dangling: usize,
    /// The first of them, at most [`MAX_LISTED_DANGLING`].
    pub dangling_rows: Vec<DanglingReference>,
}

/// A row naming, through one of its foreign keys, a row that does not
/// exist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DanglingReference {
    /// The table holding the row.
    pub table: String,
    /// The row's SQLite `rowid`.
    pub rowid: Option<i64>,
    /// The table of the row it names.
    pub parent: String,
}

impl IntegrityReport {
    /// Whether the file's pages and indexes are sound: what decides
    /// whether it may be copied and changed. A dangling reference does
    /// not: the file reads and writes as before, the row aside.
    #[must_use]
    pub const fn is_intact(&self) -> bool {
        self.damaged == 0
    }

    /// Whether neither check found anything.
    #[must_use]
    pub const fn is_sound(&self) -> bool {
        self.damaged == 0 && self.dangling == 0
    }
}

/// Check the integrity of SQLite database `db`: the structure of its pages
/// and indexes (`PRAGMA quick_check`, which reads every page but skips the
/// comparison of each index with its table that makes `integrity_check`
/// several times slower), and its foreign keys (`PRAGMA
/// foreign_key_check`).
pub async fn check_integrity(db: &DatabaseConnection) -> Result<IntegrityReport, DbErr> {
    let pragma = |sql: String| Statement::from_string(DatabaseBackend::Sqlite, sql);
    // A file damaged enough fails the check itself rather than reporting.
    let damaged = match db
        .query_all_raw(pragma("PRAGMA quick_check".to_owned()))
        .await
    {
        Ok(lines) => lines
            .iter()
            .filter(|row| {
                row.try_get_by_index::<String>(0)
                    .map_or(true, |line| line != "ok")
            })
            .count(),
        Err(error) if crate::repo::error::is_sqlite_corruption(&error) => 1,
        Err(error) => return Err(error),
    };
    // A damaged file decides on its own, and reading its keys could only
    // stumble on the pages `quick_check` found damaged.
    if damaged > 0 {
        return Ok(IntegrityReport {
            damaged,
            ..IntegrityReport::default()
        });
    }
    // One row per broken key of a row: a row naming a missing person
    // breaks its single and its composite key alike, and counts once.
    let dangling = db
        .query_one_raw(pragma(
            "SELECT COUNT(*) FROM (SELECT DISTINCT \"table\", rowid FROM pragma_foreign_key_check)"
                .to_owned(),
        ))
        .await?
        .map_or(Ok(0), |row| row.try_get_by_index::<i64>(0))?;
    let dangling = usize::try_from(dangling).unwrap_or(usize::MAX);
    let dangling_rows = if dangling == 0 {
        Vec::new()
    } else {
        db.query_all_raw(pragma(format!(
            "SELECT DISTINCT \"table\", rowid, parent FROM pragma_foreign_key_check \
             ORDER BY \"table\", rowid, parent LIMIT {MAX_LISTED_DANGLING}"
        )))
        .await?
        .iter()
        .map(|row| {
            Ok(DanglingReference {
                table: row.try_get_by_index(0)?,
                rowid: row.try_get_by_index(1)?,
                parent: row.try_get_by_index(2)?,
            })
        })
        .collect::<Result<_, DbErr>>()?
    };
    Ok(IntegrityReport {
        damaged,
        dangling,
        dangling_rows,
    })
}

/// Write a consistent copy of SQLite database `db` to `destination`, which
/// must not exist, with `VACUUM INTO`: the copy holds what was committed
/// when it started, without the free pages, whatever is written meanwhile.
pub async fn snapshot_into(db: &DatabaseConnection, destination: &Path) -> Result<(), DbErr> {
    let Some(path) = destination.to_str() else {
        return Err(DbErr::Custom(
            "the snapshot's path is not valid UTF-8".to_owned(),
        ));
    };
    // `VACUUM INTO` takes a string literal, not a parameter.
    let literal = path.replace('\'', "''");
    db.execute_unprepared(&format!("VACUUM INTO '{literal}'"))
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNOWN: &[(&str, &str)] = &[("m1", "digest 1"), ("m2", "digest 2")];

    fn known(applied: &[&str], recorded: Option<&str>) -> bool {
        let applied: Vec<String> = applied.iter().map(|&name| name.to_owned()).collect();
        is_known(&applied, recorded, KNOWN)
    }

    #[test]
    fn a_file_of_this_version_or_an_earlier_one_is_known() {
        assert!(known(&["m1"], Some("digest 1")));
        assert!(known(&["m1", "m2"], Some("digest 2")));
        // Stopped between the second migration and its record.
        assert!(known(&["m1", "m2"], Some("digest 1")));
    }

    #[test]
    fn a_file_no_migration_of_this_version_left_is_not_known() {
        assert!(!known(&["m1"], None));
        assert!(!known(&["m1"], Some("an edit that never shipped")));
        assert!(!known(&["m1"], Some("digest 2")));
        // A later version's file.
        assert!(!known(&["m1", "m2", "m3"], Some("digest 3")));
        assert!(!known(&["m1", "m2", "m3"], Some("digest 2")));
    }
}
