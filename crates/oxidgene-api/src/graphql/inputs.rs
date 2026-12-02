//! GraphQL input objects that exist on GraphQL alone: a file's bytes sent as
//! base64, and the filters of a query. Every input that has a REST body is the
//! contract's type, derived as an input object (docs/api.md, Contract types).

use async_graphql::{Error, ID, InputObject, Result};
use oxidgene_contract::geneanet::MediaFidelity;
use oxidgene_core::OxidGeneError;
use oxidgene_core::enums::{DocumentCategory, MediaFileKind};
use std::collections::HashMap;

use super::scope::{uuid, uuids};

// ── Person merge input ───────────────────────────────────────────────

/// What the comparison of a merge chose (`docs/api.md`, merge). Every field
/// defaults to "as the kept person has it, everything else moves".
#[derive(Debug, Default, InputObject)]
pub struct MergeChoicesInput {
    /// Own events of either person left out of the merged record.
    #[graphql(default)]
    pub left_out_events: Vec<ID>,
    /// The duplicate's direct media links not taken.
    #[graphql(default)]
    pub left_out_media_links: Vec<ID>,
    #[graphql(default)]
    pub surname_from_duplicate: bool,
    #[graphql(default)]
    pub given_names_from_duplicate: bool,
    #[graphql(default)]
    pub sex_from_duplicate: bool,
}

impl MergeChoicesInput {
    pub fn into_choices(self) -> Result<crate::service::duplicates::MergeChoices> {
        Ok(crate::service::duplicates::MergeChoices {
            left_out_events: uuids(&self.left_out_events)?,
            left_out_media_links: uuids(&self.left_out_media_links)?,
            surname_from_duplicate: self.surname_from_duplicate,
            given_names_from_duplicate: self.given_names_from_duplicate,
            sex_from_duplicate: self.sex_from_duplicate,
        })
    }
}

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

// ── Import Inputs ────────────────────────────────────────────────────

/// Input for the dictionary's bulk surname-particle edit.
///
/// `value` is a surname as listed by the dictionary, particle included;
/// `particle` is the new cut to apply to every occurrence of it, empty meaning
/// "this name has no particle". The particle must already be at the head of
/// `value` — this edit moves a boundary, it never adds a word.
#[derive(Debug, InputObject)]
pub struct SetFamilyNameParticleInput {
    pub value: String,
    pub particle: String,
}

impl From<SetFamilyNameParticleInput> for crate::service::family_names::ParticleChange {
    fn from(input: SetFamilyNameParticleInput) -> Self {
        Self {
            value: input.value,
            particle: input.particle,
        }
    }
}

/// Input for the dictionary's family-name rename.
///
/// Every person whose primary name carries surname `value` (as listed, matched
/// exactly) gets `new_value`, stored as sent. `particle` chooses where
/// `new_value` splits and must be at its head; absent, the split `new_value`
/// already has in the tree is kept, or detected when it is new.
#[derive(Debug, InputObject)]
pub struct RenameFamilyNameInput {
    pub value: String,
    pub new_value: String,
    pub particle: Option<String>,
}

impl From<RenameFamilyNameInput> for crate::service::family_names::FamilyNameChange {
    fn from(input: RenameFamilyNameInput) -> Self {
        Self {
            value: input.value,
            new_value: input.new_value,
            particle: input.particle,
        }
    }
}

/// Input for the dictionary's occupation rename: every occupation event
/// labelled `value` (as listed, trimmed) gets `new_value`, trimmed.
#[derive(Debug, InputObject)]
pub struct RenameOccupationInput {
    pub value: String,
    pub new_value: String,
}

impl From<RenameOccupationInput> for crate::service::occupations::OccupationChange {
    fn from(input: RenameOccupationInput) -> Self {
        Self {
            value: input.value,
            new_value: input.new_value,
        }
    }
}

// ── Media library ────────────────────────────────────────────────────

/// Filters of `mediaList`. Every field is optional and the set ones combine
/// with AND; blank text is no filter.
#[derive(Debug, Default, InputObject)]
pub struct MediaListFilterInput {
    /// Tags by id: a document must carry all of them.
    #[graphql(default)]
    pub tags: Vec<ID>,
    /// Documents with at least one page of this file kind.
    pub kind: Option<MediaFileKind>,
    pub category: Option<DocumentCategory>,
    /// Substring of the title or a file name, case- and accent-insensitive.
    pub name: Option<String>,
    /// Substring of a connected person's name, case- and accent-insensitive.
    pub linked_name: Option<String>,
    /// Earliest year, inclusive, of a linked event.
    pub event_from: Option<i32>,
    /// Latest year, inclusive, of a linked event.
    pub event_to: Option<i32>,
    /// Earliest day, inclusive and in UTC, the document was added.
    pub added_from: Option<chrono::NaiveDate>,
    /// Latest day, inclusive and in UTC, the document was added.
    pub added_to: Option<chrono::NaiveDate>,
}

impl TryFrom<MediaListFilterInput> for crate::service::media_library::MediaListFilters {
    type Error = Error;

    fn try_from(input: MediaListFilterInput) -> Result<Self> {
        Ok(Self {
            tags: input.tags.iter().map(uuid).collect::<Result<Vec<_>>>()?,
            kind: input.kind,
            category: input.category,
            name: input.name,
            linked_name: input.linked_name,
            event_from: input.event_from,
            event_to: input.event_to,
            added_from: input.added_from,
            added_to: input.added_to,
        })
    }
}
