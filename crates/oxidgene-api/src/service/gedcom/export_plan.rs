//! An export planned (docs/architecture.md §6.2): what its scopes and
//! privacy options leave out ([`Cut`]), the [`ExportContext`] of the
//! records it writes, the kept GEDCOM it puts back, the media a GEDZIP
//! packs; and how the tree is read.
//!
//! A tree a tree-wide read takes whole (`ProfileService::reads_whole`, the
//! decision of the statistics, the anomalies and the duplicates) is read
//! whole, as it always was: every table at once, then written whole
//! ([`ExportReading::Whole`]). A larger one is read a page of records at a
//! time ([`ExportReading::Paged`], `export_pages`): what a page names that
//! no page owns — the places and the media, a few hundred bytes each — is
//! read once here and held.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use oxidgene_core::OxidGeneError;
use oxidgene_core::types::{GedcomKept, Media, Place, Tree};
use oxidgene_db::repo::{
    CitationRepo, EventRepo, EventWitnessRepo, FamilyChildRepo, FamilyRepo, FamilySpouseRepo,
    GedcomKeptRepo, MediaLinkRepo, MediaRepo, NoteRepo, PersonNameRepo, PersonRepo, PlaceRepo,
    RepositoryRepo, SourceRepo, SourceRepositoryRepo, TreeRepo, VignetteRepo,
};
use oxidgene_gedcom::export::{
    ExportChoices, ExportContext, ExportContextBuilder, ExportOptions, ExportTarget, KeptGedcom,
    SubmitterSettings, archive_path,
};
use sea_orm::DatabaseConnection;
use uuid::Uuid;

use super::export_cut::{Cut, Skeleton, Table};
use super::export_read::{Bucket, Read, Row, read_tree};
use super::{ExportPrivacy, TreeRecords};
use crate::profile::ProfileService;
use crate::service::tag_bulk;
use oxidgene_contract::tag::TagTarget;

/// How many records a page holds by default: the persons, families,
/// sources, repositories or media whose rows one read gathers.
pub const PAGE_SIZE: usize = 2_000;

/// How an export reads the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportReading {
    /// Every table at once, the export written whole.
    Whole,
    /// Every table once, a page of rows at a time, each row spooled to
    /// the pages of the export that hold it in the directory `scratch`
    /// (removed with the plan); written a page at a time, as the pages
    /// come when the destination streams.
    Paged { scratch: PathBuf },
}

/// How an export reads the tree, and the records a page holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportPaging {
    pub reading: ExportReading,
    pub page_size: usize,
}

impl ExportPaging {
    /// The tree read as `reading` says, [`PAGE_SIZE`] records a page.
    #[must_use]
    pub fn new(reading: ExportReading) -> Self {
        Self {
            reading,
            page_size: PAGE_SIZE,
        }
    }
}

/// How an export of tree `tree_id` reads it: whole when a tree-wide read
/// takes it whole, by pages otherwise ([`ProfileService::reads_whole`]),
/// spooled in the directory `scratch`.
///
/// # Errors
///
/// What reading the size of the tree's projections answers.
pub async fn export_reading(
    profiles: &ProfileService,
    tree_id: Uuid,
    scratch: &Path,
) -> Result<ExportReading, OxidGeneError> {
    Ok(if profiles.reads_whole(tree_id).await? {
        ExportReading::Whole
    } else {
        ExportReading::Paged {
            scratch: scratch.to_path_buf(),
        }
    })
}

/// An export planned (`plan_export`): what it leaves out, the numbers of the
/// records it writes, the kept GEDCOM it puts back, the media a GEDZIP
/// packs, and the rows read whole or held for the pages.
pub struct ExportPlan {
    pub(super) tree: Tree,
    pub(super) choices: ExportChoices,
    pub(super) for_archive: bool,
    pub(super) cut: Cut,
    pub(super) ctx: ExportContext,
    pub(super) kept: KeptGedcom,
    /// The archive entry of each medium a GEDZIP packs.
    media_paths: HashMap<Uuid, String>,
    /// What a GEDZIP must contain, as (storage key, path inside the
    /// archive).
    pub(super) media_files: Vec<(String, String)>,
    /// What planning warned of.
    pub(super) warnings: Vec<String>,
    /// The page size of a tree read by pages.
    pub(super) page_size: usize,
    /// Every row of a tree read whole, cut, and its kept GEDCOM rows.
    pub(super) whole: Option<(TreeRecords, Vec<GedcomKept>)>,
    /// The one read of a tree read by pages.
    pub(super) read: Option<Read>,
    /// The pages of each document of the read's media, by index into them.
    pages: HashMap<Uuid, Vec<usize>>,
}

