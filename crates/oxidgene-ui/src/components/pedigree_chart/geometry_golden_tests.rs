//! Golden reference for the pedigree's absolute geometry.
//!
//! Every card position, connector path and canvas transform below is derived
//! by pure functions from the layout constants at the top of this file. Those
//! constants are about to be routed through a pedigree theme, and the classic
//! theme has to stay pixel-for-pixel identical to what ships today.
//!
//! Nothing else in the suite can catch that. The existing layout tests assert
//! *relations* — cards do not overlap, a parent stays centered over its
//! children — and a geometry that was uniformly wrong would satisfy every one
//! of them. This module pins the numbers themselves.
//!
//! The expected block is generated, not hand-written: set `OXIDGENE_BLESS=1`
//! to have the test print the current geometry in paste-ready form instead of
//! asserting. Regenerate it only for a change you meant to make.

use super::cards::{CardGeometry, card_bg, card_geometry, text_max_width};
use super::*;
use crate::components::pedigree_theme::CardStyle;
use oxidgene_core::{Calendar, NameType};

pub(super) fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn epoch() -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::UNIX_EPOCH
}

/// Assembles a [`PedigreeData`] without going through the projection API.
///
/// Ids are sequential rather than v7 so the fixture is byte-stable: the
/// layout reads relations in insertion order, so a random id would not
/// move a card, but it would make the golden block unreadable.
#[derive(Default)]
pub(super) struct Fixture {
    persons: HashMap<Uuid, Person>,
    names: HashMap<Uuid, Vec<PersonName>>,
    spouses_by_family: HashMap<Uuid, Vec<FamilySpouse>>,
    children_by_family: HashMap<Uuid, Vec<FamilyChild>>,
    families_as_child: HashMap<Uuid, Vec<Uuid>>,
    families_as_spouse: HashMap<Uuid, Vec<Uuid>>,
    events_by_person: HashMap<Uuid, Vec<DomainEvent>>,
}

impl Fixture {
    pub(super) fn person(&mut self, n: u128, sex: Sex, given: &str, surname: &str) -> &mut Self {
        let pid = id(n);
        self.persons.insert(
            pid,
            Person {
                placeholder: None,
                id: pid,
                tree_id: id(0),
                sex,
                privacy: Privacy::Default,
                portrait_media_id: None,
                portrait_vignette_id: None,
                tags: Vec::new(),
                created_at: epoch(),
                updated_at: epoch(),
            },
        );
        self.names.insert(
            pid,
            vec![PersonName {
                id: id(n + 10_000),
                person_id: pid,
                name_type: NameType::Birth,
                given_names: Some(given.to_string()),
                surname: Some(surname.to_string()),
                surname_prefix: None,
                prefix: None,
                suffix: None,
                nickname: None,
                is_primary: true,
                sort_order: 0,
                created_at: epoch(),
                updated_at: epoch(),
            }],
        );
        self
    }

    /// Gives a person a birth and/or death year, with its precision mark —
    /// the card draws `ca 1849-< 1917` from exactly this.
    pub(super) fn life(
        &mut self,
        n: u128,
        birth: Option<(&str, DateQualifier)>,
        death: Option<(&str, DateQualifier)>,
    ) -> &mut Self {
        let pid = id(n);
        let mut events = Vec::new();
        for (offset, event_type, dated) in [
            (20_000, EventType::Birth, birth),
            (30_000, EventType::Death, death),
        ] {
            if let Some((value, qualifier)) = dated {
                events.push(DomainEvent {
                    classification: None,
                    id: id(n + offset),
                    tree_id: id(0),
                    event_type,
                    date_value: Some(value.to_string()),
                    date_sort: None,
                    date_qualifier: qualifier,
                    date_value2: None,
                    calendar: Calendar::Gregorian,
                    cause: None,
                    age: None,
                    agency: None,
                    spouse_ages: Vec::new(),
                    place_id: None,
                    person_id: Some(pid),
                    family_id: None,
                    related_family_id: None,
                    description: None,
                    tags: Vec::new(),
                    created_at: epoch(),
                    updated_at: epoch(),
                });
            }
        }
        self.events_by_person.insert(pid, events);
        self
    }

    pub(super) fn family(&mut self, fam: u128, spouses: &[u128], children: &[u128]) -> &mut Self {
        let fid = id(fam);
        self.spouses_by_family.insert(
            fid,
            spouses
                .iter()
                .enumerate()
                .map(|(i, &n)| FamilySpouse {
                    id: id(fam + 40_000 + i as u128),
                    family_id: fid,
                    person_id: id(n),
                    role: match self.persons.get(&id(n)).map(|p| p.sex) {
                        Some(Sex::Female) => SpouseRole::Wife,
                        Some(Sex::Male) => SpouseRole::Husband,
                        _ => SpouseRole::Partner,
                    },
                    sort_order: i as i32,
                })
                .collect(),
        );
        self.children_by_family.insert(
            fid,
            children
                .iter()
                .enumerate()
                .map(|(i, &n)| FamilyChild {
                    id: id(fam + 50_000 + i as u128),
                    family_id: fid,
                    person_id: id(n),
                    child_type: ChildType::Biological,
                    sort_order: i as i32,
                })
                .collect(),
        );
        for &n in spouses {
            self.families_as_spouse.entry(id(n)).or_default().push(fid);
        }
        for &n in children {
            self.families_as_child.entry(id(n)).or_default().push(fid);
        }
        self
    }

    pub(super) fn build(self) -> PedigreeData {
        PedigreeData {
            persons: self.persons,
            names: self.names,
            spouses_by_family: self.spouses_by_family,
            children_by_family: self.children_by_family,
            families_as_child: self.families_as_child,
            families_as_spouse: self.families_as_spouse,
            events_by_person: self.events_by_person,
            events_by_family: HashMap::new(),
            places: HashMap::new(),
            self_person_id: None,
            ancestor_depth_loaded: None,
            descendant_depth_loaded: None,
        }
    }
}

/// The person ids the golden block refers to, so a diff in it can be read
/// back to a card. `1` is the root the chart is centered on.
const ROOT: u128 = 1;

