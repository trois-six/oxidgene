//! The integration tests of `oxidgene-geneanet`: the synchronisation's
//! (`sync_*`), which run with every other test, and the opt-in ones,
//! ignored otherwise: the harnesses run on real Geneanet data by `just
//! geneanet-harness` (`phash_*`, `unkeyed_references`) and the pin of the
//! saisie messages to a clone of the plugin, run by `just
//! geneanet-proto-pin` (`proto_pin`).
//!
//! One binary for the crate: Cargo builds every `tests/*.rs` file it finds
//! as an executable of its own, each linking the crate and its dependencies
//! again. The manifest turns that discovery off, so a file of `tests/` runs
//! only once declared below; the `test_targets` guard keeps it so.

mod phash_cost;
mod phash_real_session;
mod phash_separation;
mod proto_pin;
mod sync_canonical;
mod sync_fixtures;
mod sync_history;
mod sync_merge;
mod sync_outbound;
mod sync_protocol;
mod sync_wire;
mod unkeyed_references;
