//! The declared messages pinned to the plugin's `.proto` files
//! (docs/geneanet-sync.md §3): every field of every message declared in
//! `src/sync/proto/` has the number, the label and the type the plugin's
//! `.proto` gives it, and every declared enum has exactly the `.proto`'s
//! values. The declarations are read from their source text, the contract
//! from the `.proto` files themselves.
//!
//! Opt-in: the plugin's repository declares no licence, so its files are
//! not copied into OxidGene's. The developer clones it
//! (`git clone -b gnt https://github.com/geneanet/geneweb-plugin-api`) and
//! runs `just geneanet-proto-pin <clone>`, which points
//! `OXIDGENE_GNT_PROTO_DIR` at its `src/assets/`. The declarations were
//! pinned against the `gnt` branch at commit `8d59ec03` (2026-11-19). The
//! default suite proves the declared field numbers with hand-written wire
//! expectations instead (`sync_wire`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use oxidgene_geneanet::sync::history::EditKind;

const WRITE_RS: &str = include_str!("../src/sync/proto/write.rs");
const READ_RS: &str = include_str!("../src/sync/proto/read.rs");

/// Why the pin is ignored by default, for every test of this file.
const NEEDS_CLONE: &str = "a clone of the plugin's gnt branch";

/// A `.proto` file of the directory `OXIDGENE_GNT_PROTO_DIR` names.
fn proto(file: &str) -> String {
    let dir = std::env::var_os("OXIDGENE_GNT_PROTO_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("OXIDGENE_GNT_PROTO_DIR must name {NEEDS_CLONE}'s src/assets"));
    let path = dir.join(file);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A field: its name, number, label and type.
#[derive(Debug, PartialEq, Eq, Clone)]
struct Field {
    number: u32,
    label: String,
    kind: String,
}

/// The messages and enums of one file.
#[derive(Debug, Default)]
struct Declarations {
    messages: BTreeMap<String, BTreeMap<String, Field>>,
    enums: BTreeMap<String, BTreeMap<String, i32>>,
}

/// `SCREAMING_CASE` in camel case, as the Rust enums name their variants.
fn camel(name: &str) -> String {
    name.split('_')
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_ascii_uppercase().to_string() + &chars.as_str().to_ascii_lowercase()
            })
        })
        .collect()
}

/// Reads the messages and enums of a `.proto` file (proto2, one statement a
/// line, as the plugin writes them).
fn parse_proto(text: &str) -> Declarations {
    let mut out = Declarations::default();
    let mut current: Option<(bool, String)> = None;
    for line in text.lines() {
        let line = line.split("//").next().unwrap_or("").trim();
        if let Some(rest) = line.strip_prefix("message ") {
            let name = rest.trim_end_matches('{').trim().to_owned();
            out.messages.entry(name.clone()).or_default();
            current = Some((true, name));
        } else if let Some(rest) = line.strip_prefix("enum ") {
            let name = rest.trim_end_matches('{').trim().to_owned();
            out.enums.entry(name.clone()).or_default();
            current = Some((false, name));
        } else if line.starts_with('}') {
            current = None;
        } else if let Some((is_message, name)) = &current {
            let statement = line.trim_end_matches(';');
            let Some((left, right)) = statement.split_once('=') else {
                continue;
            };
            let number = right.split('[').next().unwrap_or("").trim();
            if *is_message {
                let words: Vec<&str> = left.split_whitespace().collect();
                let (label, kind, field) = match words[..] {
                    [label, kind, field] => (label, kind, field),
                    // A member of a `oneof`, which carries no label.
                    [kind, field] => ("oneof", kind, field),
                    _ => panic!("unexpected field line in {name}: {line}"),
                };
                out.messages.get_mut(name).unwrap().insert(
                    field.to_owned(),
                    Field {
                        number: number.parse().unwrap(),
                        label: label.to_owned(),
                        kind: kind.to_owned(),
                    },
                );
            } else {
                out.enums
                    .get_mut(name)
                    .unwrap()
                    .insert(camel(left.trim()), number.parse().unwrap());
            }
        }
    }
    out
}

/// The source with every `#[prost(…)]` attribute rustfmt broke over several
/// lines put back on one.
fn one_line_attributes(text: &str) -> String {
    let mut out = String::new();
    let mut open: Option<Vec<&str>> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        match &mut open {
            None if trimmed == "#[prost(" => open = Some(Vec::new()),
            None => {
                out.push_str(line);
                out.push('\n');
            }
            Some(parts) if trimmed.starts_with(")]") => {
                out.push_str(&format!("#[prost({})]\n", parts.join(" ")));
                open = None;
            }
            Some(parts) => parts.push(trimmed),
        }
    }
    out
}

/// The text between the double quotes after `key = ` in an attribute.
fn quoted<'a>(attribute: &'a str, key: &str) -> Option<&'a str> {
    let start = attribute.find(&format!("{key} = \""))? + key.len() + 4;
    let end = attribute[start..].find('"')? + start;
    Some(&attribute[start..end])
}

