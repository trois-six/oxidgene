//! How each platform's viewer shows a register, read in the reader's page
//! (Archive Portals §6.1, §9.1).
//!
//! One JSON document, `viewers.json`, keyed by platform id, describes each
//! viewer's controls as CSS selectors: the element showing the view number,
//! the view count, and a reuse licence to accept. The live checks' browser
//! reads it to verify that a target opens on the cited view; the desktop's
//! archive window reads it to drive a viewer without an address per view to
//! the cited view (`go_to`). A browser tool built on the crate reads its
//! licence fields to tell when a viewer asks the reader to accept a reuse
//! licence (§5.2); OxidGene never accepts one. Selectors may be lists, for
//! the viewers a platform runs on different portals.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

/// The viewers of every platform, as the live checks' browser reads them.
pub const VIEWERS_JSON: &str = include_str!("viewers.json");

/// One platform's viewer. Its `comment` in the JSON is for the reader of
/// the file only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Viewer {
    #[serde(default, rename = "comment", skip_serializing)]
    _comment: Option<String>,
    /// The button accepting the reuse licence the viewer shows first, or
    /// the one of the licence page a target stands behind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence: Option<String>,
    /// Whether the viewer draws its licence over the page late, after its
    /// page has loaded (Arkothèque): it is read once its `licence` or its
    /// `view` is in the document ([`Viewer::ready`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub licence_late: bool,
    /// The element showing the one-based view number: an input's value or
    /// an element's text, whose first number is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
    /// The element showing the register's view count: its last number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_count: Option<String>,
    /// The element whose text is the reuse licence the viewer shows, read
    /// to tell a licence from a mere attribution beside the same button
    /// ([`LicenceKind::of`](crate::LicenceKind::of)).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence_text: Option<String>,
    /// The elements, tried in order after `licence_text`, whose first
    /// visible one holds the licence's text where the dialog `licence_text`
    /// names is not shown: a wider dialog, or the page itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub licence_dialog: Vec<String>,
    /// A regular expression (its source, matched case-insensitively) of the
    /// text or value of the visible button or link accepting the licence,
    /// for a viewer whose accept control has no selector of its own
    /// (`licence` names it otherwise).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence_accept: Option<String>,
    /// A regular expression of the viewer page's source showing that it asks
    /// the reader to accept a reuse licence before an image, which the live
    /// check refuses for a `display: "iiif"` archive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence_wall: Option<String>,
    /// Whether `licence_wall` asks for the licence only while its dialog
    /// (`licence_text`) is visible with a control matching
    /// `licence_accept`: the viewer's configuration enabling the licence
    /// stays in the page once the reader accepted it (Ligeo's Monocle
    /// clickwrap).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub licence_wall_visible: bool,
    /// Whether the live check aborts the viewer's image requests, the view
    /// number showing without them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub block_images: bool,
    /// How to bring the viewer to a view, for a viewer without an address
    /// per view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub go_to: Option<GoTo>,
}

impl Viewer {
    /// For a viewer drawing its licence late (`licence_late`), the CSS
    /// selector list of what shows it ready to be read: its `licence` or its
    /// `view`, whichever comes first. `None` for a viewer read as soon as
    /// its page has loaded.
    pub fn ready(&self) -> Option<String> {
        self.licence_late.then(|| {
            [self.licence.as_deref(), self.view.as_deref()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(", ")
        })
    }
}

/// How the viewer's page-number control is set to a view: the view number
/// is written in `input` (the `view` element by default), then submitted.
/// The view is read back from `view`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoTo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    pub submit: Submit,
    /// The button submitting the number, for [`Submit::Click`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<String>,
}

/// How the number written in the control is submitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Submit {
    /// A `change` event, which the control listens to.
    Change,
    /// A `change` event, then the Enter key.
    Enter,
    /// A `blur` event: the control applies the number once left.
    Blur,
    /// A click of the `button` beside the control.
    Click,
}

static VIEWERS: LazyLock<HashMap<String, Viewer>> = LazyLock::new(|| {
    serde_json::from_str(VIEWERS_JSON)
        .unwrap_or_else(|error| panic!("the embedded viewers: {error}"))
});

