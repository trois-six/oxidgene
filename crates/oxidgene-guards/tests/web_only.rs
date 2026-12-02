//! Web-only features: the desktop compiles neither authentication nor
//! GraphQL (docs/authentication.md §7, docs/api.md).
//!
//! Drift it prevents: a manifest change — the desktop's, or that of a crate
//! it depends on — that enables `oxidgene-api`'s `auth` or `graphql`
//! feature, or `oxidgene-service`'s `auth`, in the desktop's build, linking sign-in, sessions, accounts,
//! mail and their dependencies (`jsonwebtoken`, `redis`, `lettre`) into an
//! application that must keep its one local user and its loopback guards
//! unchanged. Cargo unifies features across a build, so the desktop's own
//! manifest is not enough to read: the guard asks Cargo for the resolved
//! graph.
//!
//! Fixing a failure: enable the feature in `oxidgene-server` or
//! `oxidgene-worker` only, and inject a desktop capability through a UI
//! trait instead, as `oxidgene-ui` does for the desktop-only ones.

use std::process::Command;

/// The features the desktop must not build, by crate.
const WEB_ONLY_FEATURES: &[(&str, &str)] = &[
    ("oxidgene-api", "auth"),
    ("oxidgene-api", "graphql"),
    ("oxidgene-service", "auth"),
];

/// Crates only those features link.
const WEB_ONLY_CRATES: &[&str] = &["jsonwebtoken", "redis", "lettre", "async-graphql"];

/// `cargo tree` of `package` with its features, for every target.
///
/// Not `--offline`: a build only downloads the crates of its own target,
/// and the tree of every target needs the others' too (Android's, Windows'),
/// which a fresh CI runner has never fetched. `--locked` keeps the graph the
/// lockfile's.
fn tree(package: &str) -> String {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let output = Command::new(cargo)
        .current_dir(oxidgene_guards::root())
        .args([
            "tree",
            "--locked",
            "--package",
            package,
            "--edges",
            "normal,features",
            "--target",
            "all",
            "--prefix",
            "none",
        ])
        .output()
        .expect("cargo runs");
    assert!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("UTF-8")
}

#[test]
fn the_desktop_builds_no_web_only_feature() {
    let desktop = tree("oxidgene-desktop");
    let mut problems = Vec::new();
    for (krate, feature) in WEB_ONLY_FEATURES {
        if desktop.contains(&format!("{krate} feature \"{feature}\"")) {
            problems.push(format!("{krate}'s `{feature}` feature"));
        }
    }
    for krate in WEB_ONLY_CRATES {
        if desktop
            .lines()
            .any(|line| line.starts_with(&format!("{krate} v")))
        {
            problems.push(format!("the `{krate}` crate"));
        }
    }
    assert!(
        problems.is_empty(),
        "the desktop's build includes {}",
        problems.join(", ")
    );
}

#[test]
fn the_server_builds_the_web_features() {
    // The check above means something only if the names it looks for are
    // the ones Cargo prints for the build that does enable them.
    let server = tree("oxidgene-server");
    for (krate, feature) in WEB_ONLY_FEATURES {
        assert!(
            server.contains(&format!("{krate} feature \"{feature}\"")),
            "the server's build lacks {krate}'s `{feature}` feature"
        );
    }
    assert!(
        server
            .lines()
            .any(|line| line.starts_with("jsonwebtoken v"))
    );
}
