//! Shared GEDCOM import/export service logic.
//!
//! Extracted so the import jobs, tree duplication and the exports share the
//! same persist-all-entities and load-all-entities workflows. The persist
//! half — `persist_import_result_in` — is format-agnostic: it takes the
//! output of the GEDCOM, GEDZIP and GeneWeb readers alike.

mod export_privacy;
mod export_scope;
mod import_stream;

pub use export_privacy::ExportPrivacy;
pub(crate) use import_stream::{ImportFile, stream_import};

use crate::service::tag_bulk::{self, TagTargetSpec};
use chrono::{DateTime, Utc};
use oxidgene_core::OxidGeneError;
use oxidgene_core::access::ViewerContext;
use oxidgene_core::types::TagRef;
use oxidgene_db::entities::{
    citation, event, event_spouse_age, event_witness, family, family_child, family_spouse, media,
    media_link, note, person, person_name, place, record_tag, repository, sea_enums, source,
    source_repository, vignette,
};
use oxidgene_db::html::sanitize_note_html;
use oxidgene_db::repo::{
    CitationRepo, EventRepo, EventWitnessRepo, FamilyChildRepo, FamilyRepo, FamilySpouseRepo,
    GedcomKeptRepo, MediaLinkRepo, MediaRepo, NoteRepo, PersonNameRepo, PersonRepo, PlaceRepo,
    RepositoryRepo, SourceRepo, SourceRepositoryRepo, TagRepo, TreeRepo, VignetteRepo, db_err,
};
pub use oxidgene_gedcom::export::ExportChoices;
use sea_orm::{ActiveModelTrait, ConnectionTrait, DatabaseConnection, EntityTrait, Set};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use uuid::Uuid;

/// Maximum number of rows per `insert_many` batch.
///
/// Five hundred rows keep the widest imported entity below 15,000 bind
/// parameters while substantially reducing database round trips.
const BATCH_SIZE: usize = 500;

/// The receipt of an import, whatever its source: GEDCOM, GEDZIP, GeneWeb,
/// or the tree half of a Geneanet import, which adds its own counts beside
/// it.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct ImportSummary {
    pub persons_count: usize,
    pub families_count: usize,
    pub events_count: usize,
    pub sources_count: usize,
    /// The media records stored, as pictures and documents.
    #[serde(flatten)]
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
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct MediaCounts {
    /// Records of a single page.
    pub images_count: usize,
    /// Records of any other number of pages.
    pub documents_count: usize,
    /// The pages of those documents.
    pub document_pages_count: usize,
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

/// Server-side stages of a file-backed GEDZIP import.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileImportPhase {
    #[default]
    Starting,
    Parsing,
    Media,
    Database,
    Projections,
}

/// Progress shared by a background GEDZIP worker and its status endpoint.
#[derive(Debug, Default)]
pub struct FileImportProgress {
    done: std::sync::atomic::AtomicUsize,
    total: std::sync::atomic::AtomicUsize,
    phase: std::sync::Mutex<FileImportPhase>,
    /// Whether the run was asked to stop.
    cancel: super::background_job::CancelToken,
}

impl FileImportProgress {
    /// The progress of a run that stops once `cancel` is cancelled.
    pub(crate) fn cancellable(cancel: super::background_job::CancelToken) -> Self {
        Self {
            cancel,
            ..Self::default()
        }
    }

    /// `Err` once the run was asked to stop: checked between two units of
    /// work, each medium and each batch of rows.
    pub(crate) fn check_cancelled(&self) -> Result<(), OxidGeneError> {
        #[cfg(test)]
        self.cancel.reach(&format!("{:?}", self.read().0))?;
        self.cancel.check()
    }

    /// Enter `phase`, of `total` units, none done yet.
    pub(crate) fn begin(&self, phase: FileImportPhase, total: usize) {
        self.done.store(0, std::sync::atomic::Ordering::Relaxed);
        self.expect(total);
        self.enter(phase);
    }

