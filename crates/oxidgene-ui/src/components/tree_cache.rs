//! Global tree cache — survives navigation between sibling routes.
//!
//! Provided once via [`use_init_tree_cache`] in the application shell.
//! Consumed in child pages via [`use_tree_cache`].
//!
//! Only tree metadata is held here. Pedigree and search use the API read models.

use dioxus::prelude::*;
use uuid::Uuid;

use crate::api::{ApiClient, ApiError};
use oxidgene_core::types::Tree;

// ─── Public context type ────────────────────────────────────────────

/// Shared tree cache stored in Dioxus context.
///
/// Holds the most recently loaded tree metadata.  When a page needs the
/// tree for the same `tree_id` that is already cached, it can read from
/// the signal immediately (no HTTP round-trip, no loading spinner).
#[derive(Clone, Copy)]
pub struct TreeCache {
    tree_tid: Signal<Option<Uuid>>,
    tree: Signal<Option<Tree>>,
    /// The client's write generation of the tree held when it was read
    /// (docs/architecture.md §5.1): a copy read at another one may predate
    /// a write, and is read again rather than served.
    read_at: CopyValue<u64>,
}

impl TreeCache {
    /// Return the cached tree if it matches `tid`, otherwise `None`.
    pub fn tree(&self, tid: Uuid) -> Option<Tree> {
        if *self.tree_tid.read() == Some(tid) {
            self.tree.read().clone()
        } else {
            None
        }
    }

    /// Tree `tid` as `loaded`, else as cached: resolved synchronously while
    /// its resource is pending, so a breadcrumb never flashes a loading
    /// label.
    pub fn loaded_or_cached(&self, tid: Option<Uuid>, loaded: Option<&Tree>) -> Option<Tree> {
        loaded.cloned().or_else(|| self.tree(tid?))
    }

    /// The cached tree `tid` if no write reached it since it was read at
    /// `generation`, without subscribing the current reactive scope.
    fn current_untracked(&self, tid: Uuid, generation: u64) -> Option<Tree> {
        if *self.tree_tid.peek() == Some(tid) && *self.read_at.peek() == generation {
            self.tree.peek().clone()
        } else {
            None
        }
    }

    /// Store tree `tid` as read at write generation `generation`.
    fn store_tree(&self, tid: Uuid, generation: u64, tree: Tree) {
        let mut id = self.tree_tid;
        let mut t = self.tree;
        let mut read_at = self.read_at;
        id.set(Some(tid));
        t.set(Some(tree));
        read_at.set(generation);
    }

    /// Refresh the cached metadata for `tid` with a value the caller already
    /// has — the `Tree` a write just returned, current as of that write — so
    /// the readers the write wakes are served it without a request.
    ///
    /// A no-op when another tree is cached: it would evict that entry to store
    /// something the next reader can fetch for itself.
    pub fn refresh_tree(&self, api: &ApiClient, tid: Uuid, tree: Tree) {
        if *self.tree_tid.peek() != Some(tid) {
            return;
        }
        self.store_tree(tid, api.tree_generation(tid), tree);
    }

    /// Whether tree `tid`, when it is the one held, trusts the pictures of
    /// `host` (`docs/cross-cutting.md` §7.2).
    pub fn trusts_media_host(&self, tid: Uuid, host: &str) -> bool {
        *self.tree_tid.read() == Some(tid)
            && self.tree.read().as_ref().is_some_and(|tree| {
                tree.trusted_media_hosts
                    .iter()
                    .any(|trusted| trusted == host)
            })
    }

    /// Record that tree `tid`, when it is the one held, now trusts `host`:
    /// what the server does when somebody adds an address of it themselves.
    pub fn add_trusted_media_host(&self, tid: Uuid, host: String) {
        if *self.tree_tid.peek() != Some(tid) || self.trusts_media_host_untracked(&host) {
            return;
        }
        let mut tree = self.tree;
        if let Some(tree) = tree.write().as_mut() {
            tree.trusted_media_hosts.push(host);
            tree.trusted_media_hosts.sort();
        }
    }

