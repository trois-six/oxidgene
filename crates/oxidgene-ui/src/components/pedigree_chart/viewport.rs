//! The pan and zoom of a chart's canvas, and the fit of a layout to it.

use super::*;

pub(super) const VIEWPORT_DEFAULT_W: f64 = 800.0;
const VIEWPORT_DEFAULT_H: f64 = 600.0;
const FIT_SIDE_PADDING_RATIO: f64 = 0.05;

pub(super) const ZOOM_FACTOR: f64 = 1.2;
pub(super) const ZOOM_MIN: f64 = 0.3;
/// Four steps past the 200 % the chart used to stop at: close enough to read
/// the smallest line of a compact card on a large screen.
pub(super) const ZOOM_MAX: f64 = 4.0;
/// The tallest a card may be drawn on screen by a fit, in CSS pixels.
///
/// A fit fills the canvas, which blows a pedigree of a few cards up far
/// past the size it is read at; a cap on the scale itself cannot stop that
/// for every theme, as the themes' cards differ in size (the medieval
/// shield is drawn 162 px tall, the classic card 67 px), so a scale that
/// suits one leaves the other too large or a full five-generation chart too
/// small. The cap is on what the reader sees instead: 112 px is the shield
/// at the 69 % found comfortable, and lets a classic card reach 167 %, past
/// what a chart of many cards needs to fill a large screen. Manual zoom
/// keeps [`ZOOM_MAX`].
const FIT_MAX_CARD_HEIGHT: f64 = 112.0;

/// The canvas as the page lays it out (`viewport.js`). Its `measure` gives the
/// area actually free of the event panel.
///
/// Returns `(width, height, left, pageLeft, pageTop)` in viewport pixels,
/// where `left` is relative to the viewport's own free area (event-panel
/// overlap already carved out) and `pageLeft`/`pageTop` are the viewport
/// element's own position in page/client coordinates — cached by callers so
/// the wheel-zoom handler doesn't need its own round trip on every tick. The
/// panel overlaps the canvas rather than shrinking it below 900px, where it
/// is a drawer — so there the whole rect is fair game and only the wider
/// layout has to carve the panel out.
pub(super) const VIEWPORT: Module =
    Module::new("oxidgeneChartViewport", include_str!("viewport.js"));

/// Where the free part of the pedigree viewport sits, as last measured.
///
/// Cached rather than queried per event: a wheel gesture is a stream of small
/// updates, and an async DOM read per tick would arrive late and out of order.
/// Refreshed by every fit — which a panel resize also triggers.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct ViewportRect {
    /// Page coordinates of the viewport's top-left corner, which is what turns
    /// a pointer event's client coordinates into viewport ones.
    pub(super) page_x: f64,
    pub(super) page_y: f64,
    /// The strip left free by the events panel, in viewport coordinates.
    pub(super) left: f64,
    pub(super) width: f64,
    pub(super) height: f64,
}

impl ViewportRect {
    /// What to assume before the first measurement lands.
    pub(super) const fn assumed() -> Self {
        Self {
            page_x: 0.0,
            page_y: 0.0,
            left: 0.0,
            width: VIEWPORT_DEFAULT_W,
            height: VIEWPORT_DEFAULT_H,
        }
    }

    /// The point a zoom anchors to when it has no cursor of its own.
    ///
    /// The same point a fit centres the graph on, so zooming in and then
    /// fitting again does not slide the graph sideways.
    pub(super) const fn center(self) -> (f64, f64) {
        (self.left + self.width / 2.0, self.height / 2.0)
    }
}

/// Pan and zoom move as one value so one input event produces one reactive
/// update and the renderer never observes a half-updated transform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ViewportTransform {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) scale: f64,
}

/// The scale one step away, or `None` when the zoom is already at its limit.
pub(super) fn zoom_step(current: f64, factor: f64, max: f64) -> Option<f64> {
    let next = (current * factor).clamp(ZOOM_MIN, max.max(ZOOM_MIN));
    ((next - current).abs() > f64::EPSILON).then_some(next)
}

