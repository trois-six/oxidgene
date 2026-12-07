//! A file import streamed into the database.
//!
//! The file is read on a blocking thread, one record at a time
//! (`oxidgene_gedcom::import::engine`), and its batches cross a bounded
//! channel to the job's transaction, which writes each and lets it go: what
//! the import holds is a batch or two, never the tree. Its kept GEDCOM, or
//! a GeneWeb file's Geneanet identities, follow the rows down the same
//! channel once they are all read, and the media of a GEDZIP are copied
//! from the archive to the store as the batch naming them is written, one
//! file at a time.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use chrono::Utc;
use oxidgene_core::OxidGeneError;
use oxidgene_core::types::{Family, GedcomKept};
use oxidgene_db::entities::{place, record_tag};
use oxidgene_db::repo::{GedcomKeptRepo, GeneanetIdentity, GeneanetRepo, TreeRepo, db_err};
use oxidgene_gedcom::ImportResult;
use oxidgene_gedcom::import::engine::{self, ImportBatch, Stopped, StreamError};
use oxidgene_gedcom::import::{GedzipArchive, GedzipLimits};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter};
use tracing::Instrument as _;
use uuid::Uuid;

use super::{FileImportPhase, FileImportProgress, ImportSummary, MediaCounts};
use crate::media::MediaStore;
use crate::service::background_job::reader_failure;

/// The batches a reader converts ahead of the writer: what bounds the
/// records held between the two.
const BATCHES_AHEAD: usize = 2;

/// The file a streamed import reads.
#[derive(Debug)]
pub(crate) enum ImportFile {
    /// A GEDCOM text.
    Gedcom(PathBuf),
    /// A GEDZIP archive, read within its limits.
    Gedzip(PathBuf, GedzipLimits),
    /// A GEDCOM converted from another format, a GeneWeb `.gw`, with the
    /// converter's warnings and each person's GeneWeb key, by position
    /// (`None` for a person GeneWeb names by no key). Its structures are the
    /// converter's: nothing is kept of them.
    Converted(PathBuf, Vec<String>, Vec<Option<String>>),
    /// A reader that panics, standing in for one a crafted file crashes.
    #[cfg(test)]
    Panicking,
}

impl ImportFile {
    /// The format, as the logs name it.
    const fn format(&self) -> &'static str {
        match self {
            Self::Gedcom(_) => "gedcom",
            Self::Gedzip(..) => "gedzip",
            Self::Converted(..) => "geneweb",
            #[cfg(test)]
            Self::Panicking => "test-panic",
        }
    }
}

/// What the reader hands the writer.
enum Message {
    Batch(Box<ImportBatch>),
    Kept(Vec<GedcomKept>),
    /// The Geneanet identities of a GeneWeb file's persons, once every
    /// person is written.
    Identities(Vec<GeneanetIdentity>),
}

