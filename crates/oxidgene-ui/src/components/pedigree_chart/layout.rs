//! The layout algorithm, with no Dioxus: the arenas of the ascending and descending trees, the
//! Reingold-Tilford (Buchheim variant) placement, its corrections and the connectors.

use super::*;

//
// Reingold-Tilford (Buchheim variant) algorithm.
// All traversals use explicit stacks to avoid stack overflows on deep trees.

/// SOSA badge type for a node.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum SosaBadge {
    None,
    Root,
    Direct,
}

/// A node in the layout tree arena.
#[derive(Clone, Debug)]
pub(super) struct TreeNode {
    pub(super) id: Option<Uuid>,
    pub(super) depth: i32,
    /// What the card says; blank for an empty slot.
    pub(super) card: PersonNode,
    /// Indices into the TreeNode arena of children (for RT traversal).
    pub(super) children: Vec<usize>,
    /// Spouse node indices (siblings in RT terms).
    pub(super) siblings: Vec<usize>,
    parent2: Option<usize>,
    /// 0 = male-first ordering, 1 = female-first.
    pub(super) after: i32,
    pub(super) is_sibling: bool,
    before_sibling: bool,
    after_sibling: bool,
    pub(super) x: f64,
    pub(super) y: f64,
    /// For empty ancestor slots: which child they belong to.
    pub(super) child_of: Option<Uuid>,
    /// For empty ancestor slots: is this the father slot?
    pub(super) is_father: bool,
}

impl TreeNode {
    /// The card of person `id` on row `depth`, ordered by `after` (0 = male
    /// first, 1 = female first). It has no relatives until the caller links
    /// them.
    fn new_real(id: Uuid, depth: i32, card: PersonNode, after: i32) -> Self {
        Self {
            id: Some(id),
            card,
            after,
            ..Self::new_empty(depth, None, false)
        }
    }

    /// The layout's root: `root_id` on row 0, flagged with whether siblings
    /// are drawn before and after them.
    pub(super) fn root(root_id: Uuid, cards: &CardSource) -> Self {
        let siblings = get_siblings(root_id, cards.data);
        let index = siblings.iter().position(|&s| s == root_id).unwrap_or(0);
        let card = cards.card(root_id);
        let after = card.after();
        Self {
            before_sibling: index > 0,
            after_sibling: index < siblings.len().saturating_sub(1),
            ..Self::new_real(root_id, 0, card, after)
        }
    }

    fn new_empty(depth: i32, child_of: Option<Uuid>, is_father: bool) -> Self {
        Self {
            id: None,
            depth,
            card: PersonNode::blank(),
            children: vec![],
            siblings: vec![],
            parent2: None,
            after: 0,
            is_sibling: false,
            before_sibling: false,
            after_sibling: false,
            x: 0.0,
            y: 0.0,
            child_of,
            is_father,
        }
    }
}

/// Working node for the Reingold-Tilford algorithm.
#[derive(Clone, Debug)]
struct WrapNode {
    orig: usize,
    pub(super) parent: Option<usize>,
    pub(super) children: Vec<usize>,
    pub(super) siblings: Vec<usize>,
    parent2: Option<usize>,
    z: f64,
    pub(super) m: f64,
    pub(super) c: f64,
    pub(super) s: f64,
    pub(super) t: Option<usize>,
    /// ancestor pointer (self-index by default)
    pub(super) a: usize,
    pub(super) i: usize,
}

/// What one person's card says, read off the pedigree data.
#[derive(Clone, Debug)]
pub(super) struct PersonNode {
    pub(super) sex: Sex,
    pub(super) given: String,
    pub(super) surname: String,
    pub(super) birth_year: Option<QualifiedYear>,
    pub(super) death_year: Option<QualifiedYear>,
    pub(super) sosa_badge: SosaBadge,
    pub(super) is_self: bool,
}

impl PersonNode {
    /// The card of nobody: an empty slot's.
    fn blank() -> Self {
        Self {
            sex: Sex::Unknown,
            given: String::new(),
            surname: String::new(),
            birth_year: None,
            death_year: None,
            sosa_badge: SosaBadge::None,
            is_self: false,
        }
    }

    /// Where this person sorts among a couple: a woman after a man.
    pub(super) fn after(&self) -> i32 {
        i32::from(self.sex == Sex::Female)
    }

    /// The card of the empty-slot or person node at `node`.
    pub(super) fn to_layout(&self, node: &TreeNode, is_compact: bool) -> LayoutNode {
        LayoutNode {
            id: node.id,
            x: node.x,
            y: node.y,
            sex: self.sex,
            label_surname: self.surname.clone(),
            label_given: self.given.clone(),
            birth_year: self.birth_year,
            death_year: self.death_year,
            sosa_badge: self.sosa_badge.clone(),
            is_self: self.is_self,
            is_compact,
            child_of: node.child_of,
            is_father: node.is_father,
            is_sibling: node.is_sibling,
            has_more_relations: false,
        }
    }

    pub(super) fn from_data(
        id: Uuid,
        data: &PedigreeData,
        sosa_root_id: Option<Uuid>,
        sosa_ancestors: &HashSet<Uuid>,
    ) -> Self {
        let sex = data.sex_of(id);
        let (given, surname, _) = data.name_parts(id);
        let given = given.unwrap_or_default();
        let surname = surname.unwrap_or_default();

        // Same resolution as the side panel, so a card and the panel beside it
        // never disagree about when someone lived.
        let birth_year = data.qualified_birth_year(id);
        let death_year = data.qualified_death_year(id);

        let sosa_badge = if sosa_root_id == Some(id) {
            SosaBadge::Root
        } else if sosa_ancestors.contains(&id) {
            SosaBadge::Direct
        } else {
            SosaBadge::None
        };

        PersonNode {
            sex,
            given,
            surname,
            birth_year,
            death_year,
            sosa_badge,
            is_self: data.self_person_id == Some(id),
        }
    }

    /// The card of this person drawn at (`x`, `y`), outside the tree layout:
    /// one of the root's siblings on the root's row, or an ancestor in one of
    /// the ancestor-only views.
    pub(super) fn card_at(self, id: Uuid, x: f64, y: f64) -> LayoutNode {
        LayoutNode {
            id: Some(id),
            x,
            y,
            sex: self.sex,
            label_surname: self.surname,
            label_given: self.given,
            birth_year: self.birth_year,
            death_year: self.death_year,
            sosa_badge: self.sosa_badge,
            is_self: self.is_self,
            is_compact: false,
            child_of: None,
            is_father: false,
            is_sibling: false,
            has_more_relations: false,
        }
    }
}

/// Where the cards of a layout read their people from: the pedigree, and
/// the SOSA root and its ancestors that decide the badges.
pub(super) struct CardSource<'a> {
    pub(super) data: &'a PedigreeData,
    pub(super) sosa_root_id: Option<Uuid>,
    pub(super) sosa_ancestors: &'a HashSet<Uuid>,
}

impl CardSource<'_> {
    pub(super) fn card(&self, id: Uuid) -> PersonNode {
        PersonNode::from_data(id, self.data, self.sosa_root_id, self.sosa_ancestors)
    }
}

/// Build the ascending (ancestor) tree into the arena.
/// Returns index of root node in the arena.
pub(super) fn build_ascending_tree(
    root_id: Uuid,
    cards: &CardSource,
    max_ascendants: usize,
) -> Vec<TreeNode> {
    let data = cards.data;
    let mut arena: Vec<TreeNode> = vec![TreeNode::root(root_id, cards)];

    // Iterative BFS to build ancestor tree.
    // Stack items: (arena_index, current_depth).
    let mut work: Vec<(usize, i32)> = vec![(0, 0)];
    while let Some((node_idx, depth)) = work.pop() {
        if depth.unsigned_abs() as usize >= max_ascendants {
            continue;
        }
        let pid = match arena[node_idx].id {
            Some(p) => p,
            None => continue,
        };
        let (father_id, mother_id) = data.parents_of(pid);
        let child_depth = depth - 1;

        let mut child_indices = Vec::new();

        if let Some(fid) = father_id {
            let idx = arena.len();
            arena.push(TreeNode::new_real(fid, child_depth, cards.card(fid), 0));
            child_indices.push(idx);
            work.push((idx, child_depth));
        } else {
            // Empty father slot (always shown when father is missing).
            let idx = arena.len();
            arena.push(TreeNode::new_empty(child_depth, Some(pid), true));
            child_indices.push(idx);
        }

        if let Some(mid) = mother_id {
            let idx = arena.len();
            arena.push(TreeNode::new_real(mid, child_depth, cards.card(mid), 1));
            child_indices.push(idx);
            work.push((idx, child_depth));
        } else {
            // Empty mother slot (always shown when mother is missing).
            let idx = arena.len();
            arena.push(TreeNode::new_empty(child_depth, Some(pid), false));
            child_indices.push(idx);
        }

        arena[node_idx].children = child_indices;
    }

    arena
}

