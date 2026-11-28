//! The client's response cache and the record of its writes
//! (docs/architecture.md §5.1).
//!
//! The cache holds the bodies of the GETs [`super::ApiClient`] sends, keyed
//! by their request, for [`CACHE_TTL_SECS`] at most and
//! [`CACHE_MAX_ENTRIES`] at most. Every write the client sends counts in the
//! generation of what it changed — its tree, or what lies outside any one
//! tree — drops the cached reads of it, and is told, once no other write is
//! in flight, to whoever watches the client's writes: the views, which read
//! again what they draw.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures_util::StreamExt as _;
use uuid::Uuid;

/// How long a stored answer is served, in seconds.
pub(super) const CACHE_TTL_SECS: i64 = 30;

/// The most answers the cache holds. Inserting past it drops the oldest.
pub(super) const CACHE_MAX_ENTRIES: usize = 256;

/// Where a write through the client landed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Written {
    /// A write to one tree: its records, its settings, its sharing.
    Tree(Uuid),
    /// A write outside any one tree: a tree created, the account, the
    /// instance's users, an invitation answered.
    Elsewhere,
}

impl Written {
    /// The write at `path`: in the tree the path names, else elsewhere.
    pub(super) fn at(path: &str) -> Self {
        tree_of_path(path).map_or(Self::Elsewhere, Self::Tree)
    }
}

/// The tree a request path is about: the id after `/api/v1/trees/`, or
/// `None` for a path outside any one tree.
pub(super) fn tree_of_path(path: &str) -> Option<Uuid> {
    let rest = path.strip_prefix("/api/v1/trees/")?;
    let id = rest.split(['/', '?']).next()?;
    Uuid::parse_str(id).ok()
}

/// What a cached read is about, from its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// A read of one tree: every path under `/api/v1/trees/{id}`.
    Tree(Uuid),
    /// A read about several trees or none in particular: the tree list
    /// and the batch of several trees' recent persons. Any write may
    /// change them.
    Trees,
    /// Anything else — reference data, the export destinations — which no
    /// write changes: only its lifetime ends it.
    Fixed,
}

fn scope_of(key: &str) -> Scope {
    match tree_of_path(key) {
        Some(tree) => Scope::Tree(tree),
        None if key.starts_with("/api/v1/trees") => Scope::Trees,
        None => Scope::Fixed,
    }
}

/// The generation an answer for a key must still match to be stored.
pub(super) type Generation = u64;

/// One watcher of the client's writes: the writes it has not been told of,
/// and how it is woken.
struct Watcher {
    id: u64,
    unseen: HashSet<Written>,
    wake: UnboundedSender<()>,
}

/// How many writes landed, everywhere and per tree, which are in flight,
/// and who is told of them.
#[derive(Default)]
struct Writes {
    /// Every write counts here.
    all: u64,
    /// A tree's writes count here too.
    trees: HashMap<Uuid, u64>,
    in_flight: usize,
    watchers: Vec<Watcher>,
    next_watcher: u64,
}

impl Writes {
    fn generation(&self, scope: Scope) -> Generation {
        match scope {
            Scope::Tree(tree) => self.trees.get(&tree).copied().unwrap_or_default(),
            Scope::Trees => self.all,
            Scope::Fixed => 0,
        }
    }

    /// Wakes every watcher with writes it was not told of, dropping those
    /// that stopped watching.
    fn wake_watchers(&mut self) {
        self.watchers
            .retain(|watcher| watcher.unseen.is_empty() || watcher.wake.unbounded_send(()).is_ok());
    }
}

type Gate = Arc<futures_util::lock::Mutex<()>>;

/// The gate of each key with a request in flight.
type Gates = Arc<Mutex<HashMap<String, Gate>>>;

/// Each stored answer's body and the Unix time it was stored, by key.
type Entries = Arc<Mutex<HashMap<String, (Vec<u8>, i64)>>>;

