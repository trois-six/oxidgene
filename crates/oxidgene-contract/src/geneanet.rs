//! The Geneanet import (docs/api.md, Geneanet import).

use serde::{Deserialize, Serialize};

/// Which bytes an import is asked to keep for each medium.
///
/// The two are not variations on one pipeline; they need different things from
/// the user. Originals need the data archives — a separate Geneanet request,
/// an email, and several gigabytes of ZIP — and reach for the network only for
/// what those archives cannot account for. Renditions need nothing but the
/// login: every page is taken from Geneanet's own largest per-page variant.
///
/// `normal` is provenance-unknown (see
/// `docs/geneanet-media-import.md` §4): sometimes the uploaded
/// bytes, more often a re-encoding, and always a JPEG where the deposit was a
/// PDF. That is the trade this makes, and it is the default because it is the
/// only path a user with no data archive can take at all.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlGeneanetMediaFidelity")
)]
#[serde(rename_all = "snake_case")]
pub enum MediaFidelity {
    /// Geneanet's `normal` rendition of every page. No archives, no byte-length
    /// match, no perceptual match — one fetch per view and nothing to reconcile.
    #[default]
    Renditions,
    /// The uploaded files: from the data archives wherever a byte length or a
    /// content match lands, downloaded from the deposit otherwise.
    Originals,
}

impl MediaFidelity {
    /// Whether the archives take part in this import at all.
    ///
    /// Also what says whether they are worth staging: a caller that sends
    /// archive paths with `Renditions` would otherwise have gigabytes copied
    /// into job storage for a run that never opens them.
    #[must_use]
    pub const fn uses_archives(self) -> bool {
        matches!(self, Self::Originals)
    }
}

/// What a `.gw` file turned out to hold. The `.gw` step of the wizard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetInspection")
)]
pub struct GwInspection {
    pub person_count: usize,
    pub family_count: usize,
    /// Blocks the lenient reader skipped. Reported, not fatal: a real export
    /// routinely carries a handful and losing them loses those blocks only.
    pub skipped_blocks: usize,
}

/// What one data archive turned out to hold. The archives step of the wizard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IndexedArchive {
    pub path: String,
    pub file_name: String,
    pub file_count: usize,
    pub image_count: usize,
    /// Set when this archive could not be read. The others still stand — one
    /// corrupt ZIP is not a reason to discard the four that opened.
    pub error: Option<String>,
}

/// Everything the preview step shows, computed with no further network access.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetPreview")
)]
pub struct GeneanetPreview {
    pub person_count: usize,
    /// Distinct views the account holds.
    pub photo_count: usize,
    pub persons_with_photo: usize,
    /// One per person a photo lands on, so a group photo counts several times.
    pub attachment_count: usize,
    /// Photos found in the archives by exact byte length. Nothing is fetched
    /// for these at all.
    pub in_archives: usize,
    /// Document pages recognised in the archives *by content*.
    ///
    /// A page has no byte length to match on — its deposit downloads as a ZIP
    /// that Geneanet streams without a `Content-Length`, and there is no
    /// per-page original URL — so a small rendition of each is fetched, hashed
    /// and matched against the archives. The page that gets stored is the
    /// archive's original wherever that match lands, which on the reference
    /// archive is 97 % of them. Counting these as downloads would call the
    /// mechanism that *avoids* downloading a download.
    pub to_match: usize,
    /// Media with no archive candidate at all, which really are downloaded.
    pub to_download: usize,
    /// Views showing several people.
    pub group_photos: usize,
    /// Views in deposits nobody attached to anyone; skipped, not imported.
    ///
    /// Counted per *deposit*, not per view: a page of a document whose cover
    /// is linked is imported with it, so it is not skipped and must not be
    /// reported as though it were.
    pub unlinked_views: usize,
    /// Multi-page deposits that will be imported as documents.
    pub documents: usize,
    /// Pages those documents hold, every one of which is imported.
    pub document_pages: usize,
    /// References Geneanet recorded no tree person for at all — named on the
    /// medium, never linked to somebody in the GeneWeb tree.
    pub unlinked_names: usize,
    /// References carrying a key that matches nobody in the `.gw`. Different
    /// thing entirely: Geneanet *did* link these to a person, and the export
    /// does not have them — usually a partial export, or one taken before they
    /// were added.
    pub outside_tree: usize,
    /// Keys matching more than one person, so attaching would be a coin toss.
    pub ambiguous: usize,
    pub unlinked_names_sample: Vec<String>,
    pub outside_tree_names: Vec<String>,
    pub ambiguous_names: Vec<String>,
    /// `true` when the `.gw` and the account look like different trees.
    pub mismatch: bool,
}

/// One medium the server cannot produce on its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetNeededMedia")
)]
pub struct NeededMedia {
    pub deposit_id: i64,
    pub view_id: i64,
    pub page: Option<i64>,
    /// Where the login window should fetch it from.
    pub url: String,
    /// `true` when this is the deposit's original rather than a rendition —
    /// exact bytes, but only available for a single-page deposit.
    pub original: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchiveIndex {
    pub archives: Vec<IndexedArchive>,
    pub file_count: usize,
}

/// What a saved session held.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneanetSession {
    pub collection: String,
    pub deposit_sizes: std::collections::HashMap<i64, u64>,
    pub account: Option<String>,
    pub photo_count: usize,
    /// Media the file carried. Empty means the wizard still has to gather them.
    pub media: std::collections::HashMap<String, String>,
}

/// What a saved session holds, read without keeping its media.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GeneanetSessionContentsFields")
)]
pub struct GeneanetSessionContents {
    pub collection: String,
    #[cfg_attr(feature = "graphql", graphql(skip))]
    pub deposit_sizes: std::collections::HashMap<i64, u64>,
    pub account: Option<String>,
    pub photo_count: usize,
    /// The addresses of the media the file carries, sorted. Empty means it
    /// holds the collection alone.
    pub media_urls: Vec<String>,
}

/// What the login window has to fetch before an import can run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneanetPlan {
    pub needed: Vec<NeededMedia>,
}
