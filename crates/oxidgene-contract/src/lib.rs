//! The wire shapes of OxidGene's API operations, declared once.
//!
//! REST, the MCP tools, GraphQL and the UI's client exchange these types
//! rather than copies of their own (docs/api.md, Contract types): what a
//! write takes, the parameters and enums of a read, and the update
//! convention they share. The records and enums of the domain that a read
//! returns as they are stored stay in `oxidgene-core`.
//!
//! The crate depends on `oxidgene-core` alone, so it compiles to WASM for
//! the UI. Each surface's derives sit behind a feature: serde always,
//! `schemars::JsonSchema` behind `schema` (the MCP tools' input schemas),
//! the GraphQL derives behind `graphql` (the standalone server's schema).

pub mod geneanet;
pub mod notification;
pub mod patch;
pub mod place;
pub mod search;
pub mod sharing;
pub mod suggestion;
pub mod tag;