/// Zooms about a fixed point, leaving whatever is there where it is.
///
/// Both zoom gestures are this operation; they differ only in the point they
/// hold still. Scaling without one lets the CSS transform scale about the
/// content's own origin, so the graph slides toward a corner as it grows —
/// which is what the zoom buttons did.
pub(super) fn zoom_about(
    mut transform: Signal<ViewportTransform>,
    anchor: (f64, f64),
    new_scale: f64,
) {
    let current = transform();
    let (ax, ay) = anchor;
    transform.set(ViewportTransform {
        x: offset_holding(ax, current.x, current.scale, new_scale),
        y: offset_holding(ay, current.y, current.scale, new_scale),
        scale: new_scale,
    });
}

/// The pan offset that keeps `anchor` over the same content across a rescale.
///
/// One axis of [`zoom_about`], split out because it is the whole of the
/// behaviour and the signals around it are not.
pub(super) fn offset_holding(anchor: f64, offset: f64, old_scale: f64, new_scale: f64) -> f64 {
    let content_under_anchor = (anchor - offset) / old_scale;
    anchor - content_under_anchor * new_scale
}

/// What a fit frames: the graph's extent, and the root card it keeps in view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct FitTarget {
    pub(super) content_cx: f64,
    pub(super) content_cy: f64,
    pub(super) content_w: f64,
    pub(super) content_h: f64,
    pub(super) root_cx: f64,
    pub(super) root_cy: f64,
    /// Whether the root is at the graph's left edge, as in the lineage view:
    /// a graph too large to frame whole then starts at the left margin
    /// rather than centring the root, which would leave half the screen
    /// empty.
    pub(super) root_at_left: bool,
    /// Drawn height of one of the chart's cards, in content units: a fit
    /// never draws it taller than [`FIT_MAX_CARD_HEIGHT`] on screen.
    pub(super) card_h: f64,
}

impl FitTarget {
    pub(super) fn of(layout: &PedigreeLayout, metrics: &PedigreeMetrics) -> Self {
        Self {
            content_cx: layout.content_cx,
            content_cy: layout.content_cy,
            content_w: layout.content_w,
            content_h: layout.content_h,
            root_cx: layout.root_cx,
            root_cy: layout.root_cy,
            root_at_left: false,
            card_h: metrics.inner_h,
        }
    }

    /// The largest scale a fit may choose: the one drawing a card
    /// [`FIT_MAX_CARD_HEIGHT`] tall, within the manual zoom range.
    fn max_scale(self) -> f64 {
        (FIT_MAX_CARD_HEIGHT / self.card_h.max(1.0)).clamp(ZOOM_MIN, ZOOM_MAX)
    }
}

/// The transform that fits `target` into the free part of `rect`.
///
/// A graph that fits fills the free canvas, margins kept, unless that would
/// draw its cards taller than [`FIT_MAX_CARD_HEIGHT`]: a graph of a few
/// cards stops there, centred. One that does not fit — a deep pedigree
/// already at the smallest scale — is centred on the root card instead: that
/// person is who the user asked to see, and centring the graph's middle could
/// leave them off screen entirely. A graph whose root is its left edge (the
/// lineage view) keeps the root centred vertically only: if it is wider than
/// the screen it starts at the left margin, else it is centred across.
fn fit_transform(rect: ViewportRect, target: FitTarget) -> ViewportTransform {
    let side_padding = rect.width * FIT_SIDE_PADDING_RATIO;
    let fit_w = (rect.width - 2.0 * side_padding).max(1.0);
    let fit_h = (rect.height * (1.0 - 2.0 * FIT_SIDE_PADDING_RATIO)).max(1.0);
    let whole = (fit_w / target.content_w).min(fit_h / target.content_h);
    let scale = whole.clamp(ZOOM_MIN, target.max_scale());
    let (center_x, center_y) = rect.center();
    let (x, focus_y) = if whole >= ZOOM_MIN {
        (center_x - target.content_cx * scale, target.content_cy)
    } else if !target.root_at_left {
        (center_x - target.root_cx * scale, target.root_cy)
    } else if target.content_w * scale <= fit_w {
        (center_x - target.content_cx * scale, target.root_cy)
    } else {
        let content_left = target.content_cx - target.content_w / 2.0;
        (
            rect.left + side_padding - content_left * scale,
            target.root_cy,
        )
    };
    ViewportTransform {
        x,
        y: center_y - focus_y * scale,
        scale,
    }
}

