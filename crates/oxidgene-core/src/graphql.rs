//! What the GraphQL derives of the records use to show a field as the schema
//! types it (docs/api.md, Contract types): a record keeps its `Uuid` and
//! its `NaiveDate`, and the derive shows them as `ID` and as text through a
//! `derived` field calling one of these.

use chrono::NaiveDate;
use uuid::Uuid;

use crate::id::Id;

/// An optional UUID as the `ID` scalar.
#[must_use]
pub fn option_id(id: Option<Uuid>) -> Option<Id> {
    id.map(Id)
}

/// UUIDs as `ID` scalars.
#[must_use]
pub fn ids(ids: Vec<Uuid>) -> Vec<Id> {
    ids.into_iter().map(Id).collect()
}

/// An optional date as its ISO 8601 text.
#[must_use]
pub fn date_text(date: Option<NaiveDate>) -> Option<String> {
    date.map(|date| date.to_string())
}

/// A record's state as GraphQL shows it: an object with one field per kind
/// of record, the one `recordType` names set, where REST tags the
/// [`RecordSnapshot`](crate::history::RecordSnapshot) union inline.
#[derive(Debug, Clone, async_graphql::SimpleObject)]
#[graphql(name = "GqlRecordSnapshot")]
pub struct RecordSnapshotView {
    pub record_type: crate::history::RecordType,
    pub person: Option<crate::history::PersonSnapshot>,
    pub place: Option<crate::history::PlaceSnapshot>,
    pub source: Option<crate::history::SourceSnapshot>,
    pub repository: Option<crate::history::RepositorySnapshot>,
    pub tree: Option<crate::history::TreeSnapshot>,
}

/// A version's snapshot as GraphQL shows it.
#[must_use]
pub fn record_snapshot(
    snapshot: Option<crate::history::RecordSnapshot>,
) -> Option<RecordSnapshotView> {
    use crate::history::RecordSnapshot;
    let snapshot = snapshot?;
    let mut view = RecordSnapshotView {
        record_type: snapshot.record_type(),
        person: None,
        place: None,
        source: None,
        repository: None,
        tree: None,
    };
    match snapshot {
        RecordSnapshot::Person(person) => view.person = Some(person),
        RecordSnapshot::Place(place) => view.place = Some(place),
        RecordSnapshot::Source(source) => view.source = Some(source),
        RecordSnapshot::Repository(repository) => view.repository = Some(repository),
        RecordSnapshot::Tree(tree) => view.tree = Some(tree),
    }
    Some(view)
}

/// An optional SOSA number as its decimal text: a number of 64 bits does
/// not fit GraphQL's `Int`.
#[must_use]
pub fn number_text(number: Option<u64>) -> Option<String> {
    number.map(|number| number.to_string())
}

/// Which resource a picture comes from. Never the picture itself — the bytes
/// travel over their own request, so a payload listing a hundred images stays
/// small and each one is cached, decoded and lazily loaded by the engine that
/// draws it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, async_graphql::Enum)]
#[graphql(name = "GqlImageSourceKind")]
pub enum ImageSourceKind {
    /// An address outside our control, which the client fetches directly.
    Remote,
    /// The thumbnail this backend generated for a media it holds.
    Thumbnail,
    /// The region this backend cuts out of a media it holds.
    Crop,
    /// The card rendition of a media it holds: the thumbnail at the size of a
    /// portrait on a card.
    Card,
    /// The region it cuts, at the size of a portrait on a card.
    CardCrop,
}

/// Where a picture lives.
///
/// Exactly one of the three payload fields is set, matching `kind`: `url`
/// for `REMOTE`, `mediaId` for `THUMBNAIL` and `CARD`, `vignetteId` for
/// `CROP` and `CARD_CROP`. A held picture names its resource and its
/// `version` rather than a URL: the client builds the address, `?v=` the
/// version, which changes with the picture.
#[derive(Debug, Clone, async_graphql::SimpleObject)]
#[graphql(name = "GqlImageSource")]
pub struct ImageSourceView {
    pub kind: ImageSourceKind,
    /// Set when `kind` is `REMOTE`.
    pub url: Option<String>,
    /// Set when `kind` is `THUMBNAIL` or `CARD`.
    pub media_id: Option<Id>,
    /// Set when `kind` is `CROP` or `CARD_CROP`.
    pub vignette_id: Option<Id>,
    /// The held picture's version, the same at both sizes; unset for
    /// `REMOTE`.
    pub version: Option<String>,
}