    fn trusts_media_host_untracked(&self, host: &str) -> bool {
        self.tree.peek().as_ref().is_some_and(|tree| {
            tree.trusted_media_hosts
                .iter()
                .any(|trusted| trusted == host)
        })
    }
}

// ─── Hooks ──────────────────────────────────────────────────────────

/// Call once in the application shell to provide the cache context.
pub fn use_init_tree_cache() -> TreeCache {
    let cache = TreeCache {
        tree_tid: use_context_provider(|| Signal::new(None)),
        tree: use_context_provider(|| Signal::new(None)),
        read_at: use_hook(|| CopyValue::new(0)),
    };
    use_context_provider(|| cache);
    cache
}

/// Consume the tree cache from any child component.
pub fn use_tree_cache() -> TreeCache {
    use_context::<TreeCache>()
}

// ─── Pedigree view state cache ──────────────────────────────────────

/// Saved pedigree view state for a specific tree, so navigating away
/// and back does not reset pan / zoom / depth.
#[derive(Clone, Debug)]
pub struct PedigreeViewState {
    pub tree_id: Uuid,
    pub offset_x: f64,
    pub offset_y: f64,
    pub scale: f64,
    pub ancestor_levels: usize,
    pub descendant_levels: usize,
    pub selected_root: Option<Uuid>,
}

/// Global signal holding the last pedigree view state.
#[derive(Clone, Copy, PartialEq)]
pub struct ViewStateCache {
    state: Signal<Option<PedigreeViewState>>,
    depth_generation: Signal<u64>,
}

impl ViewStateCache {
    /// Get the saved state if it matches the given tree_id.
    pub fn get(&self, tid: Uuid) -> Option<PedigreeViewState> {
        self.state.read().as_ref().and_then(|s| {
            if s.tree_id == tid {
                Some(s.clone())
            } else {
                None
            }
        })
    }

    /// Same as [`Self::get`] but does **not** subscribe the caller to changes.
    pub fn get_untracked(&self, tid: Uuid) -> Option<PedigreeViewState> {
        self.state.peek().as_ref().and_then(|s| {
            if s.tree_id == tid {
                Some(s.clone())
            } else {
                None
            }
        })
    }

    /// Reactive generation incremented only when requested depths change.
    pub fn depth_generation(&self) -> u64 {
        *self.depth_generation.read()
    }

    /// Save the current view state (no-op if values are unchanged).
    pub fn save(&self, state: PedigreeViewState) {
        let dominated = self.state.peek();
        if let Some(existing) = dominated.as_ref()
            && existing.tree_id == state.tree_id
            && existing.offset_x == state.offset_x
            && existing.offset_y == state.offset_y
            && existing.scale == state.scale
            && existing.ancestor_levels == state.ancestor_levels
            && existing.descendant_levels == state.descendant_levels
            && existing.selected_root == state.selected_root
        {
            return;
        }
        let depths_changed = dominated.as_ref().is_some_and(|existing| {
            existing.tree_id == state.tree_id
                && (existing.ancestor_levels != state.ancestor_levels
                    || existing.descendant_levels != state.descendant_levels)
        });
        drop(dominated);
        let mut sig = self.state;
        sig.set(Some(state));
        if depths_changed {
            let mut generation = self.depth_generation;
            let next = *generation.peek() + 1;
            generation.set(next);
        }
    }

    /// Point the saved view of `tid`, if there is one, at `root` — `None`
    /// for the tree's default root — keeping its depths. The chart fits
    /// itself around its root when it opens, so the next visit is framed on
    /// `root`.
    fn refocus(&self, tid: Uuid, root: Option<Uuid>) {
        let saved_here = self
            .state
            .peek()
            .as_ref()
            .is_some_and(|view| view.tree_id == tid && view.selected_root != root);
        if saved_here {
            let mut sig = self.state;
            if let Some(view) = sig.write().as_mut() {
                view.selected_root = root;
            }
        }
    }
}

