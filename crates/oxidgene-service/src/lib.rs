//! OxidGene's application layer: the business workflows every surface
//! calls.
//!
//! This crate provides:
//! - the services of `service/`, each a function or a type a REST handler,
//!   a GraphQL resolver and an MCP tool call alike;
//! - the durable read models of `profile/` and the in-process tree cache;
//! - authorization, redaction, accounts, sessions and mail;
//! - media storage and ingestion, the reference data, and the process's
//!   start: database, background worker, snapshots, memory.
//!
//! It knows nothing of HTTP, Axum, tower, GraphQL or MCP: those are
//! `oxidgene-api`'s, which adapts each request to a call of this crate. A
//! guard keeps their crates out of this one's dependency graph
//! (`crates/oxidgene-guards/tests/layering.rs`).

pub mod app_dirs;
#[cfg(feature = "auth")]
pub mod auth;
pub mod authz;
pub mod backup;
pub mod embedded;
pub mod error_contract;
pub mod limits;
#[cfg(feature = "auth")]
pub mod mail;
pub mod media;
pub mod memory;
pub mod profile;
pub mod reference;
pub mod service;
pub mod startup;
pub mod state;
pub mod tree_cache;
pub mod workdir;

pub use state::AppState;
