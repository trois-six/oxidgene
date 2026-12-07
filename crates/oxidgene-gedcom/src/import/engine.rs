//! The import, one record at a time.
//!
//! A GEDCOM is read by [`GedcomStreamParser`], which holds one record at a
//! time, and converted in batches of [`CHUNK_RECORDS`] records, each batch
//! handed to a sink as soon as it is converted: an import job writes it to
//! the database and lets it go, so that what the import holds does not grow
//! with the tree. What it does hold is the identifier of every record, and
//! the few things a record converts against that another record holds: the
//! text of the shared notes, the places and the tag vocabulary.
//!
//! The file is read several times, which only a text that can be read again
//! permits ([`GedcomSource`]):
//!
//! 1. a first reading gives every record its identifier, by its xref, so
//!    that a pointer resolves whatever the order of the file; it leaves out
//!    a record whose xref an earlier record of its type holds, and reads the
//!    shared notes, the submitter and how an OxidGene file splits a
//!    document over several `OBJE` records;
//! 2. the records a person or a family points at are converted: the
//!    repositories, sources and media, the places of the `_OXIDGENE_PLACE`
//!    records, and the families' own rows, so that every row a later batch
//!    names is written before it;
//! 3. the persons, with everything they hold;
//! 4. the families' members, events and what they hold, with the links
//!    only a person's record states (an individual's `FAMC` or `FAMS` the
//!    family does not list, an `ASSO` to a family) held from the persons'
//!    reading until their family's.
//!
//! A row that names a record a later batch writes — a source's repository,
//! a witness or an identified person not read yet — is held until that
//! record is written. A place a later record gives coordinates or tags is
//! written again at the end ([`ImportBatch::changed_places`]).

use std::io::BufRead;

use oxidged::GedcomStreamParser;
use oxidged::stream::StreamedRecord;

use super::*;

/// The records converted in one batch.
pub const CHUNK_RECORDS: usize = 500;

/// A GEDCOM text that can be read from its start as many times as asked.
pub trait GedcomSource {
    /// A reader of the text, from its start.
    ///
    /// # Errors
    ///
    /// [`GedzipReadError`] when the text cannot be opened.
    fn open(&mut self) -> Result<Box<dyn BufRead + '_>, GedzipReadError>;

    /// The size past which the text is refused as it is read, if any.
    fn limit(&self) -> Option<u64> {
        None
    }
}

/// A GEDCOM text held in memory.
pub struct BytesSource<'a>(pub &'a [u8]);

impl GedcomSource for BytesSource<'_> {
    fn open(&mut self) -> Result<Box<dyn BufRead + '_>, GedzipReadError> {
        Ok(Box::new(self.0))
    }
}

/// A GEDCOM file on disk.
pub struct FileSource(pub std::path::PathBuf);

impl GedcomSource for FileSource {
    fn open(&mut self) -> Result<Box<dyn BufRead + '_>, GedzipReadError> {
        let file = std::fs::File::open(&self.0)
            .map_err(|error| GedzipReadError::Gedcom(GedcomError::Io(error)))?;
        Ok(Box::new(std::io::BufReader::new(file)))
    }
}

/// The `gedcom.ged` of a GEDZIP, read as it inflates, refused once it
/// passes its bound whatever size the archive declares.
pub struct GedzipSource<R: Read + Seek> {
    archive: GedzipArchive<R>,
    limit: u64,
}

impl GedzipSource<std::fs::File> {
    /// The `gedcom.ged` of the GEDZIP at `path`, opened within `limits`
    /// ([`open_gedzip`]).
    ///
    /// # Errors
    ///
    /// [`GedzipReadError`] when the file cannot be opened, is no readable
    /// ZIP or holds more entries than the limit.
    pub fn open(path: &std::path::Path, limits: &GedzipLimits) -> Result<Self, GedzipReadError> {
        let file = std::fs::File::open(path)
            .map_err(|error| GedzipReadError::Gedcom(GedcomError::Io(error)))?;
        Ok(Self::new(open_gedzip(file, limits)?, limits.gedcom_bytes))
    }
}

impl<R: Read + Seek> GedzipSource<R> {
    /// The `gedcom.ged` of `archive`, within `limit` bytes.
    #[must_use]
    pub fn new(archive: GedzipArchive<R>, limit: u64) -> Self {
        Self {
            archive: archive.max_entry_size(limit),
            limit,
        }
    }

    /// The archive, to read its media.
    #[must_use]
    pub fn into_archive(self) -> GedzipArchive<R> {
        self.archive
    }
}

impl<R: Read + Seek> GedcomSource for GedzipSource<R> {
    fn open(&mut self) -> Result<Box<dyn BufRead + '_>, GedzipReadError> {
        let limit = self.limit;
        let entry = self.archive.open_gedcom().map_err(|error| match error {
            GedzipError::EntryTooLarge { .. } => GedzipReadError::GedcomTooLarge { limit },
            error => GedzipReadError::Archive(error),
        })?;
        Ok(Box::new(std::io::BufReader::new(entry)))
    }

    fn limit(&self) -> Option<u64> {
        Some(self.limit)
    }
}

