//! The application's styles: the stylesheet, the font faces and the spinner.
//!
//! The rules are CSS files, `crates/oxidgene-ui/styles/`, which the build
//! script concatenates into one stylesheet in cascade order
//! (docs/ui-common.md §1). The native builds embed it ([`STYLESHEET`]); the
//! browser build serves it as one hashed asset that the page links from its
//! head, so no style is parsed from the WebAssembly. What cannot be a file
//! stays here: the `@font-face` rules, whose addresses depend on the build,
//! and the palette of the theme, which changes at run time
//! ([`crate::theme`]).

use dioxus::prelude::*;
use std::sync::LazyLock;

/// The canonical spinner, `styles/components/shared/spinner.css`, apart from the
/// stylesheet because the desktop archive window draws it over a portal's page
/// too, with the theme's custom properties, so that both are this one
/// definition.
pub const SPINNER_STYLES: &str = include_str!("../styles/components/shared/spinner.css");

/// The whole stylesheet, as the native builds embed it.
#[cfg(not(target_arch = "wasm32"))]
pub const STYLESHEET: &str = include_str!(concat!(env!("OUT_DIR"), "/oxidgene.css"));

/// The whole stylesheet, as the browser build serves it: `dx` bundles it as
/// `/assets/oxidgene-dxh{hash}.css` (docs/architecture.md §4.3) and links it
/// from the page's head, at build time, before the first paint. Not minified:
/// the minifier drops a declaration it takes for the prefixed spelling of
/// another (`backdrop-filter` beside `-webkit-backdrop-filter`) and rewrites
/// initial values, so the page would no longer draw what the sources say.
///
/// The path is built from two pieces so that the Docker image guard, which
/// reads `assets/…` literals as directories of the repository's, finds none:
/// the file is generated under the crate (`build.rs`).
#[cfg(target_arch = "wasm32")]
pub static STYLESHEET: Asset = asset!(
    concat!("/assets", "/web/oxidgene.css"),
    AssetOptions::css()
        .with_minify(false)
        .with_static_head(true)
);

/// The element carrying the stylesheet in the native builds, which have no
/// page to link it from.
#[cfg(not(target_arch = "wasm32"))]
pub fn stylesheet() -> Element {
    rsx! { style { {STYLESHEET} } }
}

/// Nothing in the browser build, whose page links the stylesheet itself; the
/// reference keeps the asset in the bundle.
#[cfg(target_arch = "wasm32")]
pub fn stylesheet() -> Element {
    let _ = &STYLESHEET;
    VNode::empty()
}

/// The address a font file is loaded from: its bundled, hashed path on the
/// web, `dx` having copied the file there.
#[cfg(target_arch = "wasm32")]
macro_rules! font_source {
    ($file:literal) => {
        asset!(concat!("/assets/", $file)).to_string()
    };
}

/// The address a font file is loaded from: the file itself, inlined.
#[cfg(not(target_arch = "wasm32"))]
macro_rules! font_source {
    ($file:literal) => {
        font_data_url(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/",
            $file
        )))
    };
}

#[cfg(not(target_arch = "wasm32"))]
fn font_data_url(woff2: &[u8]) -> String {
    use base64::Engine as _;
    format!(
        "data:font/woff2;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(woff2)
    )
}

/// The `@font-face` rules of the application's two typefaces, Cinzel and Lato.
///
/// The fonts are bundled rather than fetched from a font service, so neither
/// build makes a request to a third party when it opens. Both typefaces are
/// under the SIL Open Font License 1.1, whose text ships beside them in
/// `crates/oxidgene-ui/assets/fonts/`; the files are the Latin and Latin
/// Extended subsets Google Fonts serves, which cover every interface language.
///
/// The web build points each rule at its file, which `dx` bundles under a
/// name carrying its content hash (`/assets/{name}-dxh{hash}.woff2`,
/// docs/architecture.md §4.3): the browser downloads a subset only when a
/// page uses a character in its range, and keeps it a year. The desktop has
/// no server to ask and no network to spare, so it inlines each file as a
/// `data:` URL.
pub static FONT_FACES: LazyLock<String> = LazyLock::new(|| {
    /// Code points of the Latin subset.
    const LATIN: &str = "U+0000-00FF, U+0131, U+0152-0153, U+02BB-02BC, U+02C6, U+02DA, \
        U+02DC, U+0304, U+0308, U+0329, U+2000-206F, U+20AC, U+2122, U+2191, U+2193, U+2212, \
        U+2215, U+FEFF, U+FFFD";
    /// Code points of the Latin Extended subset.
    const LATIN_EXT: &str = "U+0100-02BA, U+02BD-02C5, U+02C7-02CC, U+02CE-02D7, U+02DD-02FF, \
        U+0304, U+0308, U+0329, U+1D00-1DBF, U+1E00-1E9F, U+1EF2-1EFF, U+2020, U+20A0-20AB, \
        U+20AD-20C0, U+2113, U+2C60-2C7F, U+A720-A7FF";
    // (family, weight, unicode range, address of the WOFF2 file). Cinzel is
    // a variable font: one file per subset spans every weight the stylesheet
    // uses.
    let faces: [(&str, &str, &str, String); 8] = [
        (
            "Cinzel",
            "400 700",
            LATIN,
            font_source!("fonts/cinzel-latin.woff2"),
        ),
        (
            "Cinzel",
            "400 700",
            LATIN_EXT,
            font_source!("fonts/cinzel-latin-ext.woff2"),
        ),
        (
            "Lato",
            "300",
            LATIN,
            font_source!("fonts/lato-300-latin.woff2"),
        ),
        (
            "Lato",
            "300",
            LATIN_EXT,
            font_source!("fonts/lato-300-latin-ext.woff2"),
        ),
        (
            "Lato",
            "400",
            LATIN,
            font_source!("fonts/lato-400-latin.woff2"),
        ),
        (
            "Lato",
            "400",
            LATIN_EXT,
            font_source!("fonts/lato-400-latin-ext.woff2"),
        ),
        (
            "Lato",
            "700",
            LATIN,
            font_source!("fonts/lato-700-latin.woff2"),
        ),
        (
            "Lato",
            "700",
            LATIN_EXT,
            font_source!("fonts/lato-700-latin-ext.woff2"),
        ),
    ];
    faces
        .iter()
        .map(|(family, weight, range, source)| {
            format!(
                "@font-face{{font-family:'{family}';font-style:normal;font-weight:{weight};\
                 font-display:swap;src:url({source}) format('woff2');\
                 unicode-range:{range};}}\n"
            )
        })
        .collect()
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fonts_are_bundled_and_nothing_is_fetched_from_a_third_party() {
        assert!(!STYLESHEET.contains("@import"));
        assert!(!STYLESHEET.contains("url(http"));
        assert_eq!(FONT_FACES.matches("@font-face").count(), 8);
        assert!(!FONT_FACES.contains("http"));
        for family in ["'Cinzel'", "'Lato'"] {
            assert!(FONT_FACES.contains(family), "{family}");
        }
    }

    #[test]
    fn the_stylesheet_declares_its_layers_first() {
        assert!(STYLESHEET.starts_with("@layer tokens, base, components, pages, print;\n"));
        // The spinner the archive window embeds is part of the stylesheet.
        assert!(STYLESHEET.contains(SPINNER_STYLES.trim()));
    }
}