/// A pedigree wide enough to exercise every geometry path at once:
///
/// - three ascending generations, so the deepest row is drawn compact
///   (`COMPACT_W`/`COMPACT_H`) and the ones above it are not;
/// - a missing father and a wholly unknown couple, for the empty slots;
/// - a sibling beside the root, which is what draws the sibling connector;
/// - two descending generations, so both `DESC_H` and `CARD_H` rows exist;
/// - a married child with a child of their own, for the spouse link and
///   the multi-child fan-out.
fn wide_pedigree() -> PedigreeData {
    let mut f = Fixture::default();

    // Root generation.
    f.person(ROOT, Sex::Male, "Root", "Branch_A")
        .life(
            ROOT,
            Some(("ABT 1849", DateQualifier::About)),
            Some(("1917", DateQualifier::Before)),
        )
        .person(2, Sex::Female, "Sibling_1", "Branch_A");

    // Parents and grandparents.
    f.person(3, Sex::Male, "Father_1", "Branch_A")
        .life(3, Some(("1820", DateQualifier::Exact)), None)
        .person(4, Sex::Female, "Mother_1", "Branch_B")
        .person(5, Sex::Male, "Grandfather_1", "Branch_A")
        .person(6, Sex::Female, "Grandmother_1", "Branch_C")
        .person(7, Sex::Female, "Grandmother_2", "Branch_D");

    // Spouse, children and a grandchild.
    f.person(8, Sex::Female, "Spouse_1", "Branch_E")
        .person(9, Sex::Male, "Child_1", "Branch_A")
        .person(10, Sex::Female, "Child_2", "Branch_A")
        .person(11, Sex::Female, "Spouse_2", "Branch_F")
        .person(12, Sex::Male, "Grandchild_1", "Branch_A");

    // Root's parental family — the sibling makes the root a middle child.
    f.family(100, &[3, 4], &[1, 2]);
    // Father's parents: both known.
    f.family(101, &[5, 6], &[3]);
    // Mother's parents: only the mother, so the father slot stays empty.
    f.family(102, &[7], &[4]);
    // Root's own family, then the married child's.
    f.family(103, &[1, 8], &[9, 10]);
    f.family(104, &[9, 11], &[12]);

    f.build()
}

/// Culling draws a subset of the cards and connectors; this checks it is
/// never too small a one. Every card's real drawing — frame, menu trigger
/// and all — and every connector must lie inside the extent culling tests,
/// so anything touching the view is in the DOM.
/// A union's marriage year keeps its precision mark, as every year shown
/// alone does: an approximate marriage reads "ca 1870", not "1870".
#[test]
fn a_marriage_year_keeps_its_precision() {
    let mut data = wide_pedigree();
    let family = id(103);
    data.events_by_family.insert(
        family,
        vec![DomainEvent {
            classification: None,
            id: id(90_000),
            tree_id: id(0),
            event_type: EventType::Marriage,
            date_value: Some("ABT 1870".to_string()),
            date_sort: None,
            date_qualifier: DateQualifier::About,
            date_value2: None,
            calendar: Calendar::Gregorian,
            cause: None,
            age: None,
            agency: None,
            spouse_ages: Vec::new(),
            place_id: None,
            person_id: None,
            family_id: Some(family),
            related_family_id: None,
            description: None,
            tags: Vec::new(),
            created_at: epoch(),
            updated_at: epoch(),
        }],
    );
    let unions = data.unions_for_person(id(ROOT), &I18n::new(crate::i18n::Language::english()));
    let (_, _, year) = unions.iter().find(|(fid, _, _)| *fid == family).unwrap();
    assert_eq!(year, "ca 1870");
}

#[test]
fn culling_extents_contain_everything_a_card_or_connector_draws() {
    let data = wide_pedigree();
    let i18n = I18n::new(crate::i18n::Language::english());
    for theme in [&PedigreeTheme::CLASSIC, &PedigreeTheme::MEDIEVAL] {
        let layout = compute_layout(
            id(ROOT),
            &data,
            None,
            &HashSet::new(),
            PedigreeLayoutOptions::full(3, 2),
            theme,
        );
        let extents = SceneExtents::of(&layout, theme);
        let sides = [
            (
                &layout.asc_nodes,
                &extents.asc_cards,
                layout.main_tx,
                layout.main_ty,
            ),
            (
                &layout.desc_nodes,
                &extents.desc_cards,
                layout.main_tx + layout.desc_tx,
                layout.main_ty + layout.desc_ty,
            ),
        ];
        for (nodes, cards, dx, dy) in sides {
            for (node, extent) in nodes.iter().zip(cards) {
                let geo = card_geometry(node, theme, &i18n);
                let x = node.x + dx;
                let y = node.y + dy;
                let drawn = Area {
                    x0: x,
                    y0: y,
                    x1: x + 2.0 * theme.metrics.padding + geo.rect_w,
                    y1: y + geo.trigger_y + 2.0 * theme.card.menu_gap,
                };
                assert!(extent.contains(&drawn), "{:?} outside {extent:?}", node.id);
            }
        }
        for (links, extents) in [
            (&layout.asc_links, &extents.asc_links),
            (&layout.desc_links, &extents.desc_links),
        ] {
            assert!(extents.iter().all(Option::is_some));
            assert_eq!(links.len(), extents.len());
        }
    }
}

#[test]
fn mini_layout_keeps_the_root_row_focused_on_the_selected_person() {
    let data = wide_pedigree();
    let full = compute_layout(
        id(ROOT),
        &data,
        None,
        &HashSet::new(),
        PedigreeLayoutOptions::full(2, 0),
        &PedigreeTheme::CLASSIC,
    );
    let mini = compute_layout(
        id(ROOT),
        &data,
        None,
        &HashSet::new(),
        PedigreeLayoutOptions::mini(2, 0),
        &PedigreeTheme::CLASSIC,
    );

    assert!(full.asc_nodes.iter().any(|node| node.id == Some(id(2))));
    assert!(!mini.asc_nodes.iter().any(|node| node.id == Some(id(2))));
    assert_eq!(
        mini.asc_nodes
            .iter()
            .filter(|node| node.y == mini.asc_nodes[0].y)
            .count(),
        1
    );
}

/// Renders a layout as a stable text block: one line per card, per
/// connector and per canvas transform. Four decimals is past what a
/// browser can resolve and still far inside `f64`'s exactness here, so a
/// line changes only when the geometry really did.
fn describe_layout(layout: &PedigreeLayout) -> String {
    let mut out = String::new();
    let mut card = |side: &str, i: usize, n: &LayoutNode| {
        let who = match n.id {
            Some(pid) => format!("{}", pid.as_u128()),
            None => "-".to_string(),
        };
        out.push_str(&format!(
            "{side} card[{i}] id={who} x={:.4} y={:.4} compact={} sibling={} \
             given={:?} surname={:?} span={:?}\n",
            n.x,
            n.y,
            n.is_compact,
            n.is_sibling,
            n.label_given,
            n.label_surname,
            format_lifespan(DateStyle::DEFAULT, n.birth_year, n.death_year),
        ));
    };
    for (i, n) in layout.asc_nodes.iter().enumerate() {
        card("asc", i, n);
    }
    for (i, n) in layout.desc_nodes.iter().enumerate() {
        card("desc", i, n);
    }
    for (i, p) in layout.asc_links.iter().enumerate() {
        out.push_str(&format!("asc link[{i}] {p}\n"));
    }
    for (i, p) in layout.desc_links.iter().enumerate() {
        out.push_str(&format!("desc link[{i}] {p}\n"));
    }
    out.push_str(&format!(
        "canvas main=({:.4},{:.4}) desc=({:.4},{:.4}) total=({:.4},{:.4}) \
         content=({:.4},{:.4},{:.4},{:.4}) root=({:.4},{:.4})\n",
        layout.main_tx,
        layout.main_ty,
        layout.desc_tx,
        layout.desc_ty,
        layout.total_w,
        layout.total_h,
        layout.content_cx,
        layout.content_cy,
        layout.content_w,
        layout.content_h,
        layout.root_cx,
        layout.root_cy,
    ));
    out
}