/// Why a streamed import ended before its end.
#[derive(Debug, thiserror::Error)]
pub enum StreamError {
    /// The text could not be read.
    #[error(transparent)]
    Read(#[from] GedzipReadError),
    /// The sink asked the import to stop.
    #[error("the import was stopped")]
    Stopped,
}

impl StreamError {
    /// The read error, for a sink that never stops.
    #[must_use]
    pub fn into_read(self) -> GedzipReadError {
        match self {
            Self::Read(error) => error,
            Self::Stopped => GedzipReadError::Gedcom(GedcomError::Io(std::io::Error::other(
                "the import was stopped",
            ))),
        }
    }
}

/// What a sink answers to stop the import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stopped;

impl From<Stopped> for StreamError {
    fn from(_: Stopped) -> Self {
        Self::Stopped
    }
}

/// One batch of a streamed import, ready to be written.
#[derive(Debug, Default)]
pub struct ImportBatch {
    /// The rows of the batch. Its tag vocabulary is the file's as read so
    /// far, of which the rows carry some.
    pub result: ImportResult,
    /// How many records of the file the batch converted.
    pub records: usize,
    /// How many records the import converts in all, as [`Self::records`]
    /// counts them: what a progress counts up to.
    pub to_convert: usize,
    /// The pages of the batch that name a file an archive may hold, by id,
    /// with the `FILE` that names it: not a document, a URL or a medium an
    /// OxidGene GEDZIP keeps as an extension.
    pub files: Vec<(Uuid, String)>,
    /// Places an earlier batch wrote that a later record gave coordinates or
    /// tags, in their final state.
    pub changed_places: Vec<Place>,
    /// The tags of the families an earlier batch wrote, read with their
    /// members: a family's row is written before the persons, its tags
    /// read after theirs, in the order the vocabulary takes its spellings.
    pub family_tags: Vec<(Uuid, Vec<TagRef>)>,
}

impl ImportBatch {
    fn is_empty(&self) -> bool {
        let r = &self.result;
        let held = [
            self.records,
            self.changed_places.len(),
            self.family_tags.len(),
            r.warnings.len(),
            usize::from(r.submitter.is_some()),
            r.persons.len(),
            r.families.len(),
            r.events.len(),
            r.places.len(),
            r.sources.len(),
            r.repositories.len(),
            r.source_repositories.len(),
            r.media.len(),
            r.notes.len(),
            r.citations.len(),
            r.media_links.len(),
            r.vignettes.len(),
            r.event_witnesses.len(),
            r.family_children.len(),
            r.family_spouses.len(),
            r.person_names.len(),
        ];
        held.iter().all(|&count| count == 0)
    }
}

/// Read every record of `source`, in order, handing each to `each`.
fn each_record(
    source: &mut dyn GedcomSource,
    each: &mut dyn FnMut(StreamedRecord) -> Result<(), StreamError>,
) -> Result<(), StreamError> {
    let limit = source.limit();
    let read_error = |error: GedcomError| -> StreamError {
        let too_large = match &error {
            GedcomError::Gedzip(GedzipError::EntryTooLarge { .. }) => true,
            GedcomError::Io(io) => io.kind() == std::io::ErrorKind::FileTooLarge,
            _ => false,
        };
        match limit {
            Some(limit) if too_large => GedzipReadError::GedcomTooLarge { limit }.into(),
            _ => GedzipReadError::Gedcom(error).into(),
        }
    };
    let reader = source.open()?;
    let parser = GedcomStreamParser::new(reader).map_err(read_error)?;
    for record in parser {
        each(record.map_err(read_error)?)?;
    }
    Ok(())
}

/// The reading a record is converted in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pass {
    /// Repositories, sources, media, `_OXIDGENE_PLACE` records and the
    /// families' own rows.
    Records,
    Individuals,
    Families,
}

/// What the first reading of a file learns ([`Index::read`]).
#[derive(Default)]
struct Index {
    header: Option<StreamedRecord>,
    submitter_xref: Option<String>,
    submitter: Option<crate::ImportedSubmitter>,
    individuals: HashMap<String, Uuid>,
    families: HashMap<String, Uuid>,
    sources: HashMap<String, Uuid>,
    repositories: HashMap<String, Uuid>,
    notes: HashMap<String, Uuid>,
    shared_notes: HashMap<String, String>,
    shared_note_tags: HashMap<String, Vec<TagExtension>>,
    /// The `OBJE` records, and the media an OxidGene GEDZIP keeps as
    /// `_OXIDGENE_OBJE` records with their position among them, in order.
    multimedia: Vec<String>,
    multimedia_seen: HashSet<String>,
    kept_media: Vec<(Option<usize>, String)>,
    kept_xrefs: Vec<String>,
    /// The `_OXIDGENE_DOC` of each record holding one: its token and page
    /// index, by xref, in the order read.
    documents: Vec<(String, String, i32)>,
    /// The tags and the metadata a record of a document writes.
    document_tags: HashMap<String, Vec<TagExtension>>,
    document_meta: HashMap<String, crate::DocumentMetadataExtension>,
    /// The records of other types with an xref, which only kept GEDCOM
    /// holds.
    others: HashMap<String, Uuid>,
    /// The lines of the records left out: a second record of an xref.
    skipped: HashSet<u32>,
    warnings: Vec<String>,
    /// The records each reading converts.
    counts: [usize; 3],
}

impl Index {
    /// Read `source` once for what [`Index`] holds.
    fn read(source: &mut dyn GedcomSource) -> Result<Self, StreamError> {
        let mut index = Self::default();
        each_record(source, &mut |record| {
            index.add(record);
            Ok(())
        })?;
        Ok(index)
    }

    fn add(&mut self, record: StreamedRecord) {
        if let RecordRef::Header(header) = record.record() {
            if self.header.is_none() {
                self.submitter_xref = header
                    .header()
                    .submitter
                    .map(|xref| record.store().xref(xref).to_owned());
                self.header = Some(record);
            }
            return;
        }
        let line = record.line();
        let st = record.store();
        let view = record.record();
        let xref = view.xref().map(|xref| st.xref(xref).to_owned());
        let Some(xref) = xref else {
            if let Some(pass) = pass_of(view) {
                self.counts[pass as usize] += 1;
            }
            return;
        };
        let (map, kind) = match view {
            RecordRef::Individual(_) => (&mut self.individuals, "Individual"),
            RecordRef::Family(_) => (&mut self.families, "Family"),
            RecordRef::Source(_) => (&mut self.sources, "Source"),
            RecordRef::Repository(_) => (&mut self.repositories, "Repository"),
            RecordRef::Note(_) => (&mut self.notes, "Shared note"),
            RecordRef::Multimedia(_) => {
                if !self.multimedia_seen.insert(xref.clone()) {
                    self.skip(line, "Multimedia object", &xref);
                    return;
                }
                self.multimedia.push(xref.clone());
                self.read_document(&xref, view);
                self.counts[Pass::Records as usize] += 1;
                return;
            }
            RecordRef::Other(node) if node.tag() == crate::export::KEPT_MEDIA_TAG => {
                let position = node
                    .children()
                    .into_iter()
                    .filter(|child| child.tag() == crate::export::POSITION_TAG)
                    .find_map(|child| node_text(child)?.trim().parse().ok());
                if !self.multimedia_seen.insert(xref.clone()) {
                    self.skip(line, "Multimedia object", &xref);
                    return;
                }
                self.kept_media.push((position, xref.clone()));
                self.kept_xrefs.push(xref.clone());
                self.read_document(&xref, view);
                self.counts[Pass::Records as usize] += 1;
                return;
            }
            RecordRef::Submitter(submitter) => {
                if self.submitter_xref.as_deref() == Some(xref.as_str()) && self.submitter.is_none()
                {
                    self.submitter = imported_submitter(submitter);
                }
                self.others.entry(xref).or_insert_with(Uuid::now_v7);
                return;
            }
            _ => {
                if let Some(pass) = pass_of(view) {
                    self.counts[pass as usize] += 1;
                }
                self.others.entry(xref).or_insert_with(Uuid::now_v7);
                return;
            }
        };
        if map.contains_key(&xref) {
            self.skip(line, kind, &xref);
            return;
        }
        map.insert(xref.clone(), Uuid::now_v7());
        match view {
            RecordRef::Note(note) => {
                self.shared_notes
                    .insert(xref.clone(), note.text().to_str().into_owned());
                let tags = tag_lines(note.extra(), &mut self.warnings);
                if !tags.is_empty() {
                    self.shared_note_tags.insert(xref, tags);
                }
            }
            RecordRef::Individual(_) => self.counts[Pass::Individuals as usize] += 1,
            RecordRef::Family(_) => self.counts[Pass::Families as usize] += 1,
            _ => self.counts[Pass::Records as usize] += 1,
        }
    }

