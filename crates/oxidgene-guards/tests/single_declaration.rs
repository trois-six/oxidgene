//! One declaration per wire type: a shape the API exchanges is declared
//! once, and every surface uses it (docs/api.md, Contract types).
//!
//! Drift it prevents: a second declaration of a contract type — a REST DTO,
//! a GraphQL mirror, a UI client body — which then drifts from the first
//! field by field (the UI's event body once lacked two fields the server
//! took). Concretely:
//!
//! - no crate that speaks the API (`oxidgene-api`, `oxidgene-ui`,
//!   `oxidgene-db`) declares a type under the name of one of
//!   `oxidgene-contract`'s;
//! - neither `oxidgene-api` nor `oxidgene-ui` declares a type under the
//!   name of an enum `oxidgene-core` derives the GraphQL enum on;
//! - no GraphQL enum is derived in `oxidgene-api/src/graphql/` but the
//!   GraphQL-only ones below: every other is the derive of the one
//!   declaration (`graphql(name = "Gql…")`), not a mirror converted both
//!   ways.
//!
//! Fixing a failure: delete the copy and use the contract's type (adding a
//! derive behind the surface's feature if it lacks one), or, for a shape of
//! one surface only, give it a name of its own.

use std::collections::{BTreeMap, BTreeSet};

use oxidgene_guards::{files, line_of, relative, without_test_modules};

/// GraphQL enums with no REST twin: each names which field of a union REST
/// writes as a tagged object, which GraphQL flattens into one type. A view
/// of a core union lives in `oxidgene_core::graphql` with its tag
/// (`ImageSourceKind`), out of this list.
const GRAPHQL_ONLY_ENUMS: &[(&str, &str)] = &[(
    "GqlArchiveTargetKind",
    "the tag of REST's `ArchiveTarget` union",
)];

/// The `(line, name)` of every struct or enum `source` declares.
fn declarations(source: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for keyword in ["struct ", "enum "] {
        for (at, _) in source.match_indices(keyword) {
            let line_start = source[..at].rfind('\n').map_or(0, |i| i + 1);
            let prefix = source[line_start..at].trim();
            if !(prefix.is_empty() || prefix == "pub" || prefix.starts_with("pub(")) {
                continue;
            }
            let name: String = source[at + keyword.len()..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                found.push((line_of(source, at), name));
            }
        }
    }
    found
}