    /// Count `amount` more units done.
    pub(crate) fn advance_by(&self, amount: usize) {
        self.done
            .fetch_add(amount, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn enter(&self, phase: FileImportPhase) {
        if let Ok(mut current) = self.phase.lock() {
            *current = phase;
        }
    }

    fn expect(&self, total: usize) {
        self.total
            .store(total, std::sync::atomic::Ordering::Relaxed);
    }

    /// The current phase, with the units done and expected in it. How the
    /// run ends is the job row's to record.
    #[must_use]
    pub fn read(&self) -> (FileImportPhase, usize, usize) {
        (
            self.phase.lock().map(|phase| *phase).unwrap_or_default(),
            self.done.load(std::sync::atomic::Ordering::Relaxed),
            self.total.load(std::sync::atomic::Ordering::Relaxed),
        )
    }
}

/// Result returned after a GEDCOM export.
pub struct ExportData {
    pub gedcom: String,
    pub warnings: Vec<String>,
    /// What writing a `.ged` for its destination lost; `None` for a GEDZIP.
    pub report: Option<oxidgene_gedcom::DestinationReport>,
    /// What a GEDZIP of this export must contain, as (storage key, path inside
    /// the archive). Empty unless the export asked for archive paths: a plain
    /// `.ged` references the producer's own paths and carries no files.
    pub media_files: Vec<(String, String)>,
}

/// Insert a batch of active models using `insert_many`, chunked to stay within
/// SQLite's variable limit. `on_inserted` hears of each chunk written; its
/// `Err`, a cancellation, stops the insertion.
async fn batch_insert<E, A>(
    txn: &impl sea_orm::ConnectionTrait,
    models: Vec<A>,
    on_inserted: &mut impl FnMut(usize) -> Result<(), OxidGeneError>,
) -> Result<(), OxidGeneError>
where
    E: EntityTrait,
    A: ActiveModelTrait<Entity = E> + Send + 'static,
{
    let mut models = models.into_iter();
    loop {
        let chunk: Vec<_> = models.by_ref().take(BATCH_SIZE).collect();
        if chunk.is_empty() {
            break;
        }
        let inserted = chunk.len();
        E::insert_many(chunk).exec(txn).await.map_err(db_err)?;
        on_inserted(inserted)?;
    }
    Ok(())
}

/// How many rows persisting `result` inserts in measured batches: the
/// total of an import's database phase.
pub(crate) fn persisted_entity_count(result: &oxidgene_gedcom::ImportResult) -> usize {
    result.places.len()
        + result.sources.len()
        + result.media.len()
        + result.persons.len()
        + result.person_names.len()
        + result.families.len()
        + result.family_spouses.len()
        + result.family_children.len()
        + result.events.len()
        + result.event_witnesses.len()
        + result.citations.len()
        + result.media_links.len()
        + result.vignettes.len()
        + result.notes.len()
}

fn apply_ingested_media(
    media: &mut oxidgene_core::types::Media,
    ingested: crate::media::IngestedMedia,
) {
    media.file_path.clone_from(&ingested.file_name);
    media.file_name = ingested.file_name;
    media.mime_type = ingested.mime_type;
    media.storage_key = Some(ingested.storage_key);
    media.sha256 = Some(ingested.sha256);
    media.file_size = ingested.file_size;
    media.thumbnail_key = ingested.thumbnail_key;
    media.card_key = ingested.card_key;
    media.width = ingested.width;
    media.height = ingested.height;
    media.page_count = ingested.page_count;
}

/// Persist every entity of a parsed import on `db`, a transaction the
/// caller ends. `on_inserted` hears of each batch of rows written; its
/// `Err`, a cancellation, stops the import there.
///
/// Format-agnostic: it takes the domain-model output of any importer (GEDCOM,
/// GEDZIP, GeneWeb `.gw`), so all import formats share one persistence path.
///
/// Uses batch inserts for performance. Entities are inserted in FK-safe
/// order: places → sources → media → persons → person_names → families →
/// family_spouses → family_children → events → citations → media_links →
/// vignettes → notes.
#[tracing::instrument(name = "import.persist", skip_all)]
pub(crate) async fn persist_import_result_in(
    db: &impl ConnectionTrait,
    mut result: oxidgene_gedcom::ImportResult,
    on_inserted: &mut impl FnMut(usize) -> Result<(), OxidGeneError>,
) -> Result<ImportSummary, OxidGeneError> {
    // Whatever was added to the result since it was read, every row written
    // is one the schema accepts (docs/data-model.md): a repeated link or a
    // row attached to two records is a warning, not a failed import.
    result.enforce_invariants();
    let now = Utc::now();
    if let Some(submitter) = &result.submitter {
        TreeRepo::fill_submitter(
            db,
            result.tree_id,
            submitter.name.clone(),
            submitter.email.clone(),
            submitter.address.clone(),
        )
        .await?;
    }
    insert_rows(db, &result, now, on_inserted).await?;
    GedcomKeptRepo::insert_many(db, &result.kept).await?;

    Ok(ImportSummary {
        persons_count: result.persons.len(),
        families_count: result.families.len(),
        events_count: result.events.len(),
        sources_count: result.sources.len(),
        media: MediaCounts::of_rows(
            result
                .media
                .iter()
                .map(|media| (media.id, media.parent_media_id)),
        ),
        places_count: result.places.len(),
        notes_count: result.notes.len(),
        warnings: result.warnings,
    })
}

/// Inserts the rows of `result` with their tags, in an order that writes
/// every row before one naming it.
async fn insert_rows(
    db: &impl ConnectionTrait,
    result: &oxidgene_gedcom::ImportResult,
    now: DateTime<Utc>,
    on_inserted: &mut impl FnMut(usize) -> Result<(), OxidGeneError>,
) -> Result<(), OxidGeneError> {
    insert_standalone_records(db, result, now, on_inserted).await?;
    insert_persons_and_families(db, result, now, on_inserted).await?;
    insert_attached_records(db, result, now, on_inserted).await?;
    insert_tags(db, result, now).await
}

/// Inserts the imported records that reference no other imported entity:
/// places, sources, and media with their tags.
async fn insert_standalone_records(
    db: &impl ConnectionTrait,
    result: &oxidgene_gedcom::ImportResult,
    now: DateTime<Utc>,
    on_inserted: &mut impl FnMut(usize) -> Result<(), OxidGeneError>,
) -> Result<(), OxidGeneError> {
    // 1. Places (no FKs to other imported entities)
    if !result.places.is_empty() {
        let models: Vec<place::ActiveModel> = result
            .places
            .iter()
            .map(|p| place::ActiveModel {
                id: Set(p.id),
                tree_id: Set(p.tree_id),
                name: Set(p.name.clone()),
                latitude: Set(p.latitude),
                longitude: Set(p.longitude),
                created_at: Set(now),
                updated_at: Set(now),
            })
            .collect();
        batch_insert::<place::Entity, _>(db, models, on_inserted).await?;
    }

    // 2. Sources (no FKs to other imported entities)
    if !result.sources.is_empty() {
        let models: Vec<source::ActiveModel> = result
            .sources
            .iter()
            .map(|s| source::ActiveModel {
                id: Set(s.id),
                tree_id: Set(s.tree_id),
                title: Set(s.title.clone()),
                author: Set(s.author.clone()),
                publisher: Set(s.publisher.clone()),
                abbreviation: Set(s.abbreviation.clone()),
                agency: Set(s.agency.clone()),
                created_at: Set(now),
                updated_at: Set(now),
            })
            .collect();
        batch_insert::<source::Entity, _>(db, models, on_inserted).await?;
    }

    // 2b. Repositories, then the links saying which sources each holds.
    // Not counted: progress counts the records the summary reports.
    insert_repositories(db, result, now).await?;

    // 3. Media (no FKs to other imported entities)
    if !result.media.is_empty() {
        let models: Vec<media::ActiveModel> = result
            .media
            .iter()
            .map(|m| media::ActiveModel {
                id: Set(m.id),
                tree_id: Set(m.tree_id),
                file_name: Set(m.file_name.clone()),
                mime_type: Set(m.mime_type.clone()),
                file_path: Set(m.file_path.clone()),
                storage_key: Set(m.storage_key.clone()),
                sha256: Set(m.sha256.clone()),
                thumbnail_key: Set(m.thumbnail_key.clone()),
                card_key: Set(m.card_key.clone()),
                thumbnail_url: Set(m.thumbnail_url.clone()),
                width: Set(m.width),
                height: Set(m.height),
                page_count: Set(m.page_count),
                parent_media_id: Set(m.parent_media_id),
                page_index: Set(m.page_index),
                file_size: Set(m.file_size),
                title: Set(m.title.clone()),
                description: Set(m.description.clone()),
                date_value: Set(m.date_value.clone()),
                date_sort: Set(m.date_sort),
                date_qualifier: Set(m.date_qualifier.into()),
                date_value2: Set(m.date_value2.clone()),
                calendar: Set(m.calendar.into()),
                privacy: Set(m.privacy.into()),
                source_media_type: Set(m.source_media_type.into()),
                document_category: Set(m.document_category.map(|c| c.as_str().to_string())),
                place_id: Set(m.place_id),
                created_at: Set(now),
                updated_at: Set(now),
            })
            .collect();
        batch_insert::<media::Entity, _>(db, models, on_inserted).await?;
    }

    Ok(())
}

/// Inserts the tags the file's persons, couples, documents, events, sources,
/// citations, places, repositories and notes carry, and the links to them
/// (docs/api.md, OxidGene extensions). A tag the tree already has under the same
/// folded label is joined rather than duplicated, and keeps its own colour; a
/// new one takes the colour the file gave it.
async fn insert_tags(
    db: &impl ConnectionTrait,
    result: &oxidgene_gedcom::ImportResult,
    now: DateTime<Utc>,
) -> Result<(), OxidGeneError> {
    let carried: HashSet<Uuid> = result
        .persons
        .iter()
        .flat_map(|person| &person.tags)
        .chain(result.families.iter().flat_map(|family| &family.tags))
        .chain(result.media.iter().flat_map(|item| &item.tags))
        .chain(result.events.iter().flat_map(|event| &event.tags))
        .chain(result.sources.iter().flat_map(|source| &source.tags))
        .chain(result.citations.iter().flat_map(|citation| &citation.tags))
        .chain(result.places.iter().flat_map(|place| &place.tags))
        .chain(result.repositories.iter().flat_map(|repo| &repo.tags))
        .chain(result.notes.iter().flat_map(|note| &note.tags))
        .map(|tag| tag.id)
        .collect();
    let mut stored: HashMap<Uuid, Uuid> = HashMap::new();
    for tag in result.tags.iter().filter(|tag| carried.contains(&tag.id)) {
        let (model, created) = TagRepo::create(db, result.tree_id, &tag.label).await?;
        if created {
            TagRepo::update(db, result.tree_id, model.id, None, Some(tag.color)).await?;
        }
        stored.insert(tag.id, model.id);
    }

    let link = |tag: &TagRef| -> Option<record_tag::ActiveModel> {
        Some(record_tag::ActiveModel {
            id: Set(Uuid::now_v7()),
            tree_id: Set(result.tree_id),
            tag_id: Set(*stored.get(&tag.id)?),
            created_at: Set(now),
            ..Default::default()
        })
    };
    let mut links: Vec<record_tag::ActiveModel> = Vec::new();
    for person in &result.persons {
        links.extend(
            person
                .tags
                .iter()
                .filter_map(link)
                .map(|model| record_tag::ActiveModel {
                    person_id: Set(Some(person.id)),
                    ..model
                }),
        );
    }
    for family in &result.families {
        links.extend(
            family
                .tags
                .iter()
                .filter_map(link)
                .map(|model| record_tag::ActiveModel {
                    family_id: Set(Some(family.id)),
                    ..model
                }),
        );
    }
    for item in &result.media {
        links.extend(
            item.tags
                .iter()
                .filter_map(link)
                .map(|model| record_tag::ActiveModel {
                    media_id: Set(Some(item.id)),
                    ..model
                }),
        );
    }
    for event in &result.events {
        links.extend(
            event
                .tags
                .iter()
                .filter_map(link)
                .map(|model| record_tag::ActiveModel {
                    event_id: Set(Some(event.id)),
                    ..model
                }),
        );
    }
    for source in &result.sources {
        links.extend(
            source
                .tags
                .iter()
                .filter_map(link)
                .map(|model| record_tag::ActiveModel {
                    source_id: Set(Some(source.id)),
                    ..model
                }),
        );
    }
    for citation in &result.citations {
        links.extend(
            citation
                .tags
                .iter()
                .filter_map(link)
                .map(|model| record_tag::ActiveModel {
                    citation_id: Set(Some(citation.id)),
                    ..model
                }),
        );
    }
    for place in &result.places {
        links.extend(
            place
                .tags
                .iter()
                .filter_map(link)
                .map(|model| record_tag::ActiveModel {
                    place_id: Set(Some(place.id)),
                    ..model
                }),
        );
    }
    for repo in &result.repositories {
        links.extend(
            repo.tags
                .iter()
                .filter_map(link)
                .map(|model| record_tag::ActiveModel {
                    repository_id: Set(Some(repo.id)),
                    ..model
                }),
        );
    }
    for note in &result.notes {
        links.extend(
            note.tags
                .iter()
                .filter_map(link)
                .map(|model| record_tag::ActiveModel {
                    note_id: Set(Some(note.id)),
                    ..model
                }),
        );
    }
    batch_insert::<record_tag::Entity, _>(db, links, &mut |_| Ok(())).await
}

/// Inserts the imported repositories and the sources' links to them.
async fn insert_repositories(
    db: &impl ConnectionTrait,
    result: &oxidgene_gedcom::ImportResult,
    now: DateTime<Utc>,
) -> Result<(), OxidGeneError> {
    let models: Vec<repository::ActiveModel> = result
        .repositories
        .iter()
        .map(|r| repository::ActiveModel {
            id: Set(r.id),
            tree_id: Set(r.tree_id),
            name: Set(r.name.clone()),
            address: Set(r.address.clone()),
            phone: Set(r.phone.clone()),
            email: Set(r.email.clone()),
            website: Set(r.website.clone()),
            created_at: Set(now),
            updated_at: Set(now),
        })
        .collect();
    batch_insert::<repository::Entity, _>(db, models, &mut |_| Ok(())).await?;
    let links: Vec<source_repository::ActiveModel> = result
        .source_repositories
        .iter()
        .map(|l| source_repository::ActiveModel {
            id: Set(l.id),
            tree_id: Set(result.tree_id),
            source_id: Set(l.source_id),
            repository_id: Set(l.repository_id),
            call_number: Set(l.call_number.clone()),
            media_type: Set(l.media_type.map(Into::into)),
            sort_order: Set(l.sort_order),
        })
        .collect();
    batch_insert::<source_repository::Entity, _>(db, links, &mut |_| Ok(())).await
}

/// Inserts the imported persons and their names, then the families with
/// their spouses and children.
async fn insert_persons_and_families(
    db: &impl ConnectionTrait,
    result: &oxidgene_gedcom::ImportResult,
    now: DateTime<Utc>,
    on_inserted: &mut impl FnMut(usize) -> Result<(), OxidGeneError>,
) -> Result<(), OxidGeneError> {
    // 4. Persons (FK → tree)
    if !result.persons.is_empty() {
        let models: Vec<person::ActiveModel> = result
            .persons
            .iter()
            .map(|p| person::ActiveModel {
                id: Set(p.id),
                tree_id: Set(p.tree_id),
                sex: Set(sea_enums::Sex::from(p.sex)),
                portrait_media_id: Set(p.portrait_media_id),
                // Set once the vignettes exist (`set_crop_portraits`): a
                // vignette names the person it shows, so one of the two
                // rows has to be written without the other.
                portrait_vignette_id: Set(None),
                privacy: Set(sea_enums::Privacy::from(p.privacy)),
                created_at: Set(now),
                updated_at: Set(now),
            })
            .collect();
        batch_insert::<person::Entity, _>(db, models, on_inserted).await?;
    }

    // 5. Person names (FK → person)
    if !result.person_names.is_empty() {
        let models: Vec<person_name::ActiveModel> = result
            .person_names
            .iter()
            .map(|pn| person_name::ActiveModel {
                id: Set(pn.id),
                tree_id: Set(result.tree_id),
                person_id: Set(pn.person_id),
                name_type: Set(sea_enums::NameType::from(pn.name_type)),
                given_names: Set(pn.given_names.clone()),
                surname: Set(pn.surname.clone()),
                surname_prefix: Set(pn.surname_prefix.clone()),
                prefix: Set(pn.prefix.clone()),
                suffix: Set(pn.suffix.clone()),
                nickname: Set(pn.nickname.clone()),
                is_primary: Set(pn.is_primary),
                sort_order: Set(pn.sort_order),
                created_at: Set(now),
                updated_at: Set(now),
            })
            .collect();
        batch_insert::<person_name::Entity, _>(db, models, on_inserted).await?;
    }

    // 6. Families (FK → tree)
    if !result.families.is_empty() {
        let models: Vec<family::ActiveModel> = result
            .families
            .iter()
            .map(|f| family::ActiveModel {
                id: Set(f.id),
                tree_id: Set(f.tree_id),
                privacy: Set(f.privacy.into()),
                created_at: Set(now),
                updated_at: Set(now),
            })
            .collect();
        batch_insert::<family::Entity, _>(db, models, on_inserted).await?;
    }

    // 7. Family spouses (FK → family, person)
    if !result.family_spouses.is_empty() {
        let models: Vec<family_spouse::ActiveModel> = result
            .family_spouses
            .iter()
            .map(|fs| family_spouse::ActiveModel {
                id: Set(fs.id),
                tree_id: Set(result.tree_id),
                family_id: Set(fs.family_id),
                person_id: Set(fs.person_id),
                role: Set(sea_enums::SpouseRole::from(fs.role)),
                sort_order: Set(fs.sort_order),
            })
            .collect();
        batch_insert::<family_spouse::Entity, _>(db, models, on_inserted).await?;
    }

    // 8. Family children (FK → family, person)
    if !result.family_children.is_empty() {
        let models: Vec<family_child::ActiveModel> = result
            .family_children
            .iter()
            .map(|fc| family_child::ActiveModel {
                id: Set(fc.id),
                tree_id: Set(result.tree_id),
                family_id: Set(fc.family_id),
                person_id: Set(fc.person_id),
                child_type: Set(sea_enums::ChildType::from(fc.child_type)),
                sort_order: Set(fc.sort_order),
            })
            .collect();
        batch_insert::<family_child::Entity, _>(db, models, on_inserted).await?;
    }

    Ok(())
}

/// Inserts the imported records attached to persons and families: events
/// with their witnesses, citations, media links, vignettes and notes.
async fn insert_attached_records(
    db: &impl ConnectionTrait,
    result: &oxidgene_gedcom::ImportResult,
    now: DateTime<Utc>,
    on_inserted: &mut impl FnMut(usize) -> Result<(), OxidGeneError>,
) -> Result<(), OxidGeneError> {
    // 9. Events (FK → tree, person?, family?, place?)
    if !result.events.is_empty() {
        let models: Vec<event::ActiveModel> = result
            .events
            .iter()
            .map(|e| event::ActiveModel {
                id: Set(e.id),
                tree_id: Set(e.tree_id),
                event_type: Set(sea_enums::EventType::from(e.event_type)),
                date_value: Set(e.date_value.clone()),
                date_sort: Set(e.date_sort),
                date_qualifier: Set(sea_enums::DateQualifier::from(e.date_qualifier)),
                date_value2: Set(e.date_value2.clone()),
                calendar: Set(sea_enums::Calendar::from(e.calendar)),
                cause: Set(e.cause.clone()),
                age: Set(e.age.clone()),
                agency: Set(e.agency.clone()),
                classification: Set(e.classification.clone()),
                related_family_id: Set(e.related_family_id),
                place_id: Set(e.place_id),
                person_id: Set(e.person_id),
                family_id: Set(e.family_id),
                description: Set(e.description.clone()),
                created_at: Set(now),
                updated_at: Set(now),
            })
            .collect();
        batch_insert::<event::Entity, _>(db, models, on_inserted).await?;
    }

    // 9a. Family events' spouse ages (FK → event, family_spouse), not
    // counted: progress counts the records the summary reports.
    insert_spouse_ages(db, result).await?;

    // 9b. Event witnesses (FK → event, person)
    if !result.event_witnesses.is_empty() {
        let models: Vec<event_witness::ActiveModel> = result
            .event_witnesses
            .iter()
            .map(|w| event_witness::ActiveModel {
                id: Set(w.id),
                tree_id: Set(result.tree_id),
                event_id: Set(w.event_id),
                person_id: Set(w.person_id),
                relation: Set(w.relation.clone()),
                sort_order: Set(w.sort_order),
            })
            .collect();
        batch_insert::<event_witness::Entity, _>(db, models, on_inserted).await?;
    }

    // 10. Citations (FK → source, person?, event?, family?)
    if !result.citations.is_empty() {
        let models: Vec<citation::ActiveModel> = result
            .citations
            .iter()
            .map(|c| citation::ActiveModel {
                id: Set(c.id),
                tree_id: Set(result.tree_id),
                source_id: Set(c.source_id),
                person_id: Set(c.person_id),
                event_id: Set(c.event_id),
                family_id: Set(c.family_id),
                page: Set(c.page.clone()),
                confidence: Set(c.confidence.map(sea_enums::Confidence::from)),
                text: Set(c.text.clone()),
                created_at: Set(now),
                updated_at: Set(now),
            })
            .collect();
        batch_insert::<citation::Entity, _>(db, models, on_inserted).await?;
    }

    // 11. Media links (FK → media, person?, event?, source?, family?)
    if !result.media_links.is_empty() {
        let models: Vec<media_link::ActiveModel> = result
            .media_links
            .iter()
            .map(|ml| media_link::ActiveModel {
                id: Set(ml.id),
                tree_id: Set(result.tree_id),
                media_id: Set(ml.media_id),
                person_id: Set(ml.person_id),
                event_id: Set(ml.event_id),
                source_id: Set(ml.source_id),
                family_id: Set(ml.family_id),
                sort_order: Set(ml.sort_order),
            })
            .collect();
        batch_insert::<media_link::Entity, _>(db, models, on_inserted).await?;
    }

    // 12. Vignettes (FK → media, person?, event?)
    if !result.vignettes.is_empty() {
        let models: Vec<vignette::ActiveModel> = result
            .vignettes
            .iter()
            .map(|v| vignette::ActiveModel {
                id: Set(v.id),
                tree_id: Set(result.tree_id),
                media_id: Set(v.media_id),
                x: Set(v.x),
                y: Set(v.y),
                width: Set(v.width),
                height: Set(v.height),
                person_id: Set(v.person_id),
                event_id: Set(v.event_id),
                created_at: Set(now),
                updated_at: Set(now),
            })
            .collect();
        batch_insert::<vignette::Entity, _>(db, models, on_inserted).await?;
    }

    set_crop_portraits(db, result).await?;

    // 13. Notes (FK → tree, person?, event?, family?, source?)
    if !result.notes.is_empty() {
        let models: Vec<note::ActiveModel> = result
            .notes
            .iter()
            .map(|n| note::ActiveModel {
                id: Set(n.id),
                tree_id: Set(n.tree_id),
                // Imported bodies are rendered as HTML and reach here as a
                // batch insert, bypassing `NoteRepo`'s own sanitizing.
                text: Set(sanitize_note_html(&n.text)),
                person_id: Set(n.person_id),
                event_id: Set(n.event_id),
                family_id: Set(n.family_id),
                source_id: Set(n.source_id),
                media_id: Set(n.media_id),
                repository_id: Set(n.repository_id),
                shared_group: Set(n.shared_group),
                confidential: Set(n.confidential),
                created_at: Set(now),
                updated_at: Set(now),
            })
            .collect();
        batch_insert::<note::Entity, _>(db, models, on_inserted).await?;
    }

    Ok(())
}

/// Points each imported person whose portrait is a crop at its vignette,
/// now that the vignettes are stored.
async fn set_crop_portraits(
    db: &impl ConnectionTrait,
    result: &oxidgene_gedcom::ImportResult,
) -> Result<(), OxidGeneError> {
    let crops: Vec<(Uuid, Uuid)> = result
        .persons
        .iter()
        .filter_map(|person| Some((person.id, person.portrait_vignette_id?)))
        .collect();
    PersonRepo::set_crop_portraits(db, &crops).await
}

/// Inserts the ages the imported family events give for their spouses,
/// each keyed by the spouse's membership of the event's family.
async fn insert_spouse_ages(
    db: &impl ConnectionTrait,
    result: &oxidgene_gedcom::ImportResult,
) -> Result<(), OxidGeneError> {
    let memberships: std::collections::HashMap<(Uuid, Uuid), Uuid> = result
        .family_spouses
        .iter()
        .map(|s| ((s.family_id, s.person_id), s.id))
        .collect();
    let memberships = &memberships;
    let models: Vec<event_spouse_age::ActiveModel> = result
        .events
        .iter()
        .filter_map(|e| Some((e.id, e.family_id?, &e.spouse_ages)))
        .flat_map(|(event_id, family_id, ages)| {
            ages.iter().filter_map(move |age| {
                let membership = *memberships.get(&(family_id, age.person_id))?;
                Some(event_spouse_age::ActiveModel {
                    id: Set(Uuid::now_v7()),
                    tree_id: Set(result.tree_id),
                    event_id: Set(event_id),
                    family_spouse_id: Set(membership),
                    age: Set(age.age.clone()),
                })
            })
        })
        .collect();
    batch_insert::<event_spouse_age::Entity, _>(db, models, &mut |_| Ok(())).await
}

/// The export choices a request's options make, REST's and GraphQL's alike:
/// an option left out keeps the complete export, standard GEDCOM 5.5.1.
///
/// # Errors
///
/// [`OxidGeneError::Validation`] when `destination` names none of
/// [`export_destinations`].
pub fn export_choices(
    destination: Option<&str>,
    include_notes_and_sources: Option<bool>,
    include_media: Option<bool>,
) -> Result<ExportChoices, OxidGeneError> {
    let default = ExportChoices::default();
    let destination = match destination {
        None => default.destination,
        Some(id) => oxidgene_gedcom::export::destination(id).ok_or_else(|| {
            OxidGeneError::Validation(format!("`{id}` is not an export destination"))
        })?,
    };
    Ok(ExportChoices {
        destination,
        include_notes_and_sources: include_notes_and_sources
            .unwrap_or(default.include_notes_and_sources),
        include_media: include_media.unwrap_or(default.include_media),
    })
}

/// A program a `.ged` can be written for: one of `oxidged`'s export
/// profiles.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct ExportDestination {
    /// The profile id the export's `destination` takes.
    pub id: String,
    /// The program's name, as `oxidged` gives it (not translated).
    pub label: String,
    /// The GEDCOM version written: `5.5.1` or `7.0`.
    pub version: String,
    /// Whether it writes standard GEDCOM for any program (`generic-551`,
    /// `generic-70`) rather than for one.
    pub standard: bool,
    /// Whether its facts are to be re-verified against the program's recent
    /// versions (`oxidged`'s tier 1).
    pub to_be_verified: bool,
}

/// Every destination a `.ged` can be written for: the standard versions
/// first, then the programs by name.
#[must_use]
pub fn export_destinations() -> Vec<ExportDestination> {
    oxidgene_gedcom::export::destinations()
        .into_iter()
        .map(|profile| ExportDestination {
            id: profile.id().to_string(),
            label: profile.label().to_string(),
            version: profile.target().version().to_string(),
            standard: profile.tier() == 0,
            to_be_verified: oxidgene_gedcom::export::to_be_verified(profile),
        })
        .collect()
}

/// The privacy options `viewer` exports tree `tree_id` with: those asked
/// for, and what their access never lets them write
/// ([`ExportPrivacy::for_access`]). The owner's are those asked for; the
/// access is the request's, resolved already, so this reads nothing.
///
/// # Errors
///
/// What resolving the viewer's access answers.
pub async fn viewer_privacy(
    db: &impl ConnectionTrait,
    viewer: &ViewerContext,
    tree_id: Uuid,
    asked: ExportPrivacy,
) -> Result<ExportPrivacy, OxidGeneError> {
    let access = crate::authz::tree_access(db, viewer, tree_id).await?;
    Ok(asked.for_access(&access))
}

/// The scope of an export as its audit entry names it: the target as JSON
/// text, absent for a whole-tree export.
pub fn scope_details(scope: Option<&TagTargetSpec>) -> Result<Option<String>, OxidGeneError> {
    scope
        .map(|spec| {
            serde_json::to_string(spec).map_err(|error| OxidGeneError::Internal(error.to_string()))
        })
        .transpose()
}

/// Load all entities from a tree and export them as a GEDCOM string: a
/// `.ged` written for the chosen destination, GEDCOM 7.0 for the
/// `gedcom.ged` of a GEDZIP (`for_archive`). A text held whole, for a tree
/// duplicated through it; an export job writes its file instead
/// ([`LoadedExport`]).
///
/// See [`load_export`] for what the choices, the scope and the privacy
/// options do.
pub async fn load_and_export(
    db: &DatabaseConnection,
    tree_id: Uuid,
    choices: ExportChoices,
    scope: Option<&TagTargetSpec>,
    for_archive: bool,
    privacy: ExportPrivacy,
) -> Result<ExportData, OxidGeneError> {
    let loaded = load_export(db, tree_id, choices, scope, for_archive, privacy).await?;
    let span = tracing::info_span!("export.serialize", export.format = "gedcom");
    super::blocking::run(span, move || loaded.into_text()).await?
}

/// Load the records of tree `tree_id` an export writes, to be written off
/// the async workers ([`LoadedExport`]).
///
/// Verifies the tree exists and loads all entities. `choices` says what
/// the file holds and how it writes it: the destination program (a `.ged`'s
/// only), the notes and sources or the media left out (see
/// `oxidgene_gedcom::export::export_gedcom`). An archive without its media
/// packs no file. A `scope` keeps the persons it names and the records they
/// reach, and no record pointing at one left out (`export_scope`); the
/// media of a GEDZIP are those kept. `privacy` leaves out the persons the
/// tree's privacy rules hide, or those excluded from sharing
/// (`export_privacy`).
#[tracing::instrument(name = "export.load", skip_all, fields(export.for_archive = for_archive))]
pub async fn load_export(
    db: &DatabaseConnection,
    tree_id: Uuid,
    choices: ExportChoices,
    scope: Option<&TagTargetSpec>,
    for_archive: bool,
    privacy: ExportPrivacy,
) -> Result<LoadedExport, OxidGeneError> {
    // Verify tree exists; its "Who am I?" person names the submitter.
    let tree = TreeRepo::get(db, tree_id).await?;
    let records = TreeRecords::load(db, tree_id).await?;
    // The persons each cut keeps, read here; the cutting itself runs off
    // the async workers, with the writing.
    let mut cuts: Vec<Vec<Uuid>> = Vec::new();
    if let Some(spec) = scope {
        cuts.push(tag_bulk::export_persons(db, tree_id, spec).await?);
    }
    // Only the web build has access scopes: the exporter's own, and the
    // visitor scope when the export is the tree as a Visitor sees it.
    #[cfg(feature = "auth")]
    for scope in [
        privacy.access_scope,
        tree.visitor_scope_id
            .filter(|_| privacy.apply_visitor_rules),
    ]
    .into_iter()
    .flatten()
    {
        cuts.push(
            crate::service::access_scope::scope_persons(db, scope)
                .await?
                .into_iter()
                .collect(),
        );
    }
    let excluded = excluded_persons(db, tree_id, privacy).await?;
    Ok(LoadedExport {
        tree,
        records,
        cuts,
        excluded,
        privacy,
        choices,
        for_archive,
        media_paths: HashMap::new(),
        media_files: Vec::new(),
    })
}

/// A tree's records loaded for an export ([`load_export`]), written by one
/// of its methods: blocking, CPU and file work, run on the blocking pool.
pub struct LoadedExport {
    tree: oxidgene_core::types::Tree,
    records: TreeRecords,
    cuts: Vec<Vec<Uuid>>,
    excluded: HashSet<Uuid>,
    privacy: ExportPrivacy,
    choices: ExportChoices,
    for_archive: bool,
    /// The archive entry of each medium a GEDZIP packs, once cut.
    media_paths: HashMap<Uuid, String>,
    /// What a GEDZIP of this export must contain, as (storage key, path
    /// inside the archive).
    media_files: Vec<(String, String)>,
}

impl LoadedExport {
    /// Cut the records to the export's scope and privacy, and name the
    /// archive entry of each medium a GEDZIP packs.
    fn cut(&mut self) {
        for persons in &self.cuts {
            export_scope::cut_to(&mut self.records, persons, self.tree.self_person_id);
        }
        export_privacy::apply(&mut self.records, &self.tree, self.privacy, &self.excluded);

        // A GEDZIP carries the bytes, so its `FILE` lines name entries
        // inside the archive rather than the paths whatever produced the
        // record used. Media we hold no bytes for keep their original
        // value — there is nothing to pack for them and nothing better to
        // say.
        let packed = self.for_archive && self.choices.include_media;
        for medium in self.records.media.iter().filter(|_| packed) {
            let (Some(path), Some(key)) = (
                oxidgene_gedcom::export::archive_path(medium),
                medium.storage_key.clone(),
            ) else {
                continue;
            };
            self.media_paths.insert(medium.id, path.clone());
            self.media_files.push((key, path));
        }
    }