    /// Leave out the record at `line`, a second record of `xref`.
    fn skip(&mut self, line: u32, kind: &str, xref: &str) {
        self.skipped.insert(line);
        self.warnings.push(format!(
            "{kind} {xref}: a second record with this identifier was left out"
        ));
    }

    /// Read what `record`, an `OBJE` or a kept medium, says of the document
    /// it is a page of (`_OXIDGENE_DOC`), if any.
    fn read_document(&mut self, xref: &str, record: RecordRef<'_>) {
        let extra: Vec<View<'_, Node>> = match record {
            RecordRef::Multimedia(mm) => mm.extra().into_iter().collect(),
            RecordRef::Other(node) => node.children().into_iter().collect(),
            _ => return,
        };
        let Some(value) = extra
            .iter()
            .filter(|node| node.tag() == "_OXIDGENE_DOC")
            .find_map(|node| node_text(*node))
        else {
            return;
        };
        let container = match serde_json::from_str::<DocumentExtension>(&value) {
            Ok(container) if container.version == 1 => container,
            Ok(container) => {
                self.warnings.push(format!(
                    "Media {xref}: unsupported OxidGene document version {}",
                    container.version
                ));
                return;
            }
            Err(err) => {
                self.warnings.push(format!(
                    "Media {xref}: invalid OxidGene document metadata: {err}"
                ));
                return;
            }
        };
        let tags: Vec<TagExtension> = extra
            .iter()
            .filter(|node| node.tag() == crate::export::TAG_TAG)
            .filter_map(|node| {
                let value = node_text(*node)?;
                serde_json::from_str(&value).ok()
            })
            .collect();
        if !tags.is_empty() {
            self.document_tags.insert(xref.to_owned(), tags);
        }
        if let Some(meta) = container.meta {
            self.document_meta.insert(xref.to_owned(), meta);
        }
        self.documents
            .push((xref.to_owned(), container.doc, container.index));
    }

    /// The conversion context: the ids of the media in the order a
    /// restoration of the kept media gives them, and the pages of each
    /// document split over several records.
    fn context(&mut self, tree_id: Uuid) -> ImportContext {
        let mut order: Vec<String> = std::mem::take(&mut self.multimedia);
        insert_at_positions(&mut order, std::mem::take(&mut self.kept_media));
        let mut media_map: HashMap<String, Uuid> = order
            .iter()
            .map(|xref| (xref.clone(), Uuid::now_v7()))
            .collect();
        let page_map: HashMap<String, Uuid> = order
            .iter()
            .map(|xref| (xref.clone(), Uuid::now_v7()))
            .collect();

        let mut by_token: HashMap<String, Vec<(i32, usize, String)>> = HashMap::new();
        for (ordinal, (xref, token, page_index)) in self.documents.drain(..).enumerate() {
            by_token
                .entry(token)
                .or_default()
                .push((page_index, ordinal, xref));
        }
        let mut document_pages = HashMap::new();
        for (token, mut pages) in by_token {
            pages.sort();
            let Some(keeper) = pages.first().map(|(_, _, xref)| xref.clone()) else {
                continue;
            };
            let Some(&document_id) = media_map.get(&keeper) else {
                continue;
            };
            let meta = pages
                .iter()
                .find_map(|(_, _, xref)| self.document_meta.remove(xref));
            let tags: Vec<TagExtension> = pages
                .iter()
                .filter_map(|(_, _, xref)| self.document_tags.remove(xref))
                .flatten()
                .collect();
            let page_count = i32::try_from(pages.len()).unwrap_or(i32::MAX);
            let mut keeper_part = Some(DocumentKeeper { meta, tags });
            for (rank, (_, _, xref)) in pages.into_iter().enumerate() {
                media_map.insert(xref.clone(), document_id);
                document_pages.insert(
                    xref,
                    DocumentPage {
                        token: token.clone(),
                        page_index: i32::try_from(rank).unwrap_or(i32::MAX),
                        page_count,
                        keeper: keeper_part.take(),
                    },
                );
            }
        }

        ImportContext {
            tree_id,
            now: Utc::now(),
            indi_map: std::mem::take(&mut self.individuals),
            fam_map: std::mem::take(&mut self.families),
            source_map: std::mem::take(&mut self.sources),
            note_map: std::mem::take(&mut self.notes),
            media_map,
            page_map,
            document_pages,
            shared_notes: std::mem::take(&mut self.shared_notes),
        }
    }
}

/// The reading a record of this type is converted in; `None` for a record
/// no reading converts.
fn pass_of(record: RecordRef<'_>) -> Option<Pass> {
    match record {
        RecordRef::Individual(_) => Some(Pass::Individuals),
        RecordRef::Family(_) => Some(Pass::Families),
        RecordRef::Source(_) | RecordRef::Repository(_) | RecordRef::Multimedia(_) => {
            Some(Pass::Records)
        }
        RecordRef::Other(node)
            if matches!(
                node.tag(),
                crate::export::PLACE_TAG | crate::export::KEPT_MEDIA_TAG
            ) =>
        {
            Some(Pass::Records)
        }
        _ => None,
    }
}