/// Import `file` into tree `tree_id` on `db`, a transaction the caller
/// ends, storing a GEDZIP's media in `store` through files of `scratch`.
/// `progress` hears of each batch written, and stops the import at a
/// cancellation between two.
pub(crate) async fn stream_import(
    db: &impl ConnectionTrait,
    store: &dyn MediaStore,
    tree_id: Uuid,
    file: ImportFile,
    scratch: &Path,
    progress: &FileImportProgress,
) -> Result<ImportSummary, OxidGeneError> {
    progress.enter(FileImportPhase::Parsing);
    let format = file.format();
    let archive = match &file {
        ImportFile::Gedzip(path, limits) => Some(open_media(path.clone(), *limits).await?),
        _ => None,
    };
    let mut warnings = match &file {
        ImportFile::Converted(_, warnings, _) => warnings.clone(),
        _ => Vec::new(),
    };

    let (sender, mut receiver) = tokio::sync::mpsc::channel::<Message>(BATCHES_AHEAD);
    let span = tracing::info_span!("import.parse", import.format = format);
    let reader = crate::service::blocking::spawn_in(span, move || read(file, tree_id, &sender));

    let mut writer = Writer {
        store,
        tree_id,
        scratch,
        progress,
        archive,
        summary: ImportSummary::default(),
        media_rows: Vec::new(),
        referenced: HashSet::new(),
        started: false,
    };
    let persist_span = tracing::info_span!("import.persist");
    let written = async {
        while let Some(message) = receiver.recv().await {
            progress.check_cancelled()?;
            match message {
                Message::Batch(batch) => writer.write(db, *batch).await?,
                Message::Kept(rows) => GedcomKeptRepo::insert_many(db, &rows).await?,
                Message::Identities(rows) => GeneanetRepo::insert_identities(db, rows).await?,
            }
        }
        Ok::<(), OxidGeneError>(())
    }
    .instrument(persist_span)
    .await;
    // A writer that failed stops the reader at its next batch.
    drop(receiver);
    let read = reader.await.map_err(|error| reader_failure(format, &error));
    written?;
    match read? {
        Ok(()) => {}
        Err(StreamError::Read(error)) => return Err(error.into()),
        Err(StreamError::Stopped) => {
            return Err(OxidGeneError::Internal("the import reader stopped".into()));
        }
    }

    if let Some(archive) = &writer.archive {
        let unreferenced = oxidgene_gedcom::import::unreferenced_files(
            archive,
            writer.referenced.iter().map(String::as_str),
        );
        warnings.extend(oxidgene_gedcom::import::unreferenced_files_warning(
            unreferenced,
        ));
    }
    let mut summary = writer.summary;
    summary.media = MediaCounts::of_rows(writer.media_rows);
    warnings.append(&mut summary.warnings);
    summary.warnings = warnings;
    Ok(summary)
}

/// Read `file` on the blocking thread it runs on, sending its batches, then
/// what it keeps, through `sender`.
fn read(
    file: ImportFile,
    tree_id: Uuid,
    sender: &tokio::sync::mpsc::Sender<Message>,
) -> Result<(), StreamError> {
    let mut sink = |batch: ImportBatch| {
        sender
            .blocking_send(Message::Batch(Box::new(batch)))
            .map_err(|_| Stopped)
    };
    let mut keep_sink = |rows: Vec<GedcomKept>| {
        if rows.is_empty() {
            return Ok(());
        }
        sender
            .blocking_send(Message::Kept(rows))
            .map_err(|_| Stopped)
    };
    let kept_warnings = |warnings: Vec<String>| {
        if warnings.is_empty() {
            return Ok(());
        }
        let mut batch = ImportBatch::default();
        batch.result.tree_id = tree_id;
        batch.result.warnings = warnings;
        sender
            .blocking_send(Message::Batch(Box::new(batch)))
            .map_err(|_| StreamError::Stopped)
    };
    match file {
        ImportFile::Gedcom(path) => {
            let mut source = engine::FileSource(path);
            let mut importer = engine::stream(&mut source, tree_id, &mut sink)?;
            let warnings = importer.keep(&mut source, &mut keep_sink)?;
            kept_warnings(warnings)
        }
        ImportFile::Gedzip(path, limits) => {
            let mut source = engine::GedzipSource::open(&path, &limits)?;
            let mut importer = engine::stream(&mut source, tree_id, &mut sink)?;
            let warnings = importer.keep(&mut source, &mut keep_sink)?;
            kept_warnings(warnings)
        }
        ImportFile::Converted(path, _, keys) => {
            let mut source = engine::FileSource(path);
            let importer = engine::stream(&mut source, tree_id, &mut sink)?;
            let identities =
                crate::service::geneanet::person_identities(tree_id, keys, importer.person_ids());
            if identities.is_empty() {
                return Ok(());
            }
            sender
                .blocking_send(Message::Identities(identities))
                .map_err(|_| StreamError::Stopped)
        }
        #[cfg(test)]
        ImportFile::Panicking => panic!("a reader crashed"),
    }
}