/// Get ordered siblings of a person from their parent family.
pub(super) fn get_siblings(pid: Uuid, data: &PedigreeData) -> Vec<Uuid> {
    let Some(fids) = data.families_as_child.get(&pid) else {
        return vec![pid];
    };
    let Some(&fid) = fids.first() else {
        return vec![pid];
    };
    let children: Vec<Uuid> = data
        .children_by_family
        .get(&fid)
        .map(|cs| cs.iter().map(|c| c.person_id).collect())
        .unwrap_or_default();
    if children.is_empty() {
        vec![pid]
    } else {
        children
    }
}

/// Build the descending (descendant) tree into the arena.
pub(super) fn build_descending_tree(
    root_id: Uuid,
    cards: &CardSource,
    max_descendants: usize,
) -> Vec<TreeNode> {
    let data = cards.data;
    let mut arena: Vec<TreeNode> = vec![TreeNode::root(root_id, cards)];

    // Iterative DFS to build descendant tree.
    let mut visited: HashSet<Uuid> = HashSet::new();
    let mut work: Vec<(usize, i32)> = vec![(0, 0)];

    while let Some((node_idx, depth)) = work.pop() {
        let pid = match arena[node_idx].id {
            Some(p) => p,
            None => continue,
        };
        if visited.contains(&pid) {
            continue;
        }
        visited.insert(pid);

        let family_ids: Vec<Uuid> = data
            .families_as_spouse
            .get(&pid)
            .cloned()
            .unwrap_or_default();

        for fid in family_ids {
            let spouse_id = data
                .spouses_by_family
                .get(&fid)
                .and_then(|sps| sps.iter().find(|s| s.person_id != pid))
                .map(|s| s.person_id);

            // Attach point for children: the newly created spouse node, if
            // any. An unrecorded/unknown co-parent must not hide the
            // children — many older records name only one parent. In that
            // case we still render an empty "+" placeholder for the missing
            // spouse, mirroring the always-shown empty parent slots on the
            // ascending side.
            let spouse_arena_idx = match spouse_id {
                Some(sid) if visited.contains(&sid) => continue,
                Some(sid) => {
                    let card = cards.card(sid);
                    let after = card.after();
                    let spouse_arena_idx = arena.len();
                    let mut spouse_node = TreeNode::new_real(sid, depth, card, after);
                    spouse_node.is_sibling = true;
                    arena.push(spouse_node);
                    arena[node_idx].siblings.push(spouse_arena_idx);
                    Some(spouse_arena_idx)
                }
                None => {
                    let empty_arena_idx = arena.len();
                    arena.push(TreeNode::new_empty(depth, Some(pid), false));
                    arena[node_idx].siblings.push(empty_arena_idx);
                    None
                }
            };

            if depth < max_descendants as i32 {
                let children: Vec<Uuid> = data
                    .children_by_family
                    .get(&fid)
                    .map(|cs| cs.iter().map(|c| c.person_id).collect())
                    .unwrap_or_default();

                for child_id in children {
                    if visited.contains(&child_id) {
                        continue;
                    }
                    let card = cards.card(child_id);
                    let after = card.after();
                    let child_arena_idx = arena.len();
                    let mut child_node = TreeNode::new_real(child_id, depth + 1, card, after);
                    child_node.parent2 = spouse_arena_idx;
                    arena.push(child_node);
                    arena[node_idx].children.push(child_arena_idx);
                    work.push((child_arena_idx, depth + 1));
                }
            }
        }
    }

    arena
}

fn wrap_tree(arena: &[TreeNode]) -> Vec<WrapNode> {
    let n = arena.len();
    // Pre-allocate all wrap nodes (one per arena node plus a virtual root).
    // We use indices into this vec. The virtual root is at index n.
    let mut wrap: Vec<WrapNode> = Vec::with_capacity(n + 1);

    // Initialize one WrapNode per TreeNode.
    for (i, tn) in arena.iter().enumerate() {
        wrap.push(WrapNode {
            orig: i,
            parent: None,
            children: tn.children.clone(),
            siblings: tn.siblings.clone(),
            parent2: tn.parent2,
            z: 0.0,
            m: 0.0,
            c: 0.0,
            s: 0.0,
            t: None,
            a: i, // self by default
            i: 0,
        });
    }

    // Wire parent pointers and child indices.
    // Process children (wire parent = this node, i = position among children).
    for wi in 0..n {
        let children = wrap[wi].children.clone();
        for (ci, &child_idx) in children.iter().enumerate() {
            wrap[child_idx].parent = Some(wi);
            wrap[child_idx].i = ci;
        }
    }

    wrap
}

fn tree_left(wrap: &[WrapNode], v: usize) -> Option<usize> {
    let children = &wrap[v].children;
    if !children.is_empty() {
        Some(children[0])
    } else {
        wrap[v].t
    }
}

fn tree_right(wrap: &[WrapNode], v: usize) -> Option<usize> {
    let children = &wrap[v].children;
    if !children.is_empty() {
        Some(*children.last().unwrap())
    } else {
        wrap[v].t
    }
}

fn tree_move(wrap: &mut [WrapNode], wm: usize, wp: usize, shift: f64) {
    let range = (wrap[wp].i as f64) - (wrap[wm].i as f64);
    if range > 0.0 {
        let change = shift / range;
        wrap[wp].c -= change;
        wrap[wm].c += change;
    }
    wrap[wp].s += shift;
    wrap[wp].z += shift;
    wrap[wp].m += shift;
}

fn tree_ancestor(wrap: &[WrapNode], vim: usize, v: usize, ancestor: usize) -> usize {
    let vim_a = wrap[vim].a;
    if wrap[vim_a].parent == wrap[v].parent {
        vim_a
    } else {
        ancestor
    }
}

fn tree_shift(wrap: &mut [WrapNode], node: usize) {
    let children = wrap[node].children.clone();
    let mut shift = 0.0f64;
    let mut change = 0.0f64;
    for i in (0..children.len()).rev() {
        let w = children[i];
        wrap[w].z += shift;
        wrap[w].m += shift;
        change += wrap[w].c;
        shift += wrap[w].s + change;
    }
}

/// Horizontal separation, in card widths, between two nodes on the same row.
///
/// Only the current node's depth decides it (matching the JS reference this
/// is ported from): the compact deepest ancestor row packs at the theme's
/// compact separation, every other row at a full card.
fn tree_separation(depth: i32, last_level: i32, compact_sep: f64) -> f64 {
    if depth == last_level {
        compact_sep
    } else {
        1.0
    }
}

fn apportion(
    wrap: &mut [WrapNode],
    arena: &[TreeNode],
    v: usize,
    w: Option<usize>,
    ancestor_in: usize,
    last_level: i32,
    compact_sep: f64,
) -> usize {
    let mut ancestor = ancestor_in;
    let Some(w) = w else { return ancestor };

    let mut vip = v;
    let mut vop = v;
    let mut vim = w;
    let vom_start = wrap[v].parent.map(|p| wrap[p].children[0]).unwrap_or(v);
    let mut vom = vom_start;
    let mut sip = wrap[vip].m;
    let mut sop = wrap[vop].m;
    let mut sim = wrap[vim].m;
    let mut som = wrap[vom].m;

    loop {
        let vim_right = tree_right(wrap, vim);
        let vip_left = tree_left(wrap, vip);
        if vim_right.is_none() || vip_left.is_none() {
            break;
        }
        let vim_next = vim_right.unwrap();
        let vip_next = vip_left.unwrap();

        // Update vom and vop.
        let vom_left = tree_left(wrap, vom);
        let vop_right = tree_right(wrap, vop);
        if vom_left.is_none() || vop_right.is_none() {
            break;
        }
        vom = vom_left.unwrap();
        let vop_next = vop_right.unwrap();
        wrap[vop_next].a = v;

        // Compute siblings contribution for shift.
        let mut sibling_z: f64 = 0.0;
        for &si in &wrap[vim_next].siblings.clone() {
            sibling_z += wrap[si].z;
        }

        let sep = tree_separation(arena[wrap[vim_next].orig].depth, last_level, compact_sep);
        let shift = wrap[vim_next].z + sim + sibling_z - wrap[vip_next].z - sip + sep;
        if shift > 0.0 {
            let anc = tree_ancestor(wrap, vim_next, v, ancestor);
            tree_move(wrap, anc, v, shift);
            sip += shift;
            sop += shift;
        }

        sim += wrap[vim_next].m;
        sip += wrap[vip_next].m;
        som += wrap[vom].m;
        sop += wrap[vop_next].m;

        vim = vim_next;
        vip = vip_next;
        vop = vop_next;
    }

    if tree_right(wrap, vim).is_some() && tree_right(wrap, vop).is_none() {
        let vim_r = tree_right(wrap, vim).unwrap();
        wrap[vop].t = Some(vim_r);
        wrap[vop].m += sim - sop;
    }
    if tree_left(wrap, vip).is_some() && tree_left(wrap, vom).is_none() {
        let vip_l = tree_left(wrap, vip).unwrap();
        wrap[vom].t = Some(vip_l);
        wrap[vom].m += sip - som;
        ancestor = v;
    }

    ancestor
}