/// In-memory GET answer cache.
///
/// Keyed by the request: its path, then `?` and its serialised query when
/// it has one. A value is the answer's body and the Unix time it was stored.
#[derive(Clone, Default)]
pub(super) struct ResponseCache {
    entries: Entries,
    /// One in-flight request per key: losers of the race wait on the gate
    /// rather than sending the same request again. `futures_util`'s mutex
    /// rather than tokio's: this crate compiles to WASM, where tokio is not
    /// a dependency at all.
    gates: Gates,
    writes: Arc<Mutex<Writes>>,
}

impl std::fmt::Debug for ResponseCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ResponseCache({})",
            self.entries.lock().map(|c| c.len()).unwrap_or(0)
        )
    }
}

impl ResponseCache {
    pub(super) fn get(&self, key: &str) -> Option<Vec<u8>> {
        let cache = self.entries.lock().ok()?;
        let (data, ts) = cache.get(key)?;
        let age = chrono::Utc::now().timestamp() - ts;
        (age < CACHE_TTL_SECS).then(|| data.clone())
    }

    /// Stores `data` under `key`, first dropping the expired entries and,
    /// at the size limit, the oldest ones.
    pub(super) fn set(&self, key: String, data: Vec<u8>) {
        let Ok(mut cache) = self.entries.lock() else {
            return;
        };
        let now = chrono::Utc::now().timestamp();
        cache.retain(|_, (_, stored)| now - *stored < CACHE_TTL_SECS);
        cache.remove(&key);
        while cache.len() >= CACHE_MAX_ENTRIES {
            let Some(oldest) = cache
                .iter()
                .min_by_key(|(_, (_, stored))| *stored)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            cache.remove(&oldest);
        }
        cache.insert(key, (data, now));
    }

    /// The generation an answer for `key` is fetched under.
    pub(super) fn generation(&self, key: &str) -> Generation {
        self.writes
            .lock()
            .map_or(Generation::MAX, |writes| writes.generation(scope_of(key)))
    }

    /// The number of writes tree `tree` has seen through this client.
    pub(super) fn tree_generation(&self, tree: Uuid) -> Generation {
        self.writes.lock().map_or(Generation::MAX, |writes| {
            writes.generation(Scope::Tree(tree))
        })
    }

    /// Stores `data` under `key` unless a write changed what it is about
    /// since `generation` was read: the answer may predate that write.
    pub(super) fn set_if_current(&self, key: String, data: Vec<u8>, generation: Generation) {
        let Ok(writes) = self.writes.lock() else {
            return;
        };
        if writes.generation(scope_of(&key)) == generation {
            self.set(key, data);
        }
    }

    /// Records that a write landed in `written`: it counts in the
    /// generations, the cached reads it may have changed are dropped, and
    /// the watchers are told once no write is in flight.
    ///
    /// A tree's write drops that tree's reads and those about several
    /// trees; a write elsewhere drops only the latter.
    pub(super) fn written(&self, written: Written) {
        let Ok(mut writes) = self.writes.lock() else {
            return;
        };
        writes.all += 1;
        if let Written::Tree(tree) = written {
            *writes.trees.entry(tree).or_default() += 1;
        }
        if let Ok(mut cache) = self.entries.lock() {
            cache.retain(|key, _| match scope_of(key) {
                Scope::Tree(tree) => written != Written::Tree(tree),
                Scope::Trees => false,
                Scope::Fixed => true,
            });
        }
        for watcher in &mut writes.watchers {
            watcher.unseen.insert(written);
        }
        writes.wake_watchers();
    }

    /// Marks a write as in flight until the returned ticket is dropped:
    /// its watchers are told of the writes before it only once it is over,
    /// so that a sequence of writes is told once.
    pub(super) fn begin_write(&self) -> WriteTicket {
        if let Ok(mut writes) = self.writes.lock() {
            writes.in_flight += 1;
        }
        WriteTicket {
            writes: Arc::clone(&self.writes),
        }
    }

    /// A new watcher of the writes landing from now on.
    pub(super) fn watch(&self) -> WriteWatch {
        let (wake, woken) = unbounded();
        let id = self.writes.lock().map_or(u64::MAX, |mut writes| {
            let id = writes.next_watcher;
            writes.next_watcher += 1;
            writes.watchers.push(Watcher {
                id,
                unseen: HashSet::new(),
                wake,
            });
            id
        });
        WriteWatch {
            id,
            woken,
            writes: Arc::clone(&self.writes),
        }
    }