/// Compares against the golden block, or prints a fresh one under
/// `OXIDGENE_BLESS=1`.
fn assert_golden(actual: &str, expected: &str, name: &str) {
    if std::env::var_os("OXIDGENE_BLESS").is_some() {
        println!("\n===== {name} =====\n{actual}===== end {name} =====\n");
        return;
    }
    assert_eq!(
        actual.trim(),
        expected.trim(),
        "{name}: the pedigree geometry moved. If that was the point, \
         regenerate with OXIDGENE_BLESS=1."
    );
}

/// Renders one card's interior as a stable line.
fn describe_card(label: &str, geo: &CardGeometry) -> String {
    format!(
        "{label} rect=({:.4},{:.4}) line={} photo_x={:.4} text_x={:.4} \
         sosa=({:.4},{:.4}) given={:?}@{:.4} surname={:?}@{:.4} \
         date={:?}@{:.4} squeeze={:?} trigger=({:.4},{:.4}) plus=({:.4},{:.4})\n",
        geo.rect_w,
        geo.rect_h,
        geo.gender_line.as_deref().unwrap_or("-"),
        geo.photo_x,
        geo.text_x,
        geo.sosa_cx,
        geo.sosa_cy,
        geo.given,
        geo.given_y,
        geo.surname,
        geo.surname_y,
        geo.date_text,
        geo.date_y,
        geo.date_squeeze,
        geo.trigger_x,
        geo.trigger_y,
        geo.slot_plus_x,
        geo.slot_plus_y,
    )
}

/// The card interior is now measured by `card_geometry` rather than
/// inline in `rsx!`, which is what makes it checkable at all — and what
/// a themed renderer will reuse. This pins what it measures.
///
/// A card carrying whatever the case under test needs.
///
/// The layout fixture cannot supply every one of them: at three ancestor
/// levels its whole compact row is empty slots, so a compact card with a
/// name and a lifespan — the narrowest column the chart has, and the only
/// place a date is squeezed — has to be built here.
fn card(is_compact: bool, given: &str, surname: &str) -> LayoutNode {
    LayoutNode {
        id: Some(id(ROOT)),
        x: 0.0,
        y: 0.0,
        sex: Sex::Male,
        label_surname: surname.to_string(),
        label_given: given.to_string(),
        birth_year: None,
        death_year: None,
        sosa_badge: SosaBadge::None,
        is_self: false,
        is_compact,
        child_of: None,
        is_father: false,
        is_sibling: false,
        has_more_relations: false,
    }
}

/// The cards chosen are the ones with something to say: the root carries
/// two qualified years and a hover title, a compact card has the narrow
/// column that truncates a name and squeezes a lifespan, and an empty
/// slot has only its "+".
#[test]
fn the_classic_card_interior_is_unchanged() {
    let data = wide_pedigree();
    let layout = compute_layout(
        id(ROOT),
        &data,
        None,
        &HashSet::new(),
        PedigreeLayoutOptions::full(3, 2),
        &PedigreeTheme::CLASSIC,
    );
    let i18n = I18n::new(crate::i18n::Language::english());

    // A name past either column, and two ranges — the pair that does not
    // fit even a full card and degrades to its marks.
    let ranged = |from: i32, to: i32| {
        Some(QualifiedYear {
            year: from,
            qualifier: DateQualifier::Between,
            year2: Some(to),
        })
    };
    let mut long_compact = card(true, "Maximilian_Alexander", "Branch_Longname");
    long_compact.birth_year = ranged(1691, 1693);
    long_compact.death_year = ranged(1745, 1750);
    let mut long_full = card(false, "Maximilian_Alexander", "Branch_Longname");
    long_full.birth_year = ranged(1691, 1693);
    long_full.death_year = ranged(1745, 1750);

    let mut out = String::new();
    let cases: [(&str, &LayoutNode); 7] = [
        ("root", &layout.asc_nodes[0]),
        ("dated-ancestor", &layout.asc_nodes[6]),
        ("empty-compact-slot", &layout.asc_nodes[3]),
        ("empty-slot", &layout.asc_nodes[5]),
        ("compact-named", &card(true, "Given_1", "Branch_A")),
        ("compact-overflowing", &long_compact),
        ("full-overflowing", &long_full),
    ];
    for (label, node) in cases {
        out.push_str(&describe_card(
            label,
            &card_geometry(node, &PedigreeTheme::CLASSIC, &i18n),
        ));
    }

    // A theme with a narrower compact card. Two things are pinned here
    // that the classic metrics cannot reach: the squeeze branch, which
    // only fires once even the narrow lifespan overruns its column, and
    // the fact that the interior follows the metrics at all rather than
    // the constants it used to read.
    let narrow = PedigreeTheme {
        metrics: PedigreeMetrics {
            compact_inner_w: 60.0,
            ..PedigreeMetrics::CLASSIC
        },
        card: CardStyle {
            // The text column is stated, not derived, so a theme that
            // narrows its card has to narrow this too — and the squeeze
            // branch below only fires because it does.
            text_max_width_compact: 50.0,
            ..PedigreeTheme::CLASSIC.card
        },
        ..PedigreeTheme::CLASSIC
    };
    out.push_str(&describe_card(
        "narrow-theme-compact",
        &card_geometry(&long_compact, &narrow, &i18n),
    ));

    assert_golden(&out, EXPECTED_CARD_INTERIOR, "card_interior");
}

