//! The flat result of a layout, and the scene a chart draws from it.

use super::*;

/// A positioned node on the canvas (derived from TreeNode after layout).
#[derive(Clone, Debug)]
pub(super) struct LayoutNode {
    pub(super) id: Option<Uuid>,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) sex: Sex,
    pub(super) label_surname: String,
    pub(super) label_given: String,
    pub(super) birth_year: Option<QualifiedYear>,
    pub(super) death_year: Option<QualifiedYear>,
    pub(super) sosa_badge: SosaBadge,
    pub(super) is_self: bool,
    pub(super) is_compact: bool,
    /// For empty ancestor slots: which child they belong to.
    pub(super) child_of: Option<Uuid>,
    pub(super) is_father: bool,
    pub(super) is_sibling: bool,
    /// True when this person has parents, spouses, or children recorded in
    /// the tree that are not rendered anywhere in the current layout (cut
    /// off by depth limits, or simply not part of the direct ascending/
    /// descending line). Drives the small "+" badge on the card.
    pub(super) has_more_relations: bool,
}

/// Result of the pedigree layout computation.
///
/// The ascending and descending trees are kept in their own coordinate spaces so
/// that their SVG groups can each receive the correct `translate()` transform.
#[cfg_attr(test, derive(Default))]
pub(super) struct PedigreeLayout {
    /// Ascending tree nodes in ascending-tree coordinate space.
    pub(super) asc_nodes: Vec<LayoutNode>,
    /// Descending tree nodes in descending-tree coordinate space.
    pub(super) desc_nodes: Vec<LayoutNode>,
    /// SVG connector paths for the ascending tree (in ascending coordinate space).
    pub(super) asc_links: Vec<String>,
    /// SVG connector paths for the descending tree (in descending coordinate space).
    pub(super) desc_links: Vec<String>,
    /// X translate applied to the outer SVG group (shifts content so x ≥ 0).
    pub(super) main_tx: f64,
    /// Y translate applied to the outer SVG group (shifts content so y ≥ 0).
    pub(super) main_ty: f64,
    /// X translate for the descending `<g>` (aligns desc root X with asc root X).
    pub(super) desc_tx: f64,
    /// Y translate for the descending `<g>` (= asc root y, aligns vertically).
    pub(super) desc_ty: f64,
    /// Total SVG viewport width.
    pub(super) total_w: f64,
    /// Total SVG viewport height.
    pub(super) total_h: f64,
    /// Real graph content centre x in final SVG coordinates, excluding margins.
    pub(super) content_cx: f64,
    /// Real graph content centre y in final SVG coordinates, excluding margins.
    pub(super) content_cy: f64,
    /// Real graph content width, excluding margins.
    pub(super) content_w: f64,
    /// Real graph content height, excluding margins.
    pub(super) content_h: f64,
    /// Root card centre x in final SVG coordinates (for auto-centering).
    pub(super) root_cx: f64,
    /// Root card centre y in final SVG coordinates (for auto-centering).
    pub(super) root_cy: f64,
}

/// True when `pid` has a recorded parent, spouse, or child that is not part
/// of `rendered_ids` — i.e. a relation the current ascending/descending
/// layout doesn't show (cut off by depth limits, or simply off the direct
/// line, e.g. an ancestor's other children or an extra marriage).
fn person_has_hidden_relations(
    pid: Uuid,
    data: &PedigreeData,
    rendered_ids: &HashSet<Uuid>,
) -> bool {
    if let Some(fam_ids) = data.families_as_child.get(&pid) {
        for fid in fam_ids {
            if let Some(spouses) = data.spouses_by_family.get(fid)
                && spouses
                    .iter()
                    .any(|sp| !rendered_ids.contains(&sp.person_id))
            {
                return true;
            }
        }
    }
    if let Some(fam_ids) = data.families_as_spouse.get(&pid) {
        for fid in fam_ids {
            if let Some(spouses) = data.spouses_by_family.get(fid)
                && spouses
                    .iter()
                    .any(|sp| sp.person_id != pid && !rendered_ids.contains(&sp.person_id))
            {
                return true;
            }
            if let Some(children) = data.children_by_family.get(fid)
                && children
                    .iter()
                    .any(|c| !rendered_ids.contains(&c.person_id))
            {
                return true;
            }
        }
    }
    false
}

