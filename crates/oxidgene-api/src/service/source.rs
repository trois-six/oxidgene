//! Source writes: the same steps whether REST or GraphQL asked.
//!
//! A source is known by its title, so it may never be blank. Each write
//! records the change in the transaction that makes it.

use oxidgene_core::OxidGeneError;
use oxidgene_core::access::ViewerContext;
use oxidgene_core::collections::sorted_unique;
use oxidgene_core::history::AuditEntity;
use oxidgene_core::redaction::Redaction;
use oxidgene_core::types::{Citation, Source};
use oxidgene_db::repo::{
    CitationRepo, DictionaryRepo, EventRepo, SourceRepo, SourceRepositoryRepo,
};
use oxidgene_db::sea_orm::{ConnectionTrait, DatabaseConnection};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::profile::ProfileService;
use crate::service::history::Change;
use crate::service::scope::{TreeResource, begin_tree_write, commit_tx, require_tree_resource};
use oxidgene_contract::patch::double_option;

/// A source to create.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct NewSource {
    pub title: String,
    pub author: Option<String>,
    pub publisher: Option<String>,
    pub abbreviation: Option<String>,
    /// The organisation responsible for the source's data.
    #[serde(default)]
    pub agency: Option<String>,
}

/// The fields a source update changes: `None` keeps a field, and `Some(None)`
/// clears an optional one.
#[derive(Debug, Default, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct SourcePatch {
    pub title: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub author: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub publisher: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub abbreviation: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub agency: Option<Option<String>>,
}

/// Create a source in `tree_id`. A blank title is refused.
pub async fn create_source(
    viewer: &ViewerContext,
    db: &DatabaseConnection,
    tree_id: Uuid,
    new: NewSource,
) -> Result<Source, OxidGeneError> {
    require_title(&new.title)?;
    let id = Uuid::now_v7();
    let txn = begin_tree_write(db, tree_id).await?;
    let pending = Change::create(viewer, tree_id, AuditEntity::Source, id)
        .source(id)
        .prepare(&txn)
        .await?;
    let source = SourceRepo::create(
        &txn,
        id,
        tree_id,
        new.title,
        new.author,
        new.publisher,
        new.abbreviation,
        new.agency,
    )
    .await?;
    pending.record(&txn).await?;
    commit_tx(txn).await?;
    Ok(source)
}

/// Update source `id` of `tree_id`. A blank title is refused.
pub async fn update_source(
    viewer: &ViewerContext,
    db: &DatabaseConnection,
    tree_id: Uuid,
    id: Uuid,
    patch: SourcePatch,
) -> Result<Source, OxidGeneError> {
    if let Some(title) = &patch.title {
        require_title(title)?;
    }
    let txn = begin_tree_write(db, tree_id).await?;
    require_tree_resource(&txn, tree_id, TreeResource::Source, id).await?;
    let pending = Change::update(viewer, tree_id, AuditEntity::Source, id)
        .source(id)
        .prepare(&txn)
        .await?;
    let source = SourceRepo::update(
        &txn,
        id,
        patch.title,
        patch.author,
        patch.publisher,
        patch.abbreviation,
        patch.agency,
    )
    .await?;
    pending.record(&txn).await?;
    commit_tx(txn).await?;
    Ok(source)
}

/// Delete source `id` of `tree_id`, and every row that is its alone
/// (docs/data-model.md, Deletion); whether it was deleted.
///
/// The citations of it go with it: the history stores the prior state of
/// every record citing it — a person, an event's owner, a family's spouses —
/// and the persons citing it are rewritten, their citation count changing.
///
/// With `only_if_unused` the delete is a cleanup: a source still cited by a
/// citation, note, media link or repository link is kept, and `false` says so.
pub async fn delete_source(
    viewer: &ViewerContext,
    db: &DatabaseConnection,
    profiles: &ProfileService,
    tree_id: Uuid,
    id: Uuid,
    only_if_unused: bool,
) -> Result<bool, OxidGeneError> {
    let txn = begin_tree_write(db, tree_id).await?;
    require_tree_resource(&txn, tree_id, TreeResource::Source, id).await?;
    // Read while the citations still exist.
    let citations = CitationRepo::list_by_sources(&txn, &[id]).await?;
    let cited = sorted_unique(citations.iter().filter_map(|c| c.person_id));
    let change = Change::delete(viewer, tree_id, AuditEntity::Source, id).source(id);
    let pending = naming_citing_records(&txn, change, &citations)
        .await?
        .prepare(&txn)
        .await?;
    let deleted = if only_if_unused {
        SourceRepo::delete_if_unused(&txn, id).await?
    } else {
        SourceRepo::delete(&txn, id).await?;
        true
    };
    // A source kept as still used was not written: nothing to record.
    if deleted {
        profiles
            .invalidate_for_mutation(&txn, tree_id, &cited)
            .await?;
        pending.record(&txn).await?;
    }
    commit_tx(txn).await?;
    Ok(deleted)
}

/// `change`, versioning every record one of `citations` hangs off: a person,
/// an event's owner, a family's spouses.
async fn naming_citing_records(
    db: &impl ConnectionTrait,
    mut change: Change,
    citations: &[Citation],
) -> Result<Change, OxidGeneError> {
    change = change.persons(citations.iter().filter_map(|c| c.person_id));
    let events = sorted_unique(citations.iter().filter_map(|c| c.event_id));
    for event in EventRepo::get_many_untagged(db, &events).await? {
        change = change.persons(event.person_id);
        if let Some(family_id) = event.family_id {
            change = change.family(family_id);
        }
    }
    for family_id in sorted_unique(citations.iter().filter_map(|c| c.family_id)) {
        change = change.family(family_id);
    }
    Ok(change)
}

/// The sources of `tree_id` whose title starts with `prefix`, or, with
/// `exact`, whose title is `prefix` itself (ignoring case). Each comes with
/// its citation count and the names of the repositories holding it. An exact
/// lookup needs a prefix: a blank title is no source's title.
///
/// Only the sources `redaction`'s viewer sees are listed, each with the
/// citations they see (docs/privacy.md §3.2): a source only hidden records
/// cite is left out, and with it the repositories it alone names.
pub async fn dictionary_sources(
    db: &impl ConnectionTrait,
    redaction: &Redaction,
    tree_id: Uuid,
    prefix: &str,
    exact: bool,
) -> Result<Vec<SourceDictionaryEntry>, OxidGeneError> {
    if exact && prefix.trim().is_empty() {
        return Err(OxidGeneError::Validation(
            "an exact title needs a non-empty prefix".into(),
        ));
    }
    let entries =
        DictionaryRepo::sources_with_usage_for(db, tree_id, prefix, exact, redaction).await?;
    let ids: Vec<Uuid> = entries.iter().map(|(s, _)| s.id).collect();
    let mut names = SourceRepositoryRepo::repository_names(db, &ids).await?;
    Ok(entries
        .into_iter()
        .map(|(source, count)| SourceDictionaryEntry {
            repositories: names.remove(&source.id).unwrap_or_default(),
            source,
            count,
        })
        .collect())
}

/// A source paired with its citation count and the repositories holding it.
#[derive(Debug, Serialize)]
pub struct SourceDictionaryEntry {
    #[serde(flatten)]
    pub source: Source,
    pub count: i64,
    /// The names of the repositories holding the source, each once.
    pub repositories: Vec<String>,
}

fn require_title(title: &str) -> Result<(), OxidGeneError> {
    if title.trim().is_empty() {
        return Err(OxidGeneError::Validation(
            "title must not be empty".to_string(),
        ));
    }
    Ok(())
}
