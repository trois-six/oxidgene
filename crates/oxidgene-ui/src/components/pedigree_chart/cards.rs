//! What one card draws: its geometry, its outline, its text, and what it answers to.

use super::*;

/// CSS variable for the gender-coded card border stroke.
pub(super) fn gender_stroke(sex: Sex) -> &'static str {
    match sex {
        Sex::Male => "var(--pn-male-line)",
        Sex::Female => "var(--pn-female-line)",
        _ => "var(--pn-border)",
    }
}

/// CSS variable for the card background fill.
pub(super) fn card_bg(is_focus: bool, is_sibling: bool) -> &'static str {
    if is_focus {
        "var(--pn-root-bg)"
    } else if is_sibling {
        "var(--pn-spouse-bg)"
    } else {
        "var(--pn-bg)"
    }
}

/// The widest text a card's name column can hold, in pixels.
///
/// The compact column is whatever the compact rectangle has left after the
/// text indent, so a theme that narrows its compact card narrows this with it
/// rather than letting the names run past the frame.
pub(super) fn text_max_width(is_compact: bool, theme: &PedigreeTheme) -> f32 {
    if is_compact {
        theme.card.text_max_width_compact
    } else {
        theme.card.text_max_width_full
    }
}

/// Where everything inside one card goes, for the theme that is drawing it.
///
/// Pure: the same node and theme always give the same numbers and strings,
/// which is what lets a test pin a card's interior without rendering it. The
/// `rsx!` below only places what this decided, so the two themes share one
/// renderer and differ in data rather than in code.
pub(super) struct CardGeometry {
    /// Drawn rectangle of the card.
    pub(super) rect_w: f64,
    pub(super) rect_h: f64,
    /// How the outline is drawn, and the inner rule's inset when it has one.
    pub(super) frame: CardFrame,
    /// `d` of the card outline, for a theme whose frame is a shape rather
    /// than a rectangle. `None` means draw the rectangle.
    pub(super) frame_d: Option<String>,
    /// `d` of the second rule inside it.
    pub(super) inner_frame_d: Option<String>,
    /// `text-anchor` for the three name lines.
    pub(super) text_anchor: &'static str,
    /// `d` of the sex-coded rule, for a theme that draws one beside the
    /// portrait rather than colouring the whole frame.
    pub(super) gender_line: Option<String>,
    pub(super) gender_line_width: f64,
    pub(super) photo_x: f64,
    pub(super) photo_y: f64,
    pub(super) photo_w: f64,
    pub(super) photo_h: f64,
    /// Corner radius of the portrait mat; half its width makes a medallion.
    pub(super) photo_round: f64,
    /// Whether a ground is painted behind the portrait at all.
    pub(super) photo_mat: bool,
    pub(super) text_x: f64,
    pub(super) sosa_cx: f64,
    pub(super) sosa_cy: f64,
    sosa_r: f64,
    /// Name pieces already truncated to the column they must fit.
    pub(super) given: String,
    pub(super) surname: String,
    pub(super) given_y: f64,
    pub(super) surname_y: f64,
    pub(super) date_y: f64,
    /// The lifespan as drawn, and as markup carrying its own `<title>`.
    pub(super) date_text: String,
    date_html: String,
    /// Set when the lifespan has to be squeezed to fit its column.
    pub(super) date_squeeze: Option<f32>,
    /// Type the theme sets its three lines in.
    pub(super) surname_font: &'static str,
    pub(super) body_font: &'static str,
    pub(super) surname_weight: &'static str,
    pub(super) surname_font_px: f32,
    pub(super) given_font_px: f32,
    pub(super) date_font_px: f32,
    /// Centre of the "⋮" trigger hanging below a card that is selected.
    pub(super) trigger_x: f64,
    pub(super) trigger_y: f64,
    /// Baseline position of the "+" marking relations outside the layout.
    pub(super) more_relations_x: f64,
    pub(super) more_relations_y: f64,
    /// Centre of the "+" glyph drawn in an empty slot.
    pub(super) slot_plus_x: f64,
    pub(super) slot_plus_y: f64,
}