/// Scales and pans the canvas so the graph sits inside the free area.
///
/// Shared by the initial/root-change fit and by the fit-screen button, which
/// held byte-identical copies of the measurement script and the arithmetic
/// below.
pub(super) async fn fit_graph_in_viewport(
    mut transform: Signal<ViewportTransform>,
    mut viewport_rect: Signal<ViewportRect>,
    target: FitTarget,
) {
    let Ok(val) = VIEWPORT.call("measure", &[]).await else {
        return;
    };
    let vw = val
        .get(0)
        .and_then(|v| v.as_f64())
        .unwrap_or(VIEWPORT_DEFAULT_W);
    let vh = val
        .get(1)
        .and_then(|v| v.as_f64())
        .unwrap_or(VIEWPORT_DEFAULT_H);
    let vx = val.get(2).and_then(|v| v.as_f64()).unwrap_or(0.0);
    let page_x = val.get(3).and_then(|v| v.as_f64()).unwrap_or(0.0);
    let page_y = val.get(4).and_then(|v| v.as_f64()).unwrap_or(0.0);
    let rect = ViewportRect {
        page_x,
        page_y,
        left: vx,
        width: vw,
        height: vh,
    };
    viewport_rect.set(rect);
    transform.set(fit_transform(rect, target));
}

/// The only subtree that reacts to direct pan and zoom updates.
///
/// Keeping these signal reads out of [`PedigreeChart`] prevents every pointer
/// event from rebuilding the layout, cards and events panel just to change one
/// CSS transform.
#[component]
pub(super) fn PedigreeTransform(
    transform: Signal<ViewportTransform>,
    animating: Signal<bool>,
    children: Element,
) -> Element {
    let current = transform();
    let transform = format!(
        "translate({}px, {}px) scale({})",
        current.x, current.y, current.scale
    );
    let class = if animating() {
        "pedigree-inner pedigree-animated"
    } else {
        "pedigree-inner"
    };

    rsx! {
        div {
            class,
            style: "transform: {transform};",
            {children}
        }
    }
}

/// Zoom readout isolated from the chart's layout and card rendering.
#[component]
pub(super) fn PedigreeZoomValue(transform: Signal<ViewportTransform>) -> Element {
    let zoom_pct = (transform().scale * 100.0) as u32;
    rsx! { span { class: "isb-zoom-val", "{zoom_pct}%" } }
}

/// Stable component boundary between the reactive transform and the large SVG.
/// Its child is produced by `PedigreeChart`, which does not rerender during
/// direct manipulation, so transform updates can stop at this component node.
#[component]
pub(super) fn PedigreeScene(children: Element) -> Element {
    children
}

#[cfg(test)]
mod zoom_tests {
    use super::super::geometry_golden_tests::{Fixture, id};
    use super::*;

    fn fit_rect() -> ViewportRect {
        ViewportRect {
            page_x: 0.0,
            page_y: 0.0,
            left: 0.0,
            width: 1600.0,
            height: 900.0,
        }
    }

    #[test]
    fn a_graph_that_fits_is_framed_whole() {
        let target = FitTarget {
            content_cx: 500.0,
            content_cy: 300.0,
            content_w: 1000.0,
            content_h: 600.0,
            root_cx: 900.0,
            root_cy: 550.0,
            root_at_left: false,
            card_h: PedigreeMetrics::CLASSIC.inner_h,
        };
        let fit = fit_transform(fit_rect(), target);
        let (cx, cy) = fit_rect().center();
        assert!((fit.x + target.content_cx * fit.scale - cx).abs() < 1e-9);
        assert!((fit.y + target.content_cy * fit.scale - cy).abs() < 1e-9);
    }

    /// A canvas of the size the fit cap was chosen on.
    fn screen_rect() -> ViewportRect {
        ViewportRect {
            height: 1000.0,
            ..fit_rect()
        }
    }