/// The GEDZIP at `path` opened for its media, each refused past its bound
/// as it inflates.
async fn open_media(
    path: PathBuf,
    limits: GedzipLimits,
) -> Result<GedzipArchive<std::fs::File>, OxidGeneError> {
    let span = tracing::info_span!("import.media", import.format = "gedzip");
    crate::service::blocking::run(span, move || {
        let file = std::fs::File::open(&path)?;
        let archive = oxidgene_gedcom::import::open_gedzip(file, &limits)?;
        Ok::<_, OxidGeneError>(archive.max_entry_size(limits.media_bytes))
    })
    .await?
}

/// What writes the batches of one import: where its media go, and what it
/// keeps across batches — the summary, the media rows to count, and the
/// archive entries a medium named.
struct Writer<'a> {
    store: &'a dyn MediaStore,
    tree_id: Uuid,
    scratch: &'a Path,
    progress: &'a FileImportProgress,
    /// The GEDZIP the media are read from; lent to the blocking pool while
    /// a file is copied out of it.
    archive: Option<GedzipArchive<std::fs::File>>,
    summary: ImportSummary,
    media_rows: Vec<(Uuid, Option<Uuid>)>,
    referenced: HashSet<String>,
    started: bool,
}

impl Writer<'_> {
    /// Write `batch`: its media first, then its rows.
    async fn write(
        &mut self,
        db: &impl ConnectionTrait,
        mut batch: ImportBatch,
    ) -> Result<(), OxidGeneError> {
        let progress = self.progress;
        if !self.started {
            self.started = true;
            progress.begin(FileImportPhase::Database, batch.to_convert);
        }
        if self.archive.is_some() && !batch.files.is_empty() {
            progress.enter(FileImportPhase::Media);
            self.store_media(&mut batch).await?;
            progress.enter(FileImportPhase::Database);
        }
        let records = batch.records;
        persist_batch_in(
            db,
            batch,
            &mut self.summary,
            &mut self.media_rows,
            &mut |_| progress.check_cancelled(),
        )
        .await?;
        progress.advance_by(records);
        Ok(())
    }

    /// Copy the media files of `batch` out of the archive into the store,
    /// each through a file of the scratch directory, and give its pages
    /// what storing them determined.
    async fn store_media(&mut self, batch: &mut ImportBatch) -> Result<(), OxidGeneError> {
        let warnings = &mut batch.result.warnings;
        for (media_id, file_path) in std::mem::take(&mut batch.files) {
            self.progress.check_cancelled()?;
            let Some(entry) = self
                .archive
                .as_ref()
                .and_then(|archive| archive.find_entry(&file_path))
                .map(str::to_owned)
            else {
                warnings.push(oxidgene_gedcom::import::unheld_file_warning(&file_path));
                continue;
            };
            self.referenced.insert(entry.clone());
            let target = self.scratch.join(format!("medium-{media_id}"));
            if let Err(error) = copy_entry(&mut self.archive, &entry, &target).await {
                warnings.push(format!(
                    "GEDZIP: '{entry}' could not be read out of the archive: {error}"
                ));
                continue;
            }
            let Some(page) = batch.result.media.iter_mut().find(|m| m.id == media_id) else {
                continue;
            };
            let display_name = if page.file_name.is_empty() {
                "upload".to_owned()
            } else {
                page.file_name.clone()
            };
            let stored =
                crate::media::ingest_file(self.store, self.tree_id, &display_name, &target).await;
            let _ = tokio::fs::remove_file(&target).await;
            match stored {
                Ok(ingested) => super::apply_ingested_media(page, ingested),
                // Past the tree's quota no further medium fits: the import
                // fails here rather than inflate the rest of the archive.
                Err(error @ OxidGeneError::QuotaExceeded) => return Err(error),
                Err(error) => {
                    warnings.push(format!("GEDZIP: '{display_name}' was not stored: {error}"))
                }
            }
        }
        Ok(())
    }
}