/// A picture's source as GraphQL shows it.
#[must_use]
pub fn image_source(source: crate::types::ImageSource) -> ImageSourceView {
    use crate::types::ImageSource;
    let held = |kind, media_id: Option<uuid::Uuid>, vignette_id: Option<uuid::Uuid>, version| {
        ImageSourceView {
            kind,
            url: None,
            media_id: media_id.map(Id),
            vignette_id: vignette_id.map(Id),
            version: Some(version),
        }
    };
    match source {
        ImageSource::Remote { url } => ImageSourceView {
            kind: ImageSourceKind::Remote,
            url: Some(url),
            media_id: None,
            vignette_id: None,
            version: None,
        },
        ImageSource::Thumbnail { media_id, version } => {
            held(ImageSourceKind::Thumbnail, Some(media_id), None, version)
        }
        ImageSource::Crop {
            vignette_id,
            version,
        } => held(ImageSourceKind::Crop, None, Some(vignette_id), version),
        ImageSource::Card { media_id, version } => {
            held(ImageSourceKind::Card, Some(media_id), None, version)
        }
        ImageSource::CardCrop {
            vignette_id,
            version,
        } => held(ImageSourceKind::CardCrop, None, Some(vignette_id), version),
    }
}

/// An optional picture's source as GraphQL shows it.
#[must_use]
pub fn option_image_source(source: Option<crate::types::ImageSource>) -> Option<ImageSourceView> {
    source.map(image_source)
}

/// Pictures' sources as GraphQL shows them.
#[must_use]
pub fn image_sources(sources: Vec<crate::types::ImageSource>) -> Vec<ImageSourceView> {
    sources.into_iter().map(image_source).collect()
}

/// A role as the text GraphQL has always shown it (`owner`, `editor`,
/// `guest`, `visitor`).
#[must_use]
pub fn role_text(role: crate::access::TreeRole) -> String {
    role.as_str().to_string()
}

/// Permissions as their stable identifiers.
#[must_use]
pub fn permission_texts(permissions: Vec<crate::access::Permission>) -> Vec<String> {
    permissions
        .iter()
        .map(|permission| permission.as_str().to_string())
        .collect()
}

/// The persons of a pedigree as GraphQL lists them, its `nodes`.
#[must_use]
pub fn pedigree_nodes(
    persons: std::collections::HashMap<Uuid, crate::projection::PedigreeNode>,
) -> Vec<crate::projection::PedigreeNode> {
    persons.into_values().collect()
}

/// The families of a pedigree as a list.
#[must_use]
pub fn pedigree_families(
    families: std::collections::HashMap<Uuid, crate::projection::PedigreeFamily>,
) -> Vec<crate::projection::PedigreeFamily> {
    families.into_values().collect()
}

/// The events of one family of a pedigree, as GraphQL lists a pedigree's
/// map of them.
#[derive(Debug, Clone, async_graphql::SimpleObject)]
#[graphql(name = "GqlPedigreeFamilyEvents")]
pub struct PedigreeFamilyEventsView {
    pub family_id: Id,
    pub events: Vec<crate::projection::ProfileEvent>,
}

/// The events of a pedigree's families as a list.
#[must_use]
pub fn pedigree_family_events(
    events: std::collections::HashMap<Uuid, Vec<crate::projection::ProfileEvent>>,
) -> Vec<PedigreeFamilyEventsView> {
    events
        .into_iter()
        .map(|(family_id, events)| PedigreeFamilyEventsView {
            family_id: Id(family_id),
            events,
        })
        .collect()
}