    /// The options the export writes with.
    fn options(&self) -> oxidgene_gedcom::export::ExportOptions<'_> {
        oxidgene_gedcom::export::ExportOptions {
            choices: self.choices,
            target: if self.for_archive {
                oxidgene_gedcom::export::ExportTarget::Gedzip {
                    media_paths: &self.media_paths,
                }
            } else {
                oxidgene_gedcom::export::ExportTarget::Gedcom
            },
            self_person_id: self.tree.self_person_id,
            submitter: oxidgene_gedcom::export::SubmitterSettings {
                name: self.tree.submitter_name.as_deref(),
                email: self.tree.submitter_email.as_deref(),
                address: self.tree.submitter_address.as_deref(),
            },
        }
    }

    /// The export as GEDCOM text held whole.
    fn into_text(mut self) -> Result<ExportData, OxidGeneError> {
        self.cut();
        let exported = oxidgene_gedcom::export::export_gedcom(
            &self.records.export_records(),
            &self.options(),
        )?;
        Ok(ExportData {
            gedcom: exported.gedcom,
            warnings: exported.warnings,
            report: exported.report,
            media_files: self.media_files,
        })
    }

    /// Write the `.ged` of the export to the file at `path`, as the writer
    /// produces it.
    pub(crate) fn write_ged(mut self, path: &Path) -> Result<Exported, OxidGeneError> {
        self.cut();
        let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
        let exported = oxidgene_gedcom::export::write_gedcom_to(
            &self.records.export_records(),
            &self.options(),
            &mut out,
        )?;
        std::io::Write::flush(&mut out)?;
        Ok(Exported {
            warnings: exported.warnings,
            report: exported.report,
            media_files: Vec::new(),
        })
    }