fn first_walk(
    wrap: &mut [WrapNode],
    arena: &[TreeNode],
    root: usize,
    last_level: i32,
    compact_sep: f64,
) {
    for v in post_order(wrap, root) {
        let parent = wrap[v].parent;
        let siblings_in_parent = parent.map(|p| wrap[p].children.clone()).unwrap_or_default();
        let prev_sibling = if wrap[v].i > 0 {
            siblings_in_parent.get(wrap[v].i - 1).copied()
        } else {
            None
        };

        let effective_children = effective_children(wrap, arena, v);
        if !effective_children.is_empty() {
            centre_over_children(
                wrap,
                arena,
                v,
                &effective_children,
                prev_sibling,
                last_level,
                compact_sep,
            );
        } else if let Some(w) = prev_sibling {
            wrap[v].z = next_to_sibling(wrap, arena, v, w, last_level, compact_sep);
        }

        place_spouses(wrap, arena, v, effective_children.len());

        // Apportion.
        let _new_ancestor = apportion(
            wrap,
            arena,
            v,
            prev_sibling,
            siblings_in_parent.first().copied().unwrap_or(v),
            last_level,
            compact_sep,
        );
    }
}

/// Every node under `root`, children before their parent.
fn post_order(wrap: &[WrapNode], root: usize) -> Vec<usize> {
    // Iterative post-order via explicit stack.
    let mut post_order: Vec<usize> = Vec::new();
    let mut stack = vec![root];
    while let Some(v) = stack.pop() {
        post_order.push(v);
        for &c in &wrap[v].children {
            stack.push(c);
        }
    }
    post_order.reverse();
    post_order
}

/// The children `v` is centred over: all of them, or, when `v` has spouses,
/// only those of its first spouse.
fn effective_children(wrap: &[WrapNode], arena: &[TreeNode], v: usize) -> Vec<usize> {
    let Some(&first_sib) = wrap[v].siblings.first() else {
        return wrap[v].children.clone();
    };
    // Filter children belonging to first sibling (spouse). A child with no
    // recorded second parent (`parent2 == None`) belongs to an empty/unknown
    // first-sibling placeholder — without this, such children match neither
    // branch, the effective children come back empty, and the
    // centering/shift logic is skipped entirely for this node, leaving its
    // subtree adrift.
    let first_sib_orig = wrap[first_sib].orig;
    let first_sib_is_empty = arena[first_sib_orig].id.is_none();
    wrap[v]
        .children
        .iter()
        .copied()
        .filter(|&ci| {
            wrap[ci].parent2.map(|p2| wrap[p2].orig) == Some(first_sib_orig)
                || (first_sib_is_empty && wrap[ci].parent2.is_none())
        })
        .collect()
}

/// The z of the last spouse drawn beside `v`, or 0 when it has none.
fn last_spouse_z(wrap: &[WrapNode], v: usize) -> f64 {
    wrap[v].siblings.last().map(|&s| wrap[s].z).unwrap_or(0.0)
}

/// Where `v` sits after its previous sibling `w` and that sibling's spouses.
///
/// Consecutive siblings share the same parent, so they sit exactly one
/// separation apart.
fn next_to_sibling(
    wrap: &[WrapNode],
    arena: &[TreeNode],
    v: usize,
    w: usize,
    last_level: i32,
    compact_sep: f64,
) -> f64 {
    let sep = tree_separation(arena[wrap[v].orig].depth, last_level, compact_sep);
    wrap[w].z + last_spouse_z(wrap, w) + sep
}

/// Centre `v` over its effective children, or, when it follows a sibling,
/// place it after that sibling and keep the offset its subtree must move by.
fn centre_over_children(
    wrap: &mut [WrapNode],
    arena: &[TreeNode],
    v: usize,
    effective_children: &[usize],
    prev_sibling: Option<usize>,
    last_level: i32,
    compact_sep: f64,
) {
    tree_shift(wrap, v);
    let midpoint = children_midpoint(wrap, arena, v, effective_children, last_level, compact_sep);
    match prev_sibling {
        Some(w) => {
            wrap[v].z = next_to_sibling(wrap, arena, v, w, last_level, compact_sep);
            wrap[v].m = wrap[v].z - midpoint;
        }
        None => {
            wrap[v].z = midpoint;
        }
    }
}

/// The point midway over `v`'s effective children, spouses included.
fn children_midpoint(
    wrap: &[WrapNode],
    arena: &[TreeNode],
    v: usize,
    effective_children: &[usize],
    last_level: i32,
    compact_sep: f64,
) -> f64 {
    let mut midpoint = 0.0f64;
    if !wrap[v].siblings.is_empty() && (arena[v].after != 1 || effective_children.len() == 1) {
        midpoint -= 0.5;
    }

    // Adjustment for female-first nodes (after=1) with siblings.
    let first_child = effective_children[0];
    let last_child = *effective_children.last().unwrap();
    let mut m_adj = 0.0f64;
    m_adj += female_first_offset(wrap, arena, first_child);
    m_adj += female_first_offset(wrap, arena, last_child);

    let last_sib_z = last_spouse_z(wrap, last_child);
    midpoint += (wrap[first_child].z + wrap[last_child].z + last_sib_z + m_adj) / 2.0;

    // Special case for 2 children at deepest level: the midpoint above
    // was computed as if they stood a full card apart, so give back
    // half of whatever the compact row actually saves. A theme that
    // packs its top row at full width saves nothing and needs no
    // correction, which is what this expression says at 1.0.
    if effective_children.len() == 2 && arena[wrap[first_child].orig].depth == last_level {
        midpoint -= (1.0 - compact_sep) / 2.0;
    }
    midpoint
}

/// How far a female-first child (after=1) reaches past its own card: the z of
/// its last spouse. Nothing for any other child.
fn female_first_offset(wrap: &[WrapNode], arena: &[TreeNode], child: usize) -> f64 {
    if arena[wrap[child].orig].after == 1 {
        last_spouse_z(wrap, child)
    } else {
        0.0
    }
}

/// Multi-spouse positioning (simplified port): place `v`'s spouses beside it,
/// each over the children they had together.
fn place_spouses(wrap: &mut [WrapNode], arena: &[TreeNode], v: usize, effective_children: usize) {
    let mut last_z = 0.0f64;
    let node_siblings_clone = wrap[v].siblings.clone();
    let orig_children_clone = wrap[v].children.clone();

    if !node_siblings_clone.is_empty() && arena[v].after == 1 && effective_children != 1 {
        wrap[v].m -= 0.5;
        let first_sib_with_child =
            first_sib_with_child(wrap, arena, &node_siblings_clone, &orig_children_clone);
        wrap[v].m -= first_sib_with_child as f64;
    }

    for (si, &sib_wi) in node_siblings_clone.iter().enumerate() {
        let sib_children: Vec<usize> = orig_children_clone
            .iter()
            .copied()
            .filter(|&ci| wrap[ci].parent2 == Some(sib_wi))
            .collect();

        if si == 0 {
            wrap[sib_wi].z = 1.0;
            last_z = wrap[sib_wi].z;
        } else if !sib_children.is_empty() {
            let first_sc = sib_children[0];
            let last_sc = *sib_children.last().unwrap();
            let mut mp = (wrap[first_sc].z + wrap[last_sc].z) / 2.0;
            mp += if sib_children.len() > 1 { 0.0 } else { 0.5 };
            if arena[v].after == 1 {
                mp = (wrap[first_sc].z + wrap[last_sc].z) / 2.0 + 0.5;
            }
            // Adjust relative to parent position.
            let parent_z = if !orig_children_clone.is_empty() {
                wrap[orig_children_clone[0]]
                    .parent
                    .map(|p| wrap[p].m)
                    .unwrap_or(0.0)
            } else {
                0.0
            };
            wrap[sib_wi].z = (mp - parent_z).max(last_z + 1.0);
            last_z = wrap[sib_wi].z;
        } else {
            last_z += 1.0;
            wrap[sib_wi].z = last_z;
        }

        wrap[sib_wi].m = wrap[v].m;
    }
}

/// Port of JS `firstSibWithChild`, the correction a female-first node's
/// offset takes from the spouse its first child descends from.
///
/// If the FIRST sibling (index 0) is the parent2 of the children,
/// firstSibWithChild = 0 - 1 = -1 → node.m -= (-1) → m += 1. Net result for
/// the common case (first spouse has the children): m += 0.5.
fn first_sib_with_child(
    wrap: &[WrapNode],
    arena: &[TreeNode],
    siblings: &[usize],
    children: &[usize],
) -> i32 {
    let mut first_sib_with_child = 0i32;
    let Some(&first_child) = children.first() else {
        return first_sib_with_child;
    };
    let first_child_p2 = wrap[first_child].parent2;
    for (index, &sib_wi) in siblings.iter().enumerate() {
        let sib_is_empty = arena[wrap[sib_wi].orig].id.is_none();
        if first_child_p2 == Some(sib_wi) || (first_child_p2.is_none() && sib_is_empty) {
            first_sib_with_child = index as i32 - 1;
        }
    }
    first_sib_with_child
}

