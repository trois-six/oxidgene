//! The write generations the views read (docs/architecture.md §5.1).
//!
//! Every write the API client sends counts, once it landed, in the global
//! generation and, when it is about one tree, in that tree's. A view reads
//! the generation covering what it draws inside its resource — a tree's
//! for anything of the tree, the global one for what spans trees or lies
//! outside them — and so reads its data again after each write that may
//! have changed it, whichever component sent the write. No component hands
//! another a callback to say it wrote.

use std::collections::{HashMap, HashSet};

use dioxus::prelude::*;
use uuid::Uuid;

use crate::api::{ApiClient, Written};

/// The client's write generations, as reactive values: reading one inside a
/// resource or a memo subscribes it to the writes it counts.
#[derive(Clone, Copy)]
pub struct WriteGenerations {
    global: Signal<u64>,
    /// One generation per tree read during the session, created by its
    /// first reader. Not reactive itself: a reader subscribes to its tree's
    /// signal, never to the map.
    trees: CopyValue<HashMap<Uuid, Signal<u64>>>,
    /// The scope the generations live in: the application shell's.
    owner: ScopeId,
}

impl WriteGenerations {
    /// The generation of tree `tree_id`, subscribing the reader to the
    /// writes to that tree.
    pub fn tree(&self, tree_id: Uuid) -> u64 {
        (self.tree_signal(tree_id))()
    }

    /// The generation of tree `tree_id` when there is one, subscribing the
    /// reader as [`Self::tree`]; zero for none.
    pub fn tree_of(&self, tree_id: Option<Uuid>) -> u64 {
        tree_id.map_or(0, |tree_id| self.tree(tree_id))
    }

    /// The global generation, subscribing the reader to every write.
    pub fn global(&self) -> u64 {
        (self.global)()
    }

    fn tree_signal(&self, tree_id: Uuid) -> Signal<u64> {
        let mut trees = self.trees;
        if let Some(signal) = trees.read().get(&tree_id) {
            return *signal;
        }
        let signal = Signal::new_in_scope(0, self.owner);
        trees.write().insert(tree_id, signal);
        signal
    }

    /// Moves the generations the writes `landed` count in.
    fn landed(&self, landed: HashSet<Written>) {
        for written in landed {
            if let Written::Tree(tree_id) = written {
                *self.tree_signal(tree_id).write() += 1;
            }
        }
        let mut global = self.global;
        *global.write() += 1;
    }
}

/// Provides the write generations and follows the client's writes (call
/// once in `AppShell`). The generations move in the task that follows
/// them, never while a component renders.
pub fn use_init_write_generations() -> WriteGenerations {
    let api = use_context::<ApiClient>();
    let generations = use_provide_generations();
    use_hook(move || {
        let mut watch = api.watch_writes();
        spawn(async move {
            while let Some(landed) = watch.next().await {
                generations.landed(landed);
            }
        });
    });
    generations
}

fn use_provide_generations() -> WriteGenerations {
    use_context_provider(|| WriteGenerations {
        global: Signal::new(0),
        trees: CopyValue::new(HashMap::new()),
        owner: dioxus::core::current_scope_id(),
    })
}

/// Generations following no client, for a component tested alone.
#[cfg(test)]
pub(crate) fn use_detached_write_generations() -> WriteGenerations {
    use_provide_generations()
}

/// The write generations, from any component below `AppShell`.
pub fn use_write_generations() -> WriteGenerations {
    use_context::<WriteGenerations>()
}
