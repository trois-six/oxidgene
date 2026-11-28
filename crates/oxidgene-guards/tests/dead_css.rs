//! Dead CSS: every class a stylesheet styles is produced by the markup, and
//! every custom property a stylesheet reads is defined somewhere.
//!
//! Drift it prevents: rules left behind when a component is removed or
//! renamed (AGENTS.md: remove obsolete CSS with the UI), and a
//! `var(--name)` that resolves to nothing — a colour or size silently
//! dropped, typically after a theme token was renamed.
//!
//! The stylesheets are the files of `crates/oxidgene-ui/styles/`. A class
//! counts as produced when it appears as a token of a string literal of the
//! crate's code (an `rsx!` class string, a `format!`, a browser script's
//! string), or when a format string builds its family: `"tools-severity-{}"`
//! covers every `tools-severity-<word>`. An identifier, a comment, a class
//! used only in a style file or one that is only the middle of another class's
//! name produces nothing. A custom property counts as defined when a
//! stylesheet or an inline style declares `--name:`, or a theme of
//! `assets/themes/` carries it as a colour.
//!
//! Fixing a failure: delete the rule, or the class from its selector list;
//! rename the `var()` to the token that exists. A family built some other
//! way goes in `DYNAMIC_FAMILIES` with where it is built.

use std::collections::BTreeSet;

use oxidgene_guards::{StyleFile, files, read, style_files, uncommented, without_test_modules};

/// Class prefixes the code builds without a `prefix-{…}` literal.
const DYNAMIC_FAMILIES: &[&str] = &[];

/// The text of the string literals of Rust source: comments, identifiers and
/// everything else the code is made of left out. A class name is only ever
/// written in a literal.
fn rust_string_literals(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let next = chars.get(i + 1);
        i = match chars[i] {
            '/' if next == Some(&'/') => skip_line_comment(&chars, i),
            '/' if next == Some(&'*') => skip_block_comment(&chars, i),
            'r' if matches!(next, Some('"' | '#'))
                && (i == 0 || !is_word(chars[i - 1]) || chars[i - 1] == 'b') =>
            {
                raw_string(&chars, i, &mut out)
            }
            '"' => string(&chars, i, &mut out),
            '\'' => skip_character(&chars, i),
            _ => i + 1,
        };
    }
    out
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The offset of the line's end.
fn skip_line_comment(chars: &[char], from: usize) -> usize {
    chars[from..]
        .iter()
        .position(|c| *c == '\n')
        .map_or(chars.len(), |end| from + end)
}

/// The offset after the (nested) block comment opening at `from`.
fn skip_block_comment(chars: &[char], from: usize) -> usize {
    let mut depth = 0;
    let mut i = from;
    while i < chars.len() {
        match (chars[i], chars.get(i + 1)) {
            ('/', Some('*')) => {
                depth += 1;
                i += 2;
            }
            ('*', Some('/')) => {
                depth -= 1;
                i += 2;
                if depth == 0 {
                    break;
                }
            }
            _ => i += 1,
        }
    }
    i
}

/// Appends the raw string opening at `from` (`r"…"`, `r#"…"#`) and returns the
/// offset after it; what is not one is skipped as a letter.
fn raw_string(chars: &[char], from: usize, out: &mut String) -> usize {
    let hashes = chars[from + 1..].iter().take_while(|c| **c == '#').count();
    if chars.get(from + 1 + hashes) != Some(&'"') {
        return from + 1;
    }
    let close: Vec<char> = std::iter::once('"')
        .chain(std::iter::repeat_n('#', hashes))
        .collect();
    let start = from + hashes + 2;
    let end = (start..chars.len())
        .find(|at| chars[*at..].starts_with(&close))
        .unwrap_or(chars.len());
    out.extend(&chars[start..end]);
    out.push('\n');
    end + close.len()
}

/// Appends the string opening at `from` and returns the offset after it.
fn string(chars: &[char], from: usize, out: &mut String) -> usize {
    let mut i = from + 1;
    while i < chars.len() && chars[i] != '"' {
        if chars[i] == '\\' {
            // A line continuation (`\` and a newline) or an escape.
            i += 1;
        } else {
            out.push(chars[i]);
        }
        i += 1;
    }
    out.push('\n');
    i + 1
}

/// The offset after the character literal, which may hold a quote, or after
/// the lifetime's tick: neither holds a class.
fn skip_character(chars: &[char], from: usize) -> usize {
    if chars.get(from + 1) == Some(&'\\') {
        chars[from + 2..]
            .iter()
            .position(|c| *c == '\'')
            .map_or(chars.len(), |end| from + 3 + end)
    } else if chars.get(from + 2) == Some(&'\'') {
        from + 3
    } else {
        from + 1
    }
}

/// The style files, and the string literals of the crate's code.
fn sheets_and_code() -> (Vec<StyleFile>, String) {
    let mut code = String::new();
    for path in files("crates/oxidgene-ui/src", "rs") {
        let source = std::fs::read_to_string(&path).unwrap();
        code.push_str(&rust_string_literals(without_test_modules(&source)));
    }
    // The browser scripts, without their comment lines.
    for path in files("crates/oxidgene-ui/src", "js") {
        for line in std::fs::read_to_string(path).unwrap().lines() {
            if !line.trim_start().starts_with("//") {
                code.push_str(line);
                code.push('\n');
            }
        }
    }
    (style_files(), code)
}

