//! Reading portal markup without an HTML parser.
//!
//! Portals render their search results server-side; an adapter needs a few
//! values out of that markup: an attribute, the text an element shows, the
//! rows of a table. These scans find them by their literal markers, decode
//! the character references the markup uses, and fold text for comparison.
//! They assume markup a server generated, not markup a person wrote: an
//! attribute is double-quoted, and the text an adapter reads holds no
//! nested element.

use std::sync::LazyLock;

use oxidgene_core::search::fold_words;
use serde::Deserialize;

use crate::ResolveError;

/// What an anti-bot measure answering in place of a portal's page asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Guard {
    /// A check a browser passes: a proof of work, a script that sets a
    /// cookie and reloads, or a widget the reader answers.
    Challenge,
    /// A refusal nobody can pass from this browser.
    Block,
}

/// One anti-bot page, recognized in its markup.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Signature {
    /// The vendor, for logs and reports: `cloudflare`, `anubis`, `f5`…
    pub vendor: String,
    pub guard: Guard,
    /// Lower-case fragments the markup holds, every one of them.
    pub markers: Vec<String>,
    /// Lower-case fragments that rule the signature out.
    #[serde(default)]
    pub unless: Vec<String>,
    /// Whether the fragments are looked for in the page's `<title>` alone:
    /// words too common in a portal's own text (`blocked`, `firewall`)
    /// that a block page's title says.
    #[serde(default)]
    pub title: bool,
}

impl Signature {
    /// Whether the page is a block, a refusal nobody passes from this
    /// browser (a WAF's `Attack detected` or `Request Rejected`, Cloudflare's
    /// error page), rather than a check a browser passes.
    pub const fn is_block(&self) -> bool {
        matches!(self.guard, Guard::Block)
    }
}

/// An element of a check asking the reader to answer, for a browser tool
/// reading the live page: the page is a challenge while one shows. Unlike
/// a signature or a widget fragment, the element counts only when visible,
/// since a portal's page may carry a hidden one.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisibleCheck {
    /// The vendor, for logs and reports: `cloudflare`, `captcha`…
    pub vendor: String,
    /// A CSS selector list of the check's elements.
    pub selector: String,
}

#[derive(Debug, Deserialize)]
struct Signatures {
    signatures: Vec<Signature>,
    widgets: Vec<String>,
    visible: Vec<VisibleCheck>,
}

/// The anti-bot pages portals answer in place of their own, the fragments
/// of a widget asking the reader to answer a check, and the elements of a
/// check that count only when visible ([`visible_checks`]), as one JSON
/// document: the adapters read answers with it, the desktop's archive
/// window classifies its pages with it (`ANTI_BOT_JSON` is handed to its
/// script), and the live checks' Playwright side reads the same file. A
/// signature matches markup, lower-cased, holding all its `markers` and none
/// of its `unless`; the first match in order wins, so a block is listed
/// before a challenge of the same vendor.
pub const ANTI_BOT_JSON: &str = include_str!("challenges.json");

static ANTI_BOT: LazyLock<Signatures> = LazyLock::new(|| {
    serde_json::from_str(ANTI_BOT_JSON)
        .unwrap_or_else(|error| panic!("the embedded anti-bot signatures: {error}"))
});

/// The anti-bot page `markup` is, if any: a page or an answer's body. A
/// signature marked `title` is looked for in the page's `<title>` alone.
pub fn anti_bot(markup: &str) -> Option<&'static Signature> {
    matching(markup, false)
}

/// The anti-bot page the body of an answer with an error status is, if
/// any: as [`anti_bot`], but a signature marked `title` reads the whole
/// text of a body that has no `<title>`, a refusal written as a bare
/// sentence (`Your request was blocked`). Only a refused answer is read so:
/// a portal's own answer without a title (its JSON, a fragment) may hold
/// those words.
pub fn anti_bot_refused(markup: &str) -> Option<&'static Signature> {
    matching(markup, true)
}