impl ExportPlan {
    /// The options the export writes with.
    pub(super) fn options(&self) -> ExportOptions<'_> {
        ExportOptions {
            choices: self.choices,
            target: if self.for_archive {
                ExportTarget::Gedzip {
                    media_paths: &self.media_paths,
                }
            } else {
                ExportTarget::Gedcom
            },
            self_person_id: self.tree.self_person_id,
            submitter: SubmitterSettings {
                name: self.tree.submitter_name.as_deref(),
                email: self.tree.submitter_email.as_deref(),
                address: self.tree.submitter_address.as_deref(),
            },
        }
    }

    /// The places `ids` of `read`.
    pub(super) fn places(&self, read: &Read, ids: &[Uuid]) -> Vec<Place> {
        ids.iter()
            .filter_map(|id| {
                let at = read.places.binary_search_by_key(id, |p| p.id).ok()?;
                Some(read.places[at].clone())
            })
            .collect()
    }

    /// The media `ids` of `read`, with every page of the documents among
    /// them and the document of every page, in id order.
    pub(super) fn media_with_pages(&self, read: &Read, ids: &[Uuid]) -> Vec<Media> {
        let media = &read.media;
        let index = |id: &Uuid| media.binary_search_by_key(id, |m| m.id).ok();
        let mut found: Vec<usize> = ids.iter().filter_map(index).collect();
        let parents: Vec<usize> = found
            .iter()
            .filter_map(|&at| media[at].parent_media_id.as_ref().and_then(index))
            .collect();
        found.extend(parents);
        let documents: Vec<Uuid> = found
            .iter()
            .map(|&at| &media[at])
            .filter(|m| m.is_document())
            .map(|m| m.id)
            .collect();
        for document in documents {
            found.extend(self.pages.get(&document).into_iter().flatten());
        }
        found.sort_unstable();
        found.dedup();
        found.into_iter().map(|at| media[at].clone()).collect()
    }
}

/// Plan the export of tree `tree_id`, read as `paging` says.
///
/// Verifies the tree exists. `choices` says what the file holds and how it
/// writes it: the destination program (a `.ged`'s only), the notes and
/// sources or the media left out (see `oxidgene_gedcom::export`). An
/// archive without its media packs no file. A `scope` keeps the persons it
/// names and the records they reach, and no record pointing at one left out
/// (`export_scope`); the media of a GEDZIP are those kept. `privacy` leaves
/// out the persons the tree's privacy rules hide, or those excluded from
/// sharing (`export_privacy`).
pub(super) async fn plan(
    db: &DatabaseConnection,
    tree_id: Uuid,
    choices: ExportChoices,
    scope: Option<&TagTarget>,
    for_archive: bool,
    privacy: ExportPrivacy,
    paging: ExportPaging,
) -> Result<ExportPlan, OxidGeneError> {
    // Verify tree exists; its "Who am I?" person names the submitter.
    let tree = TreeRepo::get(db, tree_id).await?;
    let scopes = scopes_of(db, &tree, scope, privacy).await?;
    let excluded = excluded_persons(db, tree_id, privacy).await?;
    let mut plan = ExportPlan {
        tree,
        choices,
        for_archive,
        cut: Cut::default(),
        ctx: ExportContext::default(),
        kept: KeptGedcom::default(),
        media_paths: HashMap::new(),
        media_files: Vec::new(),
        warnings: Vec::new(),
        page_size: paging.page_size.max(1),
        whole: None,
        read: None,
        pages: HashMap::new(),
    };
    match paging.reading {
        ExportReading::Whole => plan_whole(db, &mut plan, &scopes, privacy, &excluded).await?,
        ExportReading::Paged { scratch } => {
            let dir = super::export_read::spool_dir(&scratch);
            plan_paged(db, &mut plan, (&scopes, privacy, &excluded), dir).await?;
        }
    }
    Ok(plan)
}