/// A computed layout, shared with the canvas that draws it.
///
/// Equality is identity: the canvas redraws when the layout is recomputed and
/// is skipped when the chart re-renders around an unchanged one.
#[derive(Clone)]
pub(super) struct SharedLayout(Rc<PedigreeLayout>);

impl PartialEq for SharedLayout {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl std::ops::Deref for SharedLayout {
    type Target = PedigreeLayout;

    fn deref(&self) -> &PedigreeLayout {
        &self.0
    }
}

/// What a chart's layout was computed from.
pub(super) struct LayoutKey {
    pub(super) root: Uuid,
    pub(super) data: SharedPedigree,
    sosa_root: Option<Uuid>,
    sosa_ids: Option<AncestorSet>,
    pub(super) shape: SceneShape,
}

/// The part of a [`LayoutKey`] that is not read off the chart's props.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct SceneShape {
    pub(super) view: PedigreeView,
    pub(super) ancestor_levels: usize,
    pub(super) descendant_levels: usize,
    pub(super) theme: &'static PedigreeTheme,
    /// How the tree writes the lifespans the wheels and fans lay out.
    pub(super) dates: DateStyle,
}

impl LayoutKey {
    pub(super) fn of(props: &PedigreeChartProps, shape: SceneShape) -> Self {
        Self {
            root: props.root_person_id,
            data: props.data.clone(),
            sosa_root: props.sosa_root_person_id,
            sosa_ids: props.sosa_ancestor_ids.clone(),
            shape,
        }
    }

    pub(super) fn matches(&self, props: &PedigreeChartProps, shape: SceneShape) -> bool {
        self.root == props.root_person_id
            && self.data == props.data
            && self.sosa_root == props.sosa_root_person_id
            && self.shape == shape
            && self.sosa_ids == props.sosa_ancestor_ids
    }
}

/// A laid-out chart in whichever view the viewer chose.
#[derive(Clone, PartialEq)]
pub(super) enum ChartScene {
    Tree(SharedLayout),
    Circular(circular::SharedCircular),
    Lineage(lineage::SharedLineage),
}

impl ChartScene {
    /// How far the view may be zoomed: [`ZOOM_MAX`], or further for a
    /// circular chart whose narrowest labels need it to reach their size.
    pub(super) fn max_zoom(&self) -> f64 {
        match self {
            Self::Circular(layout) => layout.max_zoom,
            Self::Tree(_) | Self::Lineage(_) => ZOOM_MAX,
        }
    }

    /// What a fit frames, whichever view is drawn with `metrics`.
    pub(super) fn fit_target(&self, metrics: &PedigreeMetrics) -> FitTarget {
        match self {
            Self::Tree(layout) => FitTarget::of(layout, metrics),
            Self::Circular(layout) => layout.fit_target(),
            Self::Lineage(layout) => layout.fit_target(metrics),
        }
    }
}

/// The SOSA root's ancestors: the server's set when it sent one, else a
/// traversal that only sees the pedigree window.
fn resolve_sosa_ancestors(props: &PedigreeChartProps) -> AncestorSet {
    props
        .sosa_ancestor_ids
        .clone()
        .or_else(|| {
            props
                .sosa_root_person_id
                .map(|sosa_id| Shared::new(props.data.ancestor_set(sosa_id)))
        })
        .unwrap_or_default()
}

/// The `ui.compute` label of laying `view` out, so that a trace tells the
/// views apart.
fn layout_label(view: PedigreeView) -> &'static str {
    match view {
        PedigreeView::Tree => "pedigree_layout.tree",
        PedigreeView::Wheel => "pedigree_layout.wheel",
        PedigreeView::Fan => "pedigree_layout.fan",
        PedigreeView::DescendantWheel => "pedigree_layout.descendant_wheel",
        PedigreeView::DescendantFan => "pedigree_layout.descendant_fan",
        PedigreeView::Lineage => "pedigree_layout.lineage",
        PedigreeView::DescendantLineage => "pedigree_layout.descendant_lineage",
        PedigreeView::Hourglass => "pedigree_layout.hourglass",
        PedigreeView::Bowtie => "pedigree_layout.bowtie",
    }
}

