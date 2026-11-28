use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let assets = manifest.join("../../assets");
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());

    let documents = json_documents(&assets.join("i18n"));
    // Written for every target, so that a native test reads what the browser
    // build serves; only the browser build uses it, the others embed the
    // documents.
    web::write(&documents, &manifest, &output);
    stylesheet::write(&manifest, &output);
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("wasm32") {
        let locales: Vec<_> = documents
            .iter()
            .map(|file| embedded_locale(file, &output))
            .collect();
        write_list(&output.join("locales.rs"), &locales);
    }
    basemap_version(&assets.join("basemap/countries.json.br"));
}

/// The base map's version, `OXIDGENE_BASEMAP_VERSION`: the first 16
/// hexadecimal digits of the SHA-256 of the file the backend embeds and
/// versions its address by (docs/architecture.md §4.3). A frontend built
/// from another release than its backend's names another version, which the
/// backend redirects to its own.
fn basemap_version(file: &Path) {
    use sha2::{Digest as _, Sha256};
    println!("cargo:rerun-if-changed={}", file.display());
    let bytes = fs::read(file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
    let digest: String = Sha256::digest(&bytes)
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    println!("cargo:rustc-env=OXIDGENE_BASEMAP_VERSION={digest}");
}

/// Every `*.json` file of `directory`, sorted by name.
fn json_documents(directory: &Path) -> Vec<PathBuf> {
    println!("cargo:rerun-if-changed={}", directory.display());
    let mut files: Vec<_> = fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("{}: {error}", directory.display()))
        .map(|entry| entry.expect("asset directory entry").path())
        .filter(|file| {
            file.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect();
    files.sort();
    files
}

fn write_list(destination: &Path, items: &[String]) {
    fs::write(destination, format!("&[{}]", items.join(","))).expect("embedded asset list");
}

fn embedded_text(file: &Path) -> String {
    format!("include_str!({:?})", file.canonicalize().unwrap())
}

fn embedded_locale(file: &Path, output: &Path) -> String {
    #[cfg(feature = "compressed-locales")]
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("wasm32") {
        let compressed = output.join(format!(
            "{}.br",
            file.file_name().unwrap().to_string_lossy()
        ));
        compress_if_changed(file, &compressed);
        return format!("include_bytes!({:?}).as_slice()", compressed);
    }
    let _ = output;
    embedded_text(file)
}

/// Compresses `source` into `destination` unless `destination` already
/// holds it. Compared by content, not by modification time: a target
/// directory shared with another checkout may hold a newer compression of
/// another version of the file, which would otherwise ship that version's
/// translations.
#[cfg(feature = "compressed-locales")]
fn compress_if_changed(source: &Path, destination: &Path) {
    use std::io::Write;
    let json = fs::read(source).expect("locale JSON source");
    let current = fs::read(destination).ok().and_then(|compressed| {
        let mut json = Vec::new();
        brotli::BrotliDecompress(&mut compressed.as_slice(), &mut json).ok()?;
        Some(json)
    });
    if current.as_deref() == Some(json.as_slice()) {
        return;
    }
    let mut compressed = Vec::new();
    {
        let mut encoder = brotli::CompressorWriter::new(&mut compressed, 1 << 16, 11, 24);
        encoder.write_all(&json).expect("Brotli locale compression");
    }
    fs::write(destination, compressed).expect("compressed locale asset");
}

/// The browser build's locales (docs/architecture.md §7.1): not embedded but
/// served, one hashed file per language, so a reader downloads the language
/// they read and the year words only where the Tools page writes dates.
mod web {
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    /// Where the crate keeps what it bundles, as the `asset!` macro takes it:
    /// from the crate's own directory. Kept apart from the paths built on it
    /// so that the Docker image guard, which reads `assets/…` literals as
    /// directories of the repository's, finds none here.
    const BUNDLED: &str = "/assets";

    use serde_json::{Map, Value, json};

    /// Writes, for every locale document:
    ///
    /// - `assets/web/locale-{code}.json` under the crate, the document
    ///   without its year words and reading words (English's excepted), which `dx` bundles as
    ///   `/assets/locale-{code}-dxh{hash}.json` — a file under the crate
    ///   because the `asset!` macro takes no other;
    /// - `assets/web/dates-{code}.json`, its `dates` whole — the year words,
    ///   the days, the month names and the date templates the written-date
    ///   tool writes it in — bar its reading words;
    /// - `assets/web/lexicon.json`, the reading words and the month names of
    ///   every language, which the date reader of the Tools page understands
    ///   whatever the interface's language;
    ///
    /// and in `OUT_DIR`, `web_locales.rs`, the language list with the
    /// addresses of the first two, and `web_english.json`, the English
    /// document without those words (the fallback and the default, embedded).
    pub fn write(documents: &[PathBuf], manifest: &Path, output: &Path) {
        let directory = manifest.join("assets").join("web");
        fs::create_dir_all(&directory).expect("generated locale directory");
        let mut reading = Map::new();
        let mut months = Vec::new();
        let mut index = String::new();
        // `oxidgene.css` is the stylesheet, written by `stylesheet::write`.
        let mut kept = vec!["lexicon.json".to_owned(), "oxidgene.css".to_owned()];
        for file in documents {
            let text = fs::read_to_string(file).expect("locale document");
            let mut document: Value = serde_json::from_str(&text).expect("valid locale JSON");
            let code = document["code"].as_str().expect("locale code").to_owned();
            let dates = document["dates"].as_object_mut().expect("locale dates");
            // What the written-date tool writes this language's dates with.
            let mut written = dates.clone();
            written.insert("reading".into(), json!({}));
            dates.insert("years".into(), json!([]));
            for (word, piece) in dates
                .insert("reading".into(), json!({}))
                .and_then(|reading| reading.as_object().cloned())
                .expect("reading words")
            {
                reading.insert(word, piece);
            }
            months.push(dates["months"].clone());
            months.push(dates["months_with_day"].clone());
            let split = serde_json::to_string(&document).unwrap();
            write_if_changed(
                &directory.join(format!("dates-{code}.json")),
                &serde_json::to_string(&written).unwrap(),
            );
            kept.push(format!("dates-{code}.json"));
            // English is embedded: no file of it is served.
            let locale = if code == "en" {
                write_if_changed(&output.join("web_english.json"), &split);
                "String::new".to_owned()
            } else {
                write_if_changed(&directory.join(format!("locale-{code}.json")), &split);
                kept.push(format!("locale-{code}.json"));
                format!("|| asset!(\"{BUNDLED}/web/locale-{code}.json\").to_string()")
            };
            index.push_str(&format!(
                "Described {{ code: {code:?}, name: {:?}, flag: {:?}, reference: {:?}, \
                 locale: {locale}, \
                 dates: || asset!(\"{BUNDLED}/web/dates-{code}.json\").to_string() }},",
                document["name"].as_str().expect("locale name"),
                document["flag"].as_str().expect("locale flag"),
                document["reference_language"].as_str().unwrap_or("en"),
            ));
        }
        let lexicon = json!({ "reading": reading, "months": months });
        write_if_changed(&directory.join("lexicon.json"), &lexicon.to_string());
        // A language that left `assets/i18n/` leaves no stale file behind.
        for entry in fs::read_dir(&directory).expect("generated locale directory") {
            let entry = entry.expect("generated locale entry").path();
            let name = entry.file_name().unwrap().to_string_lossy().into_owned();
            if !kept.contains(&name) {
                let _ = fs::remove_file(&entry);
            }
        }
        fs::write(output.join("web_locales.rs"), format!("vec![{index}]"))
            .expect("web locale list");
        fs::write(
            output.join("web_lexicon.rs"),
            format!("asset!(\"{BUNDLED}/web/lexicon.json\").to_string()"),
        )
        .expect("web lexicon address");
    }

    /// Leaves `destination` alone when it already holds `content`, so that a
    /// build which changed nothing recompiles nothing.
    fn write_if_changed(destination: &Path, content: &str) {
        if fs::read_to_string(destination).is_ok_and(|current| current == content) {
            return;
        }
        fs::write(destination, content).expect("generated locale file");
    }
}

/// The application's stylesheet (docs/ui-common.md §1): the files of
/// `styles/`, concatenated in cascade order into one text.
///
/// `styles/layers.css` comes first and declares the layers; then the files of
/// each layer's directory (`tokens`, `base`, `components`, `pages`, `print`,
/// in the order the declaration gives), the files of a layer's subdirectories
/// before its own, each group sorted by path. A file opens with
/// `@layer {its directory} {`, which this checks: a rule outside its layer
/// would beat every layered one. The result is written to `OUT_DIR` for the
/// native builds, which embed it, and to `assets/web/` under the crate for the
/// browser build, which serves it as one hashed asset.
mod stylesheet {
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    pub fn write(manifest: &Path, output: &Path) {
        let styles = manifest.join("styles");
        println!("cargo:rerun-if-changed={}", styles.display());
        let layers = fs::read_to_string(styles.join("layers.css")).expect("styles/layers.css");
        let order: Vec<String> = layers
            .trim()
            .strip_prefix("@layer ")
            .and_then(|rest| rest.strip_suffix(';'))
            .expect("styles/layers.css declares the layers")
            .split(',')
            .map(|layer| layer.trim().to_owned())
            .collect();
        let mut sheet = layers;
        for layer in &order {
            for file in css_files(&styles.join(layer)) {
                let css = fs::read_to_string(&file)
                    .unwrap_or_else(|error| panic!("{}: {error}", file.display()));
                assert!(
                    css.starts_with(&format!("@layer {layer} {{\n"))
                        && css.trim_end().ends_with('}'),
                    "{} must be one `@layer {layer} {{ … }}` block",
                    file.display(),
                );
                sheet.push('\n');
                sheet.push_str(&css);
            }
        }
        // Every directory is a declared layer, so no file is left out.
        for entry in fs::read_dir(&styles).expect("styles directory") {
            let entry = entry.expect("styles entry").path();
            if entry.is_dir() {
                let name = entry.file_name().unwrap().to_string_lossy().into_owned();
                assert!(
                    order.contains(&name),
                    "styles/{name} is not a declared layer"
                );
            }
        }
        fs::write(output.join("oxidgene.css"), &sheet).expect("embedded stylesheet");
        let served = manifest.join("assets").join("web");
        fs::create_dir_all(&served).expect("generated asset directory");
        let target = served.join("oxidgene.css");
        // Left alone when unchanged, so a build that changed no style
        // recompiles nothing.
        if fs::read_to_string(&target).map_or(true, |current| current != sheet) {
            fs::write(target, &sheet).expect("served stylesheet");
        }
    }

    /// The files of a layer's directory: those of its subdirectories first
    /// (`components/shared/` holds the building blocks the other components
    /// restyle, so it comes before them), each group sorted by path.
    fn css_files(directory: &Path) -> Vec<PathBuf> {
        let mut nested = Vec::new();
        let mut direct = Vec::new();
        for entry in fs::read_dir(directory)
            .unwrap_or_else(|error| panic!("{}: {error}", directory.display()))
        {
            let path = entry.expect("style entry").path();
            if path.is_dir() {
                nested.extend(css_files(&path));
            } else if path.extension().is_some_and(|extension| extension == "css") {
                direct.push(path);
            }
        }
        nested.sort();
        direct.sort();
        nested.extend(direct);
        nested
    }
}