/// Plan an export reading the tree whole: every row, cut as planned.
async fn plan_whole(
    db: &DatabaseConnection,
    plan: &mut ExportPlan,
    scopes: &[Vec<Uuid>],
    privacy: ExportPrivacy,
    excluded: &HashSet<Uuid>,
) -> Result<(), OxidGeneError> {
    let (mut rows, mut kept_rows) = load_whole(db, plan.tree.id).await?;
    let skeleton = Cut::reads_links(scopes, privacy).then(|| Skeleton::of(&rows, &kept_rows));
    plan.cut = Cut::of(&plan.tree, scopes, privacy, excluded, skeleton);
    plan.cut.apply(&mut rows);
    plan.cut.apply_kept(&mut kept_rows);
    let mut builder = ExportContextBuilder::new(plan.choices);
    builder.persons(rows.persons.iter().map(|p| p.id));
    builder.families(rows.families.iter().map(|f| f.id));
    builder.sources(rows.sources.iter().map(|s| s.id));
    builder.repositories(rows.repositories.iter().map(|r| r.id));
    builder.notes(&rows.notes);
    if plan.choices.include_media {
        plan.packed(&rows.media);
        builder.media(&rows.media, plan.target());
    }
    builder.withheld(plan.cut.withheld().iter().copied());
    let (ctx, mut warnings) = builder.finish();
    plan.kept
        .scan(&kept_rows, &ctx, plan.choices, &mut warnings);
    plan.ctx = ctx;
    plan.warnings = warnings;
    plan.whole = Some((rows, kept_rows));
    Ok(())
}

/// Plan an export reading the tree by pages: the one read of the tree
/// spooled into its pages, the cut over the skeleton of its links, the
/// records numbered from their ids, the kept GEDCOM scanned.
async fn plan_paged(
    db: &DatabaseConnection,
    plan: &mut ExportPlan,
    (scopes, privacy, excluded): (&[Vec<Uuid>], ExportPrivacy, &HashSet<Uuid>),
    dir: PathBuf,
) -> Result<(), OxidGeneError> {
    let links = Cut::reads_links(scopes, privacy);
    let self_person = plan.tree.self_person_id;
    let mut read = read_tree(db, plan.tree.id, self_person, plan.page_size, links, dir).await?;
    let cut = Cut::of(&plan.tree, scopes, privacy, excluded, read.skeleton.take());
    let mut builder = ExportContextBuilder::new(plan.choices);
    let layout = &read.layout;
    let kept = |table: Table, ids: &[Uuid]| -> Vec<Uuid> {
        ids.iter()
            .copied()
            .filter(|id| cut.keeps(table, *id))
            .collect()
    };
    builder.persons(kept(Table::Person, &layout.persons));
    builder.families(kept(Table::Family, &layout.families));
    builder.sources(kept(Table::Source, &layout.sources));
    builder.repositories(kept(Table::Repository, &layout.repositories));
    let notes: Vec<_> = read
        .shared_notes
        .drain(..)
        .filter(|note| cut.keeps_note(note))
        .collect();
    builder.notes(&notes);
    if plan.choices.include_media {
        read.media
            .retain(|medium| cut.keeps(Table::Media, medium.id));
        plan.packed(&read.media);
        builder.media(&read.media, plan.target());
        for (at, medium) in read.media.iter().enumerate() {
            if let Some(document) = medium.parent_media_id {
                plan.pages.entry(document).or_default().push(at);
            }
        }
    }
    builder.withheld(cut.withheld().iter().copied());
    let (ctx, mut warnings) = builder.finish();
    let mut rows: Vec<GedcomKept> = read
        .partition
        .rows(Bucket::Kept)?
        .into_iter()
        .filter_map(|row| match row {
            Row::Kept(kept) => Some(kept),
            _ => None,
        })
        .collect();
    cut.apply_kept(&mut rows);
    plan.kept.scan(&rows, &ctx, plan.choices, &mut warnings);
    plan.cut = cut;
    plan.ctx = ctx;
    plan.warnings = warnings;
    plan.read = Some(read);
    Ok(())
}

impl ExportPlan {
    /// Name the archive entry of each of `media` a GEDZIP packs.
    ///
    /// A GEDZIP carries the bytes, so its `FILE` lines name entries inside
    /// the archive rather than the paths whatever produced the record used.
    /// Media we hold no bytes for keep their original value — there is
    /// nothing to pack for them and nothing better to say.
    fn packed(&mut self, media: &[Media]) {
        if !self.for_archive {
            return;
        }
        for medium in media {
            if let (Some(path), Some(key)) = (archive_path(medium), medium.storage_key.clone()) {
                self.media_paths.insert(medium.id, path.clone());
                self.media_files.push((key, path));
            }
        }
    }