/// Lays the chart out in `shape`'s view.
fn compute_scene(props: &PedigreeChartProps, shape: SceneShape) -> ChartScene {
    let label = layout_label(shape.view);
    let sosa_ancestors = resolve_sosa_ancestors(props);
    // Every person an ancestor-only view draws is an ancestor of its root, so
    // the badge marking the SOSA root's ancestors would say nothing there; it
    // keeps the SOSA root's own mark and the user's.
    let no_ancestor_badges = HashSet::new();
    // A descendant chart keeps them: among the descendants, the badge traces
    // the line that leads to the SOSA root.
    let descendant_circular = |arc| {
        ChartScene::Circular(circular::SharedCircular(Rc::new(
            crate::ui_observability::measure_ui(label, || {
                circular::descendant_circular_layout(
                    arc,
                    props.root_person_id,
                    &props.data,
                    shape.descendant_levels,
                    props.sosa_root_person_id,
                    &sosa_ancestors,
                    shape.dates,
                )
            }),
        )))
    };
    let horizontal = |layout: &dyn Fn() -> lineage::LineageLayout| {
        ChartScene::Lineage(lineage::SharedLineage(Rc::new(
            crate::ui_observability::measure_ui(label, layout),
        )))
    };
    let circular = |arc| {
        ChartScene::Circular(circular::SharedCircular(Rc::new(
            crate::ui_observability::measure_ui(label, || {
                circular::circular_layout(
                    arc,
                    props.root_person_id,
                    &props.data,
                    shape.ancestor_levels,
                    props.sosa_root_person_id,
                    &no_ancestor_badges,
                    shape.dates,
                )
            }),
        )))
    };
    match shape.view {
        PedigreeView::Tree => ChartScene::Tree(SharedLayout(Rc::new(
            crate::ui_observability::measure_ui(label, || {
                compute_layout(
                    props.root_person_id,
                    &props.data,
                    props.sosa_root_person_id,
                    &sosa_ancestors,
                    PedigreeLayoutOptions::full(shape.ancestor_levels, shape.descendant_levels),
                    shape.theme,
                )
            }),
        ))),
        PedigreeView::Wheel => circular(circular::ChartArc::WHEEL),
        PedigreeView::Fan => circular(circular::ChartArc::FAN),
        PedigreeView::DescendantWheel => descendant_circular(circular::ChartArc::DESCENDANT_WHEEL),
        PedigreeView::DescendantFan => descendant_circular(circular::ChartArc::DESCENDANT_FAN),
        PedigreeView::Lineage => horizontal(&|| {
            lineage::lineage_layout(
                props.root_person_id,
                &props.data,
                shape.ancestor_levels,
                props.sosa_root_person_id,
                &no_ancestor_badges,
                shape.theme,
            )
        }),
        PedigreeView::DescendantLineage => horizontal(&|| {
            lineage::descendant_lineage_layout(
                props.root_person_id,
                &props.data,
                shape.descendant_levels,
                props.sosa_root_person_id,
                &sosa_ancestors,
                shape.theme,
            )
        }),
        PedigreeView::Hourglass => horizontal(&|| {
            lineage::hourglass_layout(
                props.root_person_id,
                &props.data,
                shape.ancestor_levels,
                shape.descendant_levels,
                props.sosa_root_person_id,
                &sosa_ancestors,
                shape.theme,
            )
        }),
        PedigreeView::Bowtie => horizontal(&|| {
            lineage::bowtie_layout(
                props.root_person_id,
                &props.data,
                shape.ancestor_levels,
                props.sosa_root_person_id,
                &no_ancestor_badges,
                shape.theme,
            )
        }),
    }
}

