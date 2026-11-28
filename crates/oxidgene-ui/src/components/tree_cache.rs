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
