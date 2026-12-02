//! Media, their vignettes and their links (docs/api.md, Media, Vignettes,
//! Media Links).

use chrono::NaiveDate;
use oxidgene_core::enums::{
    Calendar, DateQualifier, DocumentCategory, MediaFileKind, Privacy, SourceMediaType,
};
use oxidgene_core::id::Id;
use serde::{Deserialize, Serialize};

use crate::patch::Patch;

/// A page that names a file without holding its bytes — a URL an archive
/// serves, or a path a GEDCOM mentioned.
///
/// The metadata-only path of `POST /trees/{id}/media`; the bytes of a file
/// travel by the upload instead.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UploadMediaInput")
)]
pub struct NewPage {
    /// The document this becomes a page of.
    ///
    /// Required: bytes and URLs live on pages, and a page always belongs to a
    /// document. The document is created first, with `createMediaDocument`
    /// over GraphQL.
    pub document_id: Id,
    pub file_name: String,
    pub mime_type: String,
    /// The `http(s)` address the file lives at.
    pub file_path: String,
    /// Unknown until somebody fetches it, which is the point of not doing so.
    pub file_size: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// For a page held as an `http(s)` URL, the address of a small picture of
    /// it its server also serves, which gallery tiles draw instead of the full
    /// picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_url: Option<String>,
    /// The picture's pixel size, when the client already knows it — an
    /// archive's image service states it. Sent together or not at all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<i32>,
}

/// What a media update changes.
///
/// A media carries the same descriptive fields a fact does — a date with its
/// qualifier and calendar, a place, a description — because "a photograph
/// taken around 1890 at Nantes" is the same kind of statement as an event.
/// There is deliberately no source field: a media *is* a source document.
/// `date_sort` is absent on purpose: it is derived from `calendar` and
/// `date_value`, exactly as for an event.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdateMediaInput")
)]
pub struct MediaUpdate {
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub title: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub description: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub date_value: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub date_value2: Patch<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_qualifier: Option<DateQualifier>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar: Option<Calendar>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub place_id: Patch<Id>,
    /// Where the file is. For a remote media this is the URL, and editing it
    /// is how a broken link gets fixed. Refused for a media whose bytes we
    /// hold — there `file_path` is the GEDCOM value an export writes back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    /// Only meaningful alongside a `file_path` we cannot sniff. Left out, the
    /// type is guessed from the URL's extension.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// The picture's pixel size, sent together or not at all, and only for a
    /// page we do not hold: the client that displayed it is the only witness
    /// to its size. For our own bytes the size is decoded from them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<i32>,
    /// A remote page's thumbnail address, an `http(s)` URL; `null` clears
    /// it. Repointing the page at another address without sending one clears
    /// it too, since it pictured the old address.
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub thumbnail_url: Patch<String>,
    /// Whether this is shown when the tree is published.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub privacy: Option<Privacy>,
    /// What the medium physically is, in GEDCOM's own vocabulary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_media_type: Option<SourceMediaType>,
    /// What kind of record it is; clearing it is meaningful. Setting it
    /// without a `source_media_type` also sets the medium it implies, so a
    /// census return does not export as `OTHER`.
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub document_category: Patch<DocumentCategory>,
}

/// A region to cut out of a media file, and what it shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "CreateVignetteInput")
)]
pub struct NewVignette {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_id: Option<Id>,
}

/// A vignette move or re-attribution. The four rectangle fields travel
/// together — all of them or none — and `null` clears an attribution.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdateVignetteInput")
)]
pub struct VignetteUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<i32>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub person_id: Patch<Id>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub event_id: Patch<Id>,
}

/// A media link to create: the media, and what it is attached to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "CreateMediaLinkInput")
)]
pub struct NewMediaLink {
    pub media_id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family_id: Option<Id>,
    #[serde(default)]
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub sort_order: i32,
}

impl NewMediaLink {
    /// A link attaching `media_id` to one event, first in its order.
    #[must_use]
    pub fn to_event(media_id: Id, event_id: Id) -> Self {
        Self {
            media_id,
            person_id: None,
            event_id: Some(event_id),
            source_id: None,
            family_id: None,
            sort_order: 0,
        }
    }

    /// A link attaching `media_id` to one source, first in its order.
    #[must_use]
    pub fn to_source(media_id: Id, source_id: Id) -> Self {
        Self {
            media_id,
            person_id: None,
            event_id: None,
            source_id: Some(source_id),
            family_id: None,
            sort_order: 0,
        }
    }
}

/// The media list's filters as a client sends them: every field is optional
/// and the set ones combine with AND; blank text is no filter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "MediaListFilterInput")
)]
pub struct MediaListFilters {
    /// Tags by id: a document must carry all of them.
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub tags: Vec<Id>,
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
    pub added_from: Option<NaiveDate>,
    /// Latest day, inclusive and in UTC, the document was added.
    pub added_to: Option<NaiveDate>,
}

impl MediaListFilters {
    /// The filters as the query parameters of the REST list (`tag` repeats).
    #[must_use]
    pub fn query_pairs(&self) -> Vec<(&'static str, String)> {
        let mut pairs = Vec::new();
        let mut push = |key, value: Option<String>| {
            if let Some(value) = value {
                pairs.push((key, value));
            }
        };
        for tag in &self.tags {
            push("tag", Some(tag.to_string()));
        }
        push("kind", self.kind.map(|kind| kind.as_str().to_string()));
        push(
            "category",
            self.category.map(|category| category.as_str().to_string()),
        );
        push("name", self.name.clone());
        push("linked_name", self.linked_name.clone());
        push("event_from", self.event_from.map(|year| year.to_string()));
        push("event_to", self.event_to.map(|year| year.to_string()));
        push("added_from", self.added_from.map(|day| day.to_string()));
        push("added_to", self.added_to.map(|day| day.to_string()));
        pairs
    }
}