fn matching(markup: &str, untitled_whole: bool) -> Option<&'static Signature> {
    let lowered = markup.to_lowercase();
    let title = match page_title(&lowered) {
        Some(title) => title,
        None if untitled_whole => lowered.as_str(),
        None => "",
    };
    ANTI_BOT.signatures.iter().find(|signature| {
        let text = if signature.title {
            title
        } else {
            lowered.as_str()
        };
        signature
            .markers
            .iter()
            .all(|marker| text.contains(marker.as_str()))
            && !signature
                .unless
                .iter()
                .any(|marker| text.contains(marker.as_str()))
    })
}

/// The text of a page's first `<title>`, as written.
fn page_title(markup: &str) -> Option<&str> {
    let (_, rest) = markup.split_once("<title")?;
    let (_, rest) = rest.split_once('>')?;
    rest.split_once("</title").map(|(title, _)| title)
}

/// Whether `markup` shows a widget asking the reader to answer a check.
pub fn shows_check_widget(markup: &str) -> bool {
    let lowered = markup.to_lowercase();
    ANTI_BOT
        .widgets
        .iter()
        .any(|widget| lowered.contains(widget.as_str()))
}

/// The elements of a check asking the reader to answer that count only
/// when visible on the live page, which a browser tool looks for: markup
/// alone cannot tell them, so neither [`anti_bot`] nor
/// [`shows_check_widget`] reads them.
pub fn visible_checks() -> &'static [VisibleCheck] {
    &ANTI_BOT.visible
}

/// Whether `answer` is an anti-bot page, challenge or block, rather than
/// the portal's page.
pub(crate) fn is_challenge(answer: &str) -> bool {
    anti_bot(answer).is_some()
}

/// The words of a page title announcing that the site is down, folded.
const DOWN_WORDS: [&str; 3] = ["maintenance", "indisponible", "unavailable"];

/// Whether `answer` is a page announcing that the site is down, for
/// maintenance or otherwise, which some hosts serve with a success status
/// at every address in place of the portal's pages (`Maintenance en
/// cours`, `Site temporairement indisponible`): its title says so. A
/// banner announcing maintenance on the portal's own pages lies in their
/// body, never in their title.
pub(crate) fn is_maintenance(answer: &str) -> bool {
    title(answer).is_some_and(|title| {
        fold(&title)
            .split(' ')
            .any(|word| DOWN_WORDS.contains(&word))
    })
}

/// The text of the first `<title>` of `markup`, tags stripped and
/// whitespace collapsed, as the page wrote it; `None` when the page has no
/// title. A title the page never closes ends at the next tag.
pub(crate) fn title(markup: &str) -> Option<String> {
    // ASCII lower-casing keeps every byte offset of the original.
    let start = markup.to_ascii_lowercase().find("<title")?;
    let text = markup[start..].split_once('>')?.1;
    let end = text.find('<').unwrap_or(text.len());
    Some(strip_tags(&text[..end]))
}

/// The error of an answer an adapter cannot read: `Challenged` when it is
/// an anti-bot page, `Unreachable` when it is a maintenance page — a server
/// error served as a success —, a changed shape described by `detail`
/// otherwise, so a live check tells a challenge or an outage from drift.
pub(crate) fn unreadable(answer: &str, detail: String) -> ResolveError {
    if is_challenge(answer) {
        ResolveError::Challenged
    } else if is_maintenance(answer) {
        ResolveError::Unreachable
    } else {
        ResolveError::UnexpectedResponse(detail)
    }
}

/// Folds text for comparison: case, accents and punctuation ignored, words
/// separated by single spaces. `Bourg (Le)` and `bourg le` fold alike.
pub(crate) fn fold(text: &str) -> String {
    fold_words(text)
}

/// The ASCII letters and digits of `text` once folded: `L'Étang` is `letang`.
pub(crate) fn letters(text: &str) -> Vec<char> {
    fold(text)
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect()
}

/// Whether a portal's text names one of the `wanted` [`letters`].
///
/// Some portals serve ISO-8859-1 pages. A transport that decodes them as
/// UTF-8 turns each accented letter into U+FFFD, which then stands for any
/// one letter.
pub(crate) fn is_named(portal: &str, wanted: &[Vec<char>]) -> bool {
    if !portal.contains('\u{fffd}') {
        let name = letters(portal);
        return wanted.contains(&name);
    }
    let pattern = lossy_letters(portal);
    wanted.iter().any(|form| {
        form.len() == pattern.len()
            && form
                .iter()
                .zip(&pattern)
                .all(|(letter, known)| known.is_none_or(|known| known == *letter))
    })
}

