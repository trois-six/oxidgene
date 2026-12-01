//! The one read of a tree an export reads by pages (docs/architecture.md
//! §6.2): every table of the tree read once, a page of rows at a time in id
//! order — the tables without a `(tree_id, id)` index by the ids of a page
//! of their parents, as reading the tree whole does — each row written to
//! the spool of every page of the export that holds it ([`Partition`]).
//!
//! A page of the export is the persons, families, sources, repositories or
//! pages of documents of a run of ids, as the tree holds them; its spool
//! gathers what their records hold or show: a person's names, family
//! links, events (and the family events the person witnesses), witnesses,
//! citations, notes, media links and crops; a family's links, events,
//! witnesses, spouses, citations, notes, media links and crops; a source's
//! notes and repository links; a repository's notes; a page's notes, its
//! document's and its crops. The places and the media are held whole, a
//! few hundred bytes each; the rows are routed by what they name: the
//! persons, families, sources and media by their ids, held as sorted lists
//! (16 bytes each), the events by an index of their pages (20 bytes an
//! event). The skeleton of the cut is taken from the same rows when the
//! cut reads the links. Nothing else of the rows is held: they are read
//! back from the spool a page at a time, once.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead as _, Write as _};
use std::path::{Path, PathBuf};

use oxidgene_core::OxidGeneError;
use oxidgene_core::types::{
    Citation, Event, EventWitness, Family, FamilyChild, FamilySpouse, GedcomKept, KeptEntityKind,
    Media, MediaLink, Note, Person, PersonName, Place, Repository, Source, SourceRepository,
    Vignette,
};
use oxidgene_db::repo::{ExportRepo, KeysetPage};
use sea_orm::DatabaseConnection;
use uuid::Uuid;

use super::export_cut::{
    LightCitation, LightEvent, LightKept, LightLink, LightMedia, LightMediaLink, LightNote,
    LightPerson, LightRecord, LightSourceRepository, LightVignette, LightWitness, Skeleton,
};

/// A spool of the pages of an export: one file of rows for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum Bucket {
    Submitter,
    Individuals(u32),
    Families(u32),
    SharedNotes,
    Sources(u32),
    Repositories(u32),
    Multimedia(u32),
    Places(u32),
    Vignettes(u32),
    /// Every kept GEDCOM row, scanned once the records are numbered.
    Kept,
}

impl Bucket {
    fn file_name(self) -> String {
        match self {
            Self::Submitter => "submitter".into(),
            Self::Individuals(n) => format!("individuals-{n}"),
            Self::Families(n) => format!("families-{n}"),
            Self::SharedNotes => "shared-notes".into(),
            Self::Sources(n) => format!("sources-{n}"),
            Self::Repositories(n) => format!("repositories-{n}"),
            Self::Multimedia(n) => format!("multimedia-{n}"),
            Self::Places(n) => format!("places-{n}"),
            Self::Vignettes(n) => format!("vignettes-{n}"),
            Self::Kept => "kept".into(),
        }
    }
}

/// A row of a spool, as read back.
#[derive(serde::Deserialize)]
pub(super) enum Row {
    Person(Person),
    Name(PersonName),
    Family(Family),
    Spouse(FamilySpouse),
    Child(FamilyChild),
    Event(Event),
    Witness(EventWitness),
    Citation(Citation),
    Note(Note),
    Link(MediaLink),
    Crop(Vignette),
    Source(Source),
    Repository(Repository),
    SourceRepository(SourceRepository),
    Kept(GedcomKept),
}