pub(super) fn card_geometry(node: &LayoutNode, theme: &PedigreeTheme, i18n: &I18n) -> CardGeometry {
    let metrics = &theme.metrics;
    let card = &theme.card;
    let is_compact = node.is_compact;
    let (rect_w, rect_h) = metrics.rect(is_compact);
    let (photo_x, text_x, ty, sosa_cx) = if is_compact {
        (
            card.photo_x_compact,
            card.text_x_compact,
            card.text_y_compact,
            card.sosa_cx_compact,
        )
    } else {
        (
            card.photo_x_full,
            card.text_x_full,
            card.text_y_full,
            card.sosa_cx_full,
        )
    };

    let max_width = text_max_width(is_compact, theme);
    let surname_up = node
        .label_surname
        .split(",")
        .next()
        .unwrap_or("")
        .to_uppercase();
    let surname = truncate_text_to_fit(&surname_up, max_width, card.surname_font_px);
    let label_given = node.label_given.split(",").next().unwrap_or("");
    let given = truncate_text_to_fit(label_given, max_width, card.given_font_px);
    let date_text = fit_lifespan(
        i18n.dates(),
        node.birth_year,
        node.death_year,
        max_width,
        card.date_font_px,
    );
    // Spelled-out form for the hover title; empty when both years are
    // exact and the marks need no explaining.
    let date_title = lifespan_tooltip(i18n, node.birth_year, node.death_year);
    // A bare `1849-1917` always fitted, so the date line was never
    // measured. The marks make it up to five characters longer, which
    // overruns a compact card's column. Squeeze rather than truncate:
    // dropping characters off a date would silently change what it
    // says, while `textLength` keeps every one of them legible.
    let date_squeeze = (crate::utils::estimate_text_width_px(&date_text, card.date_font_px)
        > max_width)
        .then_some(max_width);
    // A native SVG tooltip is a `<title>` child, and rsx cannot make
    // one: dioxus-html defines `title` as the HTML element (its SVG
    // twin is commented out), and an HTML-namespaced `<title>` inside
    // an `<svg>` is inert. Assigning innerHTML on an SVG element parses
    // the fragment in the SVG namespace, which is the only route to a
    // real tooltip here.
    //
    // Both strings are ours — translated words, integers and the fixed
    // marks — but the marks are literally `<` and `>`, so they are
    // escaped rather than trusted.
    let date_html = if date_title.is_empty() {
        escape_xml(&date_text)
    } else {
        format!(
            "<title>{}</title>{}",
            escape_xml(&date_title),
            escape_xml(&date_text)
        )
    };

    let given_y = ty;
    let surname_y = if given.is_empty() {
        ty
    } else {
        ty + card.name_line_step
    };
    let date_y = if !surname.is_empty() {
        surname_y + card.name_line_step
    } else if !given.is_empty() {
        given_y + card.name_line_step
    } else {
        ty
    };

    let gender_line = card.gender_rule.map(|rule| {
        let x = if is_compact {
            rule.x_compact
        } else {
            rule.x_full
        };
        format!("M{x},{} L{x},{}", rule.top, rule.bottom)
    });

    // The outline, and the second rule drawn inside it. Both are laid out
    // from the same box, so the inner rule is a smaller cartouche of the
    // same shape rather than an outline offset by a constant.
    let inset = match card.frame {
        CardFrame::Plain => 0.0,
        CardFrame::Cartouche { inner_inset } => inner_inset,
    };
    let frame_d = frame_path(card.frame, metrics.padding, metrics.padding, rect_w, rect_h);
    let inner_frame_d = frame_path(
        card.frame,
        metrics.padding + inset,
        metrics.padding + inset,
        rect_w - 2.0 * inset,
        rect_h - 2.0 * inset,
    );

    CardGeometry {
        rect_w,
        rect_h,
        frame: card.frame,
        frame_d,
        inner_frame_d,
        text_anchor: card.text_anchor,
        gender_line,
        gender_line_width: card.gender_rule.map_or(0.0, |rule| rule.width),
        photo_x,
        photo_y: card.photo_y,
        photo_w: card.photo_w,
        photo_h: card.photo_h,
        photo_round: card.photo_round,
        photo_mat: card.photo_mat,
        text_x,
        sosa_cx,
        sosa_cy: card.sosa_cy,
        sosa_r: card.sosa_r,
        given,
        surname,
        given_y,
        surname_y,
        date_y,
        date_text,
        date_html,
        date_squeeze,
        surname_font: card.surname_font,
        body_font: card.body_font,
        surname_weight: card.surname_weight,
        surname_font_px: card.surname_font_px,
        given_font_px: card.given_font_px,
        date_font_px: card.date_font_px,
        trigger_x: metrics.padding + rect_w / 2.0,
        trigger_y: metrics.padding + rect_h + card.menu_gap,
        more_relations_x: card.more_relations_x,
        more_relations_y: if is_compact {
            card.more_relations_y_compact
        } else {
            card.more_relations_y_full
        },
        slot_plus_x: metrics.padding + rect_w / 2.0,
        slot_plus_y: metrics.padding + rect_h / 2.0 + card.slot_plus_baseline,
    }
}

