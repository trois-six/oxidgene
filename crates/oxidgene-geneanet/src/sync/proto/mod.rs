//! The protobuf messages of Geneanet's online editing that the
//! synchronisation reads (docs/geneanet-sync.md §3).
//!
//! The contract is the `.proto` files of the GeneWeb plugin's `gnt` branch
//! (<https://github.com/geneanet/geneweb-plugin-api/tree/gnt>), pinned at
//! commit `8d59ec03` (2026-11-19). Its repository declares no licence, so
//! they are neither copied nor compiled: the messages are declared here with
//! `prost`'s derive macros, one module per file. The default tests prove the
//! declared field numbers and wire types with hand-written expectations
//! (`sync_wire`); the opt-in `proto_pin` (`just geneanet-proto-pin`) checks
//! every declared field and enum value against a clone's `.proto` files.
//! The write messages of phase 3 (`ModificationStatus` and the requests that
//! change the base) are not declared yet.

pub mod read;
pub mod write;

/// The trait every message implements, so that a caller decoding or
/// encoding one through [`super::request`] names it without depending on
/// `prost` itself.
pub use prost::Message;