/// A row of a spool, as written: [`Row`] borrowing what the read holds.
#[derive(serde::Serialize)]
enum RowRef<'a> {
    Person(&'a Person),
    Name(&'a PersonName),
    Family(&'a Family),
    Spouse(&'a FamilySpouse),
    Child(&'a FamilyChild),
    Event(&'a Event),
    Witness(&'a EventWitness),
    Citation(&'a Citation),
    Note(&'a Note),
    Link(&'a MediaLink),
    Crop(&'a Vignette),
    Source(&'a Source),
    Repository(&'a Repository),
    SourceRepository(&'a SourceRepository),
    Kept(&'a GedcomKept),
}

/// The spools of the pages of an export, files of a directory of the job's
/// scratch space, removed with it.
pub(super) struct Partition {
    dir: PathBuf,
    open: BTreeMap<Bucket, std::io::BufWriter<std::fs::File>>,
    /// A row encoded once for every spool it goes to.
    line: Vec<u8>,
}

impl Partition {
    fn new(dir: PathBuf) -> Result<Self, OxidGeneError> {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        Ok(Self {
            dir,
            open: BTreeMap::new(),
            line: Vec::new(),
        })
    }

    fn path(&self, bucket: Bucket) -> PathBuf {
        self.dir.join(bucket.file_name())
    }

    /// Spool `row` for each of `buckets`, encoded once.
    fn put_all(&mut self, buckets: &[Bucket], row: &RowRef<'_>) -> Result<(), OxidGeneError> {
        if buckets.is_empty() {
            return Ok(());
        }
        self.line.clear();
        serde_json::to_writer(&mut self.line, row)
            .map_err(|error| OxidGeneError::Internal(error.to_string()))?;
        self.line.push(b'\n');
        for bucket in dedup(buckets) {
            let file = match self.open.entry(bucket) {
                std::collections::btree_map::Entry::Occupied(file) => file.into_mut(),
                std::collections::btree_map::Entry::Vacant(slot) => {
                    let file = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(self.dir.join(bucket.file_name()))?;
                    slot.insert(std::io::BufWriter::with_capacity(SPOOL_BUFFER, file))
                }
            };
            file.write_all(&self.line)?;
        }
        Ok(())
    }

    /// Write out what is buffered and close the files.
    fn close(&mut self) -> Result<(), OxidGeneError> {
        for (_, mut file) in std::mem::take(&mut self.open) {
            file.flush()?;
        }
        Ok(())
    }

    /// The rows spooled for `bucket`, in the order they were read.
    pub(super) fn rows(&self, bucket: Bucket) -> Result<Vec<Row>, OxidGeneError> {
        let path = self.path(bucket);
        if !path.exists() {
            return Ok(Vec::new());
        }
        let reader = std::io::BufReader::new(std::fs::File::open(path)?);
        reader
            .lines()
            .map(|line| {
                serde_json::from_str(&line?)
                    .map_err(|error| OxidGeneError::Internal(error.to_string()))
            })
            .collect()
    }
}

impl Drop for Partition {
    fn drop(&mut self) {
        self.open.clear();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The buffer of each spool being written: what one write sends.
const SPOOL_BUFFER: usize = 64 * 1024;

/// `buckets`, each once.
fn dedup(buckets: &[Bucket]) -> Vec<Bucket> {
    let mut seen: Vec<Bucket> = buckets.to_vec();
    seen.sort_unstable();
    seen.dedup();
    seen
}

/// How the export's pages are laid out over the tree's records: runs of
/// `size` ids, in id order.
pub(super) struct Layout {
    pub(super) size: usize,
    pub(super) persons: Vec<Uuid>,
    pub(super) families: Vec<Uuid>,
    pub(super) sources: Vec<Uuid>,
    pub(super) repositories: Vec<Uuid>,
    /// The pages of documents, in id order.
    pub(super) pages: Vec<Uuid>,
    /// The tagged places, in id order.
    pub(super) tagged: Vec<Uuid>,
}

impl Layout {
    fn page_of(&self, ids: &[Uuid], id: Uuid) -> Option<u32> {
        let at = ids.binary_search(&id).ok()?;
        u32::try_from(at / self.size).ok()
    }

    fn individuals(&self, id: Uuid) -> Option<Bucket> {
        self.page_of(&self.persons, id).map(Bucket::Individuals)
    }

    fn families(&self, id: Uuid) -> Option<Bucket> {
        self.page_of(&self.families, id).map(Bucket::Families)
    }

    /// How many pages of `ids` there are.
    pub(super) fn count<T>(&self, ids: &[T]) -> u32 {
        u32::try_from(ids.len().div_ceil(self.size)).unwrap_or(u32::MAX)
    }
}

/// What the one read of a tree gathered.
pub(super) struct Read {
    pub(super) partition: Partition,
    pub(super) layout: Layout,
    pub(super) skeleton: Option<Skeleton>,
    /// Every place, in id order.
    pub(super) places: Vec<Place>,
    /// Every medium, in id order.
    pub(super) media: Vec<Media>,
    /// The notes of a shared group, which make the shared note records.
    pub(super) shared_notes: Vec<Note>,
}

/// The pages each event's rows go to: its own record's, and those of the
/// persons who witness it when it is a family's.
struct Events {
    /// Each event with its record's page, in id order.
    owners: Vec<(Uuid, Bucket)>,
    witnessed: HashMap<Uuid, Vec<Bucket>>,
}

impl Events {
    fn owner(&self, id: Uuid) -> Option<Bucket> {
        let at = self.owners.binary_search_by_key(&id, |(e, _)| *e).ok()?;
        Some(self.owners[at].1)
    }

    /// Every page that shows event `id`.
    fn shown(&self, id: Uuid) -> Vec<Bucket> {
        self.owner(id)
            .into_iter()
            .chain(self.witnessed.get(&id).into_iter().flatten().copied())
            .collect()
    }
}

/// The reader of a tree, a page of rows at a time.
struct Reader<'a> {
    db: &'a DatabaseConnection,
    tree_id: Uuid,
    limit: u64,
    self_person: Option<Uuid>,
    read: Read,
    events: Events,
    /// The links and crops, read with the media, routed once the events
    /// are.
    links: Vec<MediaLink>,
    crops: Vec<Vignette>,
    /// The events a crop names, and the spools of the crop.
    cropped: HashMap<Uuid, Vec<Bucket>>,
    /// The families pages each person is a spouse in.
    spouse_pages: HashMap<Uuid, Vec<Bucket>>,
}

/// Read tree `tree_id` once, `limit` rows a page, into the spools of the
/// pages of `size` records of an export, in `dir`; with the skeleton of its
/// links when `links`.
pub(super) async fn read_tree(
    db: &DatabaseConnection,
    tree_id: Uuid,
    self_person: Option<Uuid>,
    size: usize,
    links: bool,
    dir: PathBuf,
) -> Result<Read, OxidGeneError> {
    let limit = size as u64;
    let mut reader = Reader {
        db,
        tree_id,
        limit,
        self_person,
        read: Read {
            partition: Partition::new(dir)?,
            layout: Layout {
                size,
                persons: Vec::new(),
                families: Vec::new(),
                sources: Vec::new(),
                repositories: Vec::new(),
                pages: Vec::new(),
                tagged: Vec::new(),
            },
            skeleton: links.then(Skeleton::default),
            places: Vec::new(),
            media: Vec::new(),
            shared_notes: Vec::new(),
        },
        events: Events {
            owners: Vec::new(),
            witnessed: HashMap::new(),
        },
        links: Vec::new(),
        crops: Vec::new(),
        cropped: HashMap::new(),
        spouse_pages: HashMap::new(),
    };
    reader.layout().await?;
    reader.places_and_media().await?;
    reader.spouses().await?;
    reader.persons().await?;
    reader.families().await?;
    reader.events().await?;
    reader.links_and_crops()?;
    reader.citations().await?;
    reader.notes().await?;
    reader.sources().await?;
    reader.repositories().await?;
    reader.kept().await?;
    reader.read.partition.close()?;
    Ok(reader.read)
}

/// Read every page of `fetch`, in id order, each to `each`: the next page
/// asked for while `each` spools the one read, so that the database reads
/// as the rows are written out.
macro_rules! pages {
    ($reader:expr, $fetch:path, |$rows:ident| $each:block) => {{
        let db = $reader.db;
        let (tree_id, limit) = ($reader.tree_id, $reader.limit);
        let first = KeysetPage {
            tree_id,
            after: None,
            limit,
        };
        let mut read = $fetch(db, first).await?;
        while let Some(last) = read.last() {
            let next = KeysetPage {
                tree_id,
                after: Some(last.id),
                limit,
            };
            let $rows = read;
            let spooled = async {
                $each
                Ok::<(), OxidGeneError>(())
            };
            let (fetched, spooled) = futures_util::future::join($fetch(db, next), spooled).await;
            spooled?;
            read = fetched?;
        }
    }};
}

/// Read every page of the ids `fetch` gives, in order.
macro_rules! ids {
    ($reader:expr, $fetch:path) => {{
        let mut all = Vec::new();
        let mut after = None;
        loop {
            let page = KeysetPage {
                tree_id: $reader.tree_id,
                after,
                limit: $reader.limit,
            };
            let ids = $fetch($reader.db, page).await?;
            let Some(last) = ids.last() else { break };
            after = Some(*last);
            all.extend(ids);
        }
        all
    }};
}

impl Reader<'_> {
    fn skeleton(&mut self) -> Option<&mut Skeleton> {
        self.read.skeleton.as_mut()
    }

    fn put(&mut self, buckets: &[Bucket], row: &RowRef<'_>) -> Result<(), OxidGeneError> {
        self.read.partition.put_all(buckets, row)
    }

    /// The ids of the persons, families, sources and repositories: the
    /// layout of the pages.
    async fn layout(&mut self) -> Result<(), OxidGeneError> {
        self.read.layout.persons = ids!(self, ExportRepo::person_ids);
        self.read.layout.families = ids!(self, ExportRepo::family_ids);
        self.read.layout.sources = ids!(self, ExportRepo::source_ids);
        self.read.layout.repositories = ids!(self, ExportRepo::repository_ids);
        Ok(())
    }

    /// The places and the media, held; the links and crops of the media,
    /// held until the events are read.
    async fn places_and_media(&mut self) -> Result<(), OxidGeneError> {
        pages!(self, ExportRepo::places_page, |rows| {
            if let Some(skeleton) = self.skeleton() {
                skeleton
                    .places
                    .extend(rows.iter().map(|p| LightRecord { id: p.id }));
            }
            self.read.places.extend(rows);
        });
        self.read.layout.tagged = self
            .read
            .places
            .iter()
            .filter(|p| !p.tags.is_empty())
            .map(|p| p.id)
            .collect();
        pages!(self, ExportRepo::media_page, |rows| {
            let ids: Vec<Uuid> = rows.iter().map(|m| m.id).collect();
            self.links
                .extend(ExportRepo::links_of(self.db, &ids).await?);
            self.crops
                .extend(ExportRepo::crops_of(self.db, &ids).await?);
            if let Some(skeleton) = self.read.skeleton.as_mut() {
                skeleton.media.extend(rows.iter().map(LightMedia::of));
            }
            self.read.media.extend(rows);
        });
        self.links.sort_by_key(|l| l.id);
        self.crops.sort_by_key(|c| c.id);
        self.read.layout.pages = self
            .read
            .media
            .iter()
            .filter(|m| !m.is_document())
            .map(|m| m.id)
            .collect();
        if let Some(skeleton) = self.read.skeleton.as_mut() {
            skeleton
                .media_links
                .extend(self.links.iter().map(LightMediaLink::of));
            skeleton
                .vignettes
                .extend(self.crops.iter().map(LightVignette::of));
        }
        // The crops' spools for the warnings, by the medium they cut, and
        // the events they name, whose rows go there too.
        for crop in &self.crops {
            let Ok(at) = self
                .read
                .media
                .binary_search_by_key(&crop.media_id, |m| m.id)
            else {
                continue;
            };
            let bucket = Bucket::Vignettes(u32::try_from(at / self.read.layout.size).unwrap_or(0));
            if let Some(event) = crop.event_id {
                self.cropped.entry(event).or_default().push(bucket);
            }
        }
        Ok(())
    }

    /// The spouse links, to their persons' and their families' pages.
    async fn spouses(&mut self) -> Result<(), OxidGeneError> {
        pages!(self, ExportRepo::family_spouses_page, |rows| {
            for link in &rows {
                let buckets: Vec<Bucket> = [
                    self.read.layout.individuals(link.person_id),
                    self.read.layout.families(link.family_id),
                ]
                .into_iter()
                .flatten()
                .collect();
                self.put(&buckets, &RowRef::Spouse(link))?;
                if let Some(family) = self.read.layout.families(link.family_id) {
                    self.spouse_pages
                        .entry(link.person_id)
                        .or_default()
                        .push(family);
                }
            }
            if let Some(skeleton) = self.skeleton() {
                skeleton
                    .family_spouses
                    .extend(rows.iter().map(|l| LightLink {
                        id: l.id,
                        family_id: l.family_id,
                        person_id: l.person_id,
                    }));
            }
        });
        Ok(())
    }

    /// The persons with their names and child links: a person to its page
    /// and to the pages of the families it is a spouse in.
    async fn persons(&mut self) -> Result<(), OxidGeneError> {
        let spouse_pages = std::mem::take(&mut self.spouse_pages);
        pages!(self, ExportRepo::persons_page, |rows| {
            tracing::debug!(export.part = "individuals", "export page read");
            let ids: Vec<Uuid> = rows.iter().map(|p| p.id).collect();
            for person in &rows {
                let mut buckets: Vec<Bucket> = self
                    .read
                    .layout
                    .individuals(person.id)
                    .into_iter()
                    .collect();
                buckets.extend(spouse_pages.get(&person.id).into_iter().flatten());
                self.put(&buckets, &RowRef::Person(person))?;
            }
            let children = self.names_and_children(&ids).await?;
            if let Some(skeleton) = self.read.skeleton.as_mut() {
                skeleton.persons.extend(rows.iter().map(LightPerson::of));
                skeleton
                    .family_children
                    .extend(children.iter().map(|l| LightLink {
                        id: l.id,
                        family_id: l.family_id,
                        person_id: l.person_id,
                    }));
            }
        });
        if let Some(skeleton) = self.skeleton() {
            skeleton.family_children.sort_by_key(|l| l.id);
        }
        Ok(())
    }

    /// The names of the persons `ids`, to their pages (those of the "Who am
    /// I?" person also to the submitter's), and their child links, to their
    /// pages and their families'; the child links.
    async fn names_and_children(
        &mut self,
        ids: &[Uuid],
    ) -> Result<Vec<FamilyChild>, OxidGeneError> {
        for name in ExportRepo::names_of(self.db, self.tree_id, ids).await? {
            let mut buckets: Vec<Bucket> = self
                .read
                .layout
                .individuals(name.person_id)
                .into_iter()
                .collect();
            if Some(name.person_id) == self.self_person {
                buckets.push(Bucket::Submitter);
            }
            self.put(&buckets, &RowRef::Name(&name))?;
        }
        let children = ExportRepo::children_of(self.db, ids).await?;
        for link in &children {
            let buckets: Vec<Bucket> = [
                self.read.layout.individuals(link.person_id),
                self.read.layout.families(link.family_id),
            ]
            .into_iter()
            .flatten()
            .collect();
            self.put(&buckets, &RowRef::Child(link))?;
        }
        Ok(children)
    }

    /// The families.
    async fn families(&mut self) -> Result<(), OxidGeneError> {
        pages!(self, ExportRepo::families_page, |rows| {
            for family in &rows {
                let buckets: Vec<Bucket> =
                    self.read.layout.families(family.id).into_iter().collect();
                self.put(&buckets, &RowRef::Family(family))?;
            }
            if let Some(skeleton) = self.skeleton() {
                skeleton
                    .families
                    .extend(rows.iter().map(|f| super::export_cut::LightFamily {
                        id: f.id,
                        privacy: f.privacy,
                        tags_cleared: false,
                    }));
            }
        });
        Ok(())
    }

    /// The events with their witnesses: an event to its record's page, to
    /// the pages of the persons witnessing it when it is a family's, to the
    /// page of the tagged places it names and to the crops' it is named
    /// by; a witness to its event's page and to its own.
    async fn events(&mut self) -> Result<(), OxidGeneError> {
        pages!(self, ExportRepo::events_page, |rows| {
            let ids: Vec<Uuid> = rows.iter().map(|e| e.id).collect();
            let witnesses = ExportRepo::witnesses_of(self.db, &ids).await?;
            let mut witnessed: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
            for witness in &witnesses {
                witnessed
                    .entry(witness.event_id)
                    .or_default()
                    .push(witness.person_id);
            }
            for event in &rows {
                self.event(event, witnessed.get(&event.id))?;
            }
            for witness in &witnesses {
                let mut buckets: Vec<Bucket> =
                    self.events.owner(witness.event_id).into_iter().collect();
                buckets.extend(self.read.layout.individuals(witness.person_id));
                self.put(&buckets, &RowRef::Witness(witness))?;
            }
            if let Some(skeleton) = self.read.skeleton.as_mut() {
                skeleton.events.extend(rows.iter().map(LightEvent::of));
                skeleton
                    .event_witnesses
                    .extend(witnesses.iter().map(|w| LightWitness {
                        id: w.id,
                        event_id: w.event_id,
                        person_id: w.person_id,
                    }));
            }
        });
        if let Some(skeleton) = self.skeleton() {
            skeleton.event_witnesses.sort_by_key(|w| w.id);
        }
        Ok(())
    }

    /// Spool `event`, witnessed by `witnesses`.
    fn event(&mut self, event: &Event, witnesses: Option<&Vec<Uuid>>) -> Result<(), OxidGeneError> {
        let layout = &self.read.layout;
        let owner = match (event.person_id, event.family_id) {
            (Some(person), _) => layout.individuals(person),
            (None, Some(family)) => layout.families(family),
            (None, None) => None,
        };
        let mut buckets: Vec<Bucket> = owner.into_iter().collect();
        if event.person_id.is_none() && event.family_id.is_some() {
            let pages: Vec<Bucket> = witnesses
                .into_iter()
                .flatten()
                .filter_map(|person| layout.individuals(*person))
                .collect();
            if !pages.is_empty() {
                self.events.witnessed.insert(event.id, pages.clone());
            }
            buckets.extend(pages);
        }
        if let Some(place) = event.place_id
            && let Ok(at) = layout.tagged.binary_search(&place)
        {
            buckets.push(Bucket::Places(u32::try_from(at / layout.size).unwrap_or(0)));
        }
        buckets.extend(self.cropped.get(&event.id).into_iter().flatten());
        if let Some(owner) = owner {
            self.events.owners.push((event.id, owner));
        }
        self.put(&buckets, &RowRef::Event(event))
    }

    /// The links and crops, to the pages of what they show: their persons,
    /// families and events, a crop also to its page of a document and to
    /// its spool for the warnings.
    fn links_and_crops(&mut self) -> Result<(), OxidGeneError> {
        let links = std::mem::take(&mut self.links);
        for link in links {
            let mut buckets: Vec<Bucket> = Vec::new();
            buckets.extend(link.person_id.and_then(|p| self.read.layout.individuals(p)));
            buckets.extend(link.family_id.and_then(|f| self.read.layout.families(f)));
            if let Some(event) = link.event_id {
                buckets.extend(self.events.shown(event));
            }
            self.put(&buckets, &RowRef::Link(&link))?;
        }
        let crops = std::mem::take(&mut self.crops);
        for crop in crops {
            let layout = &self.read.layout;
            let mut buckets: Vec<Bucket> = Vec::new();
            buckets.extend(crop.person_id.and_then(|p| layout.individuals(p)));
            if let Some(event) = crop.event_id {
                buckets.extend(self.events.shown(event));
            }
            if let Some(page) = layout.page_of(&layout.pages, crop.media_id) {
                buckets.push(Bucket::Multimedia(page));
            }
            if let Ok(at) = self
                .read
                .media
                .binary_search_by_key(&crop.media_id, |m| m.id)
            {
                buckets.push(Bucket::Vignettes(
                    u32::try_from(at / layout.size).unwrap_or(0),
                ));
            }
            self.put(&buckets, &RowRef::Crop(&crop))?;
        }
        Ok(())
    }

    /// The pages of documents `medium` shows: its own, or those of its
    /// pages for a document.
    fn media_pages(&self, medium: Uuid) -> Vec<Bucket> {
        let layout = &self.read.layout;
        if let Some(page) = layout.page_of(&layout.pages, medium) {
            return vec![Bucket::Multimedia(page)];
        }
        self.read
            .media
            .iter()
            .filter(|m| m.parent_media_id == Some(medium))
            .filter_map(|m| layout.page_of(&layout.pages, m.id))
            .map(Bucket::Multimedia)
            .collect()
    }

    /// The citations, to the pages of their persons, families and events.
    async fn citations(&mut self) -> Result<(), OxidGeneError> {
        pages!(self, ExportRepo::citations_page, |rows| {
            for citation in &rows {
                let layout = &self.read.layout;
                let mut buckets: Vec<Bucket> = Vec::new();
                buckets.extend(citation.person_id.and_then(|p| layout.individuals(p)));
                buckets.extend(citation.family_id.and_then(|f| layout.families(f)));
                buckets.extend(citation.event_id.and_then(|e| self.events.owner(e)));
                self.put(&buckets, &RowRef::Citation(citation))?;
            }
            if let Some(skeleton) = self.skeleton() {
                skeleton
                    .citations
                    .extend(rows.iter().map(LightCitation::of));
            }
        });
        Ok(())
    }

    /// The notes, to the pages of what they hang from; those of a shared
    /// group held for the shared note records.
    async fn notes(&mut self) -> Result<(), OxidGeneError> {
        pages!(self, ExportRepo::notes_page, |rows| {
            for note in &rows {
                let layout = &self.read.layout;
                let mut buckets: Vec<Bucket> = Vec::new();
                buckets.extend(note.person_id.and_then(|p| layout.individuals(p)));
                buckets.extend(note.family_id.and_then(|f| layout.families(f)));
                buckets.extend(note.event_id.and_then(|e| self.events.owner(e)));
                buckets.extend(
                    note.source_id
                        .and_then(|s| layout.page_of(&layout.sources, s))
                        .map(Bucket::Sources),
                );
                buckets.extend(
                    note.repository_id
                        .and_then(|r| layout.page_of(&layout.repositories, r))
                        .map(Bucket::Repositories),
                );
                if let Some(medium) = note.media_id {
                    buckets.extend(self.media_pages(medium));
                }
                self.put(&buckets, &RowRef::Note(note))?;
            }
            self.read
                .shared_notes
                .extend(rows.iter().filter(|n| n.shared_group.is_some()).cloned());
            if let Some(skeleton) = self.skeleton() {
                skeleton.notes.extend(rows.iter().map(LightNote::of));
            }
        });
        Ok(())
    }

    /// The sources with their repository links.
    async fn sources(&mut self) -> Result<(), OxidGeneError> {
        pages!(self, ExportRepo::sources_page, |rows| {
            let ids: Vec<Uuid> = rows.iter().map(|s| s.id).collect();
            for source in &rows {
                let page = self
                    .read
                    .layout
                    .page_of(&self.read.layout.sources, source.id);
                let buckets: Vec<Bucket> = page.map(Bucket::Sources).into_iter().collect();
                self.put(&buckets, &RowRef::Source(source))?;
            }
            let links = ExportRepo::repositories_of(self.db, &ids).await?;
            for link in &links {
                let page = self
                    .read
                    .layout
                    .page_of(&self.read.layout.sources, link.source_id);
                let buckets: Vec<Bucket> = page.map(Bucket::Sources).into_iter().collect();
                self.put(&buckets, &RowRef::SourceRepository(link))?;
            }
            if let Some(skeleton) = self.read.skeleton.as_mut() {
                skeleton
                    .sources
                    .extend(rows.iter().map(|s| LightRecord { id: s.id }));
                skeleton
                    .source_repositories
                    .extend(links.iter().map(|l| LightSourceRepository {
                        id: l.id,
                        source_id: l.source_id,
                        repository_id: l.repository_id,
                    }));
            }
        });
        if let Some(skeleton) = self.skeleton() {
            skeleton.source_repositories.sort_by_key(|l| l.id);
        }
        Ok(())
    }

    /// The repositories.
    async fn repositories(&mut self) -> Result<(), OxidGeneError> {
        pages!(self, ExportRepo::repositories_page, |rows| {
            for repository in &rows {
                let layout = &self.read.layout;
                let page = layout.page_of(&layout.repositories, repository.id);
                let buckets: Vec<Bucket> = page.map(Bucket::Repositories).into_iter().collect();
                self.put(&buckets, &RowRef::Repository(repository))?;
            }
            if let Some(skeleton) = self.skeleton() {
                skeleton
                    .repositories
                    .extend(rows.iter().map(|r| LightRecord { id: r.id }));
            }
        });
        Ok(())
    }

    /// The kept GEDCOM rows, all to their own spool, and to the pages of
    /// the records they are kept beneath.
    async fn kept(&mut self) -> Result<(), OxidGeneError> {
        pages!(self, ExportRepo::kept_page, |rows| {
            for row in &rows {
                let layout = &self.read.layout;
                let mut buckets = vec![Bucket::Kept];
                match row.entity_kind {
                    KeptEntityKind::Person => buckets.extend(layout.individuals(row.entity_id)),
                    KeptEntityKind::Family => buckets.extend(layout.families(row.entity_id)),
                    KeptEntityKind::Source => buckets.extend(
                        layout
                            .page_of(&layout.sources, row.entity_id)
                            .map(Bucket::Sources),
                    ),
                    KeptEntityKind::Repository => buckets.extend(
                        layout
                            .page_of(&layout.repositories, row.entity_id)
                            .map(Bucket::Repositories),
                    ),
                    KeptEntityKind::Media => buckets.extend(
                        layout
                            .page_of(&layout.pages, row.entity_id)
                            .map(Bucket::Multimedia),
                    ),
                    KeptEntityKind::Submitter => buckets.push(Bucket::Submitter),
                    KeptEntityKind::Note => buckets.push(Bucket::SharedNotes),
                    KeptEntityKind::Record => {}
                }
                self.put(&buckets, &RowRef::Kept(row))?;
            }
            if let Some(skeleton) = self.skeleton() {
                skeleton.gedcom_kept.extend(rows.iter().map(LightKept::of));
            }
        });
        Ok(())
    }
}

/// The directory of the spools of an export in `scratch`.
pub(super) fn spool_dir(scratch: &Path) -> PathBuf {
    scratch.join("pages")
}

/// The ids of `rows`, each once.
pub(super) fn distinct(ids: impl IntoIterator<Item = Uuid>) -> Vec<Uuid> {
    let set: HashSet<Uuid> = ids.into_iter().collect();
    let mut ids: Vec<Uuid> = set.into_iter().collect();
    ids.sort_unstable();
    ids
}
