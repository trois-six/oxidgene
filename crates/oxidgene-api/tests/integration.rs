//! The integration tests of `oxidgene-api`: REST and GraphQL scenarios
//! against an in-memory SQLite database, the MCP server, the services, the
//! statement counts and the API guards.
//!
//! One binary for the crate: Cargo builds every `tests/*.rs` file it finds
//! as an executable of its own, each linking the crate and its dependencies
//! again. The manifest turns that discovery off, so a file of `tests/` runs
//! only once declared below; the `test_targets` guard keeps it so.

mod access_test;
#[cfg(feature = "auth")]
mod account_test;
mod algorithm_scaling_test;
mod archive_target_test;
#[cfg(feature = "auth")]
mod auth_test;
#[cfg(all(feature = "auth", feature = "graphql"))]
mod authorization_test;
mod common;
mod consistency_test;
mod database_health_test;
mod deletion_test;
#[cfg(feature = "graphql")]
mod dictionary_bulk_test;
mod dictionary_exact_title_test;
#[cfg(feature = "graphql")]
mod entry_lookup_test;
#[cfg(feature = "auth")]
mod exclusion_test;
mod export_memory_test;
mod export_privacy_test;
mod export_scope_test;
mod export_stream_test;
#[cfg(feature = "graphql")]
mod family_name_descent_test;
#[cfg(feature = "graphql")]
mod family_name_test;
mod gedcom_place_test;
mod gedcom_tag_test;
mod geneanet_identity_test;
mod geneanet_session_test;
mod geneanet_sync_test;
#[cfg(feature = "graphql")]
mod graphql_test;
mod guards;
#[cfg(feature = "auth")]
mod hidden_bounds_test;
mod history_test;
mod import_memory_test;
mod integrity_test;
mod kinship_test;
mod large_tree_test;
#[cfg(feature = "auth")]
mod leak_test;
mod mcp_test;
mod media_test;
mod media_validation_test;
#[cfg(all(feature = "auth", feature = "graphql"))]
mod notification_test;
mod page_bundles_test;
mod paged_tree_read_test;
#[cfg(feature = "auth")]
mod placeholder_test;
mod populated_migration_test;
mod portrait_crop_test;
mod profile_service_test;
mod query_scaling_test;
mod real_import_test;
#[cfg(all(feature = "auth", feature = "graphql"))]
mod record_redaction_test;
#[cfg(all(feature = "auth", feature = "graphql"))]
mod redacted_reads_test;
#[cfg(all(feature = "auth", feature = "graphql"))]
mod redaction_cache_test;
mod rest_test;
#[cfg(all(feature = "auth", feature = "graphql"))]
mod sharing_test;
mod tag_bulk_test;
mod tag_carrier_scaling_test;
mod tag_reads_test;
mod tag_record_reads_test;
mod tag_record_scaling_test;
mod tag_scope_test;
mod tag_test;
mod trace_continuity_test;
mod tree_cache_test;
#[cfg(feature = "auth")]
mod visibility_test;
mod write_lock_test;
