//! The receipt of an import (docs/api.md, Import).

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The receipt of an import, whatever its source: GEDCOM, GEDZIP, GeneWeb,
/// or the tree half of a Geneanet import, which adds its own counts beside
/// it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlImportResult")
)]
pub struct ImportSummary {
    pub persons_count: usize,
    pub families_count: usize,
    pub events_count: usize,
    pub sources_count: usize,
    /// The media records stored, as pictures and documents.
    #[serde(flatten)]
    #[cfg_attr(feature = "graphql", graphql(flatten))]
    pub media: MediaCounts,
    pub places_count: usize,
    pub notes_count: usize,
    pub warnings: Vec<String>,
}

/// The media records an import stored, counted the same way for every kind
/// of import.
///
/// A media record is a row with no parent; its pages are the rows beneath
/// it, each holding a file or a link to one. A record of exactly one page —
/// a photograph, a single scan — is an image. Any other — a register of
/// many pages, or a record whose pages all failed to arrive — is a
/// document, and its pages are counted beside it. So images plus document
/// pages are the pictures stored, and images plus documents the tiles a
/// gallery shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "MediaCountsFields")
)]
#[serde(default)]
pub struct MediaCounts {
    /// Records of a single page.
    pub images_count: usize,
    /// Records of any other number of pages.
    pub documents_count: usize,
    /// The pages of those documents.
    pub document_pages_count: usize,
}

/// A person created for an identification outside the tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetIsolatedPerson")
)]
pub struct IsolatedPerson {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "person_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub person_id: Uuid,
    pub surname: String,
    pub given_names: String,
}

/// What an import actually did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetImportResult")
)]
pub struct GeneanetImportSummary {
    /// What every import reports. Its persons are the `.gw`'s, those
    /// created for identifications outside it being `isolated_count`; its
    /// places include those the media name; its media are the `.gw`'s
    /// records and the deposits stored, each deposit one record.
    #[serde(flatten)]
    #[cfg_attr(feature = "graphql", graphql(flatten))]
    pub receipt: ImportSummary,
    /// Media links written, to people, couples and events; higher than the
    /// records when a photo shows several people.
    pub links_count: usize,
    /// Links marked as the person's profile photo, from the `.gw`'s `#image`.
    pub portraits_count: usize,
    /// People created for Geneanet identifications marked "hors de l'arbre".
    pub isolated_count: usize,
    /// Those people, in creation order. The receipt offers each one that
    /// bears the name of somebody else in the tree to be merged into them.
    #[serde(default)]
    pub isolated_people: Vec<IsolatedPerson>,
    /// Regions drawn round a person on a picture, from Geneanet's own boxes.
    pub vignettes_count: usize,
    /// Photos that could not be fetched, one line each. A failure here skips
    /// that photo and no more: losing one scan is not a reason to throw away
    /// ten thousand people.
    pub skipped: Vec<String>,
    /// Whether the import linked the tree to the Geneanet tree it came from
    /// (docs/geneanet-sync.md §5): the export bore Geneanet's name, and
    /// neither the tree nor that Geneanet tree was linked.
    #[serde(default)]
    pub linked: bool,
}

impl MediaCounts {
    /// Count one stored record of `pages` pages.
    pub fn add_record(&mut self, pages: usize) {
        if pages == 1 {
            self.images_count += 1;
        } else {
            self.documents_count += 1;
            self.document_pages_count += pages;
        }
    }

    /// Count the records among stored media `rows`, given as each row's id
    /// and the record it is a page of. A page whose record is not among the
    /// rows still counts toward that record.
    pub fn of_rows(rows: impl IntoIterator<Item = (Uuid, Option<Uuid>)>) -> Self {
        let mut pages: std::collections::HashMap<Uuid, usize> = std::collections::HashMap::new();
        for (id, record) in rows {
            match record {
                None => {
                    pages.entry(id).or_default();
                }
                Some(record) => *pages.entry(record).or_default() += 1,
            }
        }
        let mut counts = Self::default();
        for count in pages.into_values() {
            counts.add_record(count);
        }
        counts
    }
}