/// The class names a stylesheet's selectors name.
fn styled_classes(css: &str) -> BTreeSet<String> {
    let css = uncommented(css);
    let mut classes = BTreeSet::new();
    // Selectors are what precedes a `{` since the last `}`, `{` or `;`.
    for block in css.split('{') {
        let selector = block.rsplit(['}', ';']).next().unwrap_or_default();
        if selector.trim_start().starts_with('@') {
            continue;
        }
        let bytes: Vec<char> = selector.chars().collect();
        for (i, c) in bytes.iter().enumerate() {
            let starts_class = *c == '.'
                && bytes
                    .get(i + 1)
                    .is_some_and(|n| n.is_ascii_alphabetic() || *n == '_' || *n == '-')
                && !bytes
                    .get(i.wrapping_sub(1))
                    .is_some_and(char::is_ascii_digit);
            if starts_class {
                let name: String = bytes[i + 1..]
                    .iter()
                    .take_while(|n| n.is_ascii_alphanumeric() || **n == '-' || **n == '_')
                    .collect();
                classes.insert(name);
            }
        }
    }
    classes
}

fn tokens(code: &str) -> BTreeSet<&str> {
    code.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .filter(|t| !t.is_empty())
        .collect()
}

/// `prefix-` of every `"…prefix-{…"` the code formats.
fn built_families(code: &str) -> BTreeSet<String> {
    let mut families: BTreeSet<String> = DYNAMIC_FAMILIES.iter().map(|f| f.to_string()).collect();
    for (at, _) in code.match_indices("-{") {
        let start = code[..at]
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .map_or(0, |i| i + 1);
        let prefix = &code[start..=at];
        if prefix.len() > 2 && prefix.starts_with(|c: char| c.is_ascii_alphabetic()) {
            families.insert(prefix.to_string());
        }
    }
    families
}

#[test]
fn every_styled_class_is_produced() {
    let (sheets, code) = sheets_and_code();
    assert!(sheets.len() >= 5, "the style files were not found");
    let produced = tokens(&code);
    let families = built_families(&code);
    let mut dead = Vec::new();
    for sheet in &sheets {
        for class in styled_classes(&sheet.css) {
            let used = produced.contains(class.as_str())
                || families
                    .iter()
                    .any(|family| class.starts_with(family.as_str()));
            if !used {
                dead.push(format!("{}: .{class}", sheet.place));
            }
        }
    }
    assert!(
        dead.is_empty(),
        "classes no markup produces:\n{}",
        dead.join("\n")
    );
}

#[test]
fn every_custom_property_read_is_defined() {
    let (sheets, code) = sheets_and_code();
    let mut text = code.clone();
    for sheet in &sheets {
        text.push_str(&sheet.css);
    }
    let mut defined = BTreeSet::new();
    for (at, _) in text.match_indices("--") {
        let name: String = text[at + 2..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if !name.is_empty() && text[at + 2 + name.len()..].trim_start().starts_with(':') {
            defined.insert(name);
        }
    }
    for path in files("assets/themes", "json") {
        let theme = std::fs::read_to_string(path).unwrap();
        let colors = theme.split("\"colors\"").nth(1).unwrap_or_default();
        let colors = &colors[..colors.find('}').unwrap_or(colors.len())];
        for key in colors.split('"').skip(1).step_by(4) {
            defined.insert(key.to_string());
        }
    }
    // The style tokens (typefaces, radii, shadows, density) every theme
    // emits from `ThemeStyle::TOKENS`.
    let theme_reader = read("crates/oxidgene-ui/src/theme.rs");
    let style = theme_reader
        .split("pub const TOKENS: [&'static str;")
        .nth(1)
        .expect("ThemeStyle::TOKENS in theme.rs");
    let style = &style[..style.find("];").expect("the end of ThemeStyle::TOKENS")];
    for token in style.split('"').skip(1).step_by(2) {
        defined.insert(token.to_string());
    }
    let mut undefined = BTreeSet::new();
    for (at, _) in text.match_indices("var(--") {
        let name: String = text[at + 6..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        // `var(--{token})` is built from the theme's own keys.
        if !name.is_empty() && !defined.contains(&name) {
            undefined.insert(name);
        }
    }
    assert!(
        undefined.is_empty(),
        "custom properties read but never defined: {undefined:?}"
    );
    // The theme reader still emits the colours as properties.
    assert!(read("crates/oxidgene-ui/src/theme.rs").contains("out.push_str(\"    --\");"));
}

#[test]
fn selectors_are_read() {
    let classes =
        styled_classes(".a .b-c:hover, div.d > .e_f { x: 1.5em; } @media (x) { .g { } } /* .h */");
    assert_eq!(
        classes.into_iter().collect::<Vec<_>>(),
        ["a", "b-c", "d", "e_f", "g"]
    );
}

#[test]
fn only_the_strings_of_the_code_produce_classes() {
    let code = rust_string_literals(
        "// .commented\nlet dead = 1;\nrsx! { div { class: \"live other-{x}\" } }\n\
         let q = '\"'; let r = r#\"raw \"one\" class\"#; fn f<'a>(x: &'a str) {}\n\
         /* .blocked */ let s = \"multi \\\n    line\";\n",
    );
    let words = tokens(&code);
    for class in ["live", "other-", "raw", "one", "class", "multi", "line"] {
        assert!(words.contains(class), "{class} in {code:?}");
    }
    for class in ["commented", "dead", "blocked", "let", "div"] {
        assert!(!words.contains(class), "{class} in {code:?}");
    }
}