/// Copy entry `name` of the archive in `slot` to the file at `target`, as
/// it inflates: on the blocking pool, the archive lent for the copy.
async fn copy_entry(
    slot: &mut Option<GedzipArchive<std::fs::File>>,
    name: &str,
    target: &Path,
) -> Result<(), String> {
    let lent = slot
        .take()
        .ok_or_else(|| "the archive could not be read again".to_owned())?;
    let name = name.to_owned();
    let target = target.to_owned();
    let (returned, copied) = crate::service::blocking::spawn(move || {
        let mut lent = lent;
        let copied = (|| -> Result<u64, String> {
            let mut entry = lent
                .open_media_file(&name)
                .map_err(|error| error.to_string())?;
            let mut out = std::fs::File::create(&target).map_err(|error| error.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|error| error.to_string())
        })();
        (lent, copied)
    })
    .await
    .map_err(|error| error.to_string())?;
    *slot = Some(returned);
    copied.map(drop)
}

/// Write the rows of `batch` on `db`, counting them into `summary`.
/// `on_inserted` hears of each chunk of rows written; its `Err`, a
/// cancellation, stops the import there.
async fn persist_batch_in(
    db: &impl ConnectionTrait,
    batch: ImportBatch,
    summary: &mut ImportSummary,
    media_rows: &mut Vec<(Uuid, Option<Uuid>)>,
    on_inserted: &mut impl FnMut(usize) -> Result<(), OxidGeneError>,
) -> Result<(), OxidGeneError> {
    let ImportBatch {
        result,
        changed_places,
        family_tags,
        ..
    } = batch;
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
    super::insert_rows(db, &result, now, on_inserted).await?;
    write_changed(db, &result, changed_places, family_tags).await?;

    summary.persons_count += result.persons.len();
    summary.families_count += result.families.len();
    summary.events_count += result.events.len();
    summary.sources_count += result.sources.len();
    summary.places_count += result.places.len();
    summary.notes_count += result.notes.len();
    media_rows.extend(result.media.iter().map(|m| (m.id, m.parent_media_id)));
    summary.warnings.extend(result.warnings);
    Ok(())
}

/// Write what a batch changes of the rows earlier batches wrote: the
/// places a later record gave coordinates or tags, rewritten whole, and the
/// tags of families read after their rows.
async fn write_changed(
    db: &impl ConnectionTrait,
    result: &ImportResult,
    changed_places: Vec<oxidgene_core::types::Place>,
    family_tags: Vec<(Uuid, Vec<oxidgene_core::types::TagRef>)>,
) -> Result<(), OxidGeneError> {
    if changed_places.is_empty() && family_tags.is_empty() {
        return Ok(());
    }
    for changed in &changed_places {
        place::Entity::update_many()
            .col_expr(place::Column::Latitude, changed.latitude.into())
            .col_expr(place::Column::Longitude, changed.longitude.into())
            .filter(place::Column::Id.eq(changed.id))
            .exec(db)
            .await
            .map_err(db_err)?;
    }
    let ids: Vec<Uuid> = changed_places.iter().map(|p| p.id).collect();
    if !ids.is_empty() {
        record_tag::Entity::delete_many()
            .filter(record_tag::Column::PlaceId.is_in(ids))
            .exec(db)
            .await
            .map_err(db_err)?;
    }
    let now = Utc::now();
    let mut tagged = ImportResult::default();
    tagged.tree_id = result.tree_id;
    tagged.tags.clone_from(&result.tags);
    tagged.places = changed_places;
    tagged.families = family_tags
        .into_iter()
        .map(|(id, tags)| Family {
            tags,
            id,
            tree_id: result.tree_id,
            privacy: oxidgene_core::Privacy::default(),
            created_at: now,
            updated_at: now,
        })
        .collect();
    super::insert_tags(db, &tagged, now).await
}