/// What the people of a chart answer to, whichever view draws them: a click
/// makes a person the focus, a right click opens the action picker on them,
/// and a click on an empty slot adds the person missing there.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct ChartActions {
    pub(super) selected_person_id: Signal<Uuid>,
    pub(super) on_person_navigate: EventHandler<Uuid>,
    pub(super) on_person_click: EventHandler<(Uuid, f64, f64)>,
    pub(super) on_empty_slot: EventHandler<(Uuid, bool)>,
    /// Whether the chart opens the person menu from a selected card. A mini
    /// fragment has no menu, so its cards show no trigger.
    pub(super) menu: bool,
    /// The persons no action reaches: relatives outside the viewer's share,
    /// never selected, focused or offered a menu.
    pub(super) sealed: Memo<HashSet<Uuid>>,
    /// Whether an empty slot offers to add the person missing there: on the
    /// interactive chart, to a viewer who may create persons
    /// (docs/authorization.md §11).
    pub(super) adds: bool,
    /// The person whose menu the page is showing: their trigger reads as expanded.
    pub(super) menu_open: Option<Uuid>,
    /// Counts the touches that began and the moves and ends that followed, so
    /// a long press that a move or a release overtook does not open the menu.
    pub(super) press: Signal<u32>,
}

impl ChartActions {
    /// Whether an action may reach `pid` (see [`ChartActions::sealed`]).
    pub(super) fn reaches(self, pid: Uuid) -> bool {
        !self.sealed.read().contains(&pid)
    }

    /// Selects `pid` and makes them the focus.
    pub(super) fn navigate(mut self, pid: Uuid) {
        if !self.reaches(pid) {
            return;
        }
        self.selected_person_id.set(pid);
        self.on_person_navigate.call(pid);
    }

    /// Selects `pid` without moving the focus or the page's history, for an
    /// element that is already the focus.
    pub(super) fn select(mut self, pid: Uuid) {
        if self.reaches(pid) {
            self.selected_person_id.set(pid);
        }
    }

    /// Where `pid`'s element stands in the keyboard order: the selected
    /// person's is the chart's one stop for Tab, and the arrow keys reach
    /// the others from it (`chart_keys.js`).
    pub(super) fn tab_index(self, pid: Uuid) -> &'static str {
        if *self.selected_person_id.read() == pid {
            "0"
        } else {
            "-1"
        }
    }

    /// Enter or Space on `pid`'s focused element does what a click on it
    /// does.
    pub(super) fn key(self, pid: Uuid, evt: &Event<KeyboardData>) {
        crate::utils::on_activation_key(evt, || self.navigate(pid));
    }

    /// Selects `pid` and opens the action picker where `evt` happened.
    pub(super) fn pick(self, pid: Uuid, evt: &Event<MouseData>) {
        evt.prevent_default();
        evt.stop_propagation();
        let coords = evt.client_coordinates();
        self.open_menu_at(pid, coords.x, coords.y);
    }

    /// Selects `pid` and opens the action picker at a point of the page: what
    /// a right click and a long press both do.
    pub(super) fn open_menu_at(mut self, pid: Uuid, x: f64, y: f64) {
        if !self.reaches(pid) {
            return;
        }
        self.selected_person_id.set(pid);
        self.on_person_click.call((pid, x, y));
    }

    /// A touch that holds on `pid` for [`LONG_PRESS_MS`] opens its action
    /// picker where it landed. The touch still reaches the canvas, so a drag
    /// that starts on the element pans, and a move cancels the press.
    pub(super) fn press_start(mut self, pid: Uuid, evt: &Event<PointerData>) {
        if evt.pointer_type() != "touch" {
            return;
        }
        let point = evt.client_coordinates();
        let started = *self.press.peek() + 1;
        self.press.set(started);
        spawn(async move {
            crate::utils::sleep_ms(LONG_PRESS_MS).await;
            if *self.press.peek() == started {
                self.open_menu_at(pid, point.x, point.y);
            }
        });
    }

    /// Selects `pid` and opens the same action picker beside the "⋮" trigger
    /// that asked for it, once the trigger has its place on screen.
    pub(super) fn open_menu_from(mut self, pid: Uuid, trigger: Rc<MountedData>) {
        if !self.reaches(pid) {
            return;
        }
        self.selected_person_id.set(pid);
        spawn(async move {
            if let Some((x, y)) = trigger_point(&trigger).await {
                self.on_person_click.call((pid, x, y));
            }
        });
    }
}

