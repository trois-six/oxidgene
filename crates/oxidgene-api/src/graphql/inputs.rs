//! GraphQL input objects that exist on GraphQL alone: a file's bytes sent as
//! base64, and a map REST sends as an object. Every input that has a REST body is the
//! contract's type, derived as an input object (docs/api.md, Contract types).

use async_graphql::{Error, InputObject, Result};
use oxidgene_contract::geneanet::MediaFidelity;
use oxidgene_core::OxidGeneError;
use std::collections::HashMap;

// ── Geneanet import wizard inputs ───────────────────────────────────

/// One deposit's byte size, collected by the desktop login window.
#[derive(Debug, InputObject)]
pub struct GeneanetDepositSizeInput {
    pub deposit_id: i64,
    pub size: i64,
}

/// Shared inputs for Geneanet preview and fetch planning.
#[derive(Debug, InputObject)]
pub struct GeneanetPreviewInput {
    pub gw_base64: String,
    pub file_name: String,
    pub collection: String,
    #[graphql(default)]
    pub deposit_sizes: Vec<GeneanetDepositSizeInput>,
    /// Which bytes to keep per medium. `RENDITIONS`, the default, ignores
    /// `depositSizes`.
    #[graphql(default)]
    pub media_fidelity: MediaFidelity,
}

/// A `.gw` and a saved session to import together, as the multipart parts
/// of `POST /trees/{treeId}/geneanet/session-import`.
#[derive(Debug, InputObject)]
pub struct GeneanetSessionImportInput {
    pub gw_base64: String,
    pub file_name: String,
    /// The saved session: a ZIP with its media, or a bare JSON collection.
    pub session_base64: String,
    #[graphql(default)]
    pub media_fidelity: MediaFidelity,
}

pub(crate) fn geneanet_deposit_sizes(
    entries: &[GeneanetDepositSizeInput],
) -> Result<HashMap<i64, u64>> {
    entries
        .iter()
        .map(|entry| {
            u64::try_from(entry.size)
                .map(|size| (entry.deposit_id, size))
                .map_err(|_| {
                    Error::from(OxidGeneError::Validation(
                        "Geneanet deposit sizes cannot be negative".into(),
                    ))
                })
        })
        .collect()
}

// ── Person Inputs ────────────────────────────────────────────────────

// ── PersonName Inputs ────────────────────────────────────────────────

// ── Family Inputs ────────────────────────────────────────────────────

// Family has no extra fields beyond tree_id, so create doesn't need an input.

// ── FamilySpouse / FamilyChild Inputs ────────────────────────────────

// ── Event Inputs ─────────────────────────────────────────────────────

// ── Place Inputs ─────────────────────────────────────────────────────

// ── Source Inputs ────────────────────────────────────────────────────

// ── Repository Inputs ────────────────────────────────────────────────

// ── Citation Inputs ──────────────────────────────────────────────────

// ── Media Inputs ─────────────────────────────────────────────────────

/// Input for uploading a file's actual bytes.
///
/// The content travels base64-encoded in the request body, the same choice the
/// GEDCOM and GeneWeb import mutations make: adding the `Upload` scalar would
/// mean multipart GraphQL requests, a transport every client would then have
/// to special-case for one field. REST's `POST .../media/upload` is the
/// efficient path and is what the UI uses; this exists so no operation is
/// reachable from only one of the two APIs.
///
/// Base64 inflates the payload by a third, so the effective size ceiling here
/// is correspondingly lower than REST's.
#[derive(Debug, InputObject)]
pub struct UploadMediaFileInput {
    /// The document the file becomes a page of. Ignored when `mediaId` names
    /// an existing page to fill in.
    pub document_id: Option<String>,
    pub file_name: String,
    /// Base64-encoded file content.
    pub content_base64: String,
    pub title: Option<String>,
    pub description: Option<String>,
    /// Attach the bytes to an existing page instead of creating one.
    pub media_id: Option<String>,
}