fn second_walk(wrap: &mut [WrapNode], arena: &mut [TreeNode], root: usize) {
    // Iterative pre-order.
    let mut stack = vec![root];
    while let Some(v) = stack.pop() {
        // Get parent m.
        let parent_m = wrap[v].parent.map(|p| wrap[p].m).unwrap_or(0.0);

        if arena[v].after == 1
            && let Some(&last_sib) = wrap[v].siblings.last()
        {
            wrap[v].z += wrap[last_sib].z;
        }

        let node_x = wrap[v].z + parent_m;
        arena[v].x = node_x;
        wrap[v].m += parent_m;

        // Position siblings (spouses).
        let sibs = wrap[v].siblings.clone();
        for &sib_wi in &sibs {
            let sib_x = if arena[v].after == 1 {
                let last_sib_z = last_spouse_z(wrap, v);
                node_x - last_sib_z + wrap[sib_wi].z - 1.0
            } else {
                node_x + wrap[sib_wi].z
            };
            arena[sib_wi].x = sib_x;
        }

        // Process children.
        for &c in &wrap[v].children.clone() {
            stack.push(c);
        }
    }
}

/// How far a subtree whose leftmost card per depth is `curr_min` must move
/// right to clear the row contour `contour_max` — negative to close a gap.
///
/// Tightest depth wins: after shifting, every depth the two sides share must
/// keep a 1.0-unit gap; depths only one side occupies are unconstrained, so a
/// subtree sharing no depth does not move.
fn contour_shift(curr_min: &HashMap<i32, f64>, contour_max: &HashMap<i32, f64>) -> f64 {
    let mut shift = f64::NEG_INFINITY;
    for (d, cmin) in curr_min {
        if let Some(pmax) = contour_max.get(d) {
            shift = shift.max(1.0 - (cmin - pmax));
        }
    }
    if !shift.is_finite() {
        shift = 0.0;
    }
    shift
}

/// If `curr` starts a new parent2 (half-sibling) group, shift the matching
/// spouse sibling of the parent, and every spouse after it, along with it.
fn shift_spouse_group(
    arena: &mut [TreeNode],
    siblings: &[usize],
    prev: usize,
    curr: usize,
    shift: f64,
) {
    if arena[curr].parent2 != arena[prev].parent2
        && let Some(pos) = siblings
            .iter()
            .position(|&s| Some(s) == arena[curr].parent2)
    {
        for &si in &siblings[pos..] {
            arena[si].x += shift;
        }
    }
}

fn fix_spouse_group_overlaps(arena: &mut Vec<TreeNode>, node: usize) {
    let children = arena[node].children.clone();

    // Recurse into children FIRST (post-order). A shift applied while fixing
    // a deeper level can widen this node's own subtree (e.g. pushing a leaf
    // sibling's married-in spouse rightward), so the gap check below must see
    // the final, already-corrected width of each child — not the
    // RT-computed width from before any deeper fix-up ran. Checking gaps
    // top-down (parent before children) let an inner shift silently eat into
    // a buffer an outer check had already validated, re-introducing the
    // exact overlap this pass exists to prevent.
    for &ci in &children {
        fix_spouse_group_overlaps(arena, ci);
    }

    let siblings = arena[node].siblings.clone();

    // This pass only ever matters for nodes that themselves have a recorded
    // spouse (`siblings` non-empty) — that's how the descending tree marks a
    // couple whose children may come from more than one spouse. Ascending
    // trees never populate `siblings`, so this is a no-op there and the
    // RT-computed father/mother spacing (including the compact 0.5-unit
    // separation at the deepest level) is left untouched.
    if !siblings.is_empty() && !children.is_empty() {
        // Sweep every adjacent pair of children — full siblings as well as
        // half-sibling group boundaries. This also covers the case where a
        // child is itself a leaf with a married-in spouse card, which the
        // Reingold-Tilford contour walk does not always widen for.
        //
        // The gap can drift in EITHER direction from the ideal 1.0-unit
        // separation, not just too tight:
        //
        // `first_walk`'s `apportion`/`tree_move`/`tree_shift` is a direct
        // port of the classic Buchheim linear-time RT algorithm, which
        // deliberately distributes the extra width a wide subtree needs
        // *backward* across its earlier siblings (walking `node`'s children
        // right-to-left and accumulating `.s`/`.c`) rather than confining
        // that slack to the wide branch alone. That's correct/intentional
        // for the classic algorithm's "no kinks" guarantee on deep contour
        // conflicts between distant cousins, but for direct siblings it
        // means a sibling with a small subtree (or none) gets dragged away
        // from its neighbor just because a LATER sibling's subtree is wide
        // — e.g. a childless first child ends up many card-widths from its
        // very next sibling, even though neither of their own subtrees
        // needed that room. Any gap wider than 1.0 unit here is unused
        // slack from that redistribution, not real content — compact it
        // away symmetrically with the widen case by allowing `shift` to go
        // negative.
        //
        // Gaps are measured PER DEPTH LEVEL against the running contour of
        // everything already placed in this row, not against each subtree's
        // whole bounding box. A bounding-box check forces a childless
        // sibling a full card away from a neighbor's *deepest* descendant
        // row even though the two never share a row — per-level contours
        // let shallow cards tuck in right next to their direct neighbor
        // (the classic RT contour behaviour) while still guaranteeing the
        // 1.0-unit separation on every row the two sides actually share.
        let mut contour_max: HashMap<i32, f64> = HashMap::new();
        {
            let mut first_min = HashMap::new();
            collect_depth_extents(arena, children[0], &mut first_min, &mut contour_max);
        }
        for i in 1..children.len() {
            let prev = children[i - 1];
            let curr = children[i];

            let mut curr_min: HashMap<i32, f64> = HashMap::new();
            let mut curr_max: HashMap<i32, f64> = HashMap::new();
            collect_depth_extents(arena, curr, &mut curr_min, &mut curr_max);

            let shift = contour_shift(&curr_min, &contour_max);
            if shift.abs() > 1e-9 {
                for &ci in &children[i..] {
                    shift_subtree(arena, ci, shift);
                }
                shift_spouse_group(arena, &siblings, prev, curr, shift);
            }

            // Fold `curr`'s (post-shift) extents into the row contour so the
            // NEXT sibling is checked against everything placed so far — a
            // subtree two positions back can still be the rightmost content
            // on a deep row when the in-between sibling is shallow.
            for (d, cmax) in curr_max {
                let v = cmax + shift;
                contour_max
                    .entry(d)
                    .and_modify(|m| *m = m.max(v))
                    .or_insert(v);
            }
        }

        // Re-center the COUPLE GROUP — `node` together with its spouse
        // card(s) — over the true horizontal midpoint of ALL its children's
        // subtrees, not just the first and last child's own row.
        //
        // `first_walk`'s midpoint formula (the ported RT algorithm) only
        // centers a parent between its FIRST and LAST child's z, a classic
        // RT simplification that implicitly assumes subtree widths are
        // roughly symmetric across the row. When a MIDDLE child's subtree
        // is far wider than its neighbors (e.g. one branch has 10 recorded
        // descendants and the branches on either side of it have 1-3), that
        // assumption breaks down: the parent ends up visibly off-center
        // relative to the full row even though no individual gap overlaps
        // or looks unreasonably wide on its own. Recompute the row's true
        // bounding box across every child (not just the two ends) and
        // recenter unconditionally — this also subsumes the narrower
        // "only recenter after a gap-fix shift" case, since a shift only
        // ever changes what this bounding box already captures.
        //
        // Centering the couple's own bounding box (rather than the primary
        // card alone) is what keeps the visual convention intact: the
        // couple pair sits symmetrically over its children row. Centering
        // just the primary card left every children row half a card
        // off-center from the couple (a full card and more when the node
        // has several spouse cards trailing to one side).
        let mut row_min = f64::INFINITY;
        let mut row_max = f64::NEG_INFINITY;
        for &ci in &children {
            collect_min_x(arena, ci, &mut row_min);
            collect_max_x(arena, ci, &mut row_max);
        }

        let mut group_min = arena[node].x;
        let mut group_max = arena[node].x;
        for &si in &siblings {
            group_min = group_min.min(arena[si].x);
            group_max = group_max.max(arena[si].x);
        }

        let delta = (row_min + row_max) / 2.0 - (group_min + group_max) / 2.0;
        if delta.abs() > 1e-9 {
            arena[node].x += delta;
            for &si in &siblings {
                arena[si].x += delta;
            }
        }
    }
}

fn collect_max_x(arena: &[TreeNode], node: usize, max_x: &mut f64) {
    if arena[node].x > *max_x {
        *max_x = arena[node].x;
    }
    for &si in &arena[node].siblings {
        if arena[si].x > *max_x {
            *max_x = arena[si].x;
        }
    }
    for &ci in &arena[node].children {
        collect_max_x(arena, ci, max_x);
    }
}

fn collect_min_x(arena: &[TreeNode], node: usize, min_x: &mut f64) {
    if arena[node].x < *min_x {
        *min_x = arena[node].x;
    }
    for &si in &arena[node].siblings {
        if arena[si].x < *min_x {
            *min_x = arena[si].x;
        }
    }
    for &ci in &arena[node].children {
        collect_min_x(arena, ci, min_x);
    }
}