    /// Start the GEDZIP of the export at `path`: its `gedcom.ged` written
    /// into the archive, the records released after; its media are to add
    /// ([`add_gedzip_media`]), then the archive to finish. A text the
    /// archive keeps media as extensions in goes through the file `spill`.
    pub(crate) fn start_gedzip(
        mut self,
        path: &Path,
        spill: &Path,
    ) -> Result<(GedzipArchiveWriter, Exported), OxidGeneError> {
        self.cut();
        let mut archive = Box::new(oxidgene_gedcom::export::GedzipFileWriter::create(path)?);
        let exported = oxidgene_gedcom::export::write_gedzip_gedcom(
            &self.records.export_records(),
            &self.options(),
            &mut *archive,
            spill,
        )?;
        Ok((
            archive,
            Exported {
                warnings: exported.warnings,
                report: None,
                media_files: self.media_files,
            },
        ))
    }
}

/// The archive file of a GEDZIP export being written: boxed, as it holds
/// the ZIP writer's buffers across the awaits of its media.
pub(crate) type GedzipArchiveWriter = Box<oxidgene_gedcom::export::GedzipFileWriter>;

/// What an export written to a file reports: its warnings, what a `.ged`
/// lost for its destination, and the media a GEDZIP is to pack, as (storage
/// key, path inside the archive).
#[derive(Debug)]
pub(crate) struct Exported {
    pub(crate) warnings: Vec<String>,
    pub(crate) report: Option<oxidgene_gedcom::DestinationReport>,
    pub(crate) media_files: Vec<(String, String)>,
}

