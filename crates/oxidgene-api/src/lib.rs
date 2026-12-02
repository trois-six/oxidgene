//! OxidGene's transport layer: the REST, GraphQL and MCP surfaces over the
//! application layer of `oxidgene-service`.
//!
//! This crate provides:
//! - REST handlers for all CRUD endpoints under `/api/v1`
//! - GraphQL schema and resolvers at `/graphql`
//! - the MCP server of the desktop
//! - A router builder to wire up all routes, with the HTTP middleware:
//!   access token, authentication, time limits, memory release
//!
//! Each handler, resolver and tool adapts its request to the same call of
//! `oxidgene-service`, which is what keeps the surfaces symmetric.

pub mod access;
#[cfg(feature = "auth")]
pub mod auth;
#[cfg(feature = "graphql")]
pub mod graphql;
pub mod limits;
#[cfg(feature = "mcp")]
pub mod mcp;
pub mod memory;
pub mod request_context;
pub mod rest;
pub mod router;
pub mod startup;

#[cfg(feature = "graphql")]
pub use graphql::{OxidGeneSchema, build_schema};
pub use oxidgene_service::AppState;
pub use router::build_router;