/// Call once in the application shell.
pub fn use_init_view_state_cache() -> ViewStateCache {
    let cache = ViewStateCache {
        state: use_context_provider(|| Signal::new(None)),
        depth_generation: use_context_provider(|| Signal::new(0)),
    };
    use_context_provider(|| cache);
    cache
}

/// Consume from any child component.
pub fn use_view_state_cache() -> ViewStateCache {
    use_context::<ViewStateCache>()
}

// ─── Current person ─────────────────────────────────────────────────

/// The person last shown in each tree: the profile open, the pedigree's
/// selected card, the couple or history viewed. Pages that are about the
/// tree rather than a person (settings, dictionary, statistics, search)
/// hand it to their sidebar, so its profile and pedigree buttons lead back
/// to that person instead of the tree's root.
#[derive(Clone, Copy)]
pub struct CurrentPerson {
    state: Signal<Option<(Uuid, Uuid)>>,
}

impl CurrentPerson {
    /// The person last shown in `tree_id`, if any.
    pub fn get(&self, tree_id: Uuid) -> Option<Uuid> {
        self.state
            .read()
            .and_then(|(tid, pid)| (tid == tree_id).then_some(pid))
    }

    /// Record `person_id` as the one shown in `tree_id`.
    pub fn set(&self, tree_id: Uuid, person_id: Uuid) {
        if *self.state.peek() != Some((tree_id, person_id)) {
            let mut state = self.state;
            state.set(Some((tree_id, person_id)));
        }
    }

    /// Make `person_id` the one shown in `tree_id` if it is the tree last
    /// shown; `None` forgets it, so the tree's root takes its place.
    fn refocus(&self, tree_id: Uuid, person_id: Option<Uuid>) {
        let current = *self.state.peek();
        if current.is_some_and(|(tid, _)| tid == tree_id) {
            let next = person_id.map(|pid| (tree_id, pid));
            if current != next {
                let mut state = self.state;
                state.set(next);
            }
        }
    }
}

/// Lead the next visit of tree `tree_id`'s pedigree to its new SOSA root
/// `root` (`None`: the root was cleared, and the server's default root
/// stands in): the saved view and the person last shown of that tree, which
/// would otherwise reopen the chart where it was left, now name it
/// (docs/ui-genealogy-tree.md §1).
pub fn refocus_on_sosa_root(
    view: ViewStateCache,
    current: CurrentPerson,
    tree_id: Uuid,
    root: Option<Uuid>,
) {
    view.refocus(tree_id, root);
    current.refocus(tree_id, root);
}

/// Call once in the application shell.
pub fn use_init_current_person() -> CurrentPerson {
    let current = CurrentPerson {
        state: use_signal(|| None),
    };
    use_context_provider(|| current)
}

/// Consume from any child component.
pub fn use_current_person() -> CurrentPerson {
    use_context::<CurrentPerson>()
}

/// Keep [`CurrentPerson`] on the person a page shows, whenever it changes.
pub fn use_track_current_person(tree_id: Option<Uuid>, person_id: Option<Uuid>) {
    let current = use_current_person();
    use_effect(use_reactive!(|(tree_id, person_id)| {
        if let (Some(tree_id), Some(person_id)) = (tree_id, person_id) {
            current.set(tree_id, person_id);
        }
    }));
}

// ─── Fetch helpers ──────────────────────────────────────────────────