    /// The gate guarding network access for `key`, created on first use,
    /// and released by the ticket's drop whether the request it guards
    /// ended or was abandoned.
    pub(super) fn gate(&self, key: &str) -> GateTicket {
        // A poisoned gate map costs a duplicate request, never a wrong
        // answer: fall back to an ungated lock nobody else holds.
        let gate = self.gates.lock().map_or_else(
            |_| Gate::default(),
            |mut gates| gates.entry(key.to_string()).or_default().clone(),
        );
        GateTicket {
            gates: Arc::clone(&self.gates),
            key: key.to_string(),
            gate: Some(gate),
        }
    }

    #[cfg(test)]
    pub(super) fn entry_count(&self) -> usize {
        self.entries.lock().map_or(0, |entries| entries.len())
    }

    #[cfg(test)]
    pub(super) fn gate_count(&self) -> usize {
        self.gates.lock().map_or(0, |gates| gates.len())
    }
}

/// A key's gate, held by a request for it. Dropping it — once the request
/// ended, or when its future is abandoned midway — removes the gate from the
/// map once no other request waits on it, so the map never outgrows the
/// requests in flight.
pub(super) struct GateTicket {
    gates: Gates,
    key: String,
    gate: Option<Gate>,
}

impl GateTicket {
    pub(super) fn gate(&self) -> &futures_util::lock::Mutex<()> {
        self.gate
            .as_deref()
            .expect("a gate ticket holds its gate until dropped")
    }
}

impl Drop for GateTicket {
    fn drop(&mut self) {
        // Our own handle first: a remaining reference then means another
        // request is still queued behind this key.
        drop(self.gate.take());
        if let Ok(mut gates) = self.gates.lock()
            && gates
                .get(&self.key)
                .is_some_and(|gate| Arc::strong_count(gate) == 1)
        {
            gates.remove(&self.key);
        }
    }
}

/// A write in flight; see [`ResponseCache::begin_write`].
pub(super) struct WriteTicket {
    writes: Arc<Mutex<Writes>>,
}

impl Drop for WriteTicket {
    fn drop(&mut self) {
        if let Ok(mut writes) = self.writes.lock() {
            writes.in_flight = writes.in_flight.saturating_sub(1);
            if writes.in_flight == 0 {
                writes.wake_watchers();
            }
        }
    }
}

/// What a watcher of the client's writes reads them from
/// ([`super::ApiClient::watch_writes`]).
pub struct WriteWatch {
    id: u64,
    woken: UnboundedReceiver<()>,
    writes: Arc<Mutex<Writes>>,
}

impl WriteWatch {
    /// The writes landed since the last call, once no write is in flight;
    /// `None` once the client is gone.
    ///
    /// A sequence of writes — a form saving its fields one request after
    /// the other — is told once, when its last one is over: each next write
    /// is sent before the watcher's task runs again.
    pub async fn next(&mut self) -> Option<HashSet<Written>> {
        loop {
            self.woken.next().await?;
            while self.woken.try_recv().is_ok() {}
            if let Some(landed) = self.take() {
                return Some(landed);
            }
        }
    }

    /// The writes not yet told, unless a write is still in flight.
    fn take(&self) -> Option<HashSet<Written>> {
        let mut writes = self.writes.lock().ok()?;
        if writes.in_flight > 0 {
            return None;
        }
        let watcher = writes
            .watchers
            .iter_mut()
            .find(|watcher| watcher.id == self.id)?;
        let landed = std::mem::take(&mut watcher.unseen);
        (!landed.is_empty()).then_some(landed)
    }
}

