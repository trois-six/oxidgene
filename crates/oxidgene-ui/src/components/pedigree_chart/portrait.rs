//! The silhouettes a card falls back on, and the portraits a chart's cards draw.

use super::*;

/// The silhouettes, embedded as the PNG files themselves.
const PORTRAIT_MALE: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/portraits/male.png"
));
const PORTRAIT_FEMALE: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/portraits/female.png"
));
const PORTRAIT_UNKNOWN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/portraits/unknown.png"
));

/// The silhouette as a data URL, for a build with no shell to serve it.
///
/// Encoded once, the first time a card asks, from the same bytes
/// [`silhouette_png`] serves, so whichever path a card takes it draws the
/// identical PNG.
pub(crate) fn default_portrait(sex: Sex) -> &'static str {
    use std::sync::LazyLock;

    static URLS: LazyLock<[String; 3]> = LazyLock::new(|| {
        [Sex::Male, Sex::Female, Sex::Unknown]
            .map(|sex| crate::utils::png_data_url(silhouette_png(sex)))
    });
    match sex {
        Sex::Male => &URLS[0],
        Sex::Female => &URLS[1],
        Sex::Unknown => &URLS[2],
    }
}

/// The silhouette's own bytes, for a shell that serves it as a file.
#[must_use]
pub fn silhouette_png(sex: Sex) -> &'static [u8] {
    match sex {
        Sex::Male => PORTRAIT_MALE,
        Sex::Female => PORTRAIT_FEMALE,
        Sex::Unknown => PORTRAIT_UNKNOWN,
    }
}

/// person_id → the picture their portrait is drawn from, built by
/// [`crate::api::ApiClient::portrait_map_for_ids`]. Absent means no portrait:
/// the card draws the silhouette rather than asking for bytes that do not
/// exist. A portrait that arrives as a region of a larger photograph carries
/// that region, and the card cuts it itself.
///
/// Kept apart from the [`PedigreeData`] and the layout: portraits arrive
/// after the pedigree. Folded into the pedigree, their arrival built a new one,
/// which laid the chart out again and redrew every card, and each picture
/// was copied into every node of the layout.
pub type Portraits = Shared<HashMap<Uuid, CroppedSource>>;

/// The portraits a chart's cards draw, provided by the chart to the pictures
/// inside it. A signal, so that portraits arriving redraw only the pictures
/// that read it — not the layout, the canvas or the cards around them.
#[derive(Clone, Copy)]
struct ChartPortraits(Signal<Option<Portraits>>);

/// Provides `portraits` to the pictures of the chart being rendered, and
/// keeps them current when a later render passes others.
pub(super) fn use_chart_portraits(portraits: Option<&Portraits>) {
    let mut provided = use_context_provider(|| ChartPortraits(Signal::new(portraits.cloned()))).0;
    if provided.peek().as_ref() != portraits {
        provided.set(portraits.cloned());
    }
}

/// The portrait of `person` among the chart's, when it has one.
pub(super) fn chart_portrait(person: Uuid) -> Option<CroppedSource> {
    let ChartPortraits(portraits) = try_use_context::<ChartPortraits>()?;
    portraits
        .read()
        .as_ref()
        .and_then(|portraits| portraits.get(&person).cloned())
}

/// A card's picture: the person's portrait, else the silhouette of their sex.
///
/// A component of its own, the only part of a card that reads the chart's
/// portraits, so their arrival redraws the pictures and nothing else.
#[component]
pub(super) fn CardPortrait(
    person: Uuid,
    sex: Sex,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Element {
    let silhouette = CroppedSource::silhouette(sex);
    let image = chart_portrait(person).unwrap_or_else(|| silhouette.clone());
    rsx! {
        CroppedSvgImage { image, x, y, width, height, fallback: silhouette }
    }
}

#[cfg(test)]
mod silhouette_tests {
    use super::*;

    /// The two platforms draw the same picture: the web inlines the embedded
    /// data URL, the desktop serves these bytes. If the decode ever stopped
    /// matching, a card would render differently depending on where it ran.
    #[test]
    fn the_served_silhouette_is_the_embedded_png() {
        for sex in [Sex::Male, Sex::Female, Sex::Unknown] {
            let bytes = silhouette_png(sex);

            assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "{sex:?} is a PNG");
            assert!(
                default_portrait(sex).starts_with("data:image/png;base64,"),
                "{sex:?} is inlined as the same PNG"
            );
        }
    }
}