/// The names `dir`'s sources declare, test modules left out.
fn declared_in(dir: &str) -> BTreeSet<String> {
    files(dir, "rs")
        .iter()
        .flat_map(|path| {
            let source = std::fs::read_to_string(path).unwrap();
            declarations(without_test_modules(&source))
                .into_iter()
                .map(|(_, name)| name)
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The enums of `oxidgene-core` that carry the GraphQL derive.
fn core_graphql_enums() -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for path in files("crates/oxidgene-core/src", "rs") {
        let source = std::fs::read_to_string(&path).unwrap();
        for (at, _) in source.match_indices("derive(async_graphql::Enum)") {
            let after = &source[at..];
            let declared = after
                .find("pub enum ")
                .map(|i| &after[i + "pub enum ".len()..]);
            if let Some(rest) = declared {
                names.insert(
                    rest.chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect(),
                );
            }
        }
    }
    names
}

/// Every declaration of a name of `names` under `dir`, as `path:line: name`.
fn redeclared(dir: &str, names: &BTreeSet<String>, why: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for path in files(dir, "rs") {
        // The migration's identifiers name tables and columns, not wire types.
        if relative(&path).contains("/migration/") {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        for (line, name) in declarations(without_test_modules(&source)) {
            if names.contains(&name) {
                problems.push(format!("{}:{line}: {name} {why}", relative(&path)));
            }
        }
    }
    problems
}

#[test]
fn no_crate_declares_a_contract_type_again() {
    let contract = declared_in("crates/oxidgene-contract/src");
    assert!(
        contract.contains("NewEvent") && contract.contains("PersonSearchSort"),
        "the guard no longer reads the contract's declarations"
    );
    let mut problems = Vec::new();
    for dir in [
        "crates/oxidgene-api/src",
        "crates/oxidgene-ui/src",
        "crates/oxidgene-db/src",
    ] {
        problems.extend(redeclared(
            dir,
            &contract,
            "is declared by oxidgene-contract: use that type",
        ));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn no_surface_declares_a_core_enum_again() {
    let enums = core_graphql_enums();
    assert!(
        enums.contains("EventType") && enums.contains("AuditAction"),
        "the guard no longer finds oxidgene-core's GraphQL enums"
    );
    let mut problems = Vec::new();
    for dir in ["crates/oxidgene-api/src", "crates/oxidgene-ui/src"] {
        problems.extend(redeclared(
            dir,
            &enums,
            "is an enum of oxidgene-core: use that type",
        ));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn graphql_derives_no_mirror_enum() {
    let allowed: BTreeSet<&str> = GRAPHQL_ONLY_ENUMS.iter().map(|(name, _)| *name).collect();
    let mut problems = Vec::new();
    let mut seen = BTreeSet::new();
    for path in files("crates/oxidgene-api/src/graphql", "rs") {
        let source = std::fs::read_to_string(&path).unwrap();
        let source = without_test_modules(&source);
        for (at, _) in source.match_indices("#[derive(") {
            let attribute = &source[at..source[at..].find(")]").map_or(source.len(), |i| at + i)];
            let derives_enum = attribute
                .trim_start_matches("#[derive(")
                .split(',')
                .any(|derive| matches!(derive.trim(), "Enum" | "async_graphql::Enum"));
            if !derives_enum {
                continue;
            }
            let after = &source[at..];
            let name: String = after
                .find("enum ")
                .map(|i| &after[i + "enum ".len()..])
                .unwrap_or_default()
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            seen.insert(name.clone());
            if !allowed.contains(name.as_str()) {
                problems.push(format!(
                    "{}:{}: {name} mirrors an enum: derive async_graphql::Enum on its \
                     declaration in oxidgene-core or oxidgene-contract instead",
                    relative(&path),
                    line_of(source, at)
                ));
            }
        }
    }
    for name in allowed {
        if !seen.contains(name) {
            problems.push(format!(
                "{name} is declared GraphQL-only but no longer exists: remove it from \
                 GRAPHQL_ONLY_ENUMS"
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// A GraphQL input object converted into a contract type is a second
/// declaration of that type's fields: the type derives the input object
/// itself, behind the contract's `graphql` feature.
#[test]
fn no_graphql_input_converts_into_a_contract_type() {
    let mut problems = Vec::new();
    for path in files("crates/oxidgene-api/src/graphql", "rs") {
        let source = std::fs::read_to_string(&path).unwrap();
        let source = without_test_modules(&source);
        for (at, _) in source.match_indices("impl ") {
            let header = &source[at..source[at..].find('{').map_or(source.len(), |i| at + i)];
            let converts = header.starts_with("impl From<") || header.starts_with("impl TryFrom<");
            if converts && header.contains("for oxidgene_contract::") {
                problems.push(format!(
                    "{}:{}: {} — derive async_graphql::InputObject on the contract type instead",
                    relative(&path),
                    line_of(source, at),
                    header.trim()
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The fields of the struct `name` declares in `source`, each with whether
/// it is `#[graphql(flatten)]` or `#[graphql(skip)]`: the record itself, or a
/// field the schema does not show.
fn struct_fields(source: &str, name: &str) -> Vec<(String, bool)> {
    let header = format!("pub struct {name} {{");
    let Some(start) = source.find(&header) else {
        return Vec::new();
    };
    let body = &source[start + header.len()..];
    let body = &body[..body.find("\n}").unwrap_or(body.len())];
    let mut fields = Vec::new();
    let mut flatten = false;
    for line in body.lines().map(str::trim) {
        if line.starts_with("#[graphql(") && (line.contains("flatten") || line.contains("skip")) {
            flatten = true;
        } else if let Some(rest) = line.strip_prefix("pub ") {
            let field: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            fields.push((field, flatten));
            flatten = false;
        }
    }
    fields
}

/// An output object named after a core or contract record (`GqlPerson`
/// for `Person`) flattens that record and declares none of its fields: its
/// nested fields are resolvers. A copy of the record's fields would
/// drift from it, as the GraphQL types did before (docs/api.md, Contract
/// types).
#[test]
fn no_output_object_redeclares_a_record() {
    // Records are structs: an object shaping one of the core's enums (a
    // snapshot of one record type or another, a portrait that is a medium or
    // a crop) is a GraphQL view of its variants, not a copy of its fields.
    let mut records: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for dir in ["crates/oxidgene-core/src", "crates/oxidgene-contract/src"] {
        for path in files(dir, "rs") {
            let source = std::fs::read_to_string(&path).unwrap();
            let source = without_test_modules(&source);
            for (at, _) in source.match_indices("pub struct ") {
                let name: String = source[at + "pub struct ".len()..]
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                let fields = struct_fields(source, &name).into_iter().map(|(f, _)| f);
                records.entry(name).or_default().extend(fields);
            }
        }
    }
    let mut problems = Vec::new();
    for path in files("crates/oxidgene-api/src/graphql", "rs") {
        let source = std::fs::read_to_string(&path).unwrap();
        let source = without_test_modules(&source);
        for (line, name) in declarations(source) {
            let Some(record) = name.strip_prefix("Gql") else {
                continue;
            };
            let Some(record_fields) = records.get(record) else {
                continue;
            };
            // A field of its own the record does not have (the state a read
            // already knows, kept out of the schema) is no copy.
            let copies = struct_fields(source, &name)
                .iter()
                .any(|(field, flatten)| !flatten && record_fields.contains(field));
            if copies {
                problems.push(format!(
                    "{}:{line}: {name} declares fields of {record}: flatten the record \
                     (docs/api.md, Contract types)",
                    relative(&path)
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// GraphQL input objects with no contract twin: each carries something the
/// transport cannot send the way REST does. Every other input object of an
/// operation is the contract's type, derived behind the `graphql` feature.
const GRAPHQL_ONLY_INPUTS: &[(&str, &str)] = &[
    (
        "GeneanetDepositSizeInput",
        "a pair of the deposit sizes REST sends as a JSON object: GraphQL has no map",
    ),
    (
        "GeneanetPreviewInput",
        "a `.gw` file as base64, REST's preview body, with the deposit sizes as pairs",
    ),
    (
        "GeneanetSessionImportInput",
        "two files as base64, which REST takes as a multipart form",
    ),
    (
        "UploadAvatarInput",
        "an image as base64, which REST takes as a multipart upload",
    ),
    (
        "UploadMediaFileInput",
        "a file as base64, which REST takes as a multipart upload",
    ),
];

#[test]
fn graphql_declares_no_input_object_a_contract_type_could_be() {
    let allowed: BTreeSet<&str> = GRAPHQL_ONLY_INPUTS.iter().map(|(name, _)| *name).collect();
    let mut problems = Vec::new();
    let mut seen = BTreeSet::new();
    for path in files("crates/oxidgene-api/src/graphql", "rs") {
        let source = std::fs::read_to_string(&path).unwrap();
        let source = without_test_modules(&source);
        for (at, _) in source.match_indices("#[derive(") {
            let attribute = &source[at..source[at..].find(")]").map_or(source.len(), |i| at + i)];
            let derives_input =
                attribute
                    .trim_start_matches("#[derive(")
                    .split(',')
                    .any(|derive| {
                        matches!(derive.trim(), "InputObject" | "async_graphql::InputObject")
                    });
            if !derives_input {
                continue;
            }
            let after = &source[at..];
            let name: String = after
                .find("struct ")
                .map(|i| &after[i + "struct ".len()..])
                .unwrap_or_default()
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            seen.insert(name.clone());
            if !allowed.contains(name.as_str()) {
                problems.push(format!(
                    "{}:{}: {name} is an input object of GraphQL alone: derive \
                     async_graphql::InputObject on the contract type of the operation instead",
                    relative(&path),
                    line_of(source, at)
                ));
            }
        }
    }
    for name in allowed {
        if !seen.contains(name) {
            problems.push(format!(
                "{name} is declared GraphQL-only but no longer exists: remove it from \
                 GRAPHQL_ONLY_INPUTS"
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

// ── The payloads a surface returns ───────────────────────────────────

/// The text of the declaration that starts at `at`, up to the line before:
/// its documentation and attributes.
fn header(source: &str, at: usize) -> &str {
    let line = source[..at].rfind('\n').map_or(0, |i| i + 1);
    let from = source[..line].rfind("\n\n").map_or(0, |i| i + 2);
    &source[from..line]
}

/// Whether `header` derives `name`, by that name or by a path ending in it.
fn derives(header: &str, name: &str) -> bool {
    header.match_indices("derive(").any(|(at, _)| {
        let list = &header[at + "derive(".len()..];
        let list = &list[..list.find(')').unwrap_or(list.len())];
        list.split(',')
            .any(|derive| derive.trim().rsplit("::").next() == Some(name))
    })
}

/// The `(line, name)` of every struct or enum of `source` whose header derives
/// `derive`.
fn declared_deriving(source: &str, derive: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for keyword in ["struct ", "enum "] {
        for (at, _) in source.match_indices(keyword) {
            let line_start = source[..at].rfind('\n').map_or(0, |i| i + 1);
            let prefix = source[line_start..at].trim();
            if !(prefix.is_empty() || prefix == "pub" || prefix.starts_with("pub(")) {
                continue;
            }
            let name: String = source[at + keyword.len()..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() && derives(header(source, at), derive) {
                found.push((line_of(source, at), name));
            }
        }
    }
    found
}

/// What `declared` lists beyond `allowed`, and what `allowed` lists that is
/// no longer declared, as problems to report.
fn against_list(
    declared: &[(String, usize, String)],
    allowed: &[(&str, &str)],
    list: &str,
    advice: &str,
) -> Vec<String> {
    let mut problems = Vec::new();
    let names: BTreeSet<&str> = declared.iter().map(|(_, _, name)| name.as_str()).collect();
    for (path, line, name) in declared {
        if !allowed.iter().any(|(listed, _)| listed == name) {
            problems.push(format!("{path}:{line}: {name} {advice}"));
        }
    }
    for (listed, _) in allowed {
        if !names.contains(listed) {
            problems.push(format!("{listed} no longer exists: remove it from {list}"));
        }
    }
    problems
}

/// Response types the UI's client deserializes that are not yet the
/// contract's: each is still a copy of a shape the server declares, and
/// moves to `oxidgene-contract` with the family of its resource. The list
/// only shrinks. A shape of the client alone (a request body, a page's own
/// state) derives `Serialize` or nothing, and is not here.
const UI_RESPONSES_NOT_YET_MOVED: &[(&str, &str)] = &[
    ("AuthSession", "moves with the imports and exports family"),
    ("SessionUser", "moves with the imports and exports family"),
    ("LogoutAnswer", "moves with the page bundles family"),
    ("PersonDetail", "moves with the page bundles family"),
    ("TreeListItem", "moves with the page bundles family"),
    ("ViewerAccessRead", "moves with the page bundles family"),
    ("HeldSource", "moves with the media and galleries family"),
    (
        "WirePortraitImage",
        "moves with the media and galleries family",
    ),
    ("PedigreeEntry", "moves with the page bundles family"),
    ("RelationLabels", "moves with the page bundles family"),
    (
        "GalleryPdfPage",
        "moves with the media and galleries family",
    ),
    (
        "GallerySources",
        "moves with the media and galleries family",
    ),
    (
        "WireGalleryMedia",
        "moves with the media and galleries family",
    ),
    (
        "WireGalleryVignette",
        "moves with the media and galleries family",
    ),
    ("MediaWithLink", "moves with the media and galleries family"),
    (
        "MediaDeletionStatus",
        "moves with the media and galleries family",
    ),
    ("MediaListItem", "moves with the media and galleries family"),
    ("MediaTagFacet", "moves with the media and galleries family"),
    (
        "MediaKindFacet",
        "moves with the media and galleries family",
    ),
    (
        "MediaCategoryFacet",
        "moves with the media and galleries family",
    ),
    ("MediaFacets", "moves with the media and galleries family"),
    ("GwInspection", "moves with the imports and exports family"),
    (
        "IndexedArchive",
        "moves with the imports and exports family",
    ),
    ("ArchiveIndex", "moves with the imports and exports family"),
    (
        "GeneanetSession",
        "moves with the imports and exports family",
    ),
    (
        "GeneanetSessionContents",
        "moves with the imports and exports family",
    ),
    ("NeededMedia", "moves with the imports and exports family"),
    ("GeneanetPlan", "moves with the imports and exports family"),
    (
        "GeneanetPreview",
        "moves with the imports and exports family",
    ),
    (
        "ImportProgress",
        "moves with the imports and exports family",
    ),
    (
        "GeneanetImportResult",
        "moves with the imports and exports family",
    ),
    (
        "GeneanetIsolatedPerson",
        "moves with the imports and exports family",
    ),
    ("ImportResult", "moves with the imports and exports family"),
    (
        "FileImportJobStatus",
        "moves with the imports and exports family",
    ),
    (
        "ImportJobStarted",
        "moves with the imports and exports family",
    ),
    (
        "ExportDestination",
        "moves with the imports and exports family",
    ),
    (
        "DestinationReport",
        "moves with the imports and exports family",
    ),
    ("ExportLoss", "moves with the imports and exports family"),
    ("ExportLimit", "moves with the imports and exports family"),
    (
        "ExportJobStarted",
        "moves with the imports and exports family",
    ),
    (
        "ExportJobStatus",
        "moves with the imports and exports family",
    ),
    (
        "DownloadableExport",
        "moves with the imports and exports family",
    ),
    ("PersonDetailBundle", "moves with the page bundles family"),
    ("SourceHolding", "moves with the page bundles family"),
    ("SourceLink", "moves with the page bundles family"),
    ("CoupleDetailBundle", "moves with the page bundles family"),
    (
        "MediaViewerBundle",
        "moves with the media and galleries family",
    ),
    (
        "MediaViewerPerson",
        "moves with the media and galleries family",
    ),
    (
        "ProfileMediaTile",
        "moves with the media and galleries family",
    ),
    (
        "EventMediaTile",
        "moves with the media and galleries family",
    ),
    ("EventVignette", "moves with the media and galleries family"),
    ("TreeRecentPersons", "moves with the page bundles family"),
];

/// A type the UI's client deserializes is a type of `oxidgene-contract`: a
/// body it reads is the declaration the server writes, never a copy.
#[test]
fn the_ui_client_declares_no_response_of_its_own() {
    let mut declared = Vec::new();
    for path in files("crates/oxidgene-ui/src", "rs") {
        let relative = relative(&path);
        let in_client = relative.ends_with("src/api.rs") || relative.contains("src/api/");
        if !in_client {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        let source = without_test_modules(&source);
        for (line, name) in declared_deriving(source, "Deserialize") {
            declared.push((relative.clone(), line, name));
        }
    }
    let problems = against_list(
        &declared,
        UI_RESPONSES_NOT_YET_MOVED,
        "UI_RESPONSES_NOT_YET_MOVED",
        "is a response the client deserializes: declare it in oxidgene-contract and use it",
    );
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Response bodies of REST that are not yet the contract's, as the list
/// above. Each names the module that declares it.
const REST_RESPONSES_NOT_YET_MOVED: &[(&str, &str)] = &[
    ("PersonDetailResponse", "moves with the page bundles family"),
    ("HeldSource", "moves with the media and galleries family"),
    (
        "MediaLinkListRow",
        "moves with the media and galleries family",
    ),
    ("MediaWithLink", "moves with the media and galleries family"),
    (
        "FileImportStartedResponse",
        "moves with the imports and exports family",
    ),
    (
        "ExportJobStartedResponse",
        "moves with the imports and exports family",
    ),
    (
        "ProfileRebuildResponse",
        "moves with the page bundles family",
    ),
    ("ProfileDropResponse", "moves with the page bundles family"),
    (
        "InspectGenewebResponse",
        "moves with the imports and exports family",
    ),
    (
        "IndexedArchive",
        "moves with the imports and exports family",
    ),
    (
        "IndexArchivesResponse",
        "moves with the imports and exports family",
    ),
    (
        "GeneanetPreviewResponse",
        "moves with the imports and exports family",
    ),
    (
        "DecodeSessionResponse",
        "moves with the imports and exports family",
    ),
    (
        "ReadSessionResponse",
        "moves with the imports and exports family",
    ),
    ("NeededMedia", "moves with the imports and exports family"),
    (
        "GeneanetPlanResponse",
        "moves with the imports and exports family",
    ),
    (
        "ErrorBody",
        "REST's own error envelope: GraphQL reports errors through its own `errors` array",
    ),
    ("AcceptedInvitation", "moves with the page bundles family"),
];

/// A response body of REST is a type of `oxidgene-contract` (or of the core,
/// for a record): a handler returns the declaration GraphQL derives from and
/// the client reads, not a DTO of its own.
#[test]
fn rest_declares_no_response_body_of_its_own() {
    let mut declared = Vec::new();
    for path in files("crates/oxidgene-api/src/rest", "rs") {
        let source = std::fs::read_to_string(&path).unwrap();
        let source = without_test_modules(&source);
        for (line, name) in declared_deriving(source, "Serialize") {
            declared.push((relative(&path), line, name));
        }
    }
    let problems = against_list(
        &declared,
        REST_RESPONSES_NOT_YET_MOVED,
        "REST_RESPONSES_NOT_YET_MOVED",
        "is a response body of REST: declare it in oxidgene-contract and return it",
    );
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// GraphQL output objects that are not a record's wrapper and not yet a
/// contract type derived behind `graphql`. The list only shrinks.
const GRAPHQL_OBJECTS_NOT_YET_MOVED: &[(&str, &str)] = &[
    (
        "GqlNotificationEdge",
        "the edge of a connection, whose `cursor` and `node` are GraphQL's envelope",
    ),
    (
        "GqlNotificationConnection",
        "a connection, whose `edges` and `pageInfo` are GraphQL's envelope beside the unread count",
    ),
    ("GqlPersonWithDepth", "moves with the page bundles family"),
    (
        "GqlFamilySpouseDetail",
        "moves with the page bundles family",
    ),
    ("GqlFamilyChildDetail", "moves with the page bundles family"),
    (
        "GqlArchiveTarget",
        "GraphQL's flat view of `oxidgene_archives::ArchiveTarget`, a tagged union REST writes as it is",
    ),
    (
        "GqlRenumbering",
        "a member of `GqlArchiveTarget`'s view of the archives crate's union",
    ),
    (
        "GqlArchiveView",
        "a member of `GqlArchiveTarget`'s view of the archives crate's union",
    ),
    (
        "GqlArchiveImage",
        "a member of `GqlArchiveTarget`'s view of the archives crate's union",
    ),
    (
        "GqlMediaDownload",
        "moves with the media and galleries family",
    ),
    (
        "GqlMediaWithLink",
        "moves with the media and galleries family",
    ),
    (
        "GqlTreeMediaLink",
        "moves with the media and galleries family",
    ),
    ("GqlMediaEdge", "moves with the media and galleries family"),
    (
        "GqlMediaConnection",
        "moves with the media and galleries family",
    ),
    (
        "GqlMediaTagFacet",
        "moves with the media and galleries family",
    ),
    (
        "GqlMediaKindFacet",
        "moves with the media and galleries family",
    ),
    (
        "GqlMediaCategoryFacet",
        "moves with the media and galleries family",
    ),
    (
        "GqlMediaFacets",
        "moves with the media and galleries family",
    ),
    (
        "GqlImportResult",
        "moves with the imports and exports family",
    ),
    (
        "GqlDestinationReport",
        "moves with the imports and exports family",
    ),
    ("GqlExportLoss", "moves with the imports and exports family"),
    (
        "GqlExportLimit",
        "moves with the imports and exports family",
    ),
    (
        "GqlBackgroundJobStarted",
        "moves with the imports and exports family",
    ),
    (
        "GqlExportJobStatus",
        "moves with the imports and exports family",
    ),
    (
        "GqlDownloadableExport",
        "moves with the imports and exports family",
    ),
    (
        "GqlImportJobStatus",
        "moves with the imports and exports family",
    ),
    (
        "GqlGeneanetInspection",
        "moves with the imports and exports family",
    ),
    (
        "GqlGeneanetPreview",
        "moves with the imports and exports family",
    ),
    (
        "GqlGeneanetNeededMedia",
        "moves with the imports and exports family",
    ),
    (
        "GqlGeneanetDepositSize",
        "a pair of the deposit sizes REST sends as a JSON object: GraphQL has no map",
    ),
    (
        "GqlGeneanetSessionContents",
        "moves with the imports and exports family",
    ),
    (
        "GqlGeneanetImportResult",
        "moves with the imports and exports family",
    ),
    (
        "GqlGeneanetIsolatedPerson",
        "moves with the imports and exports family",
    ),
    ("GqlTreeRecentPersons", "moves with the page bundles family"),
    ("GqlPortrait", "moves with the media and galleries family"),
    (
        "GqlPortraitImage",
        "moves with the media and galleries family",
    ),
    (
        "GqlGalleryBundle",
        "moves with the media and galleries family",
    ),
    (
        "GqlGalleryMedia",
        "moves with the media and galleries family",
    ),
    (
        "GqlGalleryPdfPage",
        "moves with the media and galleries family",
    ),
    (
        "GqlGalleryVignette",
        "moves with the media and galleries family",
    ),
    (
        "GqlPersonDetailBundle",
        "moves with the page bundles family",
    ),
    (
        "GqlCoupleDetailBundle",
        "moves with the page bundles family",
    ),
    (
        "GqlMediaViewerBundle",
        "moves with the media and galleries family",
    ),
    (
        "GqlMediaViewerPerson",
        "moves with the media and galleries family",
    ),
    ("GqlRelationLabels", "moves with the page bundles family"),
    ("GqlSourceHolding", "moves with the page bundles family"),
    ("GqlSourceLink", "moves with the page bundles family"),
    (
        "GqlEventMediaTile",
        "moves with the media and galleries family",
    ),
    (
        "GqlEventVignette",
        "moves with the media and galleries family",
    ),
    (
        "GqlProfileMediaTile",
        "moves with the media and galleries family",
    ),
    (
        "GqlProfileRebuildResult",
        "moves with the page bundles family",
    ),
    ("GqlPedigreeEntry", "moves with the page bundles family"),
];

/// A GraphQL output object of `oxidgene-api` is either a wrapper — it flattens
/// the contract or core record it shows and adds resolvers, whatever it
/// skips — or the connection envelope of one, which a macro declares; it is
/// never a field-by-field copy of a payload (docs/api.md, Contract types).
#[test]
fn graphql_objects_are_wrappers_not_copies() {
    let mut declared = Vec::new();
    for path in files("crates/oxidgene-api/src/graphql", "rs") {
        let source = std::fs::read_to_string(&path).unwrap();
        let source = without_test_modules(&source);
        for (line, name) in declared_deriving(source, "SimpleObject") {
            if !name.starts_with("Gql") {
                continue;
            }
            // A wrapper's fields all say they are the record or are not shown.
            let shown_of_its_own = struct_fields(source, &name)
                .iter()
                .any(|(_, flatten_or_skip)| !flatten_or_skip);
            if shown_of_its_own {
                declared.push((relative(&path), line, name));
            }
        }
    }
    let problems = against_list(
        &declared,
        GRAPHQL_OBJECTS_NOT_YET_MOVED,
        "GRAPHQL_OBJECTS_NOT_YET_MOVED",
        "is an output object with fields of its own: derive the contract type instead, \
         or flatten it into a wrapper",
    );
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_scanner_sees_declarations() {
    let source = "pub struct A {}\npub(crate) enum B {}\n    struct C;\nlet structure = 1;\n";
    let names: Vec<String> = declarations(source).into_iter().map(|(_, n)| n).collect();
    assert_eq!(names, ["A", "C", "B"]);
}
