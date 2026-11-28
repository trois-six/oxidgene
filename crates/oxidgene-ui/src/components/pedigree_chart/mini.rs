//! The miniature of a pedigree, for the profile and the search results, and the view swatches.

use super::*;

/// Preferred maximum scale for [`MiniPedigree`] — not user-adjustable.
const MINI_PEDIGREE_SCALE: f64 = 0.8;

/// Bottom padding (viewport px) kept below the root card when it's anchored
/// near the bottom of the canvas (no descendants to show underneath it).
const MINI_PEDIGREE_BOTTOM_MARGIN: f64 = 20.0;

/// Vertical target for a bottom-anchored root card.
///
/// `root_cy` is the card centre, so the theme's scaled half-height must also
/// be reserved. Treating this margin as the centre offset clips tall themes.
fn mini_pedigree_root_target_y(viewport_height: f64, scale: f64, theme: &PedigreeTheme) -> f64 {
    viewport_height - theme.metrics.card_h * scale / 2.0 - MINI_PEDIGREE_BOTTOM_MARGIN
}

/// Largest scale that keeps the whole fragment inside its static viewport.
///
/// Width is measured around the root rather than the content centre so the
/// selected person stays centered even when siblings make the graph uneven.
fn mini_pedigree_fit_scale(
    viewport_width: f64,
    viewport_height: f64,
    preferred_scale: f64,
    content_cx: f64,
    content_w: f64,
    content_h: f64,
    root_cx: f64,
) -> f64 {
    let content_left = content_cx - content_w / 2.0;
    let content_right = content_cx + content_w / 2.0;
    let half_width = (root_cx - content_left)
        .max(content_right - root_cx)
        .max(0.5);
    let available_width = (viewport_width - 2.0 * MINI_PEDIGREE_BOTTOM_MARGIN).max(1.0);
    let available_height = (viewport_height - 2.0 * MINI_PEDIGREE_BOTTOM_MARGIN).max(1.0);

    preferred_scale
        .min(available_width / (2.0 * half_width))
        .min(available_height / content_h.max(1.0))
}