/// Everything a card needs besides its node, the same for every card of a
/// chart.
#[derive(Clone, Copy)]
pub(super) struct CardContext<'a> {
    pub(super) root_person_id: Uuid,
    pub(super) actions: ChartActions,
    /// Whether an empty slot offers to add the person missing there: on the
    /// interactive chart, for a missing parent or spouse; not on a mini
    /// pedigree.
    pub(super) empty_slots_open: bool,
    /// The tooltip a mini pedigree shows for the hovered card.
    pub(super) mini_tooltip: Option<MiniTooltip>,
    pub(super) theme: &'a PedigreeTheme,
    pub(super) i18n: I18n,
    /// Whether the layer drawn is the descending one, which draws the root
    /// a second time over the ascending layer's: that second card is a
    /// drawing only, the first one being the root's control.
    pub(super) second_root: bool,
}

/// What a mini pedigree's card listens to for its tooltip: shown where the
/// pointer enters the card, or beside it when the card takes the focus;
/// hidden as either leaves. The interactive chart's cards have none of
/// them, so moving over a chart costs nothing.
fn tooltip_listeners(tooltip: MiniTooltip, value: MiniPedigreeTooltipValue) -> Vec<Attribute> {
    let MiniTooltip {
        mut hovered,
        screen_width,
    } = tooltip;
    let focused = value.clone();
    let mut listeners = vec![
        dioxus::html::events::onmouseenter(move |evt: Event<MouseData>| {
            let point = evt.client_coordinates();
            hovered.set(Some(MiniPedigreeTooltipValue {
                pointer: Some(tooltip_pointer(point.x, point.y, screen_width())),
                ..value.clone()
            }));
        }),
        dioxus::html::events::onmouseleave(move |_: Event<MouseData>| hovered.set(None)),
        dioxus::html::events::onfocus(move |_: Event<FocusData>| {
            hovered.set(Some(focused.clone()))
        }),
        dioxus::html::events::onblur(move |_: Event<FocusData>| hovered.set(None)),
    ];
    // The renderer diffs an element's spread attributes as a sorted list.
    listeners.sort_by_key(|attribute| attribute.name);
    listeners
}

/// Render one card (person or empty slot) of the pedigree as an SVG `<g>`,
/// keyed `{key_prefix}-{ni}`.
pub(super) fn render_pedigree_card(
    node: &LayoutNode,
    key_prefix: &str,
    ni: usize,
    card: &CardContext,
) -> Element {
    let geo = card_geometry(node, card.theme, &card.i18n);
    let key = format!("{key_prefix}-{ni}");

    match node.id {
        Some(pid) => render_person_card(node, pid, &key, &geo, card),
        None => render_empty_slot(
            node,
            &key,
            &geo,
            card.theme,
            card.empty_slots_open.then_some(card.actions.on_empty_slot),
            card.i18n.t("linking.add_parent"),
        ),
    }
}