/// Per-depth horizontal extents of a subtree (node + spouse cards +
/// descendants), keyed by tree depth. Unlike the flat
/// [`collect_min_x`]/[`collect_max_x`] bounding box, this keeps each row's
/// extent separate, so two subtrees may interleave horizontally on rows
/// where only one of them has content.
fn collect_depth_extents(
    arena: &[TreeNode],
    node: usize,
    min_by_depth: &mut HashMap<i32, f64>,
    max_by_depth: &mut HashMap<i32, f64>,
) {
    fn record(
        depth: i32,
        x: f64,
        min_by_depth: &mut HashMap<i32, f64>,
        max_by_depth: &mut HashMap<i32, f64>,
    ) {
        min_by_depth
            .entry(depth)
            .and_modify(|m| *m = m.min(x))
            .or_insert(x);
        max_by_depth
            .entry(depth)
            .and_modify(|m| *m = m.max(x))
            .or_insert(x);
    }

    record(arena[node].depth, arena[node].x, min_by_depth, max_by_depth);
    for &si in &arena[node].siblings {
        record(arena[si].depth, arena[si].x, min_by_depth, max_by_depth);
    }
    for &ci in &arena[node].children {
        collect_depth_extents(arena, ci, min_by_depth, max_by_depth);
    }
}

fn shift_subtree(arena: &mut Vec<TreeNode>, node: usize, shift: f64) {
    arena[node].x += shift;
    let sibs = arena[node].siblings.clone();
    for si in sibs {
        arena[si].x += shift;
    }
    let children = arena[node].children.clone();
    for ci in children {
        shift_subtree(arena, ci, shift);
    }
}

fn size_node(
    arena: &mut Vec<TreeNode>,
    node: usize,
    translate_x: f64,
    translate_depth: i32,
    last_level: i32,
    metrics: &PedigreeMetrics,
) {
    let tn = &arena[node];
    let depth = tn.depth - translate_depth;
    // Determine card height for this depth.
    let sh = if tn.depth > 0 {
        metrics.desc_h
    } else if translate_depth < 0 && translate_depth == last_level {
        metrics.compact_h
    } else {
        metrics.card_h
    };

    let pixel_x = (arena[node].x - translate_x) * metrics.card_w;
    let pixel_y = if depth > 0 {
        (depth as f64 - 1.0) * metrics.card_h + sh
    } else {
        0.0
    };
    arena[node].x = pixel_x;
    arena[node].y = pixel_y;

    // Size siblings (spouses).
    let sibs = arena[node].siblings.clone();
    for si in sibs {
        size_node(arena, si, translate_x, translate_depth, last_level, metrics);
    }
}

/// Collect all nodes flat from the tree arena (including siblings).
pub(super) fn collect_all_nodes(arena: &[TreeNode]) -> Vec<usize> {
    let mut result = Vec::new();
    let mut stack = vec![0usize];
    let mut visited: HashSet<usize> = HashSet::new();
    while let Some(n) = stack.pop() {
        if !visited.insert(n) {
            continue;
        }
        result.push(n);
        for &si in &arena[n].siblings {
            result.push(si);
        }
        for &ci in &arena[n].children {
            stack.push(ci);
        }
    }
    result
}

/// Entry point: run the full RT layout on an arena.
pub(super) fn layout_tree(
    arena: &mut Vec<TreeNode>,
    last_level: i32,
    metrics: &PedigreeMetrics,
) -> (f64, f64) {
    if arena.is_empty() {
        return (0.0, 0.0);
    }

    let mut wrap = wrap_tree(arena);
    first_walk(&mut wrap, arena, 0, last_level, metrics.compact_separation);

    // Adjust root's parent m so root starts at 0.
    if let Some(p) = wrap[0].parent {
        wrap[p].m = -wrap[0].z;
    }

    second_walk(&mut wrap, arena, 0);
    fix_spouse_group_overlaps(arena, 0);

    // Compute bounding box.
    let all = collect_all_nodes(arena);
    let min_x = all
        .iter()
        .map(|&i| arena[i].x)
        .fold(f64::INFINITY, f64::min);
    let max_x = all
        .iter()
        .map(|&i| arena[i].x)
        .fold(f64::NEG_INFINITY, f64::max);
    let min_depth = all.iter().map(|&i| arena[i].depth).min().unwrap_or(0);
    let max_depth = all.iter().map(|&i| arena[i].depth).max().unwrap_or(0);

    let translate_x = min_x;
    let translate_depth = min_depth;

    // Size all nodes (convert tree units → pixels).
    // Note: size_node handles siblings internally (matching JS sizeNode which calls
    // node.siblings.forEach(sizeNode)). preOrderTraversal only visits children.
    let mut stack = vec![0usize];
    let mut visited: HashSet<usize> = HashSet::new();
    while let Some(n) = stack.pop() {
        if !visited.insert(n) {
            continue;
        }
        size_node(arena, n, translate_x, translate_depth, last_level, metrics);
        let children = arena[n].children.clone();
        for ci in children {
            stack.push(ci);
        }
    }

    let tree_h = (max_depth - min_depth) as f64 * metrics.card_h;
    let tree_w = (max_x - min_x) * metrics.card_w;
    (tree_w.max(metrics.card_w), tree_h.max(metrics.card_h))
}

/// Collects the `d` attribute of every SVG connector between placed nodes.
pub(super) fn collect_links(
    arena: &[TreeNode],
    last_level: i32,
    theme: &PedigreeTheme,
) -> Vec<String> {
    let metrics = &theme.metrics;
    let style = theme.link_style;
    let mut links = Vec::new();
    let mut stack = vec![0usize];
    let mut visited: HashSet<usize> = HashSet::new();

    while let Some(ni) = stack.pop() {
        if !visited.insert(ni) {
            continue;
        }
        let node = &arena[ni];

        if !node.siblings.is_empty() {
            // Spouse links + child links.
            let center = {
                let exit = metrics.card_h - metrics.card_bottom_offset;
                let base = exit
                    .min((metrics.sibling_vertical_step * node.siblings.len() as f64 + exit) / 2.0);
                base.max(metrics.sibling_min_offset)
            };

            for (si, &sib_ni) in node.siblings.iter().enumerate() {
                let y = if node.after != 1 {
                    (center - metrics.sibling_vertical_step * si as f64)
                        .max(metrics.sibling_min_offset)
                } else {
                    (center - metrics.sibling_vertical_step * (node.siblings.len() - si) as f64)
                        .max(metrics.sibling_min_offset)
                };

                // Spouse connector.
                links.push(link_path(
                    &LinkSpec::Spouse {
                        from: Point::new(node.x, node.y),
                        to: Point::new(arena[sib_ni].x, arena[sib_ni].y),
                        y_offset: y,
                    },
                    style,
                    metrics,
                ));

                // Children of this spouse. A child with no recorded second
                // parent (`parent2 == None`) is attributed to the empty
                // spouse placeholder (`id.is_none()`), if one is present.
                let sib_node = &arena[sib_ni];
                let children_of_sib: Vec<usize> = node
                    .children
                    .iter()
                    .copied()
                    .filter(|&ci| {
                        arena[ci].parent2 == Some(sib_ni)
                            || (arena[ci].parent2.is_none() && sib_node.id.is_none())
                    })
                    .collect();

                for (ci, &child_ni) in children_of_sib.iter().enumerate() {
                    let is_edge = ci == 0 || ci == children_of_sib.len() - 1;
                    links.push(link_path(
                        &LinkSpec::Child {
                            from: Point::new(sib_node.x, sib_node.y),
                            to: Point::new(arena[child_ni].x, arena[child_ni].y),
                            parent_after: node.after,
                            y_offset: y,
                            is_edge,
                        },
                        style,
                        metrics,
                    ));
                    // Push child onto stack.
                    stack.push(child_ni);
                }
            }
        } else {
            // Simple parent→child links.
            for (ci, &child_ni) in node.children.iter().enumerate() {
                if arena[child_ni].depth < 0 {
                    // Ascending: child → ancestor.
                    links.push(link_path(
                        &LinkSpec::Ancestor {
                            from: Point::new(node.x, node.y),
                            to: Point::new(arena[child_ni].x, arena[child_ni].y),
                            from_has_prev_sibling: node.before_sibling,
                            from_has_next_sibling: node.after_sibling,
                            from_depth: node.depth,
                            to_depth: arena[child_ni].depth,
                            last_level,
                        },
                        style,
                        metrics,
                    ));
                } else {
                    let is_edge = ci == 0 || ci == node.children.len() - 1;
                    links.push(link_path(
                        &LinkSpec::SimpleChild {
                            from: Point::new(node.x, node.y),
                            to: Point::new(arena[child_ni].x, arena[child_ni].y),
                            is_edge,
                        },
                        style,
                        metrics,
                    ));
                }
                stack.push(child_ni);
            }
        }
    }

    links
}