/// An individual's `FAMC`, held until its family is read.
struct ChildLink {
    person_id: Uuid,
    person_xref: String,
    family_xref: String,
    pedigree: Option<ChildType>,
}

/// An individual's `FAMS`, held until its family is read.
struct SpouseLink {
    person_id: Uuid,
    person_xref: String,
    family_xref: String,
    sex: Sex,
}

/// An individual's `ASSO` to a family, held until the family is read.
#[derive(Clone)]
struct FamilyWitness {
    owner_xref: String,
    owner_person_id: Uuid,
    target: String,
    relation: Option<String>,
}

/// A streamed import under way: what converting the next records needs.
pub struct Importer {
    ctx: ImportContext,
    header: Option<StreamedRecord>,
    skipped: HashSet<u32>,
    counts: [usize; 3],
    others: HashMap<String, Uuid>,
    shared_note_lines: HashMap<Uuid, Vec<TagExtension>>,
    shared_note_tags: HashMap<Uuid, Vec<TagRef>>,
    repositories: RepositoryIndex,
    places: PlaceNames,
    text_sources: HashMap<String, Uuid>,
    /// The pages of the media an OxidGene GEDZIP keeps as extensions, which
    /// name no file of the archive.
    kept_pages: HashSet<Uuid>,
    batch: ImportResult,
    batch_records: usize,
    changes: crate::invariants::Changes,
    written_media: HashSet<Uuid>,
    written_repositories: HashSet<Uuid>,
    written_persons: HashSet<Uuid>,
    held_source_repositories: Vec<SourceRepository>,
    held_witnesses: Vec<EventWitness>,
    held_vignettes: Vec<Vignette>,
    child_links: HashMap<Uuid, Vec<ChildLink>>,
    spouse_links: HashMap<Uuid, Vec<SpouseLink>>,
    family_witnesses: HashMap<Uuid, Vec<FamilyWitness>>,
    /// Later pages of a document whose first page is not read yet, by
    /// document token; and the tokens whose first page is read.
    waiting_pages: HashMap<String, Vec<StreamedRecord>>,
    read_documents: HashSet<String>,
    ready: Vec<StreamedRecord>,
    /// The tag lines of each family whose row is written, read with its
    /// members.
    family_tag_lines: HashMap<Uuid, Vec<TagExtension>>,
    family_tags: Vec<(Uuid, Vec<TagRef>)>,
    /// The documents an OxidGene file splits over several records, which
    /// one record links once.
    grouped_documents: HashSet<Uuid>,
    /// What kept GEDCOM, computed a batch of records at a time once the
    /// rows are written, reads of the records outside the batch
    /// ([`keeping`]).
    beyond: keeping::Beyond,
}

impl Importer {
    /// The UUID each individual of the file was given, by xref: every one
    /// of them is a person the import wrote.
    #[must_use]
    pub fn person_ids(&self) -> &HashMap<String, Uuid> {
        &self.ctx.indi_map
    }

    fn new(mut index: Index, tree_id: Uuid) -> Self {
        let ctx = index.context(tree_id);
        let beyond = keeping::Beyond::new(
            index
                .header
                .as_ref()
                .map_or(GedcomVersion::V5_5_1, StreamedRecord::version),
            index.submitter_xref.take(),
            index.submitter.clone().unwrap_or_default(),
        );
        let shared_note_lines = index
            .shared_note_tags
            .drain()
            .filter_map(|(xref, lines)| Some((*ctx.note_map.get(&xref)?, lines)))
            .collect();
        let kept_pages = index
            .kept_xrefs
            .iter()
            .filter_map(|xref| ctx.page_map.get(xref).copied())
            .collect();
        let repositories = RepositoryIndex {
            by_xref: std::mem::take(&mut index.repositories),
            by_text: HashMap::new(),
        };
        let batch = ImportResult {
            tree_id,
            submitter: index.submitter.take(),
            warnings: std::mem::take(&mut index.warnings),
            ..ImportResult::default()
        };
        let places = PlaceNames::new(tree_id, ctx.now);
        let grouped_documents = ctx
            .document_pages
            .keys()
            .filter_map(|xref| ctx.media_map.get(xref).copied())
            .collect();
        Self {
            ctx,
            header: index.header.take(),
            skipped: std::mem::take(&mut index.skipped),
            counts: index.counts,
            others: std::mem::take(&mut index.others),
            shared_note_lines,
            shared_note_tags: HashMap::new(),
            repositories,
            places,
            text_sources: HashMap::new(),
            kept_pages,
            batch,
            batch_records: 0,
            changes: crate::invariants::Changes::default(),
            written_media: HashSet::new(),
            written_repositories: HashSet::new(),
            written_persons: HashSet::new(),
            held_source_repositories: Vec::new(),
            held_witnesses: Vec::new(),
            held_vignettes: Vec::new(),
            child_links: HashMap::new(),
            spouse_links: HashMap::new(),
            family_witnesses: HashMap::new(),
            waiting_pages: HashMap::new(),
            read_documents: HashSet::new(),
            ready: Vec::new(),
            family_tag_lines: HashMap::new(),
            family_tags: Vec::new(),
            grouped_documents,
            beyond,
        }
    }

    /// How many records the readings convert, as [`ImportBatch::records`]
    /// counts them, for a progress to count: a family is read twice, its own
    /// row before the persons, its members after.
    #[must_use]
    pub fn records_to_convert(&self) -> usize {
        self.records_of(Pass::Records)
            + self.records_of(Pass::Individuals)
            + self.records_of(Pass::Families)
    }

    /// How many records `pass` converts.
    fn records_of(&self, pass: Pass) -> usize {
        match pass {
            Pass::Records => {
                self.counts[Pass::Records as usize] + self.counts[Pass::Families as usize]
            }
            pass => self.counts[pass as usize],
        }
    }

    /// Whether `record` is converted in `pass` now. A later page of a
    /// document whose first page is not read yet waits for it.
    fn takes(&mut self, pass: Pass, record: StreamedRecord) -> Option<StreamedRecord> {
        if self.skipped.contains(&record.line()) {
            return None;
        }
        let read_in = pass_of(record.record());
        let taken =
            read_in == Some(pass) || (pass == Pass::Records && read_in == Some(Pass::Families));
        if !taken {
            return None;
        }
        if pass == Pass::Records {
            let st = record.store();
            let xref = record.record().xref().map(|xref| st.xref(xref).to_owned());
            if let Some(page) = xref.and_then(|xref| self.ctx.document_pages.get(&xref))
                && page.keeper.is_none()
                && !self.read_documents.contains(&page.token)
            {
                let token = page.token.clone();
                self.waiting_pages.entry(token).or_default().push(record);
                return None;
            }
        }
        Some(record)
    }