    /// The tree view of person 1, laid out with `theme`, and its fit on a
    /// [`screen_rect`].
    fn fitted(
        data: &PedigreeData,
        theme: &PedigreeTheme,
        ancestor_levels: usize,
    ) -> (PedigreeLayout, ViewportTransform) {
        let layout = compute_layout(
            id(1),
            data,
            None,
            &HashSet::new(),
            PedigreeLayoutOptions::full(ancestor_levels, 1),
            theme,
        );
        let fit = fit_transform(screen_rect(), FitTarget::of(&layout, &theme.metrics));
        (layout, fit)
    }

    /// The scale that would fill the free canvas, margins kept.
    fn filling_scale(rect: ViewportRect, layout: &PedigreeLayout) -> f64 {
        let free = 1.0 - 2.0 * FIT_SIDE_PADDING_RATIO;
        (rect.width * free / layout.content_w).min(rect.height * free / layout.content_h)
    }

    /// A small tree is not blown up to fill the canvas: its cards stop at
    /// the largest on-screen height, and it stays centred.
    #[test]
    fn a_small_graph_is_capped_and_centred() {
        let target = FitTarget {
            content_cx: 300.0,
            content_cy: 200.0,
            content_w: 600.0,
            content_h: 400.0,
            root_cx: 300.0,
            root_cy: 350.0,
            root_at_left: false,
            card_h: 80.0,
        };
        let fit = fit_transform(fit_rect(), target);
        assert!((target.card_h * fit.scale - FIT_MAX_CARD_HEIGHT).abs() < 1e-9);
        let (cx, cy) = fit_rect().center();
        assert!((fit.x + target.content_cx * fit.scale - cx).abs() < 1e-9);
        assert!((fit.y + target.content_cy * fit.scale - cy).abs() < 1e-9);
    }

    /// Shield cards, a couple with two empty parent slots: filling the canvas
    /// would draw them at more than 200 %. The fit stops at the card cap,
    /// and frames the whole extent — the "⋮" trigger under the selected card
    /// included — inside the canvas with its margins.
    #[test]
    fn a_shield_couple_with_empty_parents_is_capped_and_fully_framed() {
        let mut f = Fixture::default();
        f.person(1, Sex::Male, "Root", "Branch_A")
            .person(8, Sex::Female, "Spouse_1", "Branch_E");
        f.family(103, &[1, 8], &[]);
        let data = f.build();
        let theme = &PedigreeTheme::MEDIEVAL;
        let (layout, fit) = fitted(&data, theme, 1);
        let m = &theme.metrics;
        let trigger_bottom = layout.root_cy - m.card_h / 2.0
            + m.card_h
            + theme.card.menu_gap
            + 2.0 * theme.card.menu_r;
        let content_bottom = layout.content_cy + layout.content_h / 2.0;
        assert!(
            content_bottom >= trigger_bottom - 1e-9,
            "the menu trigger is framed"
        );

        let rect = screen_rect();
        assert!(
            filling_scale(rect, &layout) > 2.0,
            "filling would blow it up"
        );
        assert!((m.inner_h * fit.scale - FIT_MAX_CARD_HEIGHT).abs() < 1e-9);
        assert!((fit.scale - 0.69).abs() < 0.005, "{}", fit.scale);
        let top = fit.y + (layout.content_cy - layout.content_h / 2.0) * fit.scale;
        let bottom = fit.y + content_bottom * fit.scale;
        let margin = rect.height * FIT_SIDE_PADDING_RATIO;
        assert!(top >= margin - 1e-9 && bottom <= rect.height - margin + 1e-9);
    }