/// Fetch the tree, using the cache when possible.
pub async fn fetch_tree_cached(
    api: &ApiClient,
    cache: &TreeCache,
    tid: Uuid,
) -> Result<Tree, ApiError> {
    let generation = api.tree_generation(tid);
    if let Some(t) = cache.current_untracked(tid, generation) {
        return Ok(t);
    }
    let t = api.get_tree(tid).await?;
    cache.store_tree(tid, generation, t.clone());
    Ok(t)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    const TREE: Uuid = Uuid::from_u128(1);
    const OTHER_TREE: Uuid = Uuid::from_u128(2);
    const OLD_ROOT: Uuid = Uuid::from_u128(10);
    const NEW_ROOT: Uuid = Uuid::from_u128(11);

    /// What tree `TREE`'s pedigree would open on: the saved view's root and
    /// depths, and the person its sidebars lead to.
    #[derive(Debug, PartialEq)]
    struct Opening {
        saved_root: Option<Option<Uuid>>,
        saved_depths: Option<(usize, usize)>,
        current: Option<Uuid>,
    }

    /// What a test does to the view cache and the person last shown.
    type Steps = fn(ViewStateCache, CurrentPerson);

    thread_local! {
        static STEPS: RefCell<Option<Steps>> = const { RefCell::new(None) };
        static OPENING: RefCell<Option<Opening>> = const { RefCell::new(None) };
    }

    fn view_of(tree_id: Uuid, root: Uuid) -> PedigreeViewState {
        PedigreeViewState {
            tree_id,
            offset_x: 40.0,
            offset_y: -12.0,
            scale: 0.8,
            ancestor_levels: 6,
            descendant_levels: 2,
            selected_root: Some(root),
        }
    }

    #[component]
    fn Probe() -> Element {
        let view = use_init_view_state_cache();
        let current = use_init_current_person();
        use_hook(|| {
            let steps = STEPS.with_borrow(|steps| steps.expect("steps"));
            steps(view, current);
            let saved = view.get_untracked(TREE);
            let opening = Opening {
                saved_root: saved.as_ref().map(|s| s.selected_root),
                saved_depths: saved.map(|s| (s.ancestor_levels, s.descendant_levels)),
                current: current.get(TREE),
            };
            OPENING.with_borrow_mut(|slot| *slot = Some(opening));
        });
        rsx! {}
    }

    /// Runs `steps` against a fresh view cache and person last shown.
    fn opening_after(steps: Steps) -> Opening {
        STEPS.with_borrow_mut(|slot| *slot = Some(steps));
        VirtualDom::new(Probe).rebuild_in_place();
        OPENING
            .with_borrow_mut(Option::take)
            .expect("the probe ran")
    }

    #[test]
    fn a_new_sosa_root_is_where_the_pedigree_reopens_with_its_depths() {
        let opening = opening_after(|view, current| {
            view.save(view_of(TREE, OLD_ROOT));
            current.set(TREE, OLD_ROOT);
            refocus_on_sosa_root(view, current, TREE, Some(NEW_ROOT));
        });
        assert_eq!(
            opening,
            Opening {
                saved_root: Some(Some(NEW_ROOT)),
                saved_depths: Some((6, 2)),
                current: Some(NEW_ROOT),
            }
        );
    }

    #[test]
    fn a_cleared_sosa_root_leaves_the_pedigree_to_the_default_root() {
        let opening = opening_after(|view, current| {
            view.save(view_of(TREE, OLD_ROOT));
            current.set(TREE, OLD_ROOT);
            refocus_on_sosa_root(view, current, TREE, None);
        });
        assert_eq!(
            opening,
            Opening {
                saved_root: Some(None),
                saved_depths: Some((6, 2)),
                current: None,
            }
        );
    }

    #[test]
    fn another_tree_s_view_and_person_are_left_alone() {
        let opening = opening_after(|view, current| {
            view.save(view_of(TREE, OLD_ROOT));
            current.set(TREE, OLD_ROOT);
            refocus_on_sosa_root(view, current, OTHER_TREE, Some(NEW_ROOT));
        });
        assert_eq!(
            opening,
            Opening {
                saved_root: Some(Some(OLD_ROOT)),
                saved_depths: Some((6, 2)),
                current: Some(OLD_ROOT),
            }
        );
    }
}