    /// The pages ready to be read since their document's first page was.
    fn take_ready(&mut self) -> Vec<StreamedRecord> {
        std::mem::take(&mut self.ready)
    }

    /// The records of `chunk` as one dataset, after the file's header so
    /// that they read in the file's version, with the media an OxidGene
    /// GEDZIP keeps as extensions restored.
    fn dataset(&self, chunk: Vec<StreamedRecord>) -> Dataset {
        let mut data: Dataset = self.header.iter().cloned().chain(chunk).collect();
        restore_kept_media(&mut data);
        data
    }

    fn convert(&mut self, pass: Pass, chunk: Vec<StreamedRecord>) {
        self.batch_records += chunk.len();
        let data = self.dataset(chunk);
        match pass {
            Pass::Records => self.convert_records(&data),
            Pass::Individuals => self.convert_individuals(&data),
            Pass::Families => self.convert_families(&data),
        }
    }

    fn convert_records(&mut self, data: &Dataset) {
        let batch = &mut self.batch;
        import_repositories(data, &self.ctx, &self.repositories, batch);
        import_sources(data, &self.ctx, &mut self.repositories, batch);
        import_multimedia(data, &self.ctx, &mut self.places, batch);
        import_oxidgene_media_extensions(data, &self.ctx, batch);
        let st = data.store();
        for fam in data.families() {
            let Some(&id) = fam
                .xref()
                .and_then(|xref| self.ctx.fam_map.get(st.xref(xref)))
            else {
                continue;
            };
            let lines = tag_lines(fam.extra(), &mut batch.warnings);
            if !lines.is_empty() {
                self.family_tag_lines.insert(id, lines);
            }
            batch.families.push(Family {
                tags: Vec::new(),
                id,
                tree_id: self.ctx.tree_id,
                privacy: privacy_from_restriction(st, fam.restriction().as_ref()),
                created_at: self.ctx.now,
                updated_at: self.ctx.now,
            });
        }
        import_standalone_places(data, &mut self.places, batch);
        for mm in data.multimedia() {
            let Some(xref) = mm.xref().map(|xref| st.xref(xref)) else {
                continue;
            };
            if let Some(page) = self.ctx.document_pages.get(xref)
                && page.keeper.is_some()
            {
                self.read_documents.insert(page.token.clone());
                if let Some(waiting) = self.waiting_pages.remove(&page.token) {
                    self.ready.extend(waiting);
                }
            }
        }
    }

    fn convert_individuals(&mut self, data: &Dataset) {
        let st = data.store();
        let tree_id = self.ctx.tree_id;
        let now = self.ctx.now;
        let text_sources = &mut self.text_sources;
        let mut text_source = |text: &str, result: &mut ImportResult| {
            text_source_id(text_sources, tree_id, now, text, result)
        };
        let mut lookups = Lookups {
            place: &mut self.places,
            text_source: &mut text_source,
        };
        for indi in data.individuals() {
            let before = self.batch.persons.len();
            import_individual(indi, &self.ctx, &mut lookups, &mut self.batch);
            if self.batch.persons.len() == before {
                continue;
            }
            let tags = read_tags(indi.extra(), &mut self.batch);
            let Some(person) = self.batch.persons.last_mut() else {
                continue;
            };
            person.tags = tags;
            let (person_id, sex) = (person.id, person.sex);
            let person_xref = indi.xref().map_or("", |xref| st.xref(xref));
            for link in indi.child_of() {
                let Some(family) = link.family() else {
                    continue;
                };
                let family_xref = st.xref(family);
                let Some(&family_id) = self.ctx.fam_map.get(family_xref) else {
                    continue;
                };
                self.child_links
                    .entry(family_id)
                    .or_default()
                    .push(ChildLink {
                        person_id,
                        person_xref: person_xref.to_owned(),
                        family_xref: family_xref.to_owned(),
                        pedigree: link
                            .pedigree()
                            .map(|pedigree| convert_pedigree(st, &pedigree.value())),
                    });
            }
            for link in indi.spouse_of() {
                let Some(family) = link.family() else {
                    continue;
                };
                let family_xref = st.xref(family);
                let Some(&family_id) = self.ctx.fam_map.get(family_xref) else {
                    continue;
                };
                self.spouse_links
                    .entry(family_id)
                    .or_default()
                    .push(SpouseLink {
                        person_id,
                        person_xref: person_xref.to_owned(),
                        family_xref: family_xref.to_owned(),
                        sex,
                    });
            }
        }
        self.individual_associations(data);
    }

    /// Associations (top-level `1 ASSO` — Gramps' witness/godparent
    /// convention).
    ///
    /// Gramps (and the GEDCOM 5.5.1 grammar) places `ASSO` as a direct child
    /// of the INDI record that "owns" the relationship, never nested inside
    /// a specific event. Which direction it describes depends on what the
    /// xref resolves to:
    ///   - target is a FAM: the owner witnessed that family's marriage
    ///     (`1 ASSO @F1@` / `2 RELA witness` on the witness's own record,
    ///     which a conformant 5.5.1 writer keeps as `1 _ASSO @F1@`), held
    ///     until the family is read ([`Self::family_associations`]).
    ///   - target is an INDI: the target holds a role (godparent, ...) at
    ///     the owner's own birth/baptism (`1 ASSO @I2@` / `2 RELA GODM` on
    ///     the godchild's own record).
    ///
    /// GEDCOM's ASSO has no way to name which specific event it applies to
    /// when the owner has several candidate events, so that case is a
    /// best-effort guess (flagged with a warning), not a guarantee.
    fn individual_associations(&mut self, data: &Dataset) {
        let st = data.store();
        let mut witnesses = WitnessLog::new(&self.batch);
        for indi in data.individuals() {
            let Some(owner_xref) = indi.xref().map(|id| st.xref(id)) else {
                continue;
            };
            let Some(&owner_person_id) = self.ctx.indi_map.get(owner_xref) else {
                continue;
            };
            for (target, relation) in associations_of(st, indi.associations(), indi.extra()) {
                if let Some(&family_id) = self.ctx.fam_map.get(target) {
                    self.family_witnesses
                        .entry(family_id)
                        .or_default()
                        .push(FamilyWitness {
                            owner_xref: owner_xref.to_owned(),
                            owner_person_id,
                            target: target.to_owned(),
                            relation,
                        });
                } else if let Some(&role_holder_id) = self.ctx.indi_map.get(target) {
                    witness_individual_event(
                        owner_xref,
                        owner_person_id,
                        role_holder_id,
                        Associated { target, relation },
                        &mut witnesses,
                        &mut self.batch,
                    );
                } else {
                    self.batch.warnings.push(format!(
                        "Individual {owner_xref}: ASSO {target} target not found in file — skipped"
                    ));
                }
            }
        }
    }