/// The scene for `shape`, from `cache` when nothing it depends on changed.
///
/// The chart re-renders for plenty of other reasons — the event panel, the
/// depth popover, the selection — and each of those used to recompute the
/// whole layout.
pub(super) fn cached_scene(
    cache: &RefCell<Option<(LayoutKey, ChartScene)>>,
    props: &PedigreeChartProps,
    shape: SceneShape,
) -> ChartScene {
    let mut cache = cache.borrow_mut();
    if let Some((key, scene)) = &*cache
        && key.matches(props, shape)
    {
        return scene.clone();
    }
    let scene = compute_scene(props, shape);
    *cache = Some((LayoutKey::of(props, shape), scene.clone()));
    scene
}

/// Compute the RT layout for both ascending and descending trees.
///
/// Uses two independent `LayoutTreeService`-equivalent passes (one per tree) and
/// computes the SVG group transforms needed to make the root card appear at the
/// same canvas position in both trees.
/// Lay the pedigree out.
///
/// The SOSA root and its ancestor set are parameters rather than fields read
/// off `data`: the chart resolves them from its own props, and copying the
/// whole pedigree just to write two fields into it cost more than the layout.
#[derive(Clone, Copy)]
pub(super) struct PedigreeLayoutOptions {
    pub(super) ancestor_levels: usize,
    pub(super) descendant_levels: usize,
    include_root_siblings: bool,
}

impl PedigreeLayoutOptions {
    pub(super) const fn full(ancestor_levels: usize, descendant_levels: usize) -> Self {
        Self {
            ancestor_levels,
            descendant_levels,
            include_root_siblings: true,
        }
    }

    pub(super) const fn mini(ancestor_levels: usize, descendant_levels: usize) -> Self {
        Self {
            ancestor_levels,
            descendant_levels,
            include_root_siblings: false,
        }
    }
}

/// The horizontal extent of the root couple, with the root drawn at
/// `root_x`: the root's card widened by its spouses from the descending tree —
/// to the right of a male root (his wife), to the left of a female one.
fn root_couple_extent(desc_arena: &[TreeNode], root_x: f64) -> (f64, f64) {
    let root = &desc_arena[0];
    let mut min_x = root_x;
    let mut max_x = root_x;
    if root.after == 0 && !root.siblings.is_empty() {
        // Male root: wife is to the right → extend maxX.
        let last_si = *root.siblings.last().unwrap();
        max_x += desc_arena[last_si].x - root.x;
    } else if !root.siblings.is_empty() {
        // Female root: husband is to the left → extend minX.
        let first_si = root.siblings[0];
        min_x -= root.x - desc_arena[first_si].x;
    }
    (min_x, max_x)
}

/// Position and depth of the root's `index`-th parent in the ascending tree.
fn root_parent_anchor(asc_arena: &[TreeNode], index: usize) -> Option<(f64, f64, i32)> {
    asc_arena[0]
        .children
        .get(index)
        .map(|&ci| (asc_arena[ci].x, asc_arena[ci].y, asc_arena[ci].depth))
}

/// The extent of a layout's cards, before its margin.
#[derive(Clone, Copy)]
pub(super) struct Bounds {
    pub(super) min_x: f64,
    pub(super) max_x: f64,
    min_y: f64,
    max_y: f64,
}

impl Bounds {
    const EMPTY: Self = Self {
        min_x: f64::INFINITY,
        max_x: f64::NEG_INFINITY,
        min_y: f64::INFINITY,
        max_y: f64::NEG_INFINITY,
    };

    /// Grows to hold a card `w` by `h` at `(x, y)`.
    pub(super) fn add(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.min_x = self.min_x.min(x);
        self.max_x = self.max_x.max(x + w);
        self.min_y = self.min_y.min(y);
        self.max_y = self.max_y.max(y + h);
    }
}

/// The root's biological siblings, drawn on the root's row outside the
/// Reingold–Tilford layout: the elder to the left, linked to the father, the
/// younger to the right, linked to the mother (or the father when there is
/// no mother).
struct SiblingRow<'a> {
    pub(super) cards: &'a CardSource<'a>,
    pub(super) theme: &'a PedigreeTheme,
    pub(super) last_level: i32,
}