    /// Shield cards, two parents and their three children with four empty
    /// grandparent slots: filling the canvas would draw them near 150 %, and
    /// the fit stops at the card cap — 69 %, the size found comfortable.
    #[test]
    fn a_few_shield_cards_stop_at_the_card_cap() {
        let mut f = Fixture::default();
        f.person(1, Sex::Male, "Root", "Branch_A")
            .person(2, Sex::Male, "Father", "Branch_A")
            .person(3, Sex::Female, "Mother", "Branch_B")
            .person(4, Sex::Female, "Sibling_1", "Branch_A")
            .person(5, Sex::Male, "Sibling_2", "Branch_A");
        f.family(100, &[2, 3], &[1, 4, 5]);
        let data = f.build();
        let theme = &PedigreeTheme::MEDIEVAL;
        let (layout, fit) = fitted(&data, theme, 2);
        assert!(filling_scale(screen_rect(), &layout) > 1.4);
        assert!((theme.metrics.inner_h * fit.scale - FIT_MAX_CARD_HEIGHT).abs() < 1e-9);
        assert!((fit.scale - 0.69).abs() < 0.005, "{}", fit.scale);
    }

    /// Classic cards, five full generations (31 cards, 16 on the top row):
    /// the cap is far above the scale that fills the canvas, so the chart
    /// fills it, and is not stopped at a fixed scale.
    #[test]
    fn five_generations_of_classic_cards_fill_the_canvas() {
        let mut f = Fixture::default();
        for n in 1..=31_u128 {
            let sex = if n == 1 || n % 2 == 0 {
                Sex::Male
            } else {
                Sex::Female
            };
            f.person(n, sex, &format!("Given_{n}"), &format!("Branch_{n}"));
        }
        for n in 1..=15_u128 {
            f.family(1_000 + n, &[2 * n, 2 * n + 1], &[n]);
        }
        let data = f.build();
        let theme = &PedigreeTheme::CLASSIC;
        let (layout, fit) = fitted(&data, theme, 4);
        let fill = filling_scale(screen_rect(), &layout);
        assert!((fit.scale - fill).abs() < 1e-9, "{} vs {fill}", fit.scale);
        assert!(fit.scale > 0.9, "{}", fit.scale);
        assert!(theme.metrics.inner_h * fit.scale < FIT_MAX_CARD_HEIGHT);
    }

    /// A graph larger than the canvas is still shrunk to fit, below the cap.
    #[test]
    fn a_large_graph_is_shrunk_to_fit() {
        let target = FitTarget {
            content_cx: 2_000.0,
            content_cy: 1_000.0,
            content_w: 4_000.0,
            content_h: 2_000.0,
            root_cx: 2_000.0,
            root_cy: 1_000.0,
            root_at_left: false,
            card_h: PedigreeMetrics::CLASSIC.inner_h,
        };
        let fit = fit_transform(fit_rect(), target);
        assert!(fit.scale < target.max_scale() && fit.scale > ZOOM_MIN);
        assert!(target.content_h * fit.scale <= fit_rect().height);
        assert!(target.content_w * fit.scale <= fit_rect().width + 1e-9);
    }

    /// A deep pedigree cannot be framed whole at the smallest scale; the
    /// person it is centred on — the one just searched for — must then be in
    /// the middle, not wherever the middle of the graph happens to fall.
    #[test]
    fn a_graph_too_wide_to_fit_is_centred_on_its_root() {
        let target = FitTarget {
            content_cx: 40_000.0,
            content_cy: 700.0,
            content_w: 80_000.0,
            content_h: 1_400.0,
            root_cx: 61_234.0,
            root_cy: 1_100.0,
            root_at_left: false,
            card_h: PedigreeMetrics::CLASSIC.inner_h,
        };
        let fit = fit_transform(fit_rect(), target);
        assert_eq!(fit.scale, ZOOM_MIN);
        let (cx, cy) = fit_rect().center();
        assert!((fit.x + target.root_cx * fit.scale - cx).abs() < 1e-9);
        assert!((fit.y + target.root_cy * fit.scale - cy).abs() < 1e-9);
    }

