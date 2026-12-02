//! Layering of the backend: the surfaces of `oxidgene-api` call the
//! services of `oxidgene-service`, which know nothing of any transport.
//!
//! Drift it prevents: a REST handler or a GraphQL mutation writing through a
//! repository or opening its own transaction — the business rule (history,
//! projection refresh, validation) then lives in one surface only, and the
//! other drifts away from it; and the application crate naming a transport
//! type — an Axum extractor, a tower layer, a GraphQL context, an MCP
//! tool — or depending on their crates, which ties the shared logic to one
//! surface and recompiles every service when a handler changes; and the
//! worker, or the configuration it shares with the server, reaching those
//! crates, which makes an edit of a handler recompile the worker.
//!
//! Fixing a failure: move the write, with its transaction, into a function
//! of `oxidgene-service`'s `service/` (or `profile/` for projections) that
//! both surfaces call. A new read of a repository from a surface is fine:
//! add its method name to `READS` when it matches none of the read
//! prefixes. A transport type in `oxidgene-service` moves to `oxidgene-api`,
//! the application keeping what names no transport type: an error kind, not
//! its status; the bytes of a body, not the body (docs/architecture.md
//! §9.1).

use std::process::Command;

use oxidgene_guards::{files, line_of, read, relative, without_test_modules};

/// The crates of the transports: HTTP, its server framework and middleware,
/// GraphQL and MCP. None may be a dependency of `oxidgene-service`, of
/// `oxidgene-config` or of `oxidgene-worker`.
const TRANSPORT_CRATES: &[&str] = &[
    "axum",
    "tower",
    "tower-http",
    "async-graphql",
    "async-graphql-axum",
    "rmcp",
    "http",
];

/// The clients through which the application layer speaks to other
/// servers — an archive portal or the identity provider (`reqwest`), an S3
/// bucket (`object_store`), the telemetry collector (`opentelemetry-otlp`).
/// They bring an HTTP stack of their own, which serves no request; the
/// graph below them is not the application's.
const HTTP_CLIENTS: &[&str] = &["reqwest", "object_store", "opentelemetry-otlp"];

/// Repository methods a surface may call: reads. Every other `…Repo::name`
/// call from a surface is a write that belongs in a service.
const READ_PREFIXES: &[&str] = &[
    "get", "list", "find", "count", "exists", "resolve", "search", "load", "fetch",
];

/// Reads whose names start with none of the prefixes above.
const READS: &[&str] = &[
    "occupations",
    "family_names",
    "places_with_usage",
    "source_usage_person_ids",
    "place_usage_person_ids",
    "occupation_usage_person_ids",
    "family_name_usage_person_ids",
];

/// What opens a transaction.
const TRANSACTIONS: &[&str] = &[
    "begin_tree_write(",
    "begin_write(",
    "begin_with_options(",
    "commit_tx(",
    ".begin()",
    ".commit()",
];

