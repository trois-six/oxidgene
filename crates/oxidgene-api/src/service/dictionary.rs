//! The Dictionary's reads, REST's, GraphQL's and MCP's alike, as the
//! viewer sees the tree (docs/privacy.md §7): values and counts from the
//! records the viewer's [`Redaction`] shows, usage lists without the persons
//! it hides.
//!
//! The owner's redaction is unrestricted: each read is then the repository's
//! own, with no statement more. A restricted viewer's reads go through the
//! repository's `*_for` twins.

use oxidgene_contract::dictionary::{
    DictionaryEntry, PersonUsageEntry, PlaceDictionaryEntry, SourceDictionaryDrill,
    SourceDictionaryGroup,
};
use oxidgene_core::OxidGeneError;
use oxidgene_core::redaction::Redaction;
use oxidgene_db::repo::DictionaryRepo;
use sea_orm::DatabaseConnection;
use uuid::Uuid;

use crate::service::scope::{TreeResource, require_tree_resource};

/// The family names the viewer sees, with their bearers.
pub async fn family_names(
    db: &DatabaseConnection,
    redaction: &Redaction,
    tree_id: Uuid,
) -> Result<Vec<DictionaryEntry>, OxidGeneError> {
    DictionaryRepo::family_names_for(db, tree_id, redaction).await
}

/// The occupations the viewer sees, with their holders.
pub async fn occupations(
    db: &DatabaseConnection,
    redaction: &Redaction,
    tree_id: Uuid,
) -> Result<Vec<DictionaryEntry>, OxidGeneError> {
    DictionaryRepo::occupations_for(db, tree_id, redaction).await
}

/// The places the viewer sees, with their visible uses.
pub async fn places(
    db: &DatabaseConnection,
    redaction: &Redaction,
    tree_id: Uuid,
) -> Result<Vec<PlaceDictionaryEntry>, OxidGeneError> {
    Ok(
        DictionaryRepo::places_with_usage_for(db, tree_id, redaction)
            .await?
            .into_iter()
            .map(|(place, count)| PlaceDictionaryEntry { place, count })
            .collect(),
    )
}

/// The persons the viewer sees among those `ids` lists, resolved into the
/// usage panel's entries.
async fn usage_entries(
    db: &DatabaseConnection,
    redaction: &Redaction,
    ids: Vec<Uuid>,
) -> Result<Vec<PersonUsageEntry>, OxidGeneError> {
    let ids: Vec<Uuid> = ids.into_iter().filter(|id| redaction.shows(*id)).collect();
    DictionaryRepo::resolve_person_usage_entries(db, &ids).await
}

/// The bearers of family name `value` the viewer sees.
pub async fn family_name_usage(
    db: &DatabaseConnection,
    redaction: &Redaction,
    tree_id: Uuid,
    value: &str,
) -> Result<Vec<PersonUsageEntry>, OxidGeneError> {
    let ids = DictionaryRepo::family_name_usage_person_ids(db, tree_id, value).await?;
    usage_entries(db, redaction, ids).await
}

/// The holders of occupation `value` the viewer sees.
pub async fn occupation_usage(
    db: &DatabaseConnection,
    redaction: &Redaction,
    tree_id: Uuid,
    value: &str,
) -> Result<Vec<PersonUsageEntry>, OxidGeneError> {
    let ids = DictionaryRepo::occupation_usage_person_ids(db, tree_id, value).await?;
    usage_entries(db, redaction, ids).await
}

/// The persons source `source_id` of `tree_id` documents, through the
/// citations the viewer sees.
pub async fn source_usage(
    db: &DatabaseConnection,
    redaction: &Redaction,
    tree_id: Uuid,
    source_id: Uuid,
) -> Result<Vec<PersonUsageEntry>, OxidGeneError> {
    require_tree_resource(db, tree_id, TreeResource::Source, source_id).await?;
    let ids =
        DictionaryRepo::source_usage_person_ids_for(db, tree_id, source_id, redaction).await?;
    usage_entries(db, redaction, ids).await
}

/// The persons place `place_id` of `tree_id` concerns, through the events
/// and media the viewer sees.
pub async fn place_usage(
    db: &DatabaseConnection,
    redaction: &Redaction,
    tree_id: Uuid,
    place_id: Uuid,
) -> Result<Vec<PersonUsageEntry>, OxidGeneError> {
    require_tree_resource(db, tree_id, TreeResource::Place, place_id).await?;
    let ids = DictionaryRepo::place_usage_person_ids_for(db, tree_id, place_id, redaction).await?;
    usage_entries(db, redaction, ids).await
}

/// The Sources tab's drill-down from `prefix` over the sources the viewer
/// sees: the resolved prefix, the sources under it, and the next branch
/// choices, or the final list once they are few enough.
pub async fn source_drill(
    db: &DatabaseConnection,
    redaction: &Redaction,
    tree_id: Uuid,
    prefix: &str,
) -> Result<SourceDictionaryDrill, OxidGeneError> {
    let (prefix, total, groups) = DictionaryRepo::resolve_source_drill_down_for(
        db,
        tree_id,
        prefix,
        oxidgene_db::repo::SOURCE_DRILL_THRESHOLD,
        redaction,
    )
    .await?;
    let sources = if groups.is_empty() {
        Some(
            crate::service::source::dictionary_sources(db, redaction, tree_id, &prefix, false)
                .await?,
        )
    } else {
        None
    };
    Ok(SourceDictionaryDrill {
        prefix,
        total,
        groups: groups
            .into_iter()
            .map(|(label, count)| SourceDictionaryGroup { label, count })
            .collect(),
        sources,
    })
}