/// The card of the person `pid`: outline, portrait, SOSA mark, name and
/// lifespan, plus the "⋮" trigger of the selected card and the "+" marking
/// relations outside the layout.
fn render_person_card(
    node: &LayoutNode,
    pid: Uuid,
    key: &str,
    geo: &CardGeometry,
    card: &CardContext,
) -> Element {
    let CardContext {
        root_person_id,
        actions,
        mini_tooltip,
        theme,
        second_root,
        ..
    } = *card;
    let i18n = &card.i18n;
    let (nx, ny) = (node.x, node.y);
    let is_focus = pid == root_person_id;
    // The root's second drawing is not a second control.
    let control = !(second_root && is_focus);
    let mark = card_mark(pid);
    let bg = card_bg(is_focus, node.is_sibling);
    // The lifespan is secondary to the name, and every theme gives it a
    // colour of its own for that; on the root card both sit on the
    // accent and share its contrast colour.
    let (text_fill, date_fill) = if is_focus {
        ("var(--white)", "var(--white)")
    } else {
        ("var(--pn-text)", "var(--pn-text-muted)")
    };
    let stroke = gender_stroke(node.sex);
    let card_class = format!(
        "{} {}",
        if is_focus {
            "ped-card ped-card-focus"
        } else {
            "ped-card"
        },
        dim_class(mark),
    );
    let tooltip_value = card_tooltip(node, i18n);
    let tooltip_name = tooltip_value.name.clone();
    // Named as the tooltip names the person: the full name, then the years.
    let label = if tooltip_value.lifespan.is_empty() {
        tooltip_name.clone()
    } else {
        format!("{tooltip_name}, {}", tooltip_value.lifespan)
    };
    let (menu_x, menu_y) = (geo.trigger_x, geo.trigger_y);
    let CardGeometry {
        gender_line,
        gender_line_width,
        photo_x: ph_x,
        photo_y: ph_y,
        photo_w: ph_w,
        photo_h: ph_h,
        photo_round,
        photo_mat,
        more_relations_x,
        more_relations_y,
        ..
    } = geo;
    rsx! {
        g {
            key: "{key}",
            class: "{card_class}",
            transform: "translate({nx},{ny})",
            style: "cursor:pointer",
            // A link: making a person the focus opens the chart's page on
            // them. A mini fragment's cards are each a stop of the Tab
            // order; the chart's share one. A link rather than a button
            // also because the selected card holds its "⋮" trigger, and a
            // button's content is never interactive.
            role: control.then_some("link"),
            tabindex: control.then(|| if mini_tooltip.is_some() { "0" } else { actions.tab_index(pid) }),
            "aria-label": control.then(|| label.clone()),
            "aria-hidden": (!control).then_some("true"),
            "data-chart-item": control.then_some("true"),
            onclick: move |_| actions.navigate(pid),
            onkeydown: move |evt: Event<KeyboardData>| actions.key(pid, &evt),
            oncontextmenu: move |evt: Event<MouseData>| actions.pick(pid, &evt),
            onpointerdown: move |evt: Event<PointerData>| actions.press_start(pid, &evt),
            ..mini_tooltip.map(|tooltip| tooltip_listeners(tooltip, tooltip_value)).unwrap_or_default(),
            {card_outline(node, geo, theme, bg, mark)}
            {mark_dot(mark, geo.rect_w + theme.metrics.padding - 3.0, theme.metrics.padding + 3.0, 4.0)}
            if let Some(gl) = gender_line {
                path { d: "{gl}", style: "stroke:{stroke};stroke-width:{gender_line_width};fill:none" }
            }
            if *photo_mat {
                rect { class: "ped-card-mat", x: "{ph_x}", y: "{ph_y}", rx: "{photo_round}", ry: "{photo_round}", width: "{ph_w}", height: "{ph_h}", style: "fill:var(--pn-mat,var(--white))" }
            }
            CardPortrait { person: pid, sex: node.sex, x: *ph_x, y: *ph_y, width: *ph_w, height: *ph_h }
            {sosa_mark(node, geo)}
            {card_text(geo, text_fill, date_fill)}
            if actions.menu && *actions.selected_person_id.read() == pid {
                ChartMenuButton {
                    name: tooltip_name.clone(),
                    x: menu_x,
                    y: menu_y,
                    radius: theme.card.menu_r,
                    expanded: actions.menu_open == Some(pid),
                    on_point: move |(x, y): (f64, f64)| actions.open_menu_at(pid, x, y),
                    on_request: move |trigger: Rc<MountedData>| actions.open_menu_from(pid, trigger),
                }
            }
            if node.has_more_relations {
                // The card's own action, repeated for the pointer: not a
                // control of its own.
                g {
                    transform: "translate({more_relations_x},{more_relations_y})",
                    style: "cursor:pointer",
                    "aria-hidden": "true",
                    onclick: move |evt: Event<MouseData>| {
                        evt.stop_propagation();
                        actions.navigate(pid);
                    },
                    text { x: "0", y: "0", style: "fill:var(--blue);font-size:13px;font-weight:700;text-anchor:middle;font-family:sans-serif", "+" }
                }
            }
        }
    }
}

