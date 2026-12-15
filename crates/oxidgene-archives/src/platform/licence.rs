//! The reuse licences portals declare in their answers (Archive Portals
//! §5.2), told from a mere attribution.
//!
//! A portal may declare, for a register, a licence its viewer asks the
//! reader to accept (an Arkothèque viewer's « licence clic », a Pleade
//! manifest's `license`), or a credit that asks nothing of the reader
//! (`© Archives départementales de …`). The rule telling them apart is data,
//! `licences.json`, which a browser tool reading a viewer's dialog can load
//! as well, with the way a page of any platform asks the reader to accept a
//! licence ([`LicencePrompt`]). OxidGene accepts no licence on the reader's
//! behalf (§8): the declaration is for the caller to show or to stop on.

use std::sync::LazyLock;

use serde::Deserialize;

use super::markup::fold;

/// The rule telling a licence from an attribution, and the
/// [`LicencePrompt`] of any platform, as one JSON document.
pub const LICENCES_JSON: &str = include_str!("licences.json");

#[derive(Deserialize)]
struct Rule {
    attribution_max_chars: usize,
    licence_words: Vec<String>,
    prompt: LicencePrompt,
}

/// How a page or a dialog of any platform asks the reader to accept a
/// reuse licence (a French portal's « conditions de réutilisation »), for a
/// browser tool reading the page: its visible text matches one of
/// `phrases`, and a visible button or link accepts it. A viewer's own
/// controls ([`Viewer`](crate::Viewer)'s licence fields) come before it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LicencePrompt {
    /// Regular expressions (their sources, matched case-insensitively) of
    /// the visible text of a page asking for the licence: any one is enough.
    pub phrases: Vec<String>,
    /// A regular expression (its source, matched case-insensitively) of
    /// the text or value of the visible button or link accepting it.
    pub accept: String,
    /// The elements, tried in order, whose first visible one holds the
    /// licence's text.
    pub dialog: Vec<String>,
}

/// How a page of any platform asks the reader to accept a reuse licence
/// ([`LICENCES_JSON`]'s `prompt`).
pub fn licence_prompt() -> &'static LicencePrompt {
    &RULE.prompt
}

static RULE: LazyLock<Rule> = LazyLock::new(|| {
    serde_json::from_str(LICENCES_JSON)
        .unwrap_or_else(|error| panic!("the embedded licence rule: {error}"))
});

/// What a declaration asks of the reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LicenceKind {
    /// Reuse terms the reader accepts before the images.
    Licence,
    /// A credit to the archive, asking nothing of the reader.
    Attribution,
}

impl LicenceKind {
    /// The kind of a declared text: an attribution when it is short and
    /// names no word of a licence ([`LICENCES_JSON`]), a licence otherwise.
    pub fn of(text: &str) -> Self {
        let text = text.trim();
        let folded = fold(text);
        let short = text.chars().count() < RULE.attribution_max_chars;
        if short
            && !RULE
                .licence_words
                .iter()
                .any(|word| folded.contains(word.as_str()))
        {
            Self::Attribution
        } else {
            Self::Licence
        }
    }
}

/// Where a portal declares what applies to a register's images.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LicenceSource {
    /// The viewer's answer for the register: an Arkothèque viewer's
    /// `medias[].licence`.
    ViewerAnswer,
    /// The register's IIIF manifest, its `license`.
    Manifest,
    /// The viewer itself, which shows its reuse conditions with a button to
    /// accept them before any image (Mnesys Expo); the text stands in the
    /// viewer's page only.
    Viewer,
    /// A licence page standing before every page of the collection
    /// ([`super::Licence`], Visualys); the text is the page's address.
    LicencePage,
}

/// A licence or attribution a portal declares for a register.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredLicence {
    pub kind: LicenceKind,
    pub source: LicenceSource,
    /// The text or address declared, as the portal writes it; `None` where
    /// only the viewer's page shows it.
    pub text: Option<String>,
}

impl DeclaredLicence {
    /// The declaration of a text, its kind read from it; `None` for an empty
    /// one, which declares nothing.
    pub fn declared(source: LicenceSource, text: &str) -> Option<Self> {
        let text = text.trim();
        (!text.is_empty()).then(|| Self {
            kind: LicenceKind::of(text),
            source,
            text: Some(text.to_owned()),
        })
    }

    /// Reuse conditions a viewer shows before any image, whose text only its
    /// page holds.
    pub fn viewer() -> Self {
        Self {
            kind: LicenceKind::Licence,
            source: LicenceSource::Viewer,
            text: None,
        }
    }

    /// The licence page standing before a collection's pages.
    pub fn page(licence: &super::Licence) -> Self {
        Self {
            kind: LicenceKind::Licence,
            source: LicenceSource::LicencePage,
            text: Some(licence.page.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_a_licence_from_an_attribution() {
        for (text, kind) in [
            (
                "© Archives départementales d'Exemple",
                LicenceKind::Attribution,
            ),
            ("Archives d'Exemple, 9 E 99", LicenceKind::Attribution),
            (
                "La réutilisation des images est soumise à autorisation",
                LicenceKind::Licence,
            ),
            (
                "http://example.org/theme/module-img-viewer-licence-clic.html",
                LicenceKind::Licence,
            ),
            ("Usage commercial interdit", LicenceKind::Licence),
            (&"Archives d'Exemple ".repeat(12), LicenceKind::Licence),
        ] {
            assert_eq!(LicenceKind::of(text), kind, "{text}");
        }
        assert_eq!(
            DeclaredLicence::declared(LicenceSource::Manifest, "  "),
            None
        );
    }

    #[test]
    fn reads_how_a_page_asks_for_a_licence() {
        let prompt = licence_prompt();
        assert!(!prompt.phrases.is_empty());
        assert!(
            prompt
                .phrases
                .iter()
                .all(|phrase| !phrase.trim().is_empty())
        );
        assert!(prompt.accept.starts_with('^'), "the control's whole text");
        // The page itself comes last, after every dialog.
        assert_eq!(prompt.dialog.last().map(String::as_str), Some("body"));
        assert!(prompt.dialog.contains(&r#"[role="dialog"]"#.to_owned()));
    }
}