    fn convert_families(&mut self, data: &Dataset) {
        let st = data.store();
        let tree_id = self.ctx.tree_id;
        let now = self.ctx.now;
        let text_sources = &mut self.text_sources;
        let mut text_source = |text: &str, result: &mut ImportResult| {
            text_source_id(text_sources, tree_id, now, text, result)
        };
        let mut lookups = Lookups {
            place: &mut self.places,
            text_source: &mut text_source,
        };
        let mut read = Vec::new();
        for fam in data.families() {
            import_family(fam, &self.ctx, &mut lookups, &mut self.batch);
            if let Some(&id) = fam
                .xref()
                .and_then(|xref| self.ctx.fam_map.get(st.xref(xref)))
            {
                read.push(id);
            }
        }
        // The records pass wrote the families' own rows.
        self.batch.families.clear();
        for &family_id in &read {
            if let Some(lines) = self.family_tag_lines.remove(&family_id) {
                let tags = tags_of_lines(lines, &mut self.batch);
                if !tags.is_empty() {
                    self.family_tags.push((family_id, tags));
                }
            }
            self.link_children(family_id);
            self.link_spouses(family_id);
        }
        let first_witness = self.batch.event_witnesses.len();
        self.family_associations(&read);
        self.beyond
            .read_family_witnesses(&self.batch, first_witness);
    }

    /// The `FAMC` links to `family_id`: a child the family lists keeps its
    /// row and takes the `PEDI` of the link; a child only the link names gets
    /// a row.
    fn link_children(&mut self, family_id: Uuid) {
        let Some(links) = self.child_links.remove(&family_id) else {
            return;
        };
        let batch = &mut self.batch;
        let mut rows: HashMap<Uuid, Vec<usize>> = HashMap::new();
        for (index, fc) in batch.family_children.iter().enumerate() {
            if fc.family_id == family_id {
                rows.entry(fc.person_id).or_default().push(index);
            }
        }
        let mut next_order = rows.values().map(Vec::len).sum::<usize>();
        for link in links {
            if let Some(indexes) = rows.get(&link.person_id) {
                if let Some(child_type) = link.pedigree {
                    for &index in indexes {
                        batch.family_children[index].child_type = child_type;
                    }
                }
                continue;
            }
            rows.entry(link.person_id)
                .or_default()
                .push(batch.family_children.len());
            batch.family_children.push(FamilyChild {
                id: Uuid::now_v7(),
                family_id,
                person_id: link.person_id,
                child_type: link.pedigree.unwrap_or(ChildType::Biological),
                sort_order: i32::try_from(next_order).unwrap_or(i32::MAX),
            });
            next_order += 1;
            batch.warnings.push(format!(
                "Individual {}: FAMC {} names a family that does not list them as a child; linked as its child",
                link.person_xref, link.family_xref
            ));
        }
    }

    /// The `FAMS` links to `family_id`: a spouse the family does not list
    /// gets a row, its role taken from their sex.
    fn link_spouses(&mut self, family_id: Uuid) {
        let Some(links) = self.spouse_links.remove(&family_id) else {
            return;
        };
        let batch = &mut self.batch;
        let mut rows: HashSet<Uuid> = batch
            .family_spouses
            .iter()
            .filter(|fs| fs.family_id == family_id)
            .map(|fs| fs.person_id)
            .collect();
        let mut next_order = rows.len();
        for link in links {
            if !rows.insert(link.person_id) {
                continue;
            }
            let role = match link.sex {
                Sex::Male => SpouseRole::Husband,
                Sex::Female => SpouseRole::Wife,
                _ => SpouseRole::Partner,
            };
            batch.family_spouses.push(FamilySpouse {
                id: Uuid::now_v7(),
                family_id,
                person_id: link.person_id,
                role,
                sort_order: i32::try_from(next_order).unwrap_or(i32::MAX),
            });
            next_order += 1;
            batch.warnings.push(format!(
                "Individual {}: FAMS {} names a family that does not list them as a spouse; linked as its spouse",
                link.person_xref, link.family_xref
            ));
        }
    }

    /// The `ASSO` of individuals to the families of `families`, read now
    /// that their events are.
    fn family_associations(&mut self, families: &[Uuid]) {
        let mut witnesses = WitnessLog::new(&self.batch);
        for family_id in families {
            let held_witnesses = self.family_witnesses.remove(family_id).unwrap_or_default();
            if !held_witnesses.is_empty() {
                self.beyond
                    .family_witnesses
                    .insert(*family_id, held_witnesses.clone());
            }
            for held in held_witnesses {
                witness_family_event(
                    &held.owner_xref,
                    held.owner_person_id,
                    *family_id,
                    Associated {
                        target: &held.target,
                        relation: held.relation,
                    },
                    &mut witnesses,
                    &mut self.batch,
                );
            }
        }
    }

    /// What a reading leaves to its end: the rows held for records it read
    /// since.
    fn end_pass(&mut self, pass: Pass) {
        match pass {
            Pass::Records => {
                // A later page whose document is never read: read it alone.
                for (_, waiting) in self.waiting_pages.drain() {
                    self.ready.extend(waiting);
                }
                self.batch
                    .source_repositories
                    .append(&mut self.held_source_repositories);
            }
            Pass::Individuals => {
                self.batch.event_witnesses.append(&mut self.held_witnesses);
                self.batch.vignettes.append(&mut self.held_vignettes);
            }
            Pass::Families => {}
        }
    }