/// What the mini pedigree's tooltip says about a card: the name, and the
/// lifespan with its qualifiers spelled out when it has any.
pub(super) fn card_tooltip(node: &LayoutNode, i18n: &I18n) -> MiniPedigreeTooltipValue {
    let name = format!("{} {}", node.label_given, node.label_surname)
        .trim()
        .to_string();
    let qualified_lifespan = lifespan_tooltip(i18n, node.birth_year, node.death_year);
    MiniPedigreeTooltipValue {
        name,
        lifespan: if qualified_lifespan.is_empty() {
            format_lifespan(i18n.dates(), node.birth_year, node.death_year)
        } else {
            qualified_lifespan
        },
        pointer: None,
    }
}

/// A person card's outline filled with `bg`, and a cartouche's inner rule.
fn card_outline(
    node: &LayoutNode,
    geo: &CardGeometry,
    theme: &PedigreeTheme,
    bg: &str,
    mark: Option<CardMark>,
) -> Element {
    let padding = theme.metrics.padding;
    let border_radius = theme.metrics.border_radius;
    let (rw, rh) = (geo.rect_w, geo.rect_h);
    // The classic card shows sex on a short rule beside the portrait and
    // keeps a neutral outline; a cartouche is heavy enough to carry the
    // colour itself, and drops the rule. A carrier of the highlighted tag
    // is outlined in the tag's colour instead.
    let (frame_stroke, frame_width) = match mark_stroke(mark) {
        Some(colour) => (colour, 3.0),
        None => (
            match theme.card.frame_stroke {
                FrameStroke::Border => "var(--pn-border)",
                FrameStroke::Gender => gender_stroke(node.sex),
            },
            theme.card.frame_width,
        ),
    };
    let inner = match geo.frame {
        CardFrame::Plain => None,
        CardFrame::Cartouche { inner_inset } => Some((
            padding + inner_inset,
            rw - 2.0 * inner_inset,
            rh - 2.0 * inner_inset,
        )),
    };
    rsx! {
        if let Some(d) = &geo.frame_d {
            path { class: "ped-card-rect", d: "{d}", style: "fill:{bg};stroke:{frame_stroke};stroke-width:{frame_width}" }
        } else {
            rect { class: "ped-card-rect", x: "{padding}", y: "{padding}", rx: "{border_radius}", ry: "{border_radius}", width: "{rw}", height: "{rh}", style: "fill:{bg};stroke:{frame_stroke};stroke-width:{frame_width}" }
        }
        if let Some(d) = &geo.inner_frame_d {
            path { class: "ped-card-inner-rule", d: "{d}", style: "fill:none;stroke:var(--pn-border);stroke-width:1" }
        } else if let Some((inset, iw, ih)) = inner {
            rect { class: "ped-card-inner-rule", x: "{inset}", y: "{inset}", width: "{iw}", height: "{ih}", style: "fill:none;stroke:var(--pn-border);stroke-width:1" }
        }
    }
}

/// The badge in a card's corner: the user's own mark, the SOSA root's "1",
/// or a direct ancestor's ring. Nothing for anyone else.
fn sosa_mark(node: &LayoutNode, geo: &CardGeometry) -> Element {
    let (sosa_cx, sosa_cy, sosa_r) = (geo.sosa_cx, geo.sosa_cy, geo.sosa_r);
    rsx! {
        if node.is_self {
            g {
                circle { cx: "{sosa_cx}", cy: "{sosa_cy}", r: "{sosa_r}", style: "fill:var(--pn-self)" }
                circle { cx: "{sosa_cx}", cy: "{sosa_cy}", r: "3", style: "fill:var(--white)" }
            }
        } else if matches!(node.sosa_badge, SosaBadge::Root) {
            g {
                circle { cx: "{sosa_cx}", cy: "{sosa_cy}", r: "{sosa_r}", style: "fill:var(--pn-sosa-root)" }
                text { x: "{sosa_cx}", y: "{sosa_cy+4.0}", style: "fill:var(--white);font-size:10px;font-weight:700;text-anchor:middle;font-family:Arial,sans-serif", "1" }
            }
        } else if matches!(node.sosa_badge, SosaBadge::Direct) {
            g {
                circle { cx: "{sosa_cx}", cy: "{sosa_cy}", r: "{sosa_r}", style: "fill:var(--pn-sosa)" }
                circle { cx: "{sosa_cx}", cy: "{sosa_cy}", r: "5", style: "fill:var(--white)" }
                circle { cx: "{sosa_cx}", cy: "{sosa_cy}", r: "3", style: "fill:var(--pn-sosa)" }
            }
        }
    }
}

