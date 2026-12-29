//! The chart's frame while its data loads.
//!
//! What a chart has to know before its first frame — the room its canvas has,
//! and whether the events panel is open beside it — only the page can say.
//! Asked once the cards are drawn, the page answers after it has laid them
//! all out, and they are drawn again; asked of an empty frame while the data
//! is on its way, it answers at once and the chart is drawn once, in place.

use dioxus::prelude::*;

use super::event_panel;
use super::viewport::{ViewportRect, measured};

/// The canvas a chart opens on, as [`EmptyChart`] measured it.
#[derive(Clone, Copy, PartialEq)]
pub struct ChartCanvas {
    pub(super) rect: ViewportRect,
    pub(super) window_width: f64,
    /// Whether the events panel is collapsed.
    pub(super) panel_collapsed: bool,
}

/// The sidebar, the canvas and the events panel with nothing in them, laid
/// out as the chart's own. It restores the panel as the reader left it, then
/// says in `canvas` what room is left for the chart. `children` is what the
/// canvas shows meanwhile.
#[component]
pub fn EmptyChart(canvas: Signal<Option<ChartCanvas>>, children: Element) -> Element {
    let mut collapsed = use_signal(|| false);
    use_hook(move || {
        spawn(async move {
            let (panel_collapsed, window_width) = event_panel::restore().await;
            if panel_collapsed {
                collapsed.set(true);
            }
            let rect = measured(panel_collapsed).await;
            event_panel::settle();
            let mut canvas = canvas;
            canvas.set(Some(ChartCanvas {
                rect: rect.unwrap_or(ViewportRect::assumed()),
                window_width,
                panel_collapsed,
            }));
        });
    });
    rsx! {
        div { class: "pedigree-outer",
            div { class: "isb" }
            div { class: "pedigree-empty", {children} }
            div { class: if collapsed() { "ev-panel ev-panel-collapsed" } else { "ev-panel" } }
        }
    }
}