/// A link style is a change of shape, never of position.
///
/// This is the assertion the whole seam rests on: swapping the style must
/// leave every card exactly where the classic theme put it, and must
/// leave no curve behind. If a style ever started moving cards, the
/// layout and the connectors would have stopped agreeing — the failure
/// this design exists to prevent.
#[test]
fn the_ruled_style_reshapes_the_links_and_moves_nothing() {
    use crate::components::pedigree_theme::LinkStyle;

    let data = wide_pedigree();
    let ruled = PedigreeTheme {
        link_style: LinkStyle::Ruled,
        ..PedigreeTheme::CLASSIC
    };
    let classic = compute_layout(
        id(ROOT),
        &data,
        None,
        &HashSet::new(),
        PedigreeLayoutOptions::full(3, 2),
        &PedigreeTheme::CLASSIC,
    );
    let layout = compute_layout(
        id(ROOT),
        &data,
        None,
        &HashSet::new(),
        PedigreeLayoutOptions::full(3, 2),
        &ruled,
    );

    assert_eq!(
        layout.asc_nodes.len(),
        classic.asc_nodes.len(),
        "the two styles disagree about how many cards there are"
    );
    for (r, c) in layout
        .asc_nodes
        .iter()
        .chain(layout.desc_nodes.iter())
        .zip(classic.asc_nodes.iter().chain(classic.desc_nodes.iter()))
    {
        assert_eq!(
            (r.x, r.y),
            (c.x, c.y),
            "a card moved when the style changed"
        );
    }
    assert_eq!(
        (layout.total_w, layout.total_h),
        (classic.total_w, classic.total_h),
        "the canvas resized when only the style changed"
    );

    // `S` is the only curve command these paths ever use.
    for path in layout.asc_links.iter().chain(layout.desc_links.iter()) {
        assert!(
            !path.contains('S'),
            "a ruled connector kept a curve: {path}"
        );
    }
    // And the classic theme must still be drawing some, or the assertion
    // above would pass for the wrong reason.
    assert!(
        classic
            .asc_links
            .iter()
            .chain(classic.desc_links.iter())
            .any(|p| p.contains('S')),
        "the classic theme drew no curve at all — the fixture stopped covering them"
    );

    let mut out = String::new();
    for (i, p) in layout.asc_links.iter().enumerate() {
        out.push_str(&format!("asc link[{i}] {p}\n"));
    }
    for (i, p) in layout.desc_links.iter().enumerate() {
        out.push_str(&format!("desc link[{i}] {p}\n"));
    }
    assert_golden(&out, EXPECTED_RULED_LINKS, "ruled_links");
}

/// Writes an HTML preview of every theme, for a human to look at.
///
/// A theme is a visual thing, and the golden blocks above cannot say
/// whether it is any good — only whether it changed. This builds a page
/// from the real geometry, the real connector paths and the real
/// stylesheet, so what it shows is what the chart draws; only the mapping
/// from measurements to SVG elements is written here rather than by
/// `rsx!`, which needs a running Dioxus to produce anything.
///
/// Opt-in, and never part of `just check`: `just theme-preview`.
#[test]
#[ignore = "writes a preview page for a human to look at: run by `just theme-preview`"]
fn theme_preview() {
    // Colours live in the theme now, not in the stylesheet, so the preview
    // has to carry a palette of its own or every var() resolves to
    // nothing and the page renders unstyled.
    let palette = crate::theme::builtin_theme(crate::theme::DEFAULT_THEME_ID)
        .expect("default theme")
        .css();
    let data = wide_pedigree();
    let i18n = I18n::new(crate::i18n::Language::english());
    let out_dir = std::env::var("OXIDGENE_PREVIEW_DIR").unwrap_or_else(|_| ".".to_string());
    let write_page = |name: &str, page: String| {
        let path = format!("{out_dir}/{name}.html");
        std::fs::write(&path, page).expect("preview written");
        println!("wrote {path}");
    };
    for (name, theme) in [
        ("classic", &PedigreeTheme::CLASSIC),
        ("medieval", &PedigreeTheme::MEDIEVAL),
    ] {
        let page = chart_preview(&data, theme, &i18n, &palette);
        write_page(&format!("pedigree-{name}"), page);
    }
    write_page("pedigree-swatches", swatches_preview(&palette));
}

