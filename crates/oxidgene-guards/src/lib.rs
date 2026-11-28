//! Repository guards: tests that read the workspace's sources, manifests and
//! specifications and fail when they drift from the rules of `AGENTS.md`.
//!
//! The tests are the modules of one test binary, `tests/integration.rs`, one
//! per rule; this library holds what they share. Nothing here is linked
//! into a product binary. Each guard's module documentation says what drift
//! it prevents and how to fix a failure; docs/development.md lists them
//! with their tier and CI job.

use std::path::{Path, PathBuf};

/// The repository root.
#[must_use]
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root exists")
}

/// A file of the repository, read whole.
///
/// # Panics
///
/// When the file cannot be read: a guard reading a file that moved must be
/// updated, not silently pass.
#[must_use]
pub fn read(relative: impl AsRef<Path>) -> String {
    let path = root().join(relative.as_ref());
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

/// The path of `path` relative to the repository root, for messages.
#[must_use]
pub fn relative(path: &Path) -> String {
    path.strip_prefix(root())
        .unwrap_or(path)
        .display()
        .to_string()
}

/// Every file under `dir` (relative to the root) with extension `ext`,
/// sorted, skipping build output and dependencies.
#[must_use]
pub fn files(dir: impl AsRef<Path>, ext: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    walk(&root().join(dir.as_ref()), ext, &mut found);
    found.sort();
    found
}

fn walk(dir: &Path, ext: &str, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            if !matches!(
                name.to_str(),
                Some("target" | "node_modules" | "fuzz" | ".git")
            ) {
                walk(&path, ext, found);
            }
        } else if path.extension().is_some_and(|e| e == ext) {
            found.push(path);
        }
    }
}