/// Where a [`MiniPedigree`] fragment sits in a viewport of `width` × `height`:
/// scaled to fit (up to `preferred_scale`), the root card centred
/// horizontally, and either centred vertically or, with no descendants
/// below it, anchored near the bottom so the ancestor rows use the height.
fn mini_pedigree_transform(
    width: f64,
    height: f64,
    preferred_scale: f64,
    layout: &PedigreeLayout,
    anchor_bottom: bool,
    theme: &PedigreeTheme,
) -> MiniPedigreeTransformValue {
    let scale = mini_pedigree_fit_scale(
        width,
        height,
        preferred_scale,
        layout.content_cx,
        layout.content_w,
        layout.content_h,
        layout.root_cx,
    );
    let target_y = if anchor_bottom {
        mini_pedigree_root_target_y(height, scale, theme)
    } else {
        height / 2.0
    };
    MiniPedigreeTransformValue {
        x: width / 2.0 - layout.root_cx * scale,
        y: target_y - layout.root_cy * scale,
        scale,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct MiniPedigreeTransformValue {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) scale: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct MiniPedigreeTooltipValue {
    pub(super) name: String,
    pub(super) lifespan: String,
    pub(super) pointer: Option<MiniPedigreeTooltipPointer>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct MiniPedigreeTooltipPointer {
    pub(super) x: f64,
    pub(super) y: f64,
    opens_right: bool,
    opens_below: bool,
}

/// Isolates the mini-pedigree's one-time centering from its SVG scene.
#[component]
fn MiniPedigreeTransform(
    transform: Signal<MiniPedigreeTransformValue>,
    children: Element,
) -> Element {
    let current = transform();
    let transform = format!(
        "translate({}px, {}px) scale({})",
        current.x, current.y, current.scale
    );

    rsx! {
        div {
            class: "mini-pedigree-inner",
            style: "transform: {transform};",
            {children}
        }
    }
}

/// Screen-sized identity text for a mini-pedigree card.
///
/// This component alone subscribes to hover changes, so showing the tooltip
/// does not rebuild or diff the scaled SVG scene behind it.
#[component]
fn MiniPedigreeTooltip(hovered: Signal<Option<MiniPedigreeTooltipValue>>) -> Element {
    let Some(value) = hovered() else {
        return rsx! {};
    };
    let (class, style) = value.pointer.map_or_else(
        || ("mini-pedigree-tooltip".to_string(), String::new()),
        |pointer| {
            let horizontal = if pointer.opens_right {
                "mini-pedigree-tooltip-right"
            } else {
                "mini-pedigree-tooltip-left"
            };
            let vertical = if pointer.opens_below {
                "mini-pedigree-tooltip-below"
            } else {
                "mini-pedigree-tooltip-above"
            };
            (
                format!(
                    "mini-pedigree-tooltip mini-pedigree-tooltip-pointer {horizontal} {vertical}"
                ),
                format!(
                    "--mini-tooltip-x: {}px; --mini-tooltip-y: {}px;",
                    pointer.x, pointer.y
                ),
            )
        },
    );

    rsx! {
        div { class, style, role: "tooltip",
            div { class: "mini-pedigree-tooltip-name", "{value.name}" }
            if !value.lifespan.is_empty() {
                div { class: "mini-pedigree-tooltip-dates", "{value.lifespan}" }
            }
        }
    }
}

/// Props for [`MiniPedigree`] — a small pedigree fragment, focused and
/// centered on `root_person_id`, for embedding outside the main tree canvas
/// (e.g. on the person detail page). Its viewport is static and its scale is
/// fitted up to the preferred maximum (see `MINI_PEDIGREE_SCALE`).
#[derive(Props, Clone, PartialEq)]
pub struct MiniPedigreeProps {
    pub root_person_id: Uuid,
    pub data: SharedPedigree,
    pub ancestor_levels: usize,
    pub descendant_levels: usize,
    /// Called when the user clicks a person card (navigate to their page).
    /// Empty ancestor/descendant slots are not clickable.
    pub on_person_navigate: EventHandler<Uuid>,
    /// Preferred maximum scale; defaults to `MINI_PEDIGREE_SCALE`. The
    /// fragment reduces it as needed to fit, and embedders can request a
    /// denser maximum (e.g. search-result grid cells).
    #[props(default = MINI_PEDIGREE_SCALE)]
    pub scale: f64,
    /// Which theme to draw with, when the caller wants to decide rather than
    /// follow the viewer's preference — a settings preview showing each
    /// option as itself, for instance. `None` means the default theme.
    #[props(default)]
    pub theme: Option<&'static PedigreeTheme>,
    /// The portraits the cards draw; `None` draws silhouettes.
    #[props(default)]
    pub portraits: Option<Portraits>,
}

/// Keeps `viewport` at the element's content size, once it has one.
fn record_viewport(mut viewport: Signal<Option<(f64, f64)>>, evt: &Event<ResizeData>) {
    let Ok(size) = evt.get_content_box_size() else {
        return;
    };
    let measured = Some((size.width, size.height));
    if size.width > 0.0 && size.height > 0.0 && *viewport.peek() != measured {
        viewport.set(measured);
    }
}

/// Where a tooltip shown at client point `(x, y)` stands, opening towards
/// the larger side of a screen `screen_width` wide.
pub(super) fn tooltip_pointer(x: f64, y: f64, screen_width: f64) -> MiniPedigreeTooltipPointer {
    MiniPedigreeTooltipPointer {
        x,
        y,
        opens_right: x < screen_width / 2.0,
        opens_below: y < 72.0,
    }
}

/// The tooltip of a mini pedigree: the card it is shown for, if any, and the
/// width of the screen it opens on.
#[derive(Clone, Copy)]
pub(super) struct MiniTooltip {
    pub(super) hovered: Signal<Option<MiniPedigreeTooltipValue>>,
    pub(super) screen_width: Signal<f64>,
}

/// The connectors of one side of a tree, keyed by `side` and their index; a
/// ruled one drawn twice, as a band with a lighter core.
pub(super) fn connector_paths<'a>(
    links: impl Iterator<Item = (usize, &'a String)>,
    side: &str,
    double_ruled: bool,
) -> Element {
    rsx! {
        for (si, path) in links {
            path { key: "{side}l-{si}", d: "{path}", class: "pedigree-connector-path", fill: "none" }
            if double_ruled {
                path { key: "{side}lc-{si}", d: "{path}", class: "pedigree-connector-core", fill: "none" }
            }
        }
    }
}

/// The persons of `data` no chart action reaches, worked out once per
/// pedigree.
pub(super) fn use_sealed(data: &SharedPedigree) -> Memo<HashSet<Uuid>> {
    let data = crate::utils::use_synced(data.clone());
    use_memo(move || data.read().sealed())
}

/// A small static pedigree fragment (e.g. "parents & grandparents"), always
/// centered on `root_person_id` and fitted to its viewport. Reuses the same
/// layout engine and card renderer as the full interactive [`PedigreeChart`].
#[component]
pub fn MiniPedigree(props: MiniPedigreeProps) -> Element {
    let i18n = use_i18n();
    let selected_person_id = use_signal(|| props.root_person_id);
    let actions = ChartActions {
        selected_person_id,
        on_person_navigate: props.on_person_navigate,
        on_person_click: EventHandler::new(|_: (Uuid, f64, f64)| {}),
        on_empty_slot: EventHandler::new(|_: (Uuid, bool)| {}),
        menu: false,
        sealed: use_sealed(&props.data),
        adds: false,
        menu_open: None,
        press: use_signal(|| 0),
    };
    let preferred_scale = props.scale;
    use_chart_portraits(props.portraits.as_ref());
    let preferred = crate::prefs::use_pedigree_theme();
    let theme = props.theme.unwrap_or_else(|| preferred.theme());
    // A ruled line is drawn as a band with a lighter core, the way an
    // engraver lays one down; a Bézier one stays a single hairline.
    let double_ruled = theme.link_style == crate::components::pedigree_theme::LinkStyle::Ruled;

    let mut transform = use_signal(|| MiniPedigreeTransformValue {
        x: 0.0,
        y: 0.0,
        scale: preferred_scale,
    });
    let hovered_person = use_signal(|| None::<MiniPedigreeTooltipValue>);
    // This fragment's own viewport, measured by a resize observer: several
    // fragments can share a page, and a column can narrow or widen after
    // the first render, so neither a page-wide lookup nor a one-time
    // measurement fits them.
    let viewport = use_signal(|| None::<(f64, f64)>);
    let mut window_width = use_signal(|| 0.0_f64);

    let layout = crate::ui_observability::measure_ui("pedigree_layout.mini", || {
        compute_layout(
            props.root_person_id,
            &props.data,
            None,
            &HashSet::new(),
            PedigreeLayoutOptions::mini(props.ancestor_levels, props.descendant_levels),
            theme,
        )
    });

    // Refit on every render that changes the answer: a new root, new data,
    // or a new viewport size. Only `MiniPedigreeTransform` reads the signal,
    // so writing it here redraws the transform, not this scene.
    // (`desc_nodes` always contains at least the root card itself, even at
    // descendant_levels == 0, so the prop decides the bottom anchoring.)
    let measured = viewport();
    let fitted = measured.map(|(width, height)| {
        mini_pedigree_transform(
            width,
            height,
            preferred_scale,
            &layout,
            props.descendant_levels == 0,
            theme,
        )
    });
    if let Some(fitted) = fitted.filter(|fitted| *transform.peek() != *fitted) {
        transform.set(fitted);
    }
    // Hidden until measured, rather than drawn once at the origin.
    let pending = if measured.is_some() {
        ""
    } else {
        "mini-pedigree-pending "
    };
    let viewport_class = format!("mini-pedigree {pending}{}", theme.viewport_class);
    let card = CardContext {
        root_person_id: props.root_person_id,
        actions,
        empty_slots_open: false,
        mini_tooltip: Some(MiniTooltip {
            hovered: hovered_person,
            screen_width: window_width,
        }),
        theme,
        i18n,
        second_root: false,
    };
    let desc_card = CardContext {
        second_root: true,
        ..card
    };

    rsx! {
        div {
            class: viewport_class,
            onmounted: move |_| async move {
                if let Some(width) = crate::browser::page::window_width().await {
                    window_width.set(width);
                }
            },
            onresize: move |evt: Event<ResizeData>| record_viewport(viewport, &evt),
            MiniPedigreeTransform { transform,
                PedigreeScene {
                    svg {
                        width: "{layout.total_w}",
                        height: "{layout.total_h}",
                        "viewBox": "0 0 {layout.total_w} {layout.total_h}",
                        style: "display: block; overflow: visible;",
                        g { transform: "translate({layout.main_tx},{layout.main_ty})",
                            g {
                                {connector_paths(layout.asc_links.iter().enumerate(), "a", double_ruled)}
                                for (ni, node) in layout.asc_nodes.iter().enumerate() {
                                    {render_pedigree_card(node, "an", ni, &card)}
                                }
                            }
                            if props.descendant_levels > 0 {
                                g {
                                    transform: "translate({layout.desc_tx},{layout.desc_ty})",
                                    {connector_paths(layout.desc_links.iter().enumerate(), "d", double_ruled)}
                                    for (ni, node) in layout.desc_nodes.iter().enumerate() {
                                        {render_pedigree_card(node, "dn", ni, &desc_card)}
                                    }
                                }
                            }
                        }
                    }
                }
            }
            MiniPedigreeTooltip { hovered: hovered_person }
        }
    }
}

/// A miniature of a tree view drawing, for the view picker in the settings.
///
/// The circular views draw their own rings and segments, three generations
/// deep, so the picture cannot drift from the chart; the tree is a schematic
/// of parents above the root and children below it.
#[component]
pub fn PedigreeViewSwatch(view: PedigreeView) -> Element {
    match view {
        PedigreeView::Tree => rsx! {
            svg {
                class: "ped-theme-swatch ped-view-swatch",
                "viewBox": "0 0 120 68",
                "preserveAspectRatio": "xMidYMid meet",
                "aria-hidden": "true",
                rect { x: "0", y: "0", width: "120", height: "68", style: "fill:var(--pn-swatch-bg,transparent)" }
                path { class: "pedigree-connector-path", d: "M54,14 H66 M60,14 V30 M60,42 V47 M36,47 H84 M36,47 V52 M84,47 V52" }
                for (i, (x, y)) in [(18.0, 8.0), (66.0, 8.0), (42.0, 30.0), (18.0, 52.0), (66.0, 52.0)].into_iter().enumerate() {
                    rect {
                        key: "{i}",
                        x: "{x}", y: "{y}", width: "36", height: "12", rx: "2",
                        style: if i == 2 { "fill:var(--pn-root-bg);stroke:var(--pn-border)" } else { "fill:var(--pn-bg);stroke:var(--pn-border)" },
                    }
                }
            }
        },
        PedigreeView::Wheel => circular::swatch(circular::ChartArc::WHEEL),
        PedigreeView::Fan => circular::swatch(circular::ChartArc::FAN),
        PedigreeView::DescendantWheel => circular::swatch(circular::ChartArc::DESCENDANT_WHEEL),
        PedigreeView::DescendantFan => circular::swatch(circular::ChartArc::DESCENDANT_FAN),
        PedigreeView::Lineage => lineage::swatch(),
        PedigreeView::DescendantLineage => lineage::descendant_lineage_swatch(),
        PedigreeView::Hourglass => lineage::hourglass_swatch(),
        PedigreeView::Bowtie => lineage::bowtie_swatch(),
    }
}

#[cfg(test)]
mod mini_pedigree_tests {
    use super::*;

    /// The profile's mini-pedigree height, as its stylesheet sets it.
    const MINI_PEDIGREE_VIEWPORT_H: f64 = 280.0;

    fn layout_around_root(content_w: f64, content_h: f64) -> PedigreeLayout {
        PedigreeLayout {
            root_cx: content_w / 2.0,
            root_cy: content_h / 2.0,
            content_cx: content_w / 2.0,
            content_w,
            content_h,
            ..PedigreeLayout::default()
        }
    }

    #[test]
    fn a_narrower_viewport_shrinks_the_fragment_and_keeps_the_root_centred() {
        let theme = &PedigreeTheme::CLASSIC;
        let layout = layout_around_root(theme.metrics.card_w * 4.0, theme.metrics.card_h * 2.0);
        let wide = mini_pedigree_transform(1200.0, 280.0, 0.8, &layout, false, theme);
        let narrow = mini_pedigree_transform(300.0, 280.0, 0.8, &layout, false, theme);

        assert!(narrow.scale < wide.scale);
        for (width, fitted) in [(1200.0, wide), (300.0, narrow)] {
            let root_x = fitted.x + layout.root_cx * fitted.scale;
            assert!((root_x - width / 2.0).abs() < 1e-9, "{width}");
            assert!(layout.content_w * fitted.scale <= width, "{width}");
        }
    }

    #[test]
    fn bottom_anchored_root_keeps_the_same_margin_for_every_theme() {
        for (name, theme) in [
            ("classic", &PedigreeTheme::CLASSIC),
            ("medieval", &PedigreeTheme::MEDIEVAL),
        ] {
            let target_y =
                mini_pedigree_root_target_y(MINI_PEDIGREE_VIEWPORT_H, MINI_PEDIGREE_SCALE, theme);
            let card_bottom = target_y + theme.metrics.card_h * MINI_PEDIGREE_SCALE / 2.0;
            let margin = MINI_PEDIGREE_VIEWPORT_H - card_bottom;

            assert_eq!(margin, MINI_PEDIGREE_BOTTOM_MARGIN, "{name}");
        }
    }

    #[test]
    fn three_ancestor_rows_fit_at_the_largest_available_scale() {
        for (context, viewport_height, preferred_scale) in [
            ("profile", MINI_PEDIGREE_VIEWPORT_H, MINI_PEDIGREE_SCALE),
            ("grid", 210.0, 0.5),
        ] {
            for (theme_name, theme) in [
                ("classic", &PedigreeTheme::CLASSIC),
                ("medieval", &PedigreeTheme::MEDIEVAL),
            ] {
                let content_w = theme.metrics.card_w * 4.0;
                let content_h = theme.metrics.card_h * 3.0;
                let content_cx = content_w / 2.0;
                let scale = mini_pedigree_fit_scale(
                    1200.0,
                    viewport_height,
                    preferred_scale,
                    content_cx,
                    content_w,
                    content_h,
                    content_cx,
                );
                let available_height = viewport_height - 2.0 * MINI_PEDIGREE_BOTTOM_MARGIN;

                assert!(
                    content_h * scale <= available_height + f64::EPSILON,
                    "{context} {theme_name}"
                );
                assert!(scale <= preferred_scale, "{context} {theme_name}");
            }
        }
    }
}