/// A person card's given name and surname, then its lifespan.
fn card_text(geo: &CardGeometry, text_fill: &str, date_fill: &str) -> Element {
    let CardGeometry {
        text_anchor,
        text_x: tx,
        given: given_disp,
        surname: surname_disp,
        given_y,
        surname_y,
        date_y,
        date_text: date_s,
        date_html,
        date_squeeze,
        surname_font,
        body_font,
        surname_weight,
        surname_font_px,
        given_font_px,
        date_font_px,
        ..
    } = geo;
    let date_squeeze = *date_squeeze;
    rsx! {
        text {
            class: "ped-card-name-text",
            if !given_disp.is_empty() {
                tspan { x: "{tx}", y: "{given_y}", style: "font-size:{given_font_px}px;font-family:{body_font};fill:{text_fill};text-anchor:{text_anchor}", "{given_disp}" }
            }
            if !surname_disp.is_empty() {
                tspan { x: "{tx}", y: "{surname_y}", style: "font-size:{surname_font_px}px;font-weight:{surname_weight};font-family:{surname_font};fill:{text_fill};text-anchor:{text_anchor}", "{surname_disp}" }
            }
        }
        // The lifespan is its own `text` rather than a third tspan
        // so it can own a `<title>`: SVG 1.1 does not allow one
        // inside a `tspan`, and the qualifier marks are exactly the
        // part of the card that needs to be able to explain itself.
        // Absolute x/y means it lands where the tspan did.
        if !date_s.is_empty() {
            text {
                class: "ped-card-name-text",
                x: "{tx}",
                y: "{date_y}",
                style: "font-size:{date_font_px}px;font-family:{body_font};fill:{date_fill};text-anchor:{text_anchor}",
                "textLength": date_squeeze.map(|w| w.to_string()),
                "lengthAdjust": date_squeeze.map(|_| "spacingAndGlyphs"),
                dangerous_inner_html: "{date_html}",
            }
        }
    }
}

/// An empty slot: a dashed outline, with a "+" to fill it when
/// `on_empty_slot` is given and the slot knows whose parent it stands for,
/// faded otherwise.
fn render_empty_slot(
    node: &LayoutNode,
    key: &str,
    geo: &CardGeometry,
    theme: &PedigreeTheme,
    on_empty_slot: Option<EventHandler<(Uuid, bool)>>,
    add_parent: String,
) -> Element {
    let (nx, ny) = (node.x, node.y);
    let is_father = node.is_father;
    let plus_x = geo.slot_plus_x;
    let plus_y = geo.slot_plus_y;
    rsx! {
        g { key: "{key}", transform: "translate({nx},{ny})",
            if let (Some(on_empty_slot), Some(cid)) = (on_empty_slot, node.child_of) {
                g {
                    style: "cursor:pointer",
                    role: "button",
                    tabindex: "-1",
                    "aria-label": "{add_parent}",
                    "data-chart-item": "true",
                    onclick: move |_| on_empty_slot.call((cid, is_father)),
                    onkeydown: move |evt: Event<KeyboardData>| {
                        crate::utils::on_activation_key(&evt, || on_empty_slot.call((cid, is_father)));
                    },
                    {empty_slot_outline(geo, theme, "fill:var(--pn-bg);stroke:var(--pn-border);stroke-width:1;stroke-dasharray:4,4")}
                    text { class: "no-print", x: "{plus_x}", y: "{plus_y}", style: "fill:var(--pn-root-bg);font-size:22px;font-weight:700;text-anchor:middle;font-family:sans-serif", "+" }
                }
            } else {
                {empty_slot_outline(geo, theme, "fill:var(--pn-bg);stroke:var(--pn-border);stroke-width:1;stroke-dasharray:4,4;opacity:0.3")}
            }
        }
    }
}

/// An empty slot's outline in `style`: the theme's frame shape, or else a
/// rounded rectangle.
fn empty_slot_outline(geo: &CardGeometry, theme: &PedigreeTheme, style: &str) -> Element {
    let padding = theme.metrics.padding;
    let border_radius = theme.metrics.border_radius;
    let (rw, rh) = (geo.rect_w, geo.rect_h);
    rsx! {
        if let Some(d) = &geo.frame_d {
            path { d: "{d}", style: "{style}" }
        } else {
            rect { x: "{padding}", y: "{padding}", rx: "{border_radius}", ry: "{border_radius}", width: "{rw}", height: "{rh}", style: "{style}" }
        }
    }
}