impl Drop for WriteWatch {
    fn drop(&mut self) {
        if let Ok(mut writes) = self.writes.lock() {
            writes.watchers.retain(|watcher| watcher.id != self.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    #[test]
    fn a_path_names_the_tree_it_writes_to() {
        let tree = tree(7);
        let cases: [(String, Option<Uuid>); 7] = [
            (format!("/api/v1/trees/{tree}"), Some(tree)),
            (format!("/api/v1/trees/{tree}/persons"), Some(tree)),
            (format!("/api/v1/trees/{tree}?q=x"), Some(tree)),
            (
                format!("/api/v1/trees/{tree}/media/{tree}/pages"),
                Some(tree),
            ),
            ("/api/v1/trees".to_string(), None),
            ("/api/v1/trees/not-an-id/persons".to_string(), None),
            ("/api/v1/reference/basemap".to_string(), None),
        ];
        for (path, expected) in cases {
            assert_eq!(tree_of_path(&path), expected, "{path}");
        }
    }

    #[test]
    fn a_key_is_about_its_tree_several_trees_or_nothing_a_write_changes() {
        let tree = tree(3);
        assert_eq!(
            scope_of(&format!("/api/v1/trees/{tree}/persons?{{}}")),
            Scope::Tree(tree)
        );
        assert_eq!(
            scope_of("/api/v1/trees?[[\"first\",\"100\"]]"),
            Scope::Trees
        );
        assert_eq!(scope_of("/api/v1/trees/recent-persons?{}"), Scope::Trees);
        assert_eq!(scope_of("/api/v1/reference/fr/places?{}"), Scope::Fixed);
        assert_eq!(scope_of("/api/v1/gedcom/export-destinations"), Scope::Fixed);
    }

    /// The invalidation rules: a tree's write drops that tree's reads and
    /// the reads about several trees; a write elsewhere drops only the
    /// latter; no write drops the fixed data.
    #[test]
    fn a_write_drops_the_reads_it_may_have_changed_and_only_those() {
        let (written, other) = (tree(1), tree(2));
        let keys = [
            format!("/api/v1/trees/{written}"),
            format!("/api/v1/trees/{written}/persons/p"),
            format!("/api/v1/trees/{other}/persons/p"),
            "/api/v1/trees?[]".to_string(),
            "/api/v1/trees/recent-persons?{}".to_string(),
            "/api/v1/reference/fr/places?{}".to_string(),
        ];
        let filled = || {
            let cache = ResponseCache::default();
            for key in &keys {
                cache.set(key.clone(), b"x".to_vec());
            }
            cache
        };
        let kept = |cache: &ResponseCache| -> Vec<bool> {
            keys.iter().map(|key| cache.get(key).is_some()).collect()
        };

        let cache = filled();
        cache.written(Written::Tree(written));
        assert_eq!(kept(&cache), [false, false, true, false, false, true]);

        let cache = filled();
        cache.written(Written::Elsewhere);
        assert_eq!(kept(&cache), [true, true, true, false, false, true]);
    }

    #[test]
    fn a_write_counts_in_its_trees_generation_and_in_the_global_one() {
        let cache = ResponseCache::default();
        let (written, other) = (tree(1), tree(2));
        let list = "/api/v1/trees?[]";
        cache.written(Written::Tree(written));
        cache.written(Written::Tree(written));
        cache.written(Written::Elsewhere);
        assert_eq!(cache.tree_generation(written), 2);
        assert_eq!(cache.tree_generation(other), 0);
        assert_eq!(cache.generation(list), 3);
        assert_eq!(cache.generation("/api/v1/reference/basemap"), 0);
    }

    #[test]
    fn a_response_fetched_across_a_write_to_what_it_reads_is_not_stored() {
        let cache = ResponseCache::default();
        let (written, other) = (tree(1), tree(2));
        let key = format!("/api/v1/trees/{written}/persons/p");
        let other_key = format!("/api/v1/trees/{other}/persons/p");
        let list = "/api/v1/trees?[]".to_string();
        let reference = "/api/v1/reference/fr/places?{}".to_string();
        let before: Vec<Generation> = [&key, &other_key, &list, &reference]
            .iter()
            .map(|key| cache.generation(key))
            .collect();

        cache.written(Written::Tree(written));
        cache.set_if_current(key.clone(), b"stale".to_vec(), before[0]);
        cache.set_if_current(other_key.clone(), b"fresh".to_vec(), before[1]);
        cache.set_if_current(list.clone(), b"stale".to_vec(), before[2]);
        cache.set_if_current(reference.clone(), b"fresh".to_vec(), before[3]);

        assert!(cache.get(&key).is_none(), "may predate the write");
        assert!(
            cache.get(&other_key).is_some(),
            "another tree was not written"
        );
        assert!(cache.get(&list).is_none(), "the list may show the write");
        assert!(cache.get(&reference).is_some(), "no write changes it");
    }

    #[test]
    fn the_cache_drops_expired_and_then_oldest_entries_on_insert() {
        let cache = ResponseCache::default();
        let now = chrono::Utc::now().timestamp();
        cache.entries.lock().unwrap().extend([
            ("expired".to_string(), (Vec::new(), now - CACHE_TTL_SECS)),
            ("oldest".to_string(), (Vec::new(), now - 2)),
        ]);
        for index in 0..CACHE_MAX_ENTRIES - 1 {
            cache.set(format!("k{index}"), Vec::new());
        }
        {
            let entries = cache.entries.lock().unwrap();
            assert!(!entries.contains_key("expired"));
            assert!(entries.contains_key("oldest"));
            assert_eq!(entries.len(), CACHE_MAX_ENTRIES);
        }

        cache.set("newest".to_string(), Vec::new());

        let entries = cache.entries.lock().unwrap();
        assert_eq!(entries.len(), CACHE_MAX_ENTRIES);
        assert!(!entries.contains_key("oldest"));
        assert!(entries.contains_key("newest"));
    }

    /// A watcher is told of a sequence of writes once its last one is over,
    /// of each tree written once, and of nothing before it watched.
    #[test]
    fn writes_are_told_once_none_is_in_flight() {
        let cache = ResponseCache::default();
        cache.written(Written::Tree(tree(9)));
        let mut watch = cache.watch();
        assert_eq!(watch.take(), None, "landed before the watch");

        let first = cache.begin_write();
        cache.written(Written::Tree(tree(1)));
        drop(first);
        // The next write of the sequence is sent before the watcher runs.
        let second = cache.begin_write();
        assert_eq!(watch.take(), None, "a write is still in flight");
        cache.written(Written::Tree(tree(1)));
        cache.written(Written::Elsewhere);
        drop(second);

        assert_eq!(
            watch.take(),
            Some(HashSet::from([Written::Tree(tree(1)), Written::Elsewhere]))
        );
        assert_eq!(watch.take(), None, "told once");

        // A write that failed tells nothing, but releases what waited on it.
        let failed = cache.begin_write();
        cache.written(Written::Tree(tree(2)));
        assert_eq!(watch.take(), None);
        drop(failed);
        assert_eq!(watch.take(), Some(HashSet::from([Written::Tree(tree(2))])));
        while watch.woken.try_recv().is_ok() {}

        drop(watch);
        assert!(cache.writes.lock().unwrap().watchers.is_empty());
    }

    #[test]
    fn a_watcher_is_woken_and_reads_the_writes_landed() {
        let cache = ResponseCache::default();
        let mut watch = cache.watch();
        let ticket = cache.begin_write();
        cache.written(Written::Tree(tree(4)));
        drop(ticket);
        let landed = futures_util::FutureExt::now_or_never(watch.next());
        assert_eq!(landed, Some(Some(HashSet::from([Written::Tree(tree(4))]))));
        assert_eq!(
            futures_util::FutureExt::now_or_never(watch.next()),
            None,
            "nothing more to tell"
        );
    }

    /// A request abandoned while it holds its key's gate, or while it waits
    /// behind another, leaves no gate behind.
    #[test]
    fn an_abandoned_request_leaves_no_gate_behind() {
        let cache = ResponseCache::default();
        let holder = cache.gate("/k");
        let guard = holder.gate().try_lock().expect("first in");
        let waiter = cache.gate("/k");
        let waiting = waiter.gate().lock();
        assert_eq!(cache.gate_count(), 1);

        drop(waiting);
        drop(waiter);
        assert_eq!(cache.gate_count(), 1, "the holder is still in");
        drop(guard);
        drop(holder);
        assert_eq!(cache.gate_count(), 0);
    }
}