    /// Give the notes of the batch pointing at a shared note record the tags
    /// of that record (docs/api.md, `_OXIDGENE_TAG`).
    fn shared_note_tags(&mut self) {
        for index in 0..self.batch.notes.len() {
            let Some(group) = self.batch.notes[index].shared_group else {
                continue;
            };
            if let Some(lines) = self.shared_note_lines.remove(&group) {
                let tags = tags_of_lines(lines, &mut self.batch);
                self.shared_note_tags.insert(group, tags);
            }
            if let Some(tags) = self.shared_note_tags.get(&group) {
                self.batch.notes[index].tags = tags.clone();
            }
        }
    }

    /// Hand the batch converted to `sink`, valid on its own given what the
    /// batches before it wrote, and start the next one.
    fn flush(
        &mut self,
        sink: &mut dyn FnMut(ImportBatch) -> Result<(), Stopped>,
    ) -> Result<(), Stopped> {
        self.shared_note_tags();
        one_link_per_document(&mut self.batch, &self.grouped_documents);
        let written_media = &self.written_media;
        let places = &self.places;
        self.batch
            .enforce_invariants_counting(&mut self.changes, &|id| {
                written_media.contains(&id) || places.was_written(id)
            });

        // Rows naming a record no batch wrote yet wait for it.
        self.written_repositories
            .extend(self.batch.repositories.iter().map(|r| r.id));
        let written_repositories = &self.written_repositories;
        let (ready, held): (Vec<_>, Vec<_>) = std::mem::take(&mut self.batch.source_repositories)
            .into_iter()
            .partition(|link| written_repositories.contains(&link.repository_id));
        self.batch.source_repositories = ready;
        self.held_source_repositories.extend(held);
        self.written_persons
            .extend(self.batch.persons.iter().map(|p| p.id));
        let written_persons = &self.written_persons;
        let (ready, held): (Vec<_>, Vec<_>) = std::mem::take(&mut self.batch.event_witnesses)
            .into_iter()
            .partition(|w| written_persons.contains(&w.person_id));
        self.batch.event_witnesses = ready;
        self.held_witnesses.extend(held);
        let (ready, held): (Vec<_>, Vec<_>) = std::mem::take(&mut self.batch.vignettes)
            .into_iter()
            .partition(|v| v.person_id.is_none_or(|id| written_persons.contains(&id)));
        self.batch.vignettes = ready;
        self.held_vignettes.extend(held);

        self.written_media
            .extend(self.batch.media.iter().map(|m| m.id));
        self.places.wrote(&self.batch.places);
        self.beyond.wrote(&self.batch);
        let files = self
            .batch
            .media
            .iter()
            .filter(|media| {
                !media.is_document()
                    && !is_remote_url(&media.file_path)
                    && !self.kept_pages.contains(&media.id)
            })
            .map(|media| (media.id, media.file_path.clone()))
            .collect();

        let next = ImportResult {
            tree_id: self.ctx.tree_id,
            tags: self.batch.tags.clone(),
            tag_by_folded: std::mem::take(&mut self.batch.tag_by_folded),
            ..ImportResult::default()
        };
        let batch = ImportBatch {
            result: std::mem::replace(&mut self.batch, next),
            records: std::mem::take(&mut self.batch_records),
            to_convert: self.records_to_convert(),
            files,
            changed_places: Vec::new(),
            family_tags: std::mem::take(&mut self.family_tags),
        };
        if batch.is_empty() {
            return Ok(());
        }
        sink(batch)
    }

    /// The last batch: the places changed since they were written, and the
    /// warnings of the rows the invariants changed.
    fn finish(
        &mut self,
        sink: &mut dyn FnMut(ImportBatch) -> Result<(), Stopped>,
    ) -> Result<(), Stopped> {
        self.flush(sink)?;
        let mut result = ImportResult {
            tree_id: self.ctx.tree_id,
            tags: self.batch.tags.clone(),
            ..ImportResult::default()
        };
        result.warnings = self.changes.warnings();
        let batch = ImportBatch {
            result,
            changed_places: self.places.take_changed(),
            ..ImportBatch::default()
        };
        if batch.is_empty() {
            return Ok(());
        }
        sink(batch)
    }

    /// The UUID each imported record's xref was given, by kind, as an
    /// [`ImportResult`] hands them back.
    fn fill_maps(&self, result: &mut ImportResult) {
        result.person_by_xref = self.ctx.indi_map.clone();
        result.family_by_xref = self.ctx.fam_map.clone();
        result.source_by_xref = self.ctx.source_map.clone();
        result.repository_by_xref = self.repositories.by_xref.clone();
        result.note_by_xref = self.ctx.note_map.clone();
        result.media_by_xref = self.ctx.page_map.clone();
    }
}

/// Two links of one record to pages of a document an OxidGene file splits
/// over several records, of `grouped`, are one link to the document.
fn one_link_per_document(result: &mut ImportResult, grouped: &HashSet<Uuid>) {
    if grouped.is_empty() {
        return;
    }
    let mut seen = HashSet::new();
    result.media_links.retain(|link| {
        !grouped.contains(&link.media_id)
            || seen.insert((
                link.media_id,
                link.person_id,
                link.family_id,
                link.event_id,
                link.source_id,
            ))
    });
}

/// The source a citation's free text names, created in `result` on first
/// use.
///
/// Some exporters write a free-text description (an archive reference, a
/// URL...) instead of a pointer to a structured SOUR record — valid per the
/// GEDCOM 5.5.1 SOURCE_CITATION grammar. A `Source` is synthesized from that
/// text so the citation survives import instead of being dropped,
/// deduplicating by exact text so citations that repeat the same reference
/// (e.g. several people in the same parish register) share one `Source`.
fn text_source_id(
    known: &mut HashMap<String, Uuid>,
    tree_id: Uuid,
    now: DateTime<Utc>,
    text: &str,
    result: &mut ImportResult,
) -> Uuid {
    if let Some(&id) = known.get(text) {
        return id;
    }
    let id = Uuid::now_v7();
    known.insert(text.to_string(), id);
    result.sources.push(Source {
        id,
        tree_id,
        title: text.to_string(),
        author: None,
        publisher: None,
        abbreviation: None,
        agency: None,
        tags: Vec::new(),
        created_at: now,
        updated_at: now,
    });
    id
}