    /// A lineage too tall to frame whole keeps its root centred vertically,
    /// but its left edge — where the root is — starts at the left margin
    /// when it is wider than the screen, and is centred when it is not.
    #[test]
    fn a_graph_rooted_at_its_left_edge_starts_at_the_left_margin() {
        let rect = fit_rect();
        let wide = FitTarget {
            content_cx: 3_000.0,
            content_cy: 20_000.0,
            content_w: 6_000.0,
            content_h: 40_000.0,
            root_cx: 100.0,
            root_cy: 20_000.0,
            root_at_left: true,
            card_h: PedigreeMetrics::CLASSIC.inner_h,
        };
        let fit = fit_transform(rect, wide);
        assert_eq!(fit.scale, ZOOM_MIN);
        let margin = rect.width * FIT_SIDE_PADDING_RATIO;
        assert!(
            (fit.x - rect.left - margin).abs() < 1e-9,
            "left edge at the margin"
        );
        let (cx, cy) = rect.center();
        assert!((fit.y + wide.root_cy * fit.scale - cy).abs() < 1e-9);
        let narrow = FitTarget {
            content_w: 3_000.0,
            content_cx: 1_500.0,
            ..wide
        };
        let fit = fit_transform(rect, narrow);
        assert!(
            (fit.x + narrow.content_cx * fit.scale - cx).abs() < 1e-9,
            "centred across"
        );
    }

    /// A zoom holds one point still — that is the whole of what it promises.
    ///
    /// The wheel anchors to the cursor, the buttons to the middle of the
    /// viewport. Neither was checked, and the buttons quietly anchored to
    /// nothing at all: they set the scale and left the pan alone, so the CSS
    /// transform scaled about the content's own origin and the graph crept
    /// toward a corner one click at a time.
    #[test]
    fn a_zoom_leaves_the_content_under_its_anchor_where_it_was() {
        let cases = [
            // (anchor, offset, old scale, new scale)
            (400.0, -120.0, 1.0, ZOOM_FACTOR),
            (400.0, -120.0, 1.0, 1.0 / ZOOM_FACTOR),
            (0.0, 37.5, 0.8, 1.6),
            (1280.0, -940.0, 1.75, 0.35),
        ];
        for (anchor, offset, old_scale, new_scale) in cases {
            let moved = offset_holding(anchor, offset, old_scale, new_scale);
            let before = (anchor - offset) / old_scale;
            let after = (anchor - moved) / new_scale;
            assert!(
                (before - after).abs() < 1e-9,
                "anchor {anchor} at {old_scale}x->{new_scale}x: the content under it \
                 moved from {before} to {after}"
            );
        }
    }

    /// The buttons anchor where a fit centres, so the two agree.
    ///
    /// The free area is the viewport minus the events panel, which is why the
    /// centre is measured from `left`/`width` rather than from the element.
    #[test]
    fn the_button_anchor_is_the_middle_of_the_free_area() {
        let rect = ViewportRect {
            page_x: 46.0,
            page_y: 64.0,
            left: 0.0,
            width: 900.0,
            height: 600.0,
        };
        assert_eq!(rect.center(), (450.0, 300.0));

        // A fit puts the graph's centre on that point; zooming from there must
        // leave it there, which is what a viewer means by "zoom in".
        let content_cx = 512.0;
        let (center_x, _) = rect.center();
        let offset = center_x - content_cx * 1.0;
        let zoomed = offset_holding(center_x, offset, 1.0, ZOOM_FACTOR);
        assert!(
            (center_x - (content_cx * ZOOM_FACTOR + zoomed)).abs() < 1e-9,
            "the graph's centre left the middle of the viewport"
        );
    }

    /// Nothing happens at the ends of the range, so the pan is left alone too.
    #[test]
    fn a_zoom_at_its_limit_is_not_a_zoom() {
        assert_eq!(zoom_step(ZOOM_MAX, ZOOM_FACTOR, ZOOM_MAX), None);
        assert_eq!(zoom_step(ZOOM_MIN, 1.0 / ZOOM_FACTOR, ZOOM_MAX), None);
        assert_eq!(zoom_step(1.0, ZOOM_FACTOR, ZOOM_MAX), Some(ZOOM_FACTOR));
        assert_eq!(
            zoom_step(ZOOM_MAX / ZOOM_FACTOR * 1.5, ZOOM_FACTOR, ZOOM_MAX),
            Some(ZOOM_MAX),
            "a step past the top must land on the limit, not overshoot it"
        );
    }
}
