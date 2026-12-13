//! The state of the background jobs: imports and exports (docs/api.md, Jobs).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::export::DestinationReport;
use crate::import::{GeneanetImportSummary, ImportSummary};

/// Where an export job stands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlExportJobStatus")
)]
pub struct ExportJobStatus {
    pub phase: String,
    /// Identifies this state: pass it as `since` to wait for the next one.
    pub version: String,
    pub done: i64,
    pub total: i64,
    /// Where to download the archive, once it is complete and until
    /// `expires_at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_url: Option<String>,
    /// When the archive stops being downloadable: a fixed time
    /// after the export completed, whatever the downloads meanwhile. Set
    /// exactly when `download_url` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<DateTime<Utc>>,
    /// The archive's size in bytes, once the export has completed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// What writing a `.ged` for its destination lost, once it is written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<DestinationReport>,
    /// A stable error code, once the job has failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Where an import job stands, with its receipt once it has completed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlImportJobStatus")
)]
pub struct ImportJobStatus {
    pub phase: String,
    /// Identifies this state: pass it as `since` to wait for the next one.
    pub version: String,
    pub done: i64,
    pub total: i64,
    /// The receipt of a completed file import.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<ImportSummary>,
    /// The receipt of a completed Geneanet import.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geneanet_result: Option<GeneanetImportSummary>,
    /// A stable error code, once the job has failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// A completed export of a tree whose archive can still be downloaded.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlDownloadableExport")
)]
pub struct DownloadableExport {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "job_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub job_id: Uuid,
    /// The file's format: `gedcom` (a `.ged`), `gedzip` or `geneweb` (a
    /// `.gw`).
    pub format: String,
    /// Where to download the archive, until `expires_at`.
    pub download_url: String,
    /// When the archive stops being downloadable: a fixed time
    /// after the export completed.
    pub expires_at: DateTime<Utc>,
    /// The archive's size in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<i64>,
    pub include_notes_and_sources: bool,
    pub include_media: bool,
}

/// Operation identifier returned once the upload has reached durable storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlBackgroundJobStarted")
)]
pub struct JobStarted {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "job_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub job_id: Uuid,
}