impl SiblingRow<'_> {
    /// The siblings' cards; their links are pushed onto `links`.
    pub(super) fn place(
        &self,
        root_id: Uuid,
        asc_arena: &[TreeNode],
        desc_arena: &[TreeNode],
        links: &mut Vec<String>,
    ) -> Vec<LayoutNode> {
        let all_siblings = get_siblings(root_id, self.cards.data);
        if all_siblings.len() <= 1 {
            return Vec::new();
        }
        let metrics = &self.theme.metrics;
        let root_sib_idx = all_siblings.iter().position(|&s| s == root_id).unwrap_or(0);
        let (before, after) = (
            &all_siblings[..root_sib_idx],
            &all_siblings[root_sib_idx + 1..],
        );
        let (row_y, root_x) = (asc_arena[0].y, asc_arena[0].x);
        let (sib_min_x, sib_max_x) = root_couple_extent(desc_arena, root_x);
        // Father: asc_arena[0].children[0], Mother: children[1] (if present).
        let father = root_parent_anchor(asc_arena, 0);
        let mother = root_parent_anchor(asc_arena, usize::from(asc_arena[0].children.len() > 1));
        // Elder siblings count down from the root, so the furthest is "last".
        let elder = before.iter().enumerate().map(|(i, &id)| {
            let x = sib_min_x - metrics.sibling_spacing * (before.len() - i) as f64;
            let simple = father.is_some_and(|(fx, _, _)| x >= fx);
            (id, x, father, before.len() - i - 1, before.len(), simple)
        });
        let younger = after.iter().enumerate().map(|(i, &id)| {
            let x = sib_max_x + metrics.sibling_spacing * (i + 1) as f64;
            let simple = mother.is_some_and(|(px, _, _)| x <= px);
            (id, x, mother, i, after.len(), simple)
        });
        let mut nodes = Vec::new();
        for (sib_id, sib_x, parent, index, count, simple) in elder.chain(younger) {
            nodes.push(self.cards.card(sib_id).card_at(sib_id, sib_x, row_y));
            let Some((px, py, depth)) = parent else {
                continue;
            };
            links.push(link_path(
                &LinkSpec::RootSibling {
                    from: Point::new(px, py),
                    to: Point::new(sib_x, row_y),
                    from_depth: depth,
                    index,
                    count,
                    simple,
                    last_level: self.last_level,
                },
                self.theme.link_style,
                metrics,
            ));
        }
        nodes
    }
}

