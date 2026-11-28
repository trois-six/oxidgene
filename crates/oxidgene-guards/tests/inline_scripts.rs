//! Browser JavaScript: logic lives in a `.js` file with a Node.js test, not
//! in a Rust string.
//!
//! Drift it prevents: a script written inside a `document::eval` string is
//! never run by a test, since only a browser can run it, and it grows by
//! accretion into the page's least checked code. Branches, loops, timers and
//! listeners belong in a file beside their component, run through
//! `crate::browser` (`Module` or `script`) and covered by
//! `crates/oxidgene-ui/tests/*.test.mjs` (`just ui-js`).
//!
//! The rule: in the interface's sources, a `document::eval` argument is one
//! of
//!
//! - a literal of at most [`LIMIT`] characters, or a `format!` of one, with no
//!   control flow (`if (`, `for (`, `while (`, `=>`, `function`, `try {`),
//!   timer, listener or `await`: a one-line question to the page;
//! - an `include_str!` of a script file.
//!
//! `browser.rs` is the one place that builds a script from other text.
//! Every script file under the interface's sources and the desktop's must
//! also be named by a test under its `tests/` directory.
//!
//! Fixing a failure: move the script to a `.js` file beside its component,
//! pass its values as JSON through `crate::browser::Module::call` or
//! `crate::browser::script`, and test it with a hand-made fake of `window`
//! and `document` (see `crates/oxidgene-ui/tests/page.test.mjs`). Never raise
//! the limit to fit a script.

use oxidgene_guards::{files, line_of, read, relative, without_test_modules};

/// The most characters of literal an inline `document::eval` may hold.
const LIMIT: usize = 80;

/// What a one-line question never needs.
const CONTROL: &[&str] = &[
    "if (",
    "if(",
    "for (",
    "for(",
    "while (",
    "while(",
    "=>",
    "function",
    "try {",
    "try{",
    "setTimeout",
    "setInterval",
    "addEventListener",
    "await ",
];

/// The calls of the interface's, whichever way they are written.
const CALLS: &[&str] = &["document::eval(", "dioxus::document::eval("];

/// The argument of the call opening at `open` (the byte after its
/// parenthesis): its literals' text, and the code between them.
fn argument(source: &str, open: usize) -> (String, String) {
    let bytes = source.as_bytes();
    let (mut literals, mut code) = (String::new(), String::new());
    let (mut depth, mut at) = (1_usize, open);
    while at < bytes.len() {
        match bytes[at] {
            b'"' => {
                let end = string_end(source, at);
                literals.push_str(&source[at + 1..end - 1]);
                at = end;
                continue;
            }
            b'r' if raw_open(source, at).is_some() => {
                let hashes = raw_open(source, at).unwrap_or_default();
                let body = at + 2 + hashes;
                let closing = format!("\"{}", "#".repeat(hashes));
                let end = source[body..]
                    .find(&closing)
                    .map_or(source.len(), |found| body + found);
                literals.push_str(&source[body..end]);
                at = end + closing.len();
                continue;
            }
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            byte => code.push(char::from(byte)),
        }
        at += 1;
    }
    (literals, code)
}

/// The number of `#` of a raw string opening at `at` (`r"`, `r#"`…), when
/// one opens there and the `r` does not end an identifier.
fn raw_open(source: &str, at: usize) -> Option<usize> {
    let before = source[..at].chars().next_back();
    if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    let rest = &source[at + 1..];
    let hashes = rest.bytes().take_while(|byte| *byte == b'#').count();
    rest[hashes..].starts_with('"').then_some(hashes)
}

/// The byte after the closing quote of the string opening at `open`.
fn string_end(source: &str, open: usize) -> usize {
    let bytes = source.as_bytes();
    let mut at = open + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            b'"' => return at + 1,
            _ => at += 1,
        }
    }
    bytes.len()
}

/// Why the call whose argument is `literals` and `code` is not allowed.
fn refusal(literals: &str, code: &str) -> Option<String> {
    let code = code.split_whitespace().collect::<String>();
    let code = code.trim_start_matches('&');
    if code.starts_with("include_str!") {
        return None;
    }
    if !(code.is_empty() || code.starts_with("format!")) {
        return Some(format!(
            "its argument is built by code (`{code}`): use crate::browser"
        ));
    }
    let length = literals.chars().count();
    if length > LIMIT {
        return Some(format!("{length} characters of script, over {LIMIT}"));
    }
    CONTROL
        .iter()
        .find(|token| literals.contains(**token))
        .map(|token| format!("`{token}` in an inline script"))
}