/// The letters and digits of a text decoded lossily, lower-cased: `None`
/// for each U+FFFD, which stands for a letter the decoding lost.
pub(crate) fn lossy_letters(portal: &str) -> Vec<Option<char>> {
    portal
        .split('\u{fffd}')
        .enumerate()
        .flat_map(|(index, part)| {
            let lost = (index > 0).then_some(None);
            lost.into_iter().chain(letters(part).into_iter().map(Some))
        })
        .collect()
}

/// The decoded value of the first `name="…"` attribute.
pub(crate) fn attribute(html: &str, name: &str) -> Option<String> {
    attributes(html, name).into_iter().next()
}

/// The decoded values of every `name="…"` attribute, in order.
pub(crate) fn attributes(html: &str, name: &str) -> Vec<String> {
    let marker = format!("{name}=\"");
    let mut values = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find(&marker) {
        // `data-name="…"` must not be read as `name="…"`.
        let preceded_by_name = rest[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        rest = &rest[at + marker.len()..];
        let Some(end) = rest.find('"') else {
            break;
        };
        if !preceded_by_name {
            values.push(decode_entities(&rest[..end]));
        }
        rest = &rest[end + 1..];
    }
    values
}

/// The text of every element carrying `name="…"`, with that attribute's
/// value: `(value, text)`. The text runs from the element's opening tag to
/// the next tag, decoded and trimmed; elements showing no text are left out.
pub(crate) fn labelled_texts(html: &str, name: &str) -> Vec<(String, String)> {
    let marker = format!("{name}=\"");
    let mut labelled = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find(&marker) {
        rest = &rest[at + marker.len()..];
        let Some(value_end) = rest.find('"') else {
            break;
        };
        let value = decode_entities(&rest[..value_end]);
        let Some(tag_end) = rest.find('>') else {
            break;
        };
        rest = &rest[tag_end + 1..];
        let text = decode_entities(rest[..rest.find('<').unwrap_or(rest.len())].trim());
        if !text.is_empty() {
            labelled.push((value, text));
        }
    }
    labelled
}

/// The decoded, trimmed text from just after the first `marker` to the next
/// tag, such as the count in `class="nombre_images">(46 images)<`.
pub(crate) fn text_after(html: &str, marker: &str) -> Option<String> {
    let start = html.find(marker)? + marker.len();
    let rest = &html[start..];
    Some(decode_entities(
        rest[..rest.find('<').unwrap_or(rest.len())].trim(),
    ))
}

/// The fragments that follow each occurrence of `marker`, each up to the
/// next one: the rows of a table opened by `<tr class="row`.
pub(crate) fn split_after<'h>(html: &'h str, marker: &str) -> Vec<&'h str> {
    html.split(marker).skip(1).collect()
}

