//! Brotli-compresses the reference data embedded into the binary — the
//! occupation sheets and the given name meanings — which stay plain and
//! diffable JSON in the repository. Only the compressed bytes are embedded
//! via `include_bytes!` (see `src/embedded.rs`).

use std::io::Write;
use std::path::Path;

/// The settings every embedded data file is compressed with; the place
/// dictionary generator and the OpenAPI document of `oxidgene-api` use the
/// same. Quality 11 with a 16 MiB window gives the best ratio Brotli has,
/// and decoding stays as fast whatever the quality.
const BROTLI_QUALITY: u32 = 11;
const BROTLI_WINDOW_BITS: u32 = 24;

const DATA_FILES: &[&str] = &[
    "occupations.fr.json",
    "occupations.en.json",
    "occupations.de.json",
    "occupations.es.json",
    "occupations.it.json",
    "occupations.nl.json",
    "occupations.pl.json",
    "occupations.pt.json",
    "given_names.fr.json",
    "given_names.en.json",
    "given_names.de.json",
    "given_names.es.json",
    "given_names.it.json",
    "given_names.nl.json",
    "given_names.pl.json",
    "given_names.pt.json",
];

fn main() {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let out_dir = std::env::var("OUT_DIR").unwrap();
    let data_dir = Path::new(&manifest_dir).join("../../assets/reference");

    for file_name in DATA_FILES {
        let src_path = data_dir.join(file_name);
        println!("cargo:rerun-if-changed={}", src_path.display());
        let json = std::fs::read(&src_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", src_path.display()));
        write_compressed(&Path::new(&out_dir).join(format!("{file_name}.br")), &json);
    }
}

fn write_compressed(path: &Path, bytes: &[u8]) {
    let mut compressed = Vec::new();
    {
        let mut encoder = brotli::CompressorWriter::new(
            &mut compressed,
            1 << 16,
            BROTLI_QUALITY,
            BROTLI_WINDOW_BITS,
        );
        encoder
            .write_all(bytes)
            .unwrap_or_else(|e| panic!("failed to compress {}: {e}", path.display()));
    }
    std::fs::write(path, compressed)
        .unwrap_or_else(|e| panic!("failed to write {}: {e}", path.display()));
}