#[cfg(test)]
mod layout_overlap_tests {
    use super::*;

    /// These tests assert against the geometry the chart actually ships, so
    /// they read the classic metrics rather than numbers of their own.
    const METRICS: PedigreeMetrics = PedigreeMetrics::CLASSIC;
    const CARD_W: f64 = METRICS.card_w;

    fn person(depth: i32, sex: Sex, parent2: Option<usize>) -> TreeNode {
        let card = PersonNode {
            sex,
            given: "Given".to_string(),
            surname: "Surname".to_string(),
            ..PersonNode::blank()
        };
        let after = card.after();
        let mut n = TreeNode::new_real(Uuid::now_v7(), depth, card, after);
        n.parent2 = parent2;
        n
    }

    /// Pushes `node` onto `arena` and returns its index.
    fn push(arena: &mut Vec<TreeNode>, node: TreeNode) -> usize {
        arena.push(node);
        arena.len() - 1
    }

    /// Attaches `spouse_idx` as a sibling (spouse) of `node_idx`.
    fn marry(arena: &mut [TreeNode], node_idx: usize, spouse_idx: usize) {
        arena[node_idx].siblings.push(spouse_idx);
        arena[spouse_idx].is_sibling = true;
    }

    /// The x of every card on row `depth`, left to right.
    fn row_xs(arena: &[TreeNode], depth: i32) -> Vec<f64> {
        let mut xs: Vec<f64> = arena
            .iter()
            .filter(|n| n.depth == depth)
            .map(|n| n.x)
            .collect();
        xs.sort_by(f64::total_cmp);
        xs
    }

    /// Asserts that no two cards on any row of `depths` overlap; cards may
    /// touch.
    fn assert_rows_do_not_overlap(arena: &[TreeNode], depths: &[i32]) {
        for &depth in depths {
            for pair in row_xs(arena, depth).windows(2) {
                let gap = pair[1] - pair[0];
                assert!(
                    gap + 1e-6 >= CARD_W,
                    "depth {depth}: cards overlap (gap={gap}, need >= {CARD_W})"
                );
            }
        }
    }

    /// Reproduces a cross-cousin overlap: depth-1 siblings A (with two
    /// depth-2 children, the second one childless-but-married) and B (with
    /// a single depth-2 child) must not have their depth-2 rows collide.
    #[test]
    fn cousin_branches_do_not_overlap_at_depth_two() {
        let mut arena: Vec<TreeNode> = Vec::new();

        // Root couple.
        let root = push(&mut arena, person(0, Sex::Male, None));
        let root_spouse = push(&mut arena, person(0, Sex::Female, None));
        marry(&mut arena, root, root_spouse);

        // Depth-1 children: a single childless sibling, then A (male) and B
        // (female) adjacent, then another single childless sibling —
        // mirrors the real family shape (Sibling 1, [Branch A + spouse],
        // [Branch B + spouse], Sibling 4).
        let sib_before = push(&mut arena, person(1, Sex::Female, Some(root_spouse)));
        let a = push(&mut arena, person(1, Sex::Male, Some(root_spouse)));
        let b = push(&mut arena, person(1, Sex::Female, Some(root_spouse)));
        let sib_after1 = push(&mut arena, person(1, Sex::Male, Some(root_spouse)));
        arena[root].children = vec![sib_before, a, b, sib_after1];

        let a_spouse = push(&mut arena, person(1, Sex::Female, None));
        marry(&mut arena, a, a_spouse);

        let b_spouse = push(&mut arena, person(1, Sex::Male, None));
        marry(&mut arena, b, b_spouse);

        // A's children: first child has a spouse with no children of their
        // own (the trailing, "childless spouse" case); second is the last
        // child in A's branch.
        let a_child1 = push(&mut arena, person(2, Sex::Male, Some(a_spouse)));
        let a_child1_spouse = push(&mut arena, person(2, Sex::Female, None));
        marry(&mut arena, a_child1, a_child1_spouse);

        let a_child2 = push(&mut arena, person(2, Sex::Male, Some(a_spouse)));
        let a_child2_spouse = push(&mut arena, person(2, Sex::Female, None));
        marry(&mut arena, a_child2, a_child2_spouse);
        arena[a].children = vec![a_child1, a_child2];

        // B's single child (no spouse) — the cousin branch directly to the
        // right of A's branch.
        let b_child = push(&mut arena, person(2, Sex::Female, Some(b_spouse)));
        arena[b].children = vec![b_child];

        layout_tree(&mut arena, 0, &METRICS);

        assert_rows_do_not_overlap(&arena, &[0, 1, 2]);
    }

    /// Reproduces a case one level shallower than the cousin-branch test: a
    /// leaf sibling (Branch A) who has both a married-in spouse AND his own
    /// children, sitting next to a childless full sibling (Branch B). The
    /// spouse's extra width must still push the childless sibling (and
    /// everything after it) over, even though Branch A's own subtree has
    /// descendants of its own.
    #[test]
    fn leaf_with_spouse_and_children_does_not_overlap_childless_sibling() {
        let mut arena: Vec<TreeNode> = Vec::new();

        let root = push(&mut arena, person(0, Sex::Male, None));
        let root_spouse = push(&mut arena, person(0, Sex::Female, None));
        marry(&mut arena, root, root_spouse);

        let branch_a = push(&mut arena, person(1, Sex::Male, Some(root_spouse)));
        let branch_b = push(&mut arena, person(1, Sex::Male, Some(root_spouse)));
        let branch_c = push(&mut arena, person(1, Sex::Male, Some(root_spouse)));
        arena[root].children = vec![branch_a, branch_b, branch_c];

        let branch_a_spouse = push(&mut arena, person(1, Sex::Female, None));
        marry(&mut arena, branch_a, branch_a_spouse);

        let child_a = push(&mut arena, person(2, Sex::Female, Some(branch_a_spouse)));
        let child_b = push(&mut arena, person(2, Sex::Male, Some(branch_a_spouse)));
        arena[branch_a].children = vec![child_a, child_b];

        layout_tree(&mut arena, 0, &METRICS);

        assert_rows_do_not_overlap(&arena, &[1, 2]);
    }

    /// Reproduces the exact real-world family shape that still overlapped
    /// after the first fix: two depth-1 full siblings (both children of the
    /// root couple). The first branch has two childless children before a
    /// third child who has both a spouse and two children of his own. The
    /// second branch immediately follows with two childless children. The
    /// married-in spouse card from the first branch must not collide with the
    /// first child card from the second branch.
    #[test]
    fn cross_uncle_branch_with_grandchildren_does_not_overlap() {
        let mut arena: Vec<TreeNode> = Vec::new();

        let root = push(&mut arena, person(0, Sex::Male, None));
        let root_spouse = push(&mut arena, person(0, Sex::Female, None));
        marry(&mut arena, root, root_spouse);

        let branch_a = push(&mut arena, person(1, Sex::Male, Some(root_spouse)));
        let branch_b = push(&mut arena, person(1, Sex::Male, Some(root_spouse)));
        arena[root].children = vec![branch_a, branch_b];

        let branch_a_spouse = push(&mut arena, person(1, Sex::Female, None));
        marry(&mut arena, branch_a, branch_a_spouse);

        let branch_b_spouse = push(&mut arena, person(1, Sex::Female, None));
        marry(&mut arena, branch_b, branch_b_spouse);

        let child_a = push(&mut arena, person(2, Sex::Male, Some(branch_a_spouse)));
        let child_b = push(&mut arena, person(2, Sex::Male, Some(branch_a_spouse)));
        let child_c = push(&mut arena, person(2, Sex::Male, Some(branch_a_spouse)));
        arena[branch_a].children = vec![child_a, child_b, child_c];

        // Child A also has his own spouse + 3 children. Omitting these in an
        // earlier version of this test
        // masked the real bug.
        let child_a_spouse = push(&mut arena, person(2, Sex::Female, None));
        marry(&mut arena, child_a, child_a_spouse);
        let grandchild_a = push(&mut arena, person(3, Sex::Male, Some(child_a_spouse)));
        let grandchild_b = push(&mut arena, person(3, Sex::Female, Some(child_a_spouse)));
        let grandchild_c = push(&mut arena, person(3, Sex::Female, Some(child_a_spouse)));
        arena[child_a].children = vec![grandchild_a, grandchild_b, grandchild_c];

        // Child B also has his own spouse + 1 child.
        let child_b_spouse = push(&mut arena, person(2, Sex::Female, None));
        marry(&mut arena, child_b, child_b_spouse);
        let grandchild_d = push(&mut arena, person(3, Sex::Male, Some(child_b_spouse)));
        arena[child_b].children = vec![grandchild_d];

        let child_c_spouse = push(&mut arena, person(2, Sex::Female, None));
        marry(&mut arena, child_c, child_c_spouse);

        let grandchild_e = push(&mut arena, person(3, Sex::Female, Some(child_c_spouse)));
        let grandchild_f = push(&mut arena, person(3, Sex::Male, Some(child_c_spouse)));
        arena[child_c].children = vec![grandchild_e, grandchild_f];

        let child_d = push(&mut arena, person(2, Sex::Female, Some(branch_b_spouse)));
        let child_e = push(&mut arena, person(2, Sex::Male, Some(branch_b_spouse)));
        arena[branch_b].children = vec![child_d, child_e];

        layout_tree(&mut arena, 0, &METRICS);

        assert_rows_do_not_overlap(&arena, &[1, 2, 3]);
    }