/// The innermost type name of a Rust field type: `Option<Dmy>` is `Dmy`.
fn innermost(rust_type: &str) -> String {
    rust_type
        .trim_end_matches(',')
        .rsplit('<')
        .next()
        .unwrap_or("")
        .trim_end_matches('>')
        .to_owned()
}

/// Reads the `prost` declarations of a source file.
fn parse_rust(text: &str) -> Declarations {
    let mut out = Declarations::default();
    let mut current: Option<(bool, String)> = None;
    let mut attribute: Option<String> = None;
    for line in one_line_attributes(text).lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("pub struct ") {
            let name = rest.trim_end_matches('{').trim().to_owned();
            out.messages.entry(name.clone()).or_default();
            current = Some((true, name));
        } else if let Some(rest) = line.strip_prefix("pub enum ") {
            let name = rest.trim_end_matches('{').trim().to_owned();
            out.enums.entry(name.clone()).or_default();
            current = Some((false, name));
        } else if line.starts_with('}') {
            current = None;
        } else if let Some(rest) = line.strip_prefix("#[prost(") {
            attribute = Some(rest.trim_end_matches(")]").to_owned());
        } else if let Some((is_message, name)) = &current {
            if *is_message {
                let Some(rest) = line.strip_prefix("pub ") else {
                    continue;
                };
                let attribute = attribute.take().expect("a field carries a prost attribute");
                let (field, rust_type) = rest.split_once(':').unwrap();
                let parts: Vec<&str> = attribute.split(", ").collect();
                let kind = if let Some(enumeration) = quoted(&attribute, "enumeration") {
                    enumeration.to_owned()
                } else if parts[0] == "message" {
                    innermost(rust_type.trim())
                } else {
                    parts[0].to_owned()
                };
                out.messages.get_mut(name).unwrap().insert(
                    field.trim().to_owned(),
                    Field {
                        number: quoted(&attribute, "tag").unwrap().parse().unwrap(),
                        label: parts[1].to_owned(),
                        kind,
                    },
                );
            } else if let Some((variant, value)) = line.trim_end_matches(',').split_once(" = ") {
                out.enums
                    .get_mut(name)
                    .unwrap()
                    .insert(variant.to_owned(), value.parse().unwrap());
            }
        }
    }
    out
}

fn assert_pinned(rust: &str, proto: &str, file: &str) {
    let declared = parse_rust(rust);
    let contract = parse_proto(proto);
    assert!(
        !declared.messages.is_empty(),
        "no message read from the declarations"
    );
    for (message, fields) in &declared.messages {
        let expected = contract
            .messages
            .get(message)
            .unwrap_or_else(|| panic!("{file} has no message {message}"));
        assert!(!fields.is_empty(), "{message} declares no field");
        for (name, field) in fields {
            let wanted = expected
                .get(name)
                .unwrap_or_else(|| panic!("{file}: {message} has no field {name}"));
            assert_eq!(field, wanted, "{file}: {message}.{name}");
        }
    }
    for (name, values) in &declared.enums {
        let expected = contract
            .enums
            .get(name)
            .unwrap_or_else(|| panic!("{file} has no enum {name}"));
        assert_eq!(values, expected, "{file}: enum {name}");
    }
}

#[test]
#[ignore = "needs a clone of the plugin's gnt branch: run by `just geneanet-proto-pin`"]
fn the_write_messages_match_api_saisie_write_proto() {
    assert_pinned(
        WRITE_RS,
        &proto("api_saisie_write.proto"),
        "api_saisie_write.proto",
    );
}

#[test]
#[ignore = "needs a clone of the plugin's gnt branch: run by `just geneanet-proto-pin`"]
fn the_read_messages_match_api_saisie_read_proto() {
    assert_pinned(
        READ_RS,
        &proto("api_saisie_read.proto"),
        "api_saisie_read.proto",
    );
}

#[test]
#[ignore = "needs a clone of the plugin's gnt branch: run by `just geneanet-proto-pin`"]
fn the_edit_history_kinds_match_modification_type() {
    let contract = parse_proto(&proto("api.proto"));
    let expected = &contract.enums["ModificationType"];
    let declared: BTreeMap<String, i32> = EditKind::KNOWN
        .iter()
        .map(|(number, kind)| (format!("{kind:?}"), i32::try_from(*number).unwrap()))
        .collect();
    assert_eq!(&declared, expected);
}

#[test]
#[ignore = "needs a clone of the plugin's gnt branch: run by `just geneanet-proto-pin`"]
fn the_pin_sees_a_drift() {
    // The check must not pass vacuously: a renumbered field fails it.
    let drifted = WRITE_RS.replace(
        "#[prost(int32, required, tag = \"3\")]\n    pub index: i32,\n    #[prost(enumeration = \"Sex\", required, tag = \"4\")]",
        "#[prost(int32, required, tag = \"30\")]\n    pub index: i32,\n    #[prost(enumeration = \"Sex\", required, tag = \"4\")]",
    );
    assert_ne!(drifted, WRITE_RS, "the drift was not applied");
    let contract = proto("api_saisie_write.proto");
    let outcome = std::panic::catch_unwind(|| {
        assert_pinned(&drifted, &contract, "api_saisie_write.proto");
    });
    assert!(outcome.is_err());
}