/// Read one pass of `source`: its records of `pass`, converted in chunks of
/// `chunk` records, each batch handed to `sink`.
fn run_pass(
    source: &mut dyn GedcomSource,
    importer: &mut Importer,
    pass: Pass,
    chunk: usize,
    sink: &mut dyn FnMut(ImportBatch) -> Result<(), Stopped>,
) -> Result<(), StreamError> {
    if importer.records_of(pass) == 0 {
        return Ok(());
    }
    let mut records: Vec<StreamedRecord> = Vec::new();
    each_record(source, &mut |record| {
        if let Some(record) = importer.takes(pass, record) {
            records.push(record);
        }
        if records.len() >= chunk {
            importer.convert(pass, std::mem::take(&mut records));
            importer.flush(sink)?;
            // The pages that waited for a document read in this chunk go
            // in the next.
            records = importer.take_ready();
        }
        Ok(())
    })?;
    loop {
        if records.is_empty() {
            importer.end_pass(pass);
            records = importer.take_ready();
            if records.is_empty() {
                break;
            }
        }
        importer.convert(pass, std::mem::take(&mut records));
        importer.flush(sink)?;
        records = importer.take_ready();
    }
    importer.flush(sink)?;
    Ok(())
}

/// Import `source` into tree `tree_id`, handing each batch converted to
/// `sink` (see the module documentation). The importer is returned for what
/// comes after the rows: the identifiers given, for kept GEDCOM.
///
/// # Errors
///
/// [`StreamError::Read`] when the text cannot be read, [`StreamError::Stopped`]
/// when the sink stops the import.
pub fn stream(
    source: &mut dyn GedcomSource,
    tree_id: Uuid,
    sink: &mut dyn FnMut(ImportBatch) -> Result<(), Stopped>,
) -> Result<Importer, StreamError> {
    stream_chunked(source, tree_id, CHUNK_RECORDS, sink)
}

/// [`stream`], in chunks of `chunk` records.
fn stream_chunked(
    source: &mut dyn GedcomSource,
    tree_id: Uuid,
    chunk: usize,
    sink: &mut dyn FnMut(ImportBatch) -> Result<(), Stopped>,
) -> Result<Importer, StreamError> {
    let index = Index::read(source)?;
    let mut importer = Importer::new(index, tree_id);
    for pass in [Pass::Records, Pass::Individuals, Pass::Families] {
        run_pass(source, &mut importer, pass, chunk, sink)?;
    }
    importer.finish(sink)?;
    Ok(importer)
}

/// What [`collect_with_files`] gathers: the whole result, and the pages
/// naming a file an archive may hold.
pub struct Collected {
    pub result: ImportResult,
    pub files: Vec<(Uuid, String)>,
}

/// Import `source` whole into one result, with its kept GEDCOM.
///
/// # Errors
///
/// [`StreamError::Read`] when the text cannot be read.
pub fn collect(source: &mut dyn GedcomSource, tree_id: Uuid) -> Result<ImportResult, StreamError> {
    collect_with_files(source, tree_id).map(|collected| collected.result)
}

/// [`collect`], with the pages naming a file an archive may hold.
///
/// # Errors
///
/// [`StreamError::Read`] when the text cannot be read.
pub fn collect_with_files(
    source: &mut dyn GedcomSource,
    tree_id: Uuid,
) -> Result<Collected, StreamError> {
    collect_chunked(source, tree_id, CHUNK_RECORDS, true)
}

mod keeping;
#[cfg(test)]
mod tests;

/// [`collect`] without kept GEDCOM: for a text converted from another
/// format, whose structures are the converter's rather than a producer's.
///
/// # Errors
///
/// [`StreamError::Read`] when the text cannot be read.
pub fn collect_unkept(
    source: &mut dyn GedcomSource,
    tree_id: Uuid,
) -> Result<ImportResult, StreamError> {
    collect_chunked(source, tree_id, CHUNK_RECORDS, false).map(|collected| collected.result)
}

fn collect_chunked(
    source: &mut dyn GedcomSource,
    tree_id: Uuid,
    chunk: usize,
    keep: bool,
) -> Result<Collected, StreamError> {
    let mut result = ImportResult {
        tree_id,
        ..ImportResult::default()
    };
    let mut files = Vec::new();
    let mut changed: Vec<Place> = Vec::new();
    let mut family_tags: HashMap<Uuid, Vec<TagRef>> = HashMap::new();
    let importer = stream_chunked(source, tree_id, chunk, &mut |batch| {
        append(&mut result, batch.result);
        files.extend(batch.files);
        changed.extend(batch.changed_places);
        family_tags.extend(batch.family_tags);
        Ok(())
    })?;
    for family in &mut result.families {
        if let Some(tags) = family_tags.remove(&family.id) {
            family.tags = tags;
        }
    }
    for place in changed {
        if let Some(existing) = result.places.iter_mut().find(|p| p.id == place.id) {
            *existing = place;
        }
    }
    importer.fill_maps(&mut result);
    if !keep {
        return Ok(Collected { result, files });
    }

    let mut importer = importer;
    let warnings = importer.keep_chunked(source, chunk, &mut |rows| {
        result.kept.extend(rows);
        Ok(())
    })?;
    result.warnings.extend(warnings);
    Ok(Collected { result, files })
}

/// Add the rows of `batch` to `result`.
fn append(result: &mut ImportResult, mut batch: ImportResult) {
    result.persons.append(&mut batch.persons);
    result.person_names.append(&mut batch.person_names);
    result.families.append(&mut batch.families);
    result.family_spouses.append(&mut batch.family_spouses);
    result.family_children.append(&mut batch.family_children);
    result.events.append(&mut batch.events);
    result.event_witnesses.append(&mut batch.event_witnesses);
    result.places.append(&mut batch.places);
    result.sources.append(&mut batch.sources);
    result.repositories.append(&mut batch.repositories);
    result
        .source_repositories
        .append(&mut batch.source_repositories);
    result.citations.append(&mut batch.citations);
    result.media.append(&mut batch.media);
    result.media_links.append(&mut batch.media_links);
    result.vignettes.append(&mut batch.vignettes);
    result.notes.append(&mut batch.notes);
    result.kept.append(&mut batch.kept);
    result.warnings.append(&mut batch.warnings);
    if result.submitter.is_none() {
        result.submitter = batch.submitter;
    }
    if batch.tags.len() >= result.tags.len() {
        result.tags = batch.tags;
    }
}
