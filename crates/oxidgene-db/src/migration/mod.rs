//! Database migrations for OxidGene.
//!
//! A schema change is a new migration (docs/architecture.md §9): a file
//! `mYYYYMMDD_NNNNNN_<what>.rs`, `NNNNNN` following the last one's, appended
//! to [`Migrator`] and to [`SCHEMA_DIGESTS`]. A migration here is never
//! edited again: databases it was applied to are upgraded in place.

pub mod m20250101_000001_initial;
pub mod m20261224_000002_geneanet_choices;
pub mod m20261225_000003_geneanet_read_until;

use sea_orm_migration::prelude::*;

pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20250101_000001_initial::Migration),
            Box::new(m20261224_000002_geneanet_choices::Migration),
            Box::new(m20261225_000003_geneanet_read_until::Migration),
        ]
    }
}

/// Each migration, in order, with the digest of the SQLite schema it leaves
/// (`oxidgene_db::repo::schema_digest`): what tells the files this build may
/// open. A test migrates an empty database step by step and compares; a
/// digest here changes only with a migration no one has applied yet.
pub const SCHEMA_DIGESTS: &[(&str, &str)] = &[
    (
        "m20250101_000001_initial",
        "4469e5b5c9348c395d609992d9f363bc00a39030c8f2a8f93b707c6cf9d6926b",
    ),
    (
        "m20261224_000002_geneanet_choices",
        "df6304557848bef715a4aca1e35e4ff64628d62de1dba52cc139ebe30cdd5152",
    ),
    (
        "m20261225_000003_geneanet_read_until",
        "002a1b679e1bd4247605420e7d6b289d5e1994f0fb8cc14044646e78e9cf5c41",
    ),
];