/// A page drawing `data` in `theme`, cards and connectors.
fn chart_preview(data: &PedigreeData, theme: &PedigreeTheme, i18n: &I18n, palette: &str) -> String {
    use crate::styles::STYLESHEET;
    use std::fmt::Write as _;

    let layout = compute_layout(
        id(ROOT),
        data,
        None,
        &HashSet::new(),
        PedigreeLayoutOptions::full(3, 2),
        theme,
    );
    let mut svg = String::new();
    let _ = write!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><g transform="translate({tx},{ty})">"#,
        w = layout.total_w,
        h = layout.total_h,
        tx = layout.main_tx,
        ty = layout.main_ty,
    );
    let ruled = theme.link_style == crate::components::pedigree_theme::LinkStyle::Ruled;
    let link = |svg: &mut String, path: &str| {
        let _ = write!(svg, r#"<path class="pedigree-connector-path" d="{path}"/>"#);
        if ruled {
            let _ = write!(svg, r#"<path class="pedigree-connector-core" d="{path}"/>"#);
        }
    };
    for path in layout.asc_links.iter() {
        link(&mut svg, path);
    }
    let _ = write!(
        svg,
        r#"<g transform="translate({},{})">"#,
        layout.desc_tx, layout.desc_ty
    );
    for path in layout.desc_links.iter() {
        link(&mut svg, path);
    }
    let _ = write!(svg, "</g>");
    for node in layout.asc_nodes.iter() {
        preview_card(&mut svg, node, (0.0, 0.0), theme, i18n);
    }
    for node in layout.desc_nodes.iter() {
        preview_card(
            &mut svg,
            node,
            (layout.desc_tx, layout.desc_ty),
            theme,
            i18n,
        );
    }
    let _ = write!(svg, "</g></svg>");
    format!(
        "<!doctype html><meta charset=\"utf-8\"><style>{palette}</style>\
         <style>{STYLESHEET}\n\
         body{{margin:0}} .preview{{position:relative;overflow:visible}}</style>\
         <div class=\"pedigree-viewport preview {}\" style=\"width:{}px;height:{}px\">{svg}</div>",
        theme.viewport_class, layout.total_w, layout.total_h,
    )
}

/// One card of the preview, moved by `(dx, dy)`.
fn preview_card(
    svg: &mut String,
    node: &LayoutNode,
    (dx, dy): (f64, f64),
    theme: &PedigreeTheme,
    i18n: &I18n,
) {
    use std::fmt::Write as _;

    let geo = card_geometry(node, theme, i18n);
    let stroke = match theme.card.frame_stroke {
        FrameStroke::Border => "var(--pn-border)",
        FrameStroke::Gender => gender_stroke(node.sex),
    };
    let is_focus = node.id == Some(id(ROOT));
    let (bg, fill) = match node.id {
        Some(_) if is_focus => (card_bg(true, node.is_sibling), "var(--white)"),
        Some(_) => (card_bg(false, node.is_sibling), "var(--pn-text)"),
        None => ("var(--pn-bg)", "var(--pn-text)"),
    };
    let dash = if node.id.is_none() {
        ";stroke-dasharray:4,4"
    } else {
        ""
    };
    let _ = write!(
        svg,
        r#"<g class="ped-card" transform="translate({},{})">"#,
        node.x + dx,
        node.y + dy,
    );
    let pad = theme.metrics.padding;
    let radius = theme.metrics.border_radius;
    let frame_width = theme.card.frame_width;
    let _ = match &geo.frame_d {
        Some(d) => write!(
            svg,
            r#"<path class="ped-card-rect" d="{d}" style="fill:{bg};stroke:{stroke};stroke-width:{frame_width}{dash}"/>"#,
        ),
        None => write!(
            svg,
            r#"<rect class="ped-card-rect" x="{pad}" y="{pad}" rx="{radius}" ry="{radius}" width="{}" height="{}" style="fill:{bg};stroke:{stroke};stroke-width:{frame_width}{dash}"/>"#,
            geo.rect_w, geo.rect_h,
        ),
    };
    if node.id.is_some() {
        preview_card_content(svg, node, &geo, fill);
    }
    let _ = write!(svg, "</g>");
}

/// What a card of a known person shows inside its frame, in `fill`.
fn preview_card_content(svg: &mut String, node: &LayoutNode, geo: &CardGeometry, fill: &str) {
    use std::fmt::Write as _;

    if let Some(d) = &geo.inner_frame_d {
        let _ = write!(
            svg,
            r#"<path class="ped-card-inner-rule" d="{d}" style="fill:none;stroke:var(--pn-border);stroke-width:1"/>"#
        );
    }
    if let Some(line) = &geo.gender_line {
        let _ = write!(
            svg,
            r#"<path d="{line}" style="stroke:{};stroke-width:{};fill:none"/>"#,
            gender_stroke(node.sex),
            geo.gender_line_width,
        );
    }
    if geo.photo_mat {
        let _ = write!(
            svg,
            r#"<rect class="ped-card-mat" x="{}" y="{}" rx="{r}" ry="{r}" width="{}" height="{}" style="fill:var(--pn-mat,var(--white))"/>"#,
            geo.photo_x,
            geo.photo_y,
            geo.photo_w,
            geo.photo_h,
            r = geo.photo_round,
        );
    }
    let lines = [
        (
            geo.given_y,
            geo.given_font_px,
            "",
            geo.body_font,
            &geo.given,
        ),
        (
            geo.surname_y,
            geo.surname_font_px,
            &*format!("font-weight:{};", geo.surname_weight),
            geo.surname_font,
            &geo.surname,
        ),
        (
            geo.date_y,
            geo.date_font_px,
            "",
            geo.body_font,
            &geo.date_text,
        ),
    ];
    for (y, font_px, weight, font, text) in lines {
        let _ = write!(
            svg,
            r#"<text x="{}" y="{y}" style="font-size:{font_px}px;{weight}font-family:{font};fill:{fill};text-anchor:{}">{}</text>"#,
            geo.text_x,
            geo.text_anchor,
            escape_xml(text),
        );
    }
}

/// The settings swatches, on the page that shows them, so the two
/// stylesheets fight in the order the application loads them.
fn swatches_preview(palette: &str) -> String {
    use crate::styles::STYLESHEET;

    let row: String = crate::components::pedigree_theme::PedigreeThemeId::ALL
        .into_iter()
        .map(swatch_preview)
        .collect();
    format!(
        "<!doctype html><meta charset=\"utf-8\"><style>{palette}</style>\
         <style>{STYLESHEET}</style>\
         <body style=\"background:var(--bg-deep);padding:24px\">\
         <div class=\"theme-picker\" style=\"max-width:560px\">{row}</div>",
    )
}

/// One theme's swatch button: two cards and the connector between them.
fn swatch_preview(id: crate::components::pedigree_theme::PedigreeThemeId) -> String {
    use std::fmt::Write as _;

    let theme = id.theme();
    let m = theme.metrics;
    let (rw, rh) = m.rect(false);
    let link = crate::components::pedigree_theme::link_path(
        &LinkSpec::SimpleChild {
            from: Point::new(0.0, 0.0),
            to: Point::new(m.card_w * 0.5, m.card_h),
            is_edge: true,
        },
        theme.link_style,
        &m,
    );
    let child_dx = m.card_w * 0.5;
    let vb_w = m.card_w + child_dx;
    let vb_h = m.card_h + rh + 2.0 * m.padding;
    let mut cards = String::new();
    for (x, y) in [(0.0f64, 0.0f64), (child_dx, m.card_h)] {
        let _ = write!(
            cards,
            r#"<g transform="translate({x},{y})"><rect class="ped-card-rect" x="{p}" y="{p}" rx="{r}" ry="{r}" width="{rw}" height="{rh}" style="fill:var(--pn-bg);stroke:var(--pn-border);stroke-width:{fw}"/>"#,
            p = m.padding,
            r = m.border_radius,
            fw = theme.card.frame_width,
        );
        if let CardFrame::Cartouche { inner_inset } = theme.card.frame {
            let _ = write!(
                cards,
                r#"<rect class="ped-card-inner-rule" x="{0}" y="{0}" width="{1}" height="{2}" style="fill:none;stroke:var(--pn-border);stroke-width:1"/>"#,
                m.padding + inner_inset,
                rw - 2.0 * inner_inset,
                rh - 2.0 * inner_inset,
            );
        }
        let _ = write!(cards, "</g>");
    }
    format!(
        r#"<button class="theme-picker-option"><svg class="ped-theme-swatch {cls}" viewBox="0 0 {vb_w} {vb_h}" preserveAspectRatio="xMidYMid meet"><rect x="0" y="0" width="{vb_w}" height="{vb_h}" style="fill:var(--pn-swatch-bg,transparent)"/><path d="{link}" class="pedigree-connector-path"/>{cards}</svg><span class="theme-picker-label">{id:?}</span></button>"#,
        cls = theme.viewport_class,
    )
}

/// Three lines of text have to fit inside the card that holds them.
///
/// Caught the medieval compact card sitting its lifespan four pixels from
/// the frame, which is the kind of thing a golden block records happily
/// and nobody reads. Every theme answers for it, at both card sizes, with
/// a full name and a hedged lifespan — the tallest a card ever gets.
#[test]
fn every_theme_leaves_its_lifespan_inside_the_card() {
    let i18n = I18n::new(crate::i18n::Language::english());
    for (name, theme) in [
        ("classic", &PedigreeTheme::CLASSIC),
        ("medieval", &PedigreeTheme::MEDIEVAL),
    ] {
        for is_compact in [false, true] {
            let mut node = card(is_compact, "Given_1", "Branch_A");
            node.birth_year = Some(QualifiedYear::new(1849, DateQualifier::About));
            node.death_year = Some(QualifiedYear::new(1917, DateQualifier::Before));
            let geo = card_geometry(&node, theme, &i18n);

            assert!(
                !geo.given.is_empty() && !geo.surname.is_empty() && !geo.date_text.is_empty(),
                "{name} compact={is_compact}: the case stopped covering all three lines"
            );
            // The baseline sits above the descender, so the glyphs need
            // roughly their own type size of room under it.
            let needed = geo.date_y + f64::from(geo.date_font_px) * 0.3;
            assert!(
                needed <= geo.rect_h,
                "{name} compact={is_compact}: the lifespan baseline ({}) leaves \
                 {:.1}px under it inside a {}px card — it touches the frame",
                geo.date_y,
                geo.rect_h - geo.date_y,
                geo.rect_h
            );
        }
    }
}

/// The first name line starts below the portrait, not across it.
///
/// The portrait and the baselines are separate numbers that only meet on
/// screen, and a theme that centres its names under the portrait has no
/// margin for error: the medieval compact card set its first baseline 2px
/// under the medallion, so every given name on the deepest ancestor row
/// was drawn across the bottom of the photograph.
#[test]
fn every_theme_starts_its_names_below_the_portrait() {
    let i18n = I18n::new(crate::i18n::Language::english());
    for (name, theme) in [
        ("classic", &PedigreeTheme::CLASSIC),
        ("medieval", &PedigreeTheme::MEDIEVAL),
    ] {
        for is_compact in [false, true] {
            let node = card(is_compact, "Given_1", "Branch_A");
            let geo = card_geometry(&node, theme, &i18n);
            // A card that sets its names beside the portrait is free to
            // start them level with it; only a centred column stacks.
            if geo.text_anchor != "middle" {
                continue;
            }
            // Capitals and ascenders reach roughly the type size above
            // the baseline, which is what has to clear the portrait.
            let ascender_top = geo.given_y - f64::from(geo.given_font_px);
            let photo_bottom = geo.photo_y + geo.photo_h;
            assert!(
                ascender_top >= photo_bottom,
                "{name} compact={is_compact}: the given name reaches up to \
                 {ascender_top} but the portrait ends at {photo_bottom}, so \
                 the line is drawn across it"
            );
        }
    }
}

/// The medieval badge sits outside the cartouche, left of and level with
/// its bottom point. Above the crown it can land on a ruled connector.
#[test]
fn medieval_more_relations_badge_stays_left_of_the_bottom_point() {
    let i18n = I18n::new(crate::i18n::Language::english());
    let theme = &PedigreeTheme::MEDIEVAL;

    for is_compact in [false, true] {
        let geo = card_geometry(&card(is_compact, "Given_1", "Branch_A"), theme, &i18n);
        assert!(geo.more_relations_x > theme.metrics.padding);
        assert!(geo.more_relations_x < geo.photo_x);
        assert_eq!(geo.more_relations_y, theme.metrics.padding + geo.rect_h);
        assert!(geo.more_relations_x < theme.metrics.padding + geo.rect_w / 2.0);
    }
}

/// A card has to fit the column the layout gives it.
///
/// Two numbers decide this and they live far apart: `card_w` scales the
/// Reingold-Tilford coordinates, while `padding` and the drawn rectangle
/// decide how much of the resulting column the card actually covers. A
/// theme can leave both looking reasonable and still have its cards eat
/// their neighbours — which the medieval theme did, at the deepest
/// ancestor row, where the column is the narrowest on the chart.
///
/// Checked per theme rather than per render, because the overlap it
/// catches is a property of the numbers, not of any one pedigree.
#[test]
fn no_theme_lets_its_cards_eat_their_neighbours() {
    for (name, theme) in [
        ("classic", &PedigreeTheme::CLASSIC),
        ("medieval", &PedigreeTheme::MEDIEVAL),
    ] {
        let m = &theme.metrics;
        for is_compact in [false, true] {
            let drawn = m.padding + m.rect(is_compact).0;
            let column = m.column(is_compact);
            assert!(
                drawn <= column,
                "{name} compact={is_compact}: a card drawn from {}px to {drawn}px \
                 overruns its {column}px column by {:.1}px, so neighbours overlap",
                m.padding,
                drawn - column
            );
        }
    }
}

/// The medieval theme lays out and measures its own way.
///
/// Beyond pinning it, this checks the property that made the card larger
/// in the first place: a frame and a medallion take real room, and taking
/// it from the text column instead would leave names truncated where the
/// classic theme shows them whole. So its column must be no narrower.
#[test]
fn the_medieval_theme_has_room_for_what_the_classic_one_shows() {
    let data = wide_pedigree();
    let layout = compute_layout(
        id(ROOT),
        &data,
        None,
        &HashSet::new(),
        PedigreeLayoutOptions::full(3, 2),
        &PedigreeTheme::MEDIEVAL,
    );
    let i18n = I18n::new(crate::i18n::Language::english());

    for is_compact in [false, true] {
        let classic = text_max_width(is_compact, &PedigreeTheme::CLASSIC);
        let medieval = text_max_width(is_compact, &PedigreeTheme::MEDIEVAL);
        assert!(
            medieval >= classic,
            "compact={is_compact}: the medieval column ({medieval}) is narrower \
             than the classic one ({classic}), so it truncates names the classic \
             theme shows whole"
        );
    }

    // The drawn frame, its second rule and the medallion all have to fit
    // inside the box the layout reserved.
    let m = PedigreeTheme::MEDIEVAL.metrics;
    let style = PedigreeTheme::MEDIEVAL.card;
    let CardFrame::Cartouche { inner_inset } = style.frame else {
        panic!("the medieval theme is specified to draw a cartouche");
    };
    assert!(
        style.photo_x_full + style.photo_w < m.inner_w,
        "the medallion overruns the card"
    );
    assert!(
        style.photo_y + style.photo_h < m.inner_h + m.padding,
        "the medallion overruns the card vertically"
    );
    assert!(
        inner_inset > 0.0 && inner_inset < m.inner_h / 2.0,
        "the inner rule is not inside the frame"
    );
    assert!(
        style.photo_x_full > m.padding + inner_inset,
        "the medallion sits on top of the inner rule"
    );

    let mut out = String::new();
    for (i, n) in layout.asc_nodes.iter().enumerate() {
        out.push_str(&format!(
            "asc card[{i}] x={:.4} y={:.4} compact={}\n",
            n.x, n.y, n.is_compact
        ));
    }
    for (i, p) in layout.asc_links.iter().enumerate() {
        out.push_str(&format!("asc link[{i}] {p}\n"));
    }
    out.push_str(&format!(
        "canvas total=({:.4},{:.4}) root=({:.4},{:.4})\n",
        layout.total_w, layout.total_h, layout.root_cx, layout.root_cy
    ));
    out.push_str(&describe_card(
        "root",
        &card_geometry(&layout.asc_nodes[0], &PedigreeTheme::MEDIEVAL, &i18n),
    ));
    out.push_str(&describe_card(
        "compact-named",
        &card_geometry(
            &card(true, "Given_1", "Branch_A"),
            &PedigreeTheme::MEDIEVAL,
            &i18n,
        ),
    ));
    assert_golden(&out, EXPECTED_MEDIEVAL, "medieval");
}

const EXPECTED_MEDIEVAL: &str = r#"
asc card[0] x=412.2500 y=568.0000 compact=false
asc card[1] x=630.5000 y=378.0000 compact=false
asc card[2] x=727.5000 y=188.0000 compact=false
asc card[3] x=824.5000 y=0.0000 compact=true
asc card[4] x=679.0000 y=0.0000 compact=true
asc card[5] x=533.5000 y=188.0000 compact=false
asc card[6] x=194.0000 y=378.0000 compact=false
asc card[7] x=339.5000 y=188.0000 compact=false
asc card[8] x=436.5000 y=0.0000 compact=true
asc card[9] x=291.0000 y=0.0000 compact=true
asc card[10] x=48.5000 y=188.0000 compact=false
asc card[11] x=145.5000 y=0.0000 compact=true
asc card[12] x=0.0000 y=0.0000 compact=true
asc card[13] x=806.2500 y=568.0000 compact=false
asc link[0] M509.25,586 L509.25,568 291,568 291,550
asc link[1] M509.25,586 L509.25,568 727.5,568
asc link[2] M727.5,396 L727.5,378 630.5,378 630.5,360
asc link[3] M727.5,396 L727.5,378 824.5,378 824.5,360
asc link[4] M824.5,206 L824.5,188 751.75,188 751.75,170
asc link[5] M824.5,206 L824.5,188 897.25,188 897.25,170
asc link[6] M291,396 L291,378 145.5,378 145.5,360
asc link[7] M291,396 L291,378 436.5,378 436.5,360
asc link[8] M436.5,206 L436.5,188 363.75,188 363.75,170
asc link[9] M436.5,206 L436.5,188 509.25,188 509.25,170
asc link[10] M145.5,206 L145.5,188 72.75,188 72.75,170
asc link[11] M145.5,206 L145.5,188 218.25,188 218.25,170
asc link[12] M727.5,550 L727.5,568 903.25,568 903.25,586
canvas total=(1140.2500,1358.0000) root=(579.2500,733.0000)
root rect=(158.0000,162.0000) line=- photo_x=64.0000 text_x=97.0000 sosa=(120.0000,86.0000) given="Root"@110.0000 surname="BRANCH_A"@128.0000 date="ca 1849-< 1917"@146.0000 squeeze=None trigger=(97.0000,202.0000) plus=(97.0000,107.0000)
compact-named rect=(108.0000,160.0000) line=- photo_x=39.0000 text_x=72.0000 sosa=(95.0000,86.0000) given="Given_1"@110.0000 surname="BRANCH_A"@128.0000 date=""@146.0000 squeeze=None trigger=(72.0000,200.0000) plus=(72.0000,106.0000)
"#;

const EXPECTED_RULED_LINKS: &str = r#"
asc link[0] M370,340 L370,326.5 185,326.5 185,313
asc link[1] M370,340 L370,326.5 555,326.5
asc link[2] M555,244 L555,230.5 462.5,230.5 462.5,217
asc link[3] M555,244 L555,230.5 647.5,230.5 647.5,217
asc link[4] M647.5,148 L647.5,134.5 602.5,134.5 602.5,121
asc link[5] M647.5,148 L647.5,134.5 695,134.5 695,121
asc link[6] M185,244 L185,230.5 92.5,230.5 92.5,217
asc link[7] M185,244 L185,230.5 277.5,230.5 277.5,217
asc link[8] M277.5,148 L277.5,134.5 232.5,134.5 232.5,121
asc link[9] M277.5,148 L277.5,134.5 325,134.5 325,121
asc link[10] M92.5,148 L92.5,134.5 47.5,134.5 47.5,121
asc link[11] M92.5,148 L92.5,134.5 140,134.5 140,121
asc link[12] M555,313 L555,326.5 755,326.5 755,340
desc link[0] M262.5,38.5 L282.5,38.5
desc link[1] M277.5,38.5 L277.5,126.5 92.5,126.5 92.5,144
desc link[2] M277.5,38.5 L277.5,126.5 462.5,126.5 462.5,144
desc link[3] M170,178.5 L190,178.5
desc link[4] M185,178.5 L185,222.5 185,222.5 185,240
"#;

const EXPECTED_CARD_INTERIOR: &str = r#"
root rect=(175.0000,67.0000) line=M9,10 L9,60 photo_x=10.0000 text_x=70.0000 sosa=(57.5000,57.5000) given="Root"@21.0000 surname="BRANCH_A"@35.0000 date="ca 1849-< 1917"@49.0000 squeeze=None trigger=(92.5000,94.0000) plus=(92.5000,46.5000)
dated-ancestor rect=(175.0000,67.0000) line=M9,10 L9,60 photo_x=10.0000 text_x=70.0000 sosa=(57.5000,57.5000) given="Father_1"@21.0000 surname="BRANCH_A"@35.0000 date="1820-"@49.0000 squeeze=None trigger=(92.5000,94.0000) plus=(92.5000,46.5000)
empty-compact-slot rect=(82.0000,115.0000) line=M19,10 L19,60 photo_x=20.0000 text_x=10.0000 sosa=(67.5000,57.5000) given=""@81.0000 surname=""@81.0000 date=""@81.0000 squeeze=None trigger=(46.0000,142.0000) plus=(46.0000,70.5000)
empty-slot rect=(175.0000,67.0000) line=M9,10 L9,60 photo_x=10.0000 text_x=70.0000 sosa=(57.5000,57.5000) given=""@21.0000 surname=""@21.0000 date=""@21.0000 squeeze=None trigger=(92.5000,94.0000) plus=(92.5000,46.5000)
compact-named rect=(82.0000,115.0000) line=M19,10 L19,60 photo_x=20.0000 text_x=10.0000 sosa=(67.5000,57.5000) given="Given_1"@81.0000 surname="BRANCH_A"@95.0000 date=""@109.0000 squeeze=None trigger=(46.0000,142.0000) plus=(46.0000,70.5000)
compact-overflowing rect=(82.0000,115.0000) line=M19,10 L19,60 photo_x=20.0000 text_x=10.0000 sosa=(67.5000,57.5000) given="Maximilian_A…"@81.0000 surname="BRANCH_LO…"@95.0000 date=".. 1691-.. 1745"@109.0000 squeeze=None trigger=(46.0000,142.0000) plus=(46.0000,70.5000)
full-overflowing rect=(175.0000,67.0000) line=M9,10 L9,60 photo_x=10.0000 text_x=70.0000 sosa=(57.5000,57.5000) given="Maximilian_Alexander"@21.0000 surname="BRANCH_LONGNA…"@35.0000 date=".. 1691-.. 1745"@49.0000 squeeze=None trigger=(92.5000,94.0000) plus=(92.5000,46.5000)
narrow-theme-compact rect=(60.0000,115.0000) line=M19,10 L19,60 photo_x=20.0000 text_x=10.0000 sosa=(67.5000,57.5000) given="Maximili…"@81.0000 surname="BRANCH…"@95.0000 date=".. 1691-.. 1745"@109.0000 squeeze=Some(50.0) trigger=(35.0000,142.0000) plus=(35.0000,70.5000)
"#;

#[test]
fn the_classic_geometry_is_unchanged() {
    let data = wide_pedigree();
    let layout = compute_layout(
        id(ROOT),
        &data,
        None,
        &HashSet::new(),
        PedigreeLayoutOptions::full(3, 2),
        &PedigreeTheme::CLASSIC,
    );
    assert_golden(
        &describe_layout(&layout),
        EXPECTED_WIDE_PEDIGREE,
        "wide_pedigree",
    );
}

const EXPECTED_WIDE_PEDIGREE: &str = r#"
asc card[0] id=1 x=277.5000 y=336.0000 compact=false sibling=false given="Root" surname="Branch_A" span="ca 1849-< 1917"
asc card[1] id=4 x=462.5000 y=240.0000 compact=false sibling=false given="Mother_1" surname="Branch_B" span=""
asc card[2] id=7 x=555.0000 y=144.0000 compact=false sibling=false given="Grandmother_2" surname="Branch_D" span=""
asc card[3] id=- x=647.5000 y=0.0000 compact=true sibling=false given="" surname="" span=""
asc card[4] id=- x=555.0000 y=0.0000 compact=true sibling=false given="" surname="" span=""
asc card[5] id=- x=370.0000 y=144.0000 compact=false sibling=false given="" surname="" span=""
asc card[6] id=3 x=92.5000 y=240.0000 compact=false sibling=false given="Father_1" surname="Branch_A" span="1820-"
asc card[7] id=6 x=185.0000 y=144.0000 compact=false sibling=false given="Grandmother_1" surname="Branch_C" span=""
asc card[8] id=- x=277.5000 y=0.0000 compact=true sibling=false given="" surname="" span=""
asc card[9] id=- x=185.0000 y=0.0000 compact=true sibling=false given="" surname="" span=""
asc card[10] id=5 x=0.0000 y=144.0000 compact=false sibling=false given="Grandfather_1" surname="Branch_A" span=""
asc card[11] id=- x=92.5000 y=0.0000 compact=true sibling=false given="" surname="" span=""
asc card[12] id=- x=0.0000 y=0.0000 compact=true sibling=false given="" surname="" span=""
asc card[13] id=2 x=662.5000 y=336.0000 compact=false sibling=false given="Sibling_1" surname="Branch_A" span=""
desc card[0] id=1 x=92.5000 y=0.0000 compact=false sibling=false given="Root" surname="Branch_A" span="ca 1849-< 1917"
desc card[1] id=8 x=277.5000 y=0.0000 compact=false sibling=true given="Spouse_1" surname="Branch_E" span=""
desc card[2] id=10 x=370.0000 y=140.0000 compact=false sibling=false given="Child_2" surname="Branch_A" span=""
desc card[3] id=9 x=0.0000 y=140.0000 compact=false sibling=false given="Child_1" surname="Branch_A" span=""
desc card[4] id=11 x=185.0000 y=140.0000 compact=false sibling=true given="Spouse_2" surname="Branch_F" span=""
desc card[5] id=12 x=92.5000 y=236.0000 compact=false sibling=false given="Grandchild_1" surname="Branch_A" span=""
asc link[0] M370,340 L370,335 S370,326.5 362,326.5 L193,326.5 S185,326.5 185,318 L185,313
asc link[1] M370,340 L370,335 S370,326.5 378,326.5 L555,326.5
asc link[2] M555,244 L555,239 S555,230.5 547,230.5 L470.5,230.5 S462.5,230.5 462.5,222 L462.5,217
asc link[3] M555,244 L555,239 S555,230.5 563,230.5 L639.5,230.5 S647.5,230.5 647.5,222 L647.5,217
asc link[4] M647.5,148 L647.5,143 S647.5,134.5 639.5,134.5 L610.5,134.5 S602.5,134.5 602.5,126 L602.5,121
asc link[5] M647.5,148 L647.5,143 S647.5,134.5 655.5,134.5 L687,134.5 S695,134.5 695,126 L695,121
asc link[6] M185,244 L185,239 S185,230.5 177,230.5 L100.5,230.5 S92.5,230.5 92.5,222 L92.5,217
asc link[7] M185,244 L185,239 S185,230.5 193,230.5 L269.5,230.5 S277.5,230.5 277.5,222 L277.5,217
asc link[8] M277.5,148 L277.5,143 S277.5,134.5 269.5,134.5 L240.5,134.5 S232.5,134.5 232.5,126 L232.5,121
asc link[9] M277.5,148 L277.5,143 S277.5,134.5 285.5,134.5 L317,134.5 S325,134.5 325,126 L325,121
asc link[10] M92.5,148 L92.5,143 S92.5,134.5 84.5,134.5 L55.5,134.5 S47.5,134.5 47.5,126 L47.5,121
asc link[11] M92.5,148 L92.5,143 S92.5,134.5 100.5,134.5 L132,134.5 S140,134.5 140,126 L140,121
asc link[12] M555,313 L555,326.5 747,326.5 S755,326.5 755,334.5 L755,340
desc link[0] M262.5,38.5 L282.5,38.5
desc link[1] M277.5,38.5 L277.5,126.5 100.5,126.5 S92.5,126.5 92.5,134.5 L92.5,144
desc link[2] M277.5,38.5 L277.5,126.5 454.5,126.5 S462.5,126.5 462.5,134.5 L462.5,144
desc link[3] M170,178.5 L190,178.5
desc link[4] M185,178.5 L185,222.5 185,222.5 185,240
canvas main=(50.0000,50.0000) desc=(185.0000,336.0000) total=(947.5000,812.0000) content=(473.7500,406.0000,847.5000,712.0000) root=(420.0000,434.0000)
"#;