/// Add the media of an export, `media_files` as [`Exported`] lists them,
/// from `store` to `archive`, one at a time: each copied to the file
/// `staging` then written into its entry as it is read. `done` runs after
/// each medium with the number done so far — a job's progress and
/// cancellation.
///
/// A medium whose bytes are absent from the store is left out with a
/// warning: the rest of the archive is still a correct export, whose `FILE`
/// names it, and refusing one over a single absent file would be worse.
/// Any other failure — an unreachable store, a refused read, a full disk —
/// fails the export, rather than complete it without media nobody is told
/// about. The archive comes back to be finished.
pub(crate) async fn add_gedzip_media<F, Fut>(
    store: &dyn crate::media::MediaStore,
    archive: GedzipArchiveWriter,
    staging: &Path,
    media_files: &[(String, String)],
    mut done: F,
) -> Result<GedzipArchiveWriter, OxidGeneError>
where
    F: FnMut(usize) -> Fut,
    Fut: std::future::Future<Output = Result<(), OxidGeneError>>,
{
    let mut archive = archive;
    for (index, (key, archive_path)) in media_files.iter().enumerate() {
        match store.get_to_file(key, staging).await {
            Ok(()) => {
                let staged = staging.to_path_buf();
                let entry = archive_path.clone();
                archive = super::blocking::spawn(move || {
                    let mut archive = archive;
                    let added = std::fs::File::open(&staged)
                        .map_err(OxidGeneError::Io)
                        .and_then(|mut file| {
                            archive
                                .add_media_file_from(&entry, &mut file)
                                .map_err(OxidGeneError::from)
                        });
                    let _ = std::fs::remove_file(&staged);
                    added.map(|_| archive)
                })
                .await
                .map_err(|error| OxidGeneError::Internal(error.to_string()))??;
            }
            // Both stores answer an absent object so; the staging file's
            // directory exists, so the local path is not the one missing.
            Err(OxidGeneError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                tracing::warn!(
                    error = "media_store_read",
                    error.kind = "not_found",
                    "media absent from the store; not packed"
                );
            }
            Err(error) => return Err(error),
        }
        done(index + 1).await?;
    }
    Ok(archive)
}