/// The text of `html` without its tags: character references decoded,
/// whitespace runs collapsed to one space, ends trimmed. A block-level tag
/// (`br`, `div`, `p`, `li`, `td`, `tr`, `th`) separates words, an inline one
/// (`mark`, `span`, `a`) does not, so a highlighted part of a name stays in
/// it. Elements are not interpreted, so a `<script>` body would be kept: use
/// it on cells that hold text and links.
pub(crate) fn strip_tags(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(open) = rest.find('<') {
        text.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('>') else {
            rest = "";
            break;
        };
        let name: String = rest[open + 1..open + close]
            .trim_start_matches('/')
            .chars()
            .take_while(char::is_ascii_alphabetic)
            .collect();
        if ["br", "div", "p", "li", "td", "tr", "th"]
            .iter()
            .any(|block| name.eq_ignore_ascii_case(block))
        {
            text.push(' ');
        }
        rest = &rest[open + close + 1..];
    }
    text.push_str(rest);
    decode_entities(&text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The first whole number in `text`: `46` in `(46 images)`, `1104` in
/// `1 104 medias`, whose groups of three digits a no-break space (narrow or
/// not) separates, as French typography writes thousands.
pub(crate) fn first_number<N: std::str::FromStr>(text: &str) -> Option<N> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let mut number = String::new();
    let mut rest = &text[start..];
    loop {
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        number.push_str(&rest[..end]);
        rest = &rest[end..];
        let Some(after) = rest.strip_prefix(THOUSANDS_SEPARATORS) else {
            break;
        };
        let group = after
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(after.len());
        if group != 3 {
            break;
        }
        rest = after;
    }
    number.parse().ok()
}

/// The spaces that separate the thousands of a number in French text: the
/// narrow no-break space and the no-break space.
const THOUSANDS_SEPARATORS: [char; 2] = ['\u{202f}', '\u{a0}'];

/// Decodes the character references of markup: the named ones a server
/// emits and every numeric one. Anything else is kept as written.
pub(crate) fn decode_entities(text: &str) -> String {
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        decoded.push_str(&rest[..at]);
        rest = &rest[at..];
        let reference = rest
            .find(';')
            .filter(|end| *end <= 10)
            .and_then(|end| Some((entity(&rest[1..end])?, end)));
        match reference {
            Some((character, end)) => {
                decoded.push(character);
                rest = &rest[end + 1..];
            }
            None => {
                decoded.push('&');
                rest = &rest[1..];
            }
        }
    }
    decoded.push_str(rest);
    decoded
}

fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return char::from_u32(code);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_number_whose_thousands_a_no_break_space_separates() {
        assert_eq!(first_number::<u32>("(46 images)"), Some(46));
        assert_eq!(first_number::<u32>("1\u{202f}104 medias"), Some(1104));
        assert_eq!(
            first_number::<u32>("12\u{a0}345\u{a0}678 vues"),
            Some(12_345_678)
        );
        // A plain space, or a group of another length, ends the number.
        assert_eq!(first_number::<u32>("2 lots 892 medias"), Some(2));
        assert_eq!(first_number::<u32>("1\u{202f}10 medias"), Some(1));
    }

    #[test]
    fn tells_an_anti_bot_challenge_from_a_changed_shape() {
        for page in [
            "<script>window.location.href='/redirect_0000/search'</script>",
            "<title>Making sure you&#39;re not a bot!</title> Anubis",
            "<html><body>Request Rejected</body></html>",
        ] {
            assert!(is_challenge(page), "{page}");
            assert_eq!(unreadable(page, String::new()), ResolveError::Challenged);
        }
        assert_eq!(
            unreadable("{\"other\": 1}", "changed".to_owned()),
            ResolveError::UnexpectedResponse("changed".to_owned())
        );
    }

    #[test]
    fn tells_a_maintenance_page_from_a_changed_shape() {
        // The page a host serves with a success status at every address
        // while the site is down.
        for page in [
            "<html><head><title>Maintenance en cours | Exampledept.fr</title></head><body><h1>Le site est en maintenance</h1></body></html>",
            "<TITLE lang=\"en\">Site under MAINTENANCE</TITLE>",
            // A host closed as a precaution, every address answering so
            // (the Gironde's, November 2026).
            "<html><head><title>Site temporairement indisponible | Archives de l'Exampledept</title></head><body><p>Site internet fermé par mesure de précaution</p></body></html>",
            "<title>Service Temporarily Unavailable</title>",
        ] {
            assert!(is_maintenance(page), "{page}");
            assert_eq!(unreadable(page, String::new()), ResolveError::Unreachable);
        }
        // A page of the portal announcing maintenance in a banner, or an
        // answer merely holding the word, is a changed shape.
        for page in [
            "<html><head><title>Recherche | Archives</title></head><body><div class=\"banner\">Maintenance prévue lundi</div></body></html>",
            "<html>maintenance</html>",
            "<title>Maintenances-archives</title>",
            "<html><head><title>Recherche | Archives</title></head><body><p>Document indisponible</p></body></html>",
        ] {
            assert!(!is_maintenance(page), "{page}");
            assert_eq!(
                unreadable(page, "changed".to_owned()),
                ResolveError::UnexpectedResponse("changed".to_owned())
            );
        }
    }

    fn verdict(markup: &str) -> Option<(&'static str, Guard)> {
        anti_bot(markup).map(|signature| (signature.vendor.as_str(), signature.guard))
    }

    #[test]
    fn classifies_each_vendor_s_challenge_and_block() {
        let challenge = Some(Guard::Challenge);
        let block = Some(Guard::Block);
        for (page, vendor, guard) in [
            (
                "<html><head><title>Just a moment...</title></head><body><script>window._cf_chl_opt={cType:'managed'};</script></body></html>",
                "cloudflare",
                challenge,
            ),
            // Cloudflare's interstitial in French, with either ellipsis.
            (
                "<html><head><title>Un instant\u{2026}</title></head><body>Vérification en cours</body></html>",
                "cloudflare",
                challenge,
            ),
            (
                "<html><head><title>Un instant...</title></head><body></body></html>",
                "cloudflare",
                challenge,
            ),
            (
                "<head><TITLE>V\u{e9}rification de s\u{e9}curit\u{e9} en cours</TITLE></head>",
                "cloudflare",
                challenge,
            ),
            (
                "<head><title>V\u{e9}rification en cours...</title></head>",
                "cloudflare",
                challenge,
            ),
            (
                "<html><head><title>Attack detected</title></head><body>Your request was blocked.</body></html>",
                "waf",
                block,
            ),
            (
                "<title>Attention Required! | Cloudflare</title><div id=\"cf-error-details\"><h1>Sorry, you have been blocked</h1></div>",
                "cloudflare",
                block,
            ),
            (
                "<title>Access denied | archives.example.org used Cloudflare to restrict access</title><h2>You are being rate limited</h2>",
                "cloudflare",
                block,
            ),
            (
                "<html><head><title>Request Rejected</title></head><body>The requested URL was rejected. Please consult with your administrator.</body></html>",
                "f5",
                block,
            ),
            (
                "<title>V\u{e9}rification que vous n'\u{ea}tes pas un robot !</title><script id=\"anubis_challenge\" type=\"application/json\">{}</script><script src=\"/.within.website/x/cmd/anubis/static/js/main.mjs\"></script>",
                "anubis",
                challenge,
            ),
            (
                "<title>Oh non !</title><link href=\"/.within.website/x/xess/xess.css\"><p>Acc\u{e8}s refus\u{e9} : code d'erreur 0f3a</p>",
                "anubis",
                block,
            ),
            (
                "<script>window[\"bobcmn\"] = \"10111\";</script><script src=\"/TSPD/0000?type=11\"></script>",
                "f5",
                challenge,
            ),
            (
                "<script src=\"/TSPD/0000?type=9\"></script><body>Please enable JavaScript to view the page content.</body>",
                "f5",
                challenge,
            ),
            (
                "<html><head><title>Request Rejected</title></head><body>The requested URL was rejected.</body></html>",
                "f5",
                block,
            ),
            (
                "<html><body><script>window.location.href='/redirect_0000/search'</script></body></html>",
                "bot-mitigation",
                challenge,
            ),
            (
                "<html><head><title>Checking your browser</title></head><body><p>Anti-scraping protection. Move the mouse, touch the screen, press a key or click to continue.</p><button id=\"go\">Continue</button><a hidden href=\"/.well-known/ubika/botmit/0000/index\"></a></body></html>",
                "ubika",
                challenge,
            ),
            (
                "<form><altcha-widget challengeurl=\"/altcha\" auto=\"onload\"></altcha-widget></form>",
                "altcha",
                challenge,
            ),
        ] {
            assert_eq!(verdict(page).map(|(v, _)| v), Some(vendor), "{page}");
            assert_eq!(verdict(page).map(|(_, g)| g), guard, "{page}");
        }
    }

    /// Ubika's check waits for a person's input, which a reader in the
    /// window gives: a challenge asking the reader, never a block.
    #[test]
    fn ubika_s_check_asks_the_reader() {
        for page in [
            "<title>Checking your browser</title><a hidden href=\"/.well-known/ubika/botmit/0000/index\"></a>",
            "<p>Anti-scraping protection. Click to continue.</p>",
        ] {
            assert_eq!(verdict(page), Some(("ubika", Guard::Challenge)), "{page}");
            assert!(shows_check_widget(page), "{page}");
        }
    }

    #[test]
    fn a_portal_page_carrying_a_vendor_s_scripts_is_not_a_challenge() {
        // F5 and Cloudflare inject their scripts into the pages a browser
        // reaches once it has passed: only the check's own page is one.
        for page in [
            "<title>L'\u{e9}tat civil | Archives</title><script src=\"/TSPD/0000?type=17\"></script><main>Registres</main>",
            "<title>Recherche</title><script>window.__CF$cv$params={r:'0'};a.src='/cdn-cgi/challenge-platform/scripts/jsd/main.js'</script>",
            "<frameset><frame src=\"FrmSommaire.asp\"></frameset>",
            // Titles that merely start like a check's.
            "<title>Vérification des registres | Archives</title><main>Registres</main>",
            "<title>Un registre de l'état civil</title><main>Registres</main>",
            // A title-only word in the portal's own text.
            "<title>Registres</title><main>Pages blocked for maintenance behind our firewall</main>",
        ] {
            assert_eq!(anti_bot(page), None, "{page}");
        }
    }

    /// A refusal without a title, written as a bare sentence, is a
    /// firewall's block by its whole text; an answer that is no refusal is
    /// not read so.
    #[test]
    fn an_untitled_refusal_is_read_whole() {
        let bare = "Your request was blocked. Reference 123.";
        assert_eq!(
            anti_bot_refused(bare).map(|s| (s.vendor.as_str(), s.guard)),
            Some(("waf", Guard::Block))
        );
        assert_eq!(anti_bot(bare), None);
        let titled = "<title>Registres</title><p>blocked</p>";
        assert_eq!(anti_bot_refused(titled), None);
    }

    /// A web application firewall's block page told by its title alone,
    /// the words too common for the whole page.
    #[test]
    fn a_firewall_s_block_page_is_told_by_its_title() {
        for title in ["Request Blocked", "Website Firewall", "Suspicious activity"] {
            let page =
                format!("<html><head><title>{title}</title></head><body>Ref 123</body></html>");
            assert_eq!(verdict(&page), Some(("waf", Guard::Block)), "{page}");
        }
    }

    #[test]
    fn a_viewer_page_carrying_an_idle_altcha_widget_is_not_a_check() {
        // A Ligeo viewer (Bas-Rhin's) whose footer form holds a spam check
        // that runs on submit: the reader sees the working viewer, with
        // nothing to answer.
        let viewer = include_str!("../../fixtures/ligeo/viewer-altcha-form.html");
        assert!(viewer.contains("altcha-widget"));
        assert_eq!(anti_bot(viewer), None);
        assert!(!is_challenge(viewer));
        // The Binocle viewer's page, too.
        let binocle = "<div class=\"bn-gallery-counter\"></div><altcha-widget></altcha-widget>";
        assert_eq!(anti_bot(binocle), None);
        // The same widget on a page that is nothing else stands in place of
        // the content.
        assert_eq!(
            verdict(
                "<html><body><form><altcha-widget auto=\"onload\"></altcha-widget></form></body></html>"
            ),
            Some(("altcha", Guard::Challenge))
        );
    }

    #[test]
    fn reads_the_title_of_a_page() {
        assert_eq!(
            title("<HEAD><TITLE lang=\"fr\">\n  Un&amp;  instant\u{2026} </TITLE>").as_deref(),
            Some("Un& instant\u{2026}")
        );
        assert_eq!(
            title("<title>Never closed<p>text").as_deref(),
            Some("Never closed")
        );
        assert_eq!(title("<p>no title</p>"), None);
        // The offsets of the original hold across a letter that changes
        // length when lower-cased in full Unicode.
        assert_eq!(
            title("<p>\u{130}stanbul</p><title>Request Rejected</title>").as_deref(),
            Some("Request Rejected")
        );
    }

    #[test]
    fn tells_a_widget_asking_the_reader() {
        assert!(shows_check_widget(
            "<div class=\"cf-turnstile\" data-sitekey=\"0x0\"></div>"
        ));
        assert!(shows_check_widget(
            "<iframe src=\"https://challenges.cloudflare.com/cdn-cgi/challenge-platform/h/b/turnstile/if/\"></iframe>"
        ));
        // The check's own security policy names the host without a widget.
        assert!(!shows_check_widget(
            "<meta http-equiv=\"content-security-policy\" content=\"script-src https://challenges.cloudflare.com\">"
        ));
    }

    #[test]
    fn lists_the_check_elements_that_count_when_visible() {
        let checks = visible_checks();
        assert!(!checks.is_empty());
        for check in checks {
            assert!(!check.vendor.is_empty());
            assert!(
                check
                    .selector
                    .split(',')
                    .all(|selector| !selector.trim().is_empty()),
                "{}: an empty selector",
                check.vendor
            );
        }
        let cloudflare = checks
            .iter()
            .find(|check| check.vendor == "cloudflare")
            .unwrap();
        assert!(cloudflare.selector.contains(".cf-turnstile"));
    }

    #[test]
    fn decodes_the_character_references_of_the_markup() {
        assert_eq!(
            decode_entities("Type d&#039;actes &amp; &quot;registres&quot; &#x2014; &lt;b&gt;"),
            "Type d'actes & \"registres\" \u{2014} <b>"
        );
        assert_eq!(decode_entities("A & B &unknown; &"), "A & B &unknown; &");
    }

    #[test]
    fn reads_labelled_texts_skipping_empty_ones() {
        let html = r#"<td><span data-champ="commune" data-type-champ="x">Bourg (Le)</span></td>
            <td><!-- Valeur vide pour le champ: paroisse --></td>
            <td><span data-champ="cote">  </span></td>
            <td><span data-champ="date">1700 &amp; 1701</span></td>"#;
        assert_eq!(
            labelled_texts(html, "data-champ"),
            [
                ("commune".to_owned(), "Bourg (Le)".to_owned()),
                ("date".to_owned(), "1700 & 1701".to_owned())
            ]
        );
    }

    #[test]
    fn reads_attributes_by_their_whole_name() {
        let html = r#"<a data-href="/other" href="/one?a=1&amp;b=2"></a><a href="/two"></a>"#;
        assert_eq!(attribute(html, "href").as_deref(), Some("/one?a=1&b=2"));
        assert_eq!(attributes(html, "href"), ["/one?a=1&b=2", "/two"]);
        assert_eq!(attribute(html, "data-href").as_deref(), Some("/other"));
        assert_eq!(attribute(html, "title"), None);
    }

    #[test]
    fn strips_tags_and_collapses_whitespace() {
        assert_eq!(
            strip_tags(
                "<td>\n <mark class=\"m\">Exemple</mark>-sur-Mer &amp; <b>Co</b><br/>x </td>"
            ),
            "Exemple-sur-Mer & Co x"
        );
        assert_eq!(strip_tags("plain"), "plain");
        assert_eq!(strip_tags("cut <a href"), "cut");
    }

    #[test]
    fn reads_texts_numbers_and_rows() {
        let html = r#"<span class="nombre_images">(46 images)</span>"#;
        assert_eq!(
            text_after(html, r#"class="nombre_images">"#).as_deref(),
            Some("(46 images)")
        );
        assert_eq!(first_number::<u16>("(46 images)"), Some(46));
        assert_eq!(first_number::<u16>("no images"), None);
        assert_eq!(
            split_after(
                "<table><tr class=\"row a\">1<tr class=\"row b\">2",
                "<tr class=\"row"
            ),
            [" a\">1", " b\">2"]
        );
        assert_eq!(
            strip_tags("<li>\n  Saint-Exemple <b>(Le)</b> &amp; co\n</li><li>2</li>"),
            "Saint-Exemple (Le) & co 2"
        );
        assert_eq!(strip_tags("a <unclosed"), "a");
        assert_eq!(fold("Bourg (Le)"), fold("bourg le"));
        assert_eq!(fold("Étival"), "etival");
    }
}
