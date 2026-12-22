//! Migration policy: a schema change is a new migration
//! (docs/architecture.md §9).
//!
//! Drift it prevents: a migration file that no migrator runs, or one that
//! runs before a migration existing databases already hold. That a migration
//! already committed is not edited is checked by `oxidgene-db`
//! (`each_migration_leaves_the_schema_its_digest_names`).
//!
//! Fixing a failure: name the file `mYYYYMMDD_NNNNNN_<what>.rs`, `NNNNNN`
//! one more than the last one's, and append it to `Migrator::migrations`
//! and `SCHEMA_DIGESTS` in `migration/mod.rs`.

use oxidgene_guards::files;

/// The names registered in `source`, in order: what precedes `end` in each
/// line `start` opens.
fn between<'a>(source: &'a str, start: &str, end: &str) -> Vec<&'a str> {
    source
        .split(start)
        .skip(1)
        .filter_map(|rest| rest.split(end).next())
        .collect()
}

fn number(name: &str) -> Option<u32> {
    let mut parts = name.strip_prefix('m')?.splitn(3, '_');
    let (date, number) = (parts.next()?, parts.next()?);
    let digits =
        |part: &str, length| part.len() == length && part.bytes().all(|byte| byte.is_ascii_digit());
    parts.next()?;
    (digits(date, 8) && digits(number, 6))
        .then(|| number.parse().ok())
        .flatten()
}

#[test]
fn every_migration_is_registered_after_the_ones_before_it() {
    let mut found: Vec<String> = files("crates/oxidgene-db/src/migration", "rs")
        .iter()
        .map(|path| path.file_stem().unwrap().to_string_lossy().into_owned())
        .filter(|name| name != "mod")
        .collect();
    found.sort();
    assert_eq!(
        found.first().map(String::as_str),
        Some("m20250101_000001_initial"),
        "the initial migration comes first"
    );
    for (expected, name) in (1..).zip(&found) {
        assert_eq!(number(name), Some(expected), "{name} is misnamed");
    }
    let source = std::fs::read_to_string(
        oxidgene_guards::root().join("crates/oxidgene-db/src/migration/mod.rs"),
    )
    .unwrap();
    assert_eq!(
        between(&source, "Box::new(", "::Migration)"),
        found,
        "the migrator runs every migration, in the order of their names"
    );
}