    /// What the export writes, its media's archive entries so far.
    fn target(&self) -> ExportTarget<'_> {
        if self.for_archive {
            ExportTarget::Gedzip {
                media_paths: &self.media_paths,
            }
        } else {
            ExportTarget::Gedcom
        }
    }
}

/// Every row of tree `tree_id` an export writes, read a table at a time as
/// the export always read a tree it holds whole, in the order of its pages
/// ([`TreeRecords::order`]); and the tree's kept GEDCOM rows, in id order.
async fn load_whole(
    db: &DatabaseConnection,
    tree_id: Uuid,
) -> Result<(TreeRecords, Vec<GedcomKept>), OxidGeneError> {
    let mut rows = TreeRecords {
        persons: PersonRepo::list_all(db, tree_id).await?,
        families: FamilyRepo::list_all(db, tree_id).await?,
        events: EventRepo::list_all(db, tree_id).await?,
        places: PlaceRepo::list_all(db, tree_id).await?,
        sources: SourceRepo::list_all(db, tree_id).await?,
        repositories: RepositoryRepo::list_all(db, tree_id).await?,
        media: MediaRepo::list_all(db, tree_id).await?,
        notes: NoteRepo::list_all(db, tree_id).await?,
        ..TreeRecords::default()
    };
    load_held(db, &mut rows).await?;
    rows.order();
    let mut kept = GedcomKeptRepo::list_by_tree(db, tree_id).await?;
    kept.sort_by_key(|row| row.id);
    Ok((rows, kept))
}

/// The rows the records of `rows` hold, read by their ids as reading the
/// tree whole always did: names, family links, witnesses, citations,
/// repository links, media links and crops.
async fn load_held(db: &DatabaseConnection, rows: &mut TreeRecords) -> Result<(), OxidGeneError> {
    let person_ids: Vec<Uuid> = rows.persons.iter().map(|p| p.id).collect();
    rows.person_names = PersonNameRepo::list_by_persons(db, &person_ids).await?;
    let family_ids: Vec<Uuid> = rows.families.iter().map(|f| f.id).collect();
    rows.family_spouses = FamilySpouseRepo::list_by_families(db, &family_ids).await?;
    rows.family_children = FamilyChildRepo::list_by_families(db, &family_ids).await?;
    let event_ids: Vec<Uuid> = rows.events.iter().map(|e| e.id).collect();
    rows.event_witnesses = EventWitnessRepo::list_by_events(db, &event_ids).await?;
    let source_ids: Vec<Uuid> = rows.sources.iter().map(|s| s.id).collect();
    rows.citations = CitationRepo::list_by_sources(db, &source_ids).await?;
    rows.source_repositories = SourceRepositoryRepo::list_by_sources(db, &source_ids).await?;
    let media_ids: Vec<Uuid> = rows.media.iter().map(|m| m.id).collect();
    rows.media_links = MediaLinkRepo::list_by_medias(db, &media_ids).await?;
    rows.vignettes = VignetteRepo::list_for_medias(db, &media_ids).await?;
    Ok(())
}

/// The persons each scope of an export of `tree` keeps, one list a scope:
/// the scope asked for, and on the web the exporter's access scope and the
/// visitor scope when the export is the tree as a Visitor sees it.
async fn scopes_of(
    db: &DatabaseConnection,
    tree: &Tree,
    scope: Option<&TagTarget>,
    privacy: ExportPrivacy,
) -> Result<Vec<Vec<Uuid>>, OxidGeneError> {
    let mut scopes: Vec<Vec<Uuid>> = Vec::new();
    if let Some(spec) = scope {
        scopes.push(tag_bulk::export_persons(db, tree.id, spec).await?);
    }
    #[cfg(feature = "auth")]
    for scope in [
        privacy.access_scope,
        tree.visitor_scope_id
            .filter(|_| privacy.apply_visitor_rules),
    ]
    .into_iter()
    .flatten()
    {
        scopes.push(
            crate::service::access_scope::scope_persons(db, scope)
                .await?
                .into_iter()
                .collect(),
        );
    }
    #[cfg(not(feature = "auth"))]
    let _ = privacy;
    Ok(scopes)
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
