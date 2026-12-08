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

pub mod account;
pub mod ancestry;
pub mod anomalies;
pub mod basemap;
pub mod citation;
pub mod dictionary;
pub mod duplicates;
pub mod event;
pub mod exclusion;
pub mod export;
pub mod family;
pub mod gallery;
pub mod geneanet;
pub mod geneanet_sync;
pub mod import;
pub mod job;
pub mod media;
pub mod member;
pub mod note;
pub mod notification;
pub mod patch;
pub mod pedigree;
pub mod person;
pub mod place;
pub mod reference;
pub mod repository;
pub mod search;
pub mod sharing;
pub mod source;
pub mod statistics;
pub mod suggestion;
pub mod tag;
pub mod tree;

#[cfg(test)]
mod tests {
    use serde::Serialize;

    /// An empty patch changes nothing, so the client sends no field: a field
    /// sent as `null` would clear it.
    fn sends_nothing(patch: impl Serialize) {
        assert_eq!(serde_json::to_string(&patch).unwrap(), "{}");
    }

    #[test]
    fn an_empty_patch_serializes_to_an_empty_object() {
        sends_nothing(crate::person::PersonPatch::default());
        sends_nothing(crate::person::PersonNamePatch::default());
        sends_nothing(crate::family::FamilyPatch::default());
        sends_nothing(crate::event::EventPatch::default());
        sends_nothing(crate::place::PlacePatch::default());
        sends_nothing(crate::source::SourcePatch::default());
        sends_nothing(crate::repository::RepositoryPatch::default());
        sends_nothing(crate::repository::SourceRepositoryPatch::default());
        sends_nothing(crate::citation::CitationPatch::default());
        sends_nothing(crate::note::NotePatch::default());
        sends_nothing(crate::tree::TreePatch::default());
        sends_nothing(crate::media::MediaUpdate::default());
        sends_nothing(crate::media::VignetteUpdate::default());
    }
}