/// The viewer of the platform `id`.
pub fn viewer(id: &str) -> Option<&'static Viewer> {
    VIEWERS.get(id)
}

/// Every described viewer, by platform id, in id order.
pub fn viewers() -> impl Iterator<Item = (&'static str, &'static Viewer)> {
    let mut all: Vec<(&'static str, &'static Viewer)> = VIEWERS
        .iter()
        .map(|(id, viewer)| (id.as_str(), viewer))
        .collect();
    all.sort_by_key(|(id, _)| *id);
    all.into_iter()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ArchiveRegistry;

    #[test]
    fn every_viewer_is_listed_once_in_id_order() {
        let ids: Vec<&str> = viewers().map(|(id, _)| id).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(ids, sorted);
        assert!(ids.iter().all(|id| viewer(id).is_some()));
        assert!(viewers().any(|(_, viewer)| viewer.ready().is_some()));
    }

    #[test]
    fn every_catalogued_platform_has_a_viewer() {
        let registry = ArchiveRegistry::embedded();
        for archive in registry.archives() {
            for collection in &archive.collections {
                let viewer = viewer(&collection.platform).unwrap_or_else(|| {
                    panic!("{}: no viewer of `{}`", archive.id, collection.platform)
                });
                assert!(viewer.view.is_some(), "`{}`: no view", collection.platform);
            }
        }
    }

    #[test]
    fn a_viewer_driven_to_a_view_reads_it_back() {
        for (id, viewer) in VIEWERS.iter() {
            let Some(go_to) = &viewer.go_to else {
                continue;
            };
            assert!(viewer.view.is_some(), "`{id}`: no view to read back");
            assert_eq!(
                go_to.button.is_some(),
                go_to.submit == Submit::Click,
                "`{id}`: a button for a click only"
            );
        }
    }

    #[test]
    fn a_viewer_drawing_its_licence_late_is_ready_once_it_or_the_view_shows() {
        let arkotheque = viewer("arkotheque").unwrap();
        assert_eq!(
            arkotheque.ready().as_deref(),
            Some("button[data-cy=\"accept-license\"], input[data-cy=\"input-position-image\"]")
        );
        assert_eq!(viewer("gaia").unwrap().ready(), None);
        for (id, viewer) in VIEWERS.iter() {
            if viewer.licence_late {
                assert!(
                    viewer.licence.is_some(),
                    "`{id}`: a late licence to wait for"
                );
            }
        }
    }

    #[test]
    fn the_licence_fields_hold_together() {
        for (id, viewer) in VIEWERS.iter() {
            if viewer.licence_wall_visible {
                assert!(
                    viewer.licence_wall.is_some()
                        && viewer.licence_text.is_some()
                        && viewer.licence_accept.is_some(),
                    "`{id}`: a wall shown by a dialog needs the wall, the dialog and its accept control"
                );
            }
            assert!(
                viewer.licence_dialog.is_empty() || viewer.licence_text.is_some(),
                "`{id}`: a wider dialog extends `licence_text`"
            );
            assert!(
                viewer.licence_accept.is_none() || viewer.licence.is_none(),
                "`{id}`: an accept pattern for a control without a selector only"
            );
        }
        let ligeo = viewer("ligeo").unwrap();
        assert!(ligeo.licence_wall_visible);
        assert_eq!(ligeo.licence_accept.as_deref(), Some(r"^\s*accepter\s*$"));
        assert_eq!(ligeo.licence_dialog, [r#"[role="dialog"]"#, "dialog"]);
        let pleade = viewer("pleade").unwrap();
        assert!(!pleade.licence_wall_visible);
        assert_eq!(pleade.licence_dialog, ["main", "body"]);
    }

    #[test]
    fn serializes_what_the_page_reads_without_the_comment() {
        let gaia = viewer("gaia").unwrap();
        let json = serde_json::to_value(gaia).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "view": "#pagination input[type=text]",
                "view_count": "#pagination input[type=text]",
                "block_images": true,
                "go_to": { "submit": "blur" },
            })
        );
    }
}