pub(super) fn compute_layout(
    root_id: Uuid,
    data: &PedigreeData,
    sosa_root_id: Option<Uuid>,
    sosa_ancestors: &HashSet<Uuid>,
    options: PedigreeLayoutOptions,
    theme: &PedigreeTheme,
) -> PedigreeLayout {
    let metrics = &theme.metrics;
    let last_asc_level = -(options.ancestor_levels as i32);

    let cards = CardSource {
        data,
        sosa_root_id,
        sosa_ancestors,
    };

    // ── Ascending tree ──
    let mut asc_arena = build_ascending_tree(root_id, &cards, options.ancestor_levels);
    layout_tree(&mut asc_arena, last_asc_level, metrics);
    let mut asc_links = collect_links(&asc_arena, last_asc_level, theme);

    // ── Descending tree ──
    let mut desc_arena = build_descending_tree(root_id, &cards, options.descendant_levels);
    layout_tree(&mut desc_arena, 0, metrics);
    let desc_links = collect_links(&desc_arena, 0, theme);

    // Root is always at arena index 0 in both trees.
    let asc_root_x = asc_arena[0].x;
    let asc_root_y = asc_arena[0].y;
    let desc_root_x = desc_arena[0].x;
    let desc_root_y = desc_arena[0].y;

    // Descending-group SVG transform that aligns desc root with asc root:
    //   global_x(desc_node) = desc_node.x + desc_tx + main_tx
    //   global_x(asc_node)  = asc_node.x          + main_tx
    // At root: asc_root_x = desc_root_x + desc_tx  →  desc_tx = asc_root_x - desc_root_x
    let desc_tx = asc_root_x - desc_root_x;
    let desc_ty = asc_root_y - desc_root_y; // desc_root_y is 0 after layout_tree

    // ── Root biological siblings (placed outside RT layout, same row as root).
    let extra_asc_nodes = if options.include_root_siblings {
        let row = SiblingRow {
            cards: &cards,
            theme,
            last_level: last_asc_level,
        };
        row.place(root_id, &asc_arena, &desc_arena, &mut asc_links)
    } else {
        Vec::new()
    };

    // ── Global bounding box (descending nodes shifted by desc_tx/ty) ──
    let asc_all = collect_all_nodes(&asc_arena);
    let desc_all = collect_all_nodes(&desc_arena);
    let mut bounds = Bounds::EMPTY;
    for tn in asc_all.iter().map(|&ni| &asc_arena[ni]) {
        let compact = tn.depth == last_asc_level;
        let (cw, ch) = if compact {
            (metrics.compact_w, metrics.compact_h)
        } else {
            (metrics.card_w, metrics.card_h)
        };
        bounds.add(tn.x, tn.y, cw, ch);
    }
    for tn in desc_all.iter().map(|&ni| &desc_arena[ni]) {
        let ch = if tn.depth > 0 {
            metrics.desc_h
        } else {
            metrics.card_h
        };
        bounds.add(tn.x + desc_tx, tn.y + desc_ty, metrics.card_w, ch);
    }
    // The focus card's "⋮" trigger hangs below it; a fit must frame it too.
    bounds.add(
        asc_root_x,
        asc_root_y,
        metrics.card_w,
        metrics.card_h + theme.card.menu_gap + 2.0 * theme.card.menu_r,
    );
    // Include root biological siblings in bounding box.
    for node in &extra_asc_nodes {
        bounds.add(node.x, node.y, metrics.card_w, metrics.card_h);
    }
    let Bounds {
        min_x: gmin_x,
        max_x: gmax_x,
        min_y: gmin_y,
        max_y: gmax_y,
    } = bounds;

    let margin = metrics.layout_margin;
    // Shift so that no node has a negative coordinate inside the main group.
    let main_tx = (-gmin_x + margin).max(margin);
    let main_ty = (-gmin_y + margin).max(margin);
    let total_w = (gmax_x - gmin_x + 2.0 * margin).max(metrics.card_w);
    let total_h = (gmax_y - gmin_y + 2.0 * margin).max(metrics.card_h);
    let content_cx = (gmin_x + gmax_x) / 2.0 + main_tx;
    let content_cy = (gmin_y + gmax_y) / 2.0 + main_ty;
    let content_w = (gmax_x - gmin_x).max(metrics.card_w);
    let content_h = (gmax_y - gmin_y).max(metrics.card_h);

    // Root card centre in final SVG coordinates (used for auto-centering).
    let root_cx = asc_root_x + main_tx + metrics.card_w / 2.0;
    let root_cy = asc_root_y + main_ty + metrics.card_h / 2.0;

    // ── Build LayoutNode lists ──
    let make_node = |ni: usize, arena: &[TreeNode], is_compact: bool| {
        arena[ni].card.to_layout(&arena[ni], is_compact)
    };

    let mut asc_nodes: Vec<LayoutNode> = asc_all
        .iter()
        .map(|&ni| make_node(ni, &asc_arena, asc_arena[ni].depth == last_asc_level))
        .collect();
    asc_nodes.extend(extra_asc_nodes);
    let mut desc_nodes: Vec<LayoutNode> = desc_all
        .iter()
        .map(|&ni| make_node(ni, &desc_arena, false))
        .collect();

    // ── Flag cards with relations not shown anywhere in this layout ──
    let rendered_ids: HashSet<Uuid> = asc_nodes
        .iter()
        .chain(desc_nodes.iter())
        .filter_map(|n| n.id)
        .collect();
    for node in asc_nodes.iter_mut().chain(desc_nodes.iter_mut()) {
        if let Some(pid) = node.id {
            node.has_more_relations = person_has_hidden_relations(pid, data, &rendered_ids);
        }
    }

    PedigreeLayout {
        asc_nodes,
        desc_nodes,
        asc_links,
        desc_links,
        main_tx,
        main_ty,
        desc_tx,
        desc_ty,
        total_w,
        total_h,
        content_cx,
        content_cy,
        content_w,
        content_h,
        root_cx,
        root_cy,
    }
}