    /// Reproduces a real family shape: the FIRST child of the root couple
    /// (`branch_a`) is married with 6 children of his own (some of those in
    /// turn married), followed by a childless second child (`branch_b`) and
    /// a female third child (`branch_c`, `after == 1`) married-in.
    /// `branch_a`'s own spouse card must stay exactly one card-width from
    /// him regardless of how wide his own descendant subtree grows or how
    /// the later `after == 1` sibling is positioned.
    #[test]
    fn first_child_spouse_gap_stays_one_card_width_with_wide_subtree() {
        let mut arena: Vec<TreeNode> = Vec::new();

        let root = push(&mut arena, person(0, Sex::Male, None));
        let root_spouse = push(&mut arena, person(0, Sex::Female, None));
        marry(&mut arena, root, root_spouse);

        let branch_a = push(&mut arena, person(1, Sex::Male, Some(root_spouse)));
        let branch_b = push(&mut arena, person(1, Sex::Male, Some(root_spouse)));
        let branch_c = push(&mut arena, person(1, Sex::Female, Some(root_spouse)));
        arena[root].children = vec![branch_a, branch_b, branch_c];

        let branch_a_spouse = push(&mut arena, person(1, Sex::Female, None));
        marry(&mut arena, branch_a, branch_a_spouse);

        let branch_b_spouse = push(&mut arena, person(1, Sex::Female, None));
        marry(&mut arena, branch_b, branch_b_spouse);

        let branch_c_spouse = push(&mut arena, person(1, Sex::Male, None));
        marry(&mut arena, branch_c, branch_c_spouse);

        // branch_a's 6 children, two of them married in turn.
        let child_1 = push(&mut arena, person(2, Sex::Male, Some(branch_a_spouse)));
        let child_2 = push(&mut arena, person(2, Sex::Female, Some(branch_a_spouse)));
        let child_3 = push(&mut arena, person(2, Sex::Male, Some(branch_a_spouse)));
        let child_4 = push(&mut arena, person(2, Sex::Female, Some(branch_a_spouse)));
        let child_5 = push(&mut arena, person(2, Sex::Male, Some(branch_a_spouse)));
        let child_6 = push(&mut arena, person(2, Sex::Female, Some(branch_a_spouse)));
        arena[branch_a].children = vec![child_1, child_2, child_3, child_4, child_5, child_6];

        let child_2_spouse = push(&mut arena, person(2, Sex::Male, None));
        marry(&mut arena, child_2, child_2_spouse);
        let child_3_spouse = push(&mut arena, person(2, Sex::Female, None));
        marry(&mut arena, child_3, child_3_spouse);
        // child_6 (last, female) has an unknown ("+") spouse — an empty
        // placeholder card rather than a real person.
        let child_6_spouse = push(&mut arena, TreeNode::new_empty(2, None, false));
        marry(&mut arena, child_6, child_6_spouse);

        layout_tree(&mut arena, 0, &METRICS);

        let gap = arena[branch_a_spouse].x - arena[branch_a].x;
        assert!(
            (gap - CARD_W).abs() < 1e-6,
            "branch_a spouse gap drifted: gap={gap}, expected exactly {CARD_W}"
        );
    }

    /// Builds: root couple → 3 children — `branch_a` (childless), `branch_b`
    /// (a couple of modest size, 2 children), and optionally `branch_c` (a
    /// couple with a much wider subtree: 5 children, several married in
    /// turn). Returns the gap between `branch_a` and `branch_b`.
    fn branch_a_to_branch_b_gap(with_wide_third_branch: bool) -> f64 {
        let mut arena: Vec<TreeNode> = Vec::new();

        let root = push(&mut arena, person(0, Sex::Male, None));
        let root_spouse = push(&mut arena, person(0, Sex::Female, None));
        marry(&mut arena, root, root_spouse);

        let branch_a = push(&mut arena, person(1, Sex::Male, Some(root_spouse)));
        let branch_b = push(&mut arena, person(1, Sex::Male, Some(root_spouse)));
        let mut root_children = vec![branch_a, branch_b];

        let branch_b_spouse = push(&mut arena, person(1, Sex::Female, None));
        marry(&mut arena, branch_b, branch_b_spouse);
        let bc_1 = push(&mut arena, person(2, Sex::Male, Some(branch_b_spouse)));
        let bc_2 = push(&mut arena, person(2, Sex::Female, Some(branch_b_spouse)));
        arena[branch_b].children = vec![bc_1, bc_2];

        if with_wide_third_branch {
            let branch_c = push(&mut arena, person(1, Sex::Female, Some(root_spouse)));
            root_children.push(branch_c);
            let branch_c_spouse = push(&mut arena, person(1, Sex::Male, None));
            marry(&mut arena, branch_c, branch_c_spouse);

            let cc_1 = push(&mut arena, person(2, Sex::Male, Some(branch_c_spouse)));
            let cc_2 = push(&mut arena, person(2, Sex::Female, Some(branch_c_spouse)));
            let cc_3 = push(&mut arena, person(2, Sex::Male, Some(branch_c_spouse)));
            let cc_4 = push(&mut arena, person(2, Sex::Female, Some(branch_c_spouse)));
            let cc_5 = push(&mut arena, person(2, Sex::Male, Some(branch_c_spouse)));
            arena[branch_c].children = vec![cc_1, cc_2, cc_3, cc_4, cc_5];

            let cc_2_spouse = push(&mut arena, person(2, Sex::Male, None));
            marry(&mut arena, cc_2, cc_2_spouse);
            let cc_4_spouse = push(&mut arena, person(2, Sex::Male, None));
            marry(&mut arena, cc_4, cc_4_spouse);
        }

        arena[root].children = root_children;

        layout_tree(&mut arena, 0, &METRICS);

        arena[branch_b].x - arena[branch_a].x
    }

    /// Reproduces the real-world bug: `apportion`/`tree_move`/`tree_shift`
    /// (a direct port of the classic Buchheim linear-time RT algorithm)
    /// deliberately distributes the extra width a wide subtree needs
    /// *backward* across its earlier siblings. That's intentional for the
    /// algorithm's "no kinks" guarantee on deep contour conflicts, but for
    /// direct siblings it means a sibling with a small/no subtree gets
    /// dragged away from its immediate neighbor just because a LATER
    /// sibling's subtree is wide — even though neither of their own
    /// subtrees needed that room. The gap between `branch_a` and `branch_b`
    /// must stay (approximately) the same whether or not a much wider third
    /// sibling exists further down the row.
    #[test]
    fn wide_later_sibling_does_not_inflate_earlier_sibling_gap() {
        let baseline_gap = branch_a_to_branch_b_gap(false);
        let gap_with_wide_sibling = branch_a_to_branch_b_gap(true);

        assert!(
            (gap_with_wide_sibling - baseline_gap).abs() < 1e-6,
            "adding a wide third sibling changed the branch_a-branch_b gap: \
             baseline={baseline_gap}, with_wide_sibling={gap_with_wide_sibling}"
        );
    }