/// The persons of `tree_id` excluded from sharing, when `privacy` leaves
/// them out; a build without accounts has none.
async fn excluded_persons(
    db: &DatabaseConnection,
    tree_id: Uuid,
    privacy: ExportPrivacy,
) -> Result<HashSet<Uuid>, OxidGeneError> {
    if !privacy.leave_out_excluded {
        return Ok(HashSet::new());
    }
    #[cfg(feature = "auth")]
    return crate::service::exclusion::excluded_persons(db, tree_id).await;
    #[cfg(not(feature = "auth"))]
    {
        let _ = (db, tree_id);
        Ok(HashSet::new())
    }
}

/// Every record of a tree an export writes.
#[derive(Default)]
struct TreeRecords {
    persons: Vec<oxidgene_core::types::Person>,
    person_names: Vec<oxidgene_core::types::PersonName>,
    families: Vec<oxidgene_core::types::Family>,
    family_spouses: Vec<oxidgene_core::types::FamilySpouse>,
    family_children: Vec<oxidgene_core::types::FamilyChild>,
    events: Vec<oxidgene_core::types::Event>,
    event_witnesses: Vec<oxidgene_core::types::EventWitness>,
    places: Vec<oxidgene_core::types::Place>,
    sources: Vec<oxidgene_core::types::Source>,
    repositories: Vec<oxidgene_core::types::Repository>,
    source_repositories: Vec<oxidgene_core::types::SourceRepository>,
    citations: Vec<oxidgene_core::types::Citation>,
    media: Vec<oxidgene_core::types::Media>,
    media_links: Vec<oxidgene_core::types::MediaLink>,
    vignettes: Vec<oxidgene_core::types::Vignette>,
    notes: Vec<oxidgene_core::types::Note>,
    gedcom_kept: Vec<oxidgene_core::types::GedcomKept>,
    /// The persons written as placeholders for privacy.
    withheld_persons: Vec<Uuid>,
}