/// Every workspace member's directory, read from the root manifest.
#[must_use]
pub fn workspace_members() -> Vec<String> {
    let manifest = read("Cargo.toml");
    let start = manifest
        .find("members = [")
        .expect("the root manifest lists its members");
    let end = start + manifest[start..].find(']').expect("the list ends");
    manifest[start..end]
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

/// `source` without its `#[cfg(test)]` modules, so a guard about production
/// code does not trip on a test fixture. An inline test module is cut from
/// its attribute to the end of the file, where this codebase keeps them. An
/// out-of-line declaration (`#[cfg(test)] mod tests;`) holds no code of its
/// own and may sit anywhere, so the production code after it is kept.
#[must_use]
pub fn without_test_modules(source: &str) -> &str {
    let mut search = 0;
    while let Some(found) = source[search..].find("#[cfg(test)]") {
        let at = search + found;
        search = at + "#[cfg(test)]".len();
        let after = source[search..].trim_start();
        if after.starts_with("mod ") || after.starts_with("pub(crate) mod ") {
            let line = after.lines().next().unwrap_or_default();
            if !line.trim_end().ends_with(';') {
                return &source[..at];
            }
        }
    }
    source
}

/// The 1-based line number of byte `offset` in `source`.
#[must_use]
pub fn line_of(source: &str, offset: usize) -> usize {
    source[..offset].matches('\n').count() + 1
}

/// A recipe of the root `justfile`.
pub struct Recipe {
    pub name: String,
    /// The recipes it runs first, as its header lists them.
    pub dependencies: Vec<String>,
    /// Whether it has commands of its own.
    pub has_body: bool,
}

/// The recipes of the root `justfile`, in the order it declares them.
#[must_use]
pub fn just_recipe_graph() -> Vec<Recipe> {
    let justfile = read("justfile");
    let lines: Vec<&str> = justfile.lines().collect();
    lines
        .iter()
        .enumerate()
        .filter(|(_, line)| {
            line.chars().next().is_some_and(|c| c.is_ascii_lowercase()) && !line.contains(":=")
        })
        .filter_map(|(index, line)| {
            let (header, dependencies) = line.rsplit_once(':')?;
            Some(Recipe {
                name: header.split(' ').next()?.to_string(),
                dependencies: dependencies
                    .split_whitespace()
                    .map(str::to_string)
                    .collect(),
                has_body: lines
                    .get(index + 1)
                    .is_some_and(|next| next.starts_with([' ', '\t']) && !next.trim().is_empty()),
            })
        })
        .collect()
}

/// The recipe names of the root `justfile`.
#[must_use]
pub fn just_recipes() -> Vec<String> {
    just_recipe_graph()
        .into_iter()
        .map(|recipe| recipe.name)
        .collect()
}

/// One style file of `oxidgene-ui`.
#[derive(Debug, Clone)]
pub struct StyleFile {
    /// Its path relative to the repository root, for messages.
    pub place: String,
    /// Its text.
    pub css: String,
}

/// The style files of `crates/oxidgene-ui/styles/`, in cascade order: the
/// layer declaration, then each layer's directory in the declared order, the
/// files of its subdirectories before its own, each group sorted by path — the
/// order `build.rs` concatenates them in.
///
/// # Panics
///
/// When `layers.css` does not declare the layers, or a directory is not one
/// of them: the guards read the sheets as the build assembles them.
#[must_use]
pub fn style_files() -> Vec<StyleFile> {
    let directory = "crates/oxidgene-ui/styles";
    let layers = read(format!("{directory}/layers.css"));
    let order: Vec<String> = layers
        .trim()
        .strip_prefix("@layer ")
        .and_then(|rest| rest.strip_suffix(';'))
        .expect("styles/layers.css declares the layers")
        .split(',')
        .map(|layer| layer.trim().to_string())
        .collect();
    let mut sheets = vec![StyleFile {
        place: format!("{directory}/layers.css"),
        css: layers,
    }];
    for layer in &order {
        let layer_dir = root().join(directory).join(layer);
        let (direct, nested): (Vec<_>, Vec<_>) = files(format!("{directory}/{layer}"), "css")
            .into_iter()
            .partition(|path| path.parent() == Some(layer_dir.as_path()));
        for path in nested.into_iter().chain(direct) {
            sheets.push(StyleFile {
                place: relative(&path),
                css: std::fs::read_to_string(&path).expect("a style file"),
            });
        }
    }
    assert_eq!(
        files(directory, "css").len(),
        sheets.len(),
        "a style file outside the declared layers ({order:?})"
    );
    sheets
}

/// The CSS without comments.
#[must_use]
pub fn uncommented(css: &str) -> String {
    let mut out = String::new();
    let mut rest = css;
    while let Some(open) = rest.find("/*") {
        out.push_str(&rest[..open]);
        rest = rest[open..]
            .find("*/")
            .map_or("", |close| &rest[open + close + 2..]);
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_modules_are_cut_at_their_attribute() {
        let source =
            "fn a() {}\n#[cfg(test)]\nfn helper() {}\n#[cfg(test)]\nmod tests { fn b() {} }\n";
        assert_eq!(
            without_test_modules(source),
            "fn a() {}\n#[cfg(test)]\nfn helper() {}\n"
        );
    }

    #[test]
    fn an_out_of_line_test_module_keeps_the_code_after_it() {
        let source = "#[cfg(test)]\nmod place_tests;\nfn a() {}\n#[cfg(test)]\nmod tests {}\n";
        assert_eq!(
            without_test_modules(source),
            "#[cfg(test)]\nmod place_tests;\nfn a() {}\n"
        );
    }

    #[test]
    fn the_justfile_recipes_are_read() {
        let recipes = just_recipes();
        assert!(recipes.contains(&"check".to_string()));
        assert!(recipes.contains(&"e2e".to_string()));
        assert!(!recipes.iter().any(|r| r.starts_with("e2e_")));
    }

    #[test]
    fn the_justfile_dependencies_are_read() {
        let graph = just_recipe_graph();
        let recipe = |name: &str| {
            graph
                .iter()
                .find(|recipe| recipe.name == name)
                .unwrap_or_else(|| panic!("no recipe {name}"))
        };
        assert_eq!(
            recipe("test").dependencies,
            ["test-unit", "test-functional"]
        );
        assert!(!recipe("test").has_body);
        assert!(recipe("test-unit").has_body);
        assert!(recipe("test-unit").dependencies.is_empty());
        assert!(
            recipe("e2e").dependencies.is_empty(),
            "parameters are not dependencies"
        );
    }
}