#[test]
fn the_application_names_no_transport() {
    let mut violations = Vec::new();
    for path in files("crates/oxidgene-service/src", "rs") {
        let source = std::fs::read_to_string(&path).unwrap();
        for krate in TRANSPORT_CRATES.iter().chain(&["oxidgene-api"]) {
            let needle = format!("{}::", krate.replace('-', "_"));
            for (at, _) in source.match_indices(&needle) {
                // `http::` inside another path (`oxidgene_observability::http::`)
                // is that crate's module, not the `http` crate.
                let preceded = source[..at]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == ':');
                if !preceded {
                    violations.push(format!(
                        "{}:{}: {needle}",
                        relative(&path),
                        line_of(&source, at)
                    ));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "oxidgene-service must name no transport type; move what names one to \
         oxidgene-api:\n{}",
        violations.join("\n")
    );
}

/// The packages that serve no request, each with its manifest: the
/// application layer, the configuration the server shares with the worker,
/// and the worker.
const TRANSPORT_FREE: &[(&str, &str)] = &[
    ("oxidgene-service", "crates/oxidgene-service/Cargo.toml"),
    ("oxidgene-config", "crates/oxidgene-config/Cargo.toml"),
    ("oxidgene-worker", "apps/oxidgene-worker/Cargo.toml"),
];

/// The packages of `package`'s graph with every feature, for every target,
/// the HTTP clients pruned, one per line.
fn graph_of(package: &str) -> String {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let mut args = vec![
        "tree",
        "--locked",
        "--package",
        package,
        "--all-features",
        "--edges",
        "normal,build",
        "--target",
        "all",
        "--prefix",
        "none",
    ];
    for client in HTTP_CLIENTS {
        args.extend(["--prune", client]);
    }
    let output = Command::new(cargo)
        .current_dir(oxidgene_guards::root())
        .args(&args)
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
fn the_application_depends_on_no_transport() {
    for (package, manifest) in TRANSPORT_FREE {
        assert_no_transport(package, manifest);
    }
}

fn assert_no_transport(package: &str, manifest: &str) {
    let manifest = read(manifest);
    let declared: Vec<&str> = manifest
        .lines()
        .filter_map(|line| line.split_once('=').map(|(name, _)| name.trim()))
        .filter(|name| TRANSPORT_CRATES.contains(name) || *name == "oxidgene-api")
        .collect();
    assert!(
        declared.is_empty(),
        "{package}'s manifest names {declared:?}: the transports are \
         oxidgene-api's; move the code that needs them there"
    );
    let graph = graph_of(package);
    assert!(
        graph.lines().any(|line| line.starts_with("oxidgene-db v")),
        "the guard no longer reads {package}'s graph"
    );
    let reached: Vec<&str> = TRANSPORT_CRATES
        .iter()
        .copied()
        .chain(["oxidgene-api"])
        .filter(|krate| {
            graph
                .lines()
                .any(|line| line.starts_with(&format!("{krate} v")))
        })
        .collect();
    assert!(
        reached.is_empty(),
        "{package} depends on {reached:?} (`cargo tree -p {package} \
         --all-features -i <crate>` shows through what): the transports are \
         oxidgene-api's — move the code that needs them there, or put it \
         behind a feature of the crate that brings them which only the \
         binaries enable; a setting only the server reads belongs to the \
         server, not to oxidgene-config"
    );
}

#[test]
fn surfaces_write_through_services() {
    let mut surfaces = files("crates/oxidgene-api/src/rest", "rs");
    surfaces.push(oxidgene_guards::root().join("crates/oxidgene-api/src/graphql/mutation.rs"));
    surfaces.push(oxidgene_guards::root().join("crates/oxidgene-api/src/graphql/account.rs"));
    let mut violations = Vec::new();
    for path in surfaces {
        let full = std::fs::read_to_string(&path).unwrap();
        let source = without_test_modules(&full);
        for (at, call) in repository_calls(source) {
            if !is_read(call) {
                violations.push(format!(
                    "{}:{}: repository write {call}",
                    relative(&path),
                    line_of(source, at)
                ));
            }
        }
        for needle in TRANSACTIONS {
            for (at, _) in source.match_indices(needle) {
                violations.push(format!(
                    "{}:{}: transaction {needle}",
                    relative(&path),
                    line_of(source, at)
                ));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "REST handlers and GraphQL mutations must write through a service:\n{}",
        violations.join("\n")
    );
}

/// Every `SomethingRepo::method` in `source`, with its offset.
fn repository_calls(source: &str) -> Vec<(usize, &str)> {
    let mut calls = Vec::new();
    for (at, _) in source.match_indices("Repo::") {
        let method_start = at + "Repo::".len();
        let method_len = source[method_start..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(0);
        let type_start = source[..at]
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .map_or(0, |i| i + 1);
        let is_type = source[type_start..at]
            .chars()
            .next()
            .is_some_and(char::is_uppercase);
        if is_type && method_len > 0 {
            calls.push((type_start, &source[method_start..method_start + method_len]));
        }
    }
    calls
}

fn is_read(method: &str) -> bool {
    READ_PREFIXES
        .iter()
        .any(|prefix| method.starts_with(prefix))
        || READS.contains(&method)
}

#[test]
fn the_scanner_sees_a_write() {
    let source = "let x = PersonRepo::create(db).await; let y = TreeRepo::get(db);";
    let calls = repository_calls(source);
    assert_eq!(
        calls.iter().map(|(_, m)| *m).collect::<Vec<_>>(),
        ["create", "get"]
    );
    assert!(!is_read("create"));
    assert!(is_read("get"));
    // The router is where both surfaces meet; it must exist for the scan to
    // mean anything.
    assert!(read("crates/oxidgene-api/src/router.rs").contains("fn build_router"));
}