impl TreeRecords {
    /// The records as the exporter takes them.
    fn export_records(&self) -> oxidgene_gedcom::export::ExportRecords<'_> {
        oxidgene_gedcom::export::ExportRecords {
            persons: &self.persons,
            person_names: &self.person_names,
            families: &self.families,
            family_spouses: &self.family_spouses,
            family_children: &self.family_children,
            events: &self.events,
            event_witnesses: &self.event_witnesses,
            places: &self.places,
            sources: &self.sources,
            repositories: &self.repositories,
            source_repositories: &self.source_repositories,
            citations: &self.citations,
            media: &self.media,
            media_links: &self.media_links,
            vignettes: &self.vignettes,
            notes: &self.notes,
            gedcom_kept: &self.gedcom_kept,
            withheld_persons: &self.withheld_persons,
        }
    }

    async fn load(db: &DatabaseConnection, tree_id: Uuid) -> Result<Self, OxidGeneError> {
        let mut records = Self::default();
        records.load_lineage(db, tree_id).await?;
        records.load_events(db, tree_id).await?;
        records.load_documentation(db, tree_id).await?;
        records.gedcom_kept = GedcomKeptRepo::list_by_tree(db, tree_id).await?;
        Ok(records)
    }

    /// The persons, their names, the families and their members.
    async fn load_lineage(
        &mut self,
        db: &DatabaseConnection,
        tree_id: Uuid,
    ) -> Result<(), OxidGeneError> {
        self.persons = PersonRepo::list_all(db, tree_id).await?;
        let person_ids: Vec<_> = self.persons.iter().map(|p| p.id).collect();
        self.person_names = PersonNameRepo::list_by_persons(db, &person_ids).await?;
        self.families = FamilyRepo::list_all(db, tree_id).await?;
        let family_ids: Vec<_> = self.families.iter().map(|f| f.id).collect();
        self.family_spouses = FamilySpouseRepo::list_by_families(db, &family_ids).await?;
        self.family_children = FamilyChildRepo::list_by_families(db, &family_ids).await?;
        Ok(())
    }

    /// The events, their witnesses, and the places.
    async fn load_events(
        &mut self,
        db: &DatabaseConnection,
        tree_id: Uuid,
    ) -> Result<(), OxidGeneError> {
        self.events = EventRepo::list_all(db, tree_id).await?;
        let event_ids: Vec<_> = self.events.iter().map(|e| e.id).collect();
        self.event_witnesses = EventWitnessRepo::list_by_events(db, &event_ids).await?;
        self.places = PlaceRepo::list_all(db, tree_id).await?;
        Ok(())
    }

    /// The sources and citations, the media with their links and crops, and
    /// the notes.
    async fn load_documentation(
        &mut self,
        db: &DatabaseConnection,
        tree_id: Uuid,
    ) -> Result<(), OxidGeneError> {
        self.sources = SourceRepo::list_all(db, tree_id).await?;
        let source_ids: Vec<_> = self.sources.iter().map(|s| s.id).collect();
        self.citations = CitationRepo::list_by_sources(db, &source_ids).await?;
        self.repositories = RepositoryRepo::list_all(db, tree_id).await?;
        self.source_repositories = SourceRepositoryRepo::list_by_sources(db, &source_ids).await?;
        self.media = MediaRepo::list_all(db, tree_id).await?;
        let media_ids: Vec<_> = self.media.iter().map(|m| m.id).collect();
        self.media_links = MediaLinkRepo::list_by_medias(db, &media_ids).await?;
        self.vignettes = VignetteRepo::list_for_medias(db, &media_ids).await?;
        self.notes = NoteRepo::list_all(db, tree_id).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::MediaStore as _;

    /// A content key of a fictitious tree.
    fn key(digest_start: &str) -> String {
        let digest = format!("{digest_start:0<64}");
        format!(
            "{}/{}/{}/{digest}.jpg",
            Uuid::now_v7(),
            &digest[0..2],
            &digest[2..4]
        )
    }

    #[tokio::test]
    async fn an_absent_medium_is_left_out_and_an_unreadable_one_fails_the_export() {
        let root = tempfile::tempdir().expect("creates media root");
        let store = crate::media::store::FsStore::new(root.path());
        let stored = key("ab");
        let stored_file = tempfile::NamedTempFile::new().expect("creates medium");
        std::fs::write(stored_file.path(), b"fictitious scan").expect("writes medium");
        store
            .put_file(&stored, stored_file.path())
            .await
            .expect("stores medium");
        let scratch = tempfile::tempdir().expect("creates scratch");
        let archive_path = scratch.path().join("export.gdz");
        let media = vec![
            (stored, "media/kept.jpg".to_owned()),
            (key("cd"), "media/absent.jpg".to_owned()),
        ];
        let mut progress = Vec::new();
        let mut archive = Box::new(
            oxidgene_gedcom::export::GedzipFileWriter::create(&archive_path)
                .expect("creates the archive"),
        );
        let media_paths = HashMap::new();
        oxidgene_gedcom::export::write_gedzip_gedcom(
            &oxidgene_gedcom::export::ExportRecords::default(),
            &oxidgene_gedcom::export::ExportOptions {
                choices: ExportChoices::default(),
                target: oxidgene_gedcom::export::ExportTarget::Gedzip {
                    media_paths: &media_paths,
                },
                self_person_id: None,
                submitter: oxidgene_gedcom::export::SubmitterSettings::default(),
            },
            &mut *archive,
            &scratch.path().join("spill"),
        )
        .expect("writes gedcom.ged");
        let archive = add_gedzip_media(
            &store,
            archive,
            &scratch.path().join("medium"),
            &media,
            |done| {
                progress.push(done);
                async { Ok(()) }
            },
        )
        .await
        .expect("an absent medium is no failure");
        assert_eq!(progress, [1, 2]);
        archive.finish().expect("finishes the archive");
        let mut reader = oxidged_archive(&archive_path);
        assert_eq!(reader.media_files(), ["media/kept.jpg"]);
        assert_eq!(
            reader.read_media_file("media/kept.jpg").expect("reads it"),
            b"fictitious scan"
        );

        // A store that cannot read a medium it holds: here a directory where
        // its bytes should be, as an unreachable bucket or a refused read.
        let unreadable = key("ef");
        std::fs::create_dir_all(root.path().join(&unreadable)).expect("makes it unreadable");
        let media = vec![(unreadable, "media/unreadable.jpg".to_owned())];
        let archive = Box::new(
            oxidgene_gedcom::export::GedzipFileWriter::create(&scratch.path().join("failed.gdz"))
                .expect("creates the archive"),
        );
        let failed = add_gedzip_media(
            &store,
            archive,
            &scratch.path().join("medium"),
            &media,
            |_| async { Ok(()) },
        )
        .await;
        assert!(failed.is_err());
    }

    /// The archive at `path`, read as an import reads one.
    fn oxidged_archive(path: &Path) -> oxidgene_gedcom::import::GedzipArchive<std::fs::File> {
        let file = std::fs::File::open(path).expect("opens the archive");
        oxidgene_gedcom::import::open_gedzip(
            file,
            &oxidgene_gedcom::import::GedzipLimits::default(),
        )
        .expect("reads the archive")
    }
}