    /// `fix_spouse_group_overlaps` shifts a child subtree rightward to kill
    /// an overlap, but if it doesn't also re-center the parent couple over
    /// the now-shifted children row, the parent drifts off-center relative
    /// to its own children — no cards overlap, but the row no longer lines
    /// up under its parent the way the Reingold-Tilford pass originally
    /// placed it. Same family shape as `cross_uncle_branch_with_grandchildren_does_not_overlap`,
    /// which is known to trigger a shift.
    #[test]
    fn parent_recenters_over_children_after_overlap_shift() {
        let mut arena: Vec<TreeNode> = Vec::new();

        let root = push(&mut arena, person(0, Sex::Male, None));
        let root_spouse = push(&mut arena, person(0, Sex::Female, None));
        marry(&mut arena, root, root_spouse);

        let branch_a = push(&mut arena, person(1, Sex::Male, Some(root_spouse)));
        let branch_b = push(&mut arena, person(1, Sex::Male, Some(root_spouse)));
        arena[root].children = vec![branch_a, branch_b];

        let branch_a_spouse = push(&mut arena, person(1, Sex::Female, None));
        marry(&mut arena, branch_a, branch_a_spouse);

        let branch_b_spouse = push(&mut arena, person(1, Sex::Female, None));
        marry(&mut arena, branch_b, branch_b_spouse);

        let child_a = push(&mut arena, person(2, Sex::Male, Some(branch_a_spouse)));
        let child_b = push(&mut arena, person(2, Sex::Male, Some(branch_a_spouse)));
        let child_c = push(&mut arena, person(2, Sex::Male, Some(branch_a_spouse)));
        arena[branch_a].children = vec![child_a, child_b, child_c];

        let child_a_spouse = push(&mut arena, person(2, Sex::Female, None));
        marry(&mut arena, child_a, child_a_spouse);
        let grandchild_a = push(&mut arena, person(3, Sex::Male, Some(child_a_spouse)));
        let grandchild_b = push(&mut arena, person(3, Sex::Female, Some(child_a_spouse)));
        let grandchild_c = push(&mut arena, person(3, Sex::Female, Some(child_a_spouse)));
        arena[child_a].children = vec![grandchild_a, grandchild_b, grandchild_c];

        let child_b_spouse = push(&mut arena, person(2, Sex::Female, None));
        marry(&mut arena, child_b, child_b_spouse);
        let grandchild_d = push(&mut arena, person(3, Sex::Male, Some(child_b_spouse)));
        arena[child_b].children = vec![grandchild_d];

        let child_c_spouse = push(&mut arena, person(2, Sex::Female, None));
        marry(&mut arena, child_c, child_c_spouse);
        let grandchild_e = push(&mut arena, person(3, Sex::Female, Some(child_c_spouse)));
        let grandchild_f = push(&mut arena, person(3, Sex::Male, Some(child_c_spouse)));
        arena[child_c].children = vec![grandchild_e, grandchild_f];

        let child_d = push(&mut arena, person(2, Sex::Female, Some(branch_b_spouse)));
        let child_e = push(&mut arena, person(2, Sex::Male, Some(branch_b_spouse)));
        arena[branch_b].children = vec![child_d, child_e];

        layout_tree(&mut arena, 0, &METRICS);

        // `branch_a`'s COUPLE (him + his spouse card) should sit centered
        // over the TRUE bounding box of all its children's subtrees
        // (child_a/b/c *and* their own grandchildren rows) — not just
        // wherever it landed before its children got shifted, and not just
        // the first/last child's own row (that narrower approximation
        // misses cases where a middle child's own subtree is the widest).
        // Centering the primary card alone would leave the couple half a
        // card off-center from the row.
        let mut row_min = f64::INFINITY;
        let mut row_max = f64::NEG_INFINITY;
        for &ci in &arena[branch_a].children.clone() {
            collect_min_x(&arena, ci, &mut row_min);
            collect_max_x(&arena, ci, &mut row_max);
        }
        let expected_center = (row_min + row_max) / 2.0;
        let actual = (arena[branch_a].x + arena[branch_a_spouse].x) / 2.0;
        assert!(
            (actual - expected_center).abs() < 1e-6,
            "branch_a couple not centered over its children row: couple center={actual} expected={expected_center}"
        );
    }

    /// The unconditional recenter must center the COUPLE (primary card +
    /// spouse card) over the children row — centering the primary card
    /// alone shifts every children row half a card off the couple's visual
    /// midpoint.
    #[test]
    fn couple_group_centers_over_children_row() {
        let mut arena: Vec<TreeNode> = Vec::new();

        let root = push(&mut arena, person(0, Sex::Male, None));
        let root_spouse = push(&mut arena, person(0, Sex::Female, None));
        marry(&mut arena, root, root_spouse);

        let child_a = push(&mut arena, person(1, Sex::Male, Some(root_spouse)));
        let child_b = push(&mut arena, person(1, Sex::Female, Some(root_spouse)));
        arena[root].children = vec![child_a, child_b];

        layout_tree(&mut arena, 0, &METRICS);

        let row_center = (arena[child_a].x + arena[child_b].x) / 2.0;
        let couple_center = (arena[root].x + arena[root_spouse].x) / 2.0;
        assert!(
            (couple_center - row_center).abs() < 1e-6,
            "root couple not centered over children row: couple={couple_center} row={row_center}"
        );
    }

    /// A node with SEVERAL spouse cards must have the whole card group
    /// (node + every spouse) centered over the combined children row, not
    /// the primary card alone — with two spouses trailing to one side,
    /// card-alone centering leaves the visual group more than a full card
    /// off-center.
    #[test]
    fn multi_spouse_group_centers_over_combined_children() {
        let mut arena: Vec<TreeNode> = Vec::new();

        let root = push(&mut arena, person(0, Sex::Female, None));
        let husband_1 = push(&mut arena, person(0, Sex::Male, None));
        marry(&mut arena, root, husband_1);
        let husband_2 = push(&mut arena, person(0, Sex::Male, None));
        marry(&mut arena, root, husband_2);

        let child_a = push(&mut arena, person(1, Sex::Male, Some(husband_1)));
        let child_b = push(&mut arena, person(1, Sex::Female, Some(husband_1)));
        let child_c = push(&mut arena, person(1, Sex::Male, Some(husband_2)));
        arena[root].children = vec![child_a, child_b, child_c];

        layout_tree(&mut arena, 0, &METRICS);

        let row_min = arena[child_a].x.min(arena[child_b].x).min(arena[child_c].x);
        let row_max = arena[child_a].x.max(arena[child_b].x).max(arena[child_c].x);
        let group_min = arena[root]
            .x
            .min(arena[husband_1].x)
            .min(arena[husband_2].x);
        let group_max = arena[root]
            .x
            .max(arena[husband_1].x)
            .max(arena[husband_2].x);
        let row_center = (row_min + row_max) / 2.0;
        let group_center = (group_min + group_max) / 2.0;
        assert!(
            (group_center - row_center).abs() < 1e-6,
            "multi-spouse group not centered over combined children row: \
             group={group_center} row={row_center}"
        );
    }

    /// A childless sibling only ever conflicts with its neighbor on its OWN
    /// row, so it must sit exactly one card from the neighbor couple's
    /// rightmost card — not one card past the neighbor's deepest descendant
    /// row's extent, which the old whole-bounding-box gap check enforced
    /// and which pushed childless siblings several card-widths away from a
    /// neighbor whose grandchildren row is wide.
    #[test]
    fn childless_sibling_tucks_in_next_to_wide_branch() {
        let mut arena: Vec<TreeNode> = Vec::new();

        let root = push(&mut arena, person(0, Sex::Male, None));
        let root_spouse = push(&mut arena, person(0, Sex::Female, None));
        marry(&mut arena, root, root_spouse);

        let branch_a = push(&mut arena, person(1, Sex::Male, Some(root_spouse)));
        let branch_b = push(&mut arena, person(1, Sex::Male, Some(root_spouse)));
        arena[root].children = vec![branch_a, branch_b];

        let branch_a_spouse = push(&mut arena, person(1, Sex::Female, None));
        marry(&mut arena, branch_a, branch_a_spouse);

        // branch_a has 4 children, each married with 2 children of their
        // own — a descendant subtree far wider than the branch_a couple
        // itself.
        let mut a_children = Vec::new();
        for _ in 0..4 {
            let c = push(&mut arena, person(2, Sex::Male, Some(branch_a_spouse)));
            let c_spouse = push(&mut arena, person(2, Sex::Female, None));
            marry(&mut arena, c, c_spouse);
            let g_1 = push(&mut arena, person(3, Sex::Male, Some(c_spouse)));
            let g_2 = push(&mut arena, person(3, Sex::Female, Some(c_spouse)));
            arena[c].children = vec![g_1, g_2];
            a_children.push(c);
        }
        arena[branch_a].children = a_children;

        layout_tree(&mut arena, 0, &METRICS);

        let right_of_couple = arena[branch_a].x.max(arena[branch_a_spouse].x);
        let gap = arena[branch_b].x - right_of_couple;
        assert!(
            (gap - CARD_W).abs() < 1e-6,
            "childless sibling pushed away from neighbor couple: gap={gap}, expected {CARD_W}"
        );
    }

    /// Ascending trees never populate a node's own `siblings` (married-in
    /// spouse) field, so `fix_spouse_group_overlaps` must stay a no-op there
    /// and leave the RT-computed compact 0.5-unit separation at the deepest
    /// (last_level) row untouched — i.e. grandparent pairs must stay packed
    /// at half the normal card spacing, not be force-spread to a full
    /// CARD_W gap.
    #[test]
    fn ascending_compact_row_keeps_half_width_separation() {
        let last_level = -2;
        let mut arena: Vec<TreeNode> = Vec::new();

        let root = push(&mut arena, person(0, Sex::Male, None));

        let father = push(&mut arena, person(-1, Sex::Male, None));
        let mother = push(&mut arena, person(-1, Sex::Female, None));
        arena[root].children = vec![father, mother];

        let father_father = push(&mut arena, person(last_level, Sex::Male, None));
        let father_mother = push(&mut arena, person(last_level, Sex::Female, None));
        arena[father].children = vec![father_father, father_mother];

        let mother_father = push(&mut arena, person(last_level, Sex::Male, None));
        let mother_mother = push(&mut arena, person(last_level, Sex::Female, None));
        arena[mother].children = vec![mother_father, mother_mother];

        layout_tree(&mut arena, last_level, &METRICS);

        for w in row_xs(&arena, last_level).windows(2) {
            let gap = w[1] - w[0];
            assert!(
                gap < CARD_W - 1e-6,
                "compact row: gap widened to a full card width (gap={gap}, expected < {CARD_W})"
            );
        }
    }
}