/// The calls of `source` that break the rule, as `line: reason`.
fn offences(source: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for call in CALLS {
        for (at, _) in source.match_indices(call) {
            // `dioxus::document::eval(` also contains `document::eval(`.
            if *call == "document::eval(" && source[..at].ends_with("dioxus::") {
                continue;
            }
            let (literals, code) = argument(source, at + call.len());
            if let Some(reason) = refusal(&literals, &code) {
                found.push((line_of(source, at), reason));
            }
        }
    }
    found.sort();
    found
}

#[test]
fn no_logic_is_written_inside_a_rust_string() {
    let mut found = Vec::new();
    for path in files("crates/oxidgene-ui/src", "rs")
        .into_iter()
        .chain(files("apps", "rs"))
    {
        let file = relative(&path);
        // The one place a script is assembled from other text.
        if file == "crates/oxidgene-ui/src/browser.rs" {
            continue;
        }
        let source = read(&file);
        for (line, reason) in offences(without_test_modules(&source)) {
            found.push(format!("{file}:{line}: {reason}"));
        }
    }
    assert!(
        found.is_empty(),
        "inline scripts (see this guard's header for the fix):\n{}",
        found.join("\n")
    );
}

/// Every script file is named by a Node.js test of its crate.
#[test]
fn every_script_file_has_a_node_test() {
    let mut found = Vec::new();
    for (scripts, tests) in [
        ("crates/oxidgene-ui/src", "crates/oxidgene-ui/tests"),
        ("apps/oxidgene-desktop/src", "apps/oxidgene-desktop/tests"),
    ] {
        let covered: String = files(tests, "mjs")
            .iter()
            .map(|path| read(relative(path)))
            .collect();
        for path in files(scripts, "js") {
            let file = relative(&path);
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            if !covered.contains(name) {
                found.push(format!("{file}: no test of {tests} names {name}"));
            }
        }
    }
    assert!(
        found.is_empty(),
        "scripts without a Node.js test (see this guard's header for the fix):\n{}",
        found.join("\n")
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(source: &str) -> Vec<usize> {
        offences(source).into_iter().map(|(line, _)| line).collect()
    }

    #[test]
    fn a_one_line_question_passes() {
        assert!(lines(r#"document::eval("history.go(-1);");"#).is_empty());
        assert!(
            lines("let a = 1;\ndocument::eval(&format!(\"history.go({delta});\"));").is_empty()
        );
        assert!(lines(r#"let _ = dioxus::document::eval(include_str!("a.js"));"#).is_empty());
    }

    #[test]
    fn control_flow_and_length_are_refused() {
        assert_eq!(lines("\n\ndocument::eval(\"if (a) { b(); }\");"), [3]);
        assert_eq!(
            lines(r#"document::eval("x.addEventListener('a', f)");"#),
            [1]
        );
        assert_eq!(lines(r#"document::eval("a => 1");"#), [1]);
        let long = format!("document::eval(\"{}\");", "a".repeat(LIMIT + 1));
        assert_eq!(lines(&long), [1]);
        let exact = format!("document::eval(\"{}\");", "a".repeat(LIMIT));
        assert!(lines(&exact).is_empty());
    }

    #[test]
    fn raw_strings_and_escaped_quotes_are_read_whole() {
        assert_eq!(lines("document::eval(r#\"\n if (a) {} \n\"#);"), [1]);
        assert!(lines(r#"document::eval("a \") if (");"#).len() == 1);
        // The text after the call is not part of it.
        assert!(lines("document::eval(\"a()\"); let b = \"if (\";").is_empty());
    }

    #[test]
    fn a_script_built_elsewhere_is_refused() {
        assert_eq!(lines("document::eval(&script);"), [1]);
        assert_eq!(lines("document::eval(&focus_script(&id));"), [1]);
        assert_eq!(lines("document::eval(SCRIPT);"), [1]);
    }
}
