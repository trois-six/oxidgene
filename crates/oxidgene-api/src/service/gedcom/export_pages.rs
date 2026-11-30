//! An export read a page of rows at a time while it is written
//! (docs/architecture.md §6.2).
//!
//! An export is planned first ([`plan`]): what its scopes and privacy
//! options leave out ([`Cut`]), then the [`ExportContext`] of the records
//! it writes, read as pages of ids, and the kept GEDCOM scanned. The
//! records are then read a page at a time ([`Reader`]): a page of persons
//! with their names, events, family links, citations, notes, media links
//! and crops and what those name, then the families, the shared notes, the
//! sources, the repositories, the media, the tagged places and the crops.
//! Each page goes over a bounded channel to a blocking task that builds its
//! records and hands them to `oxidged`'s streaming writer — twice, the
//! first time to the writer's survey ([`write`]) — or collects them into one
//! dataset for a destination that does not stream.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use oxidgene_core::OxidGeneError;
use oxidgene_core::types::{Event, GedcomKept, KeptEntityKind, Media, Tree};
use oxidgene_db::repo::{ExportAnchor, ExportRepo, TreeRepo};
use oxidgene_gedcom::export::{
    ExportChoices, ExportContext, ExportContextBuilder, ExportOptions, ExportPart, ExportTarget,
    GedzipFileWriter, KeptGedcom, PagedExport, SubmitterSettings, archive_path,
};
use sea_orm::DatabaseConnection;
use tokio::sync::mpsc;
use uuid::Uuid;

use super::export_cut::{Cut, Table};
use super::{ExportPrivacy, GedzipArchiveWriter, TreeRecords};
use crate::service::tag_bulk::{self, TagTargetSpec};

/// How many records a page holds by default: the persons, families,
/// sources, repositories or media whose rows one read gathers.
pub const PAGE_SIZE: usize = 500;

/// How many pages wait between the reads and the writer.
const PAGES_IN_FLIGHT: usize = 2;

/// How an export reads the tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportPaging {
    /// The records a page holds.
    pub page_size: usize,
    /// Collect the pages into one dataset whatever the destination: what
    /// a destination that does not stream does, asked for to compare.
    pub whole: bool,
}

impl Default for ExportPaging {
    fn default() -> Self {
        Self {
            page_size: PAGE_SIZE,
            whole: false,
        }
    }
}

/// An export planned (`plan_export`): what it leaves out, the numbers of the
/// records it writes, the kept GEDCOM it puts back, and the media a GEDZIP
/// packs.
pub struct ExportPlan {
    tree: Tree,
    choices: ExportChoices,
    for_archive: bool,
    cut: Cut,
    ctx: ExportContext,
    kept: KeptGedcom,
    /// The archive entry of each medium a GEDZIP packs.
    media_paths: HashMap<Uuid, String>,
    /// What a GEDZIP must contain, as (storage key, path inside the
    /// archive).
    media_files: Vec<(String, String)>,
    /// What planning warned of.
    warnings: Vec<String>,
}

impl ExportPlan {
    /// The options the export writes with.
    fn options(&self) -> ExportOptions<'_> {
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
}

/// Plan the export of tree `tree_id`, its ids read `page_size` at a time.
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
    scope: Option<&TagTargetSpec>,
    for_archive: bool,
    privacy: ExportPrivacy,
    page_size: usize,
) -> Result<ExportPlan, OxidGeneError> {
    // Verify tree exists; its "Who am I?" person names the submitter.
    let tree = TreeRepo::get(db, tree_id).await?;
    let page = page_size as u64;
    let cut = cut_of(db, &tree, scope, privacy, page).await?;
    let mut builder = ExportContextBuilder::new(choices);
    builder.persons(kept_ids(db, tree_id, &cut, Table::Person, page).await?);
    builder.families(kept_ids(db, tree_id, &cut, Table::Family, page).await?);
    if choices.include_notes_and_sources {
        builder.sources(kept_ids(db, tree_id, &cut, Table::Source, page).await?);
        builder.repositories(kept_ids(db, tree_id, &cut, Table::Repository, page).await?);
        let mut after = None;
        loop {
            let mut notes = ExportRepo::shared_notes_page(db, tree_id, after, page).await?;
            let Some(last) = notes.last() else { break };
            after = Some(last.id);
            notes.retain(|note| cut.keeps_note(note));
            builder.notes(&notes);
        }
    }
    let (media_paths, media_files) = if choices.include_media {
        media_of(db, tree_id, &cut, for_archive, page, &mut builder).await?
    } else {
        (HashMap::new(), Vec::new())
    };
    builder.withheld(cut.withheld().iter().copied());
    let (ctx, mut warnings) = builder.finish();
    let mut kept = KeptGedcom::default();
    let mut after = None;
    loop {
        let mut rows = ExportRepo::kept_page(db, tree_id, after, page).await?;
        let Some(last) = rows.last() else { break };
        after = Some(last.id);
        cut.apply_kept(&mut rows);
        kept.scan(&rows, &ctx, choices, &mut warnings);
    }
    Ok(ExportPlan {
        tree,
        choices,
        for_archive,
        cut,
        ctx,
        kept,
        media_paths,
        media_files,
        warnings,
    })
}

/// What the scopes and the privacy options of an export of `tree` leave
/// out ([`Cut::plan`]).
async fn cut_of(
    db: &DatabaseConnection,
    tree: &Tree,
    scope: Option<&TagTargetSpec>,
    privacy: ExportPrivacy,
    page: u64,
) -> Result<Cut, OxidGeneError> {
    let mut scopes: Vec<Vec<Uuid>> = Vec::new();
    if let Some(spec) = scope {
        scopes.push(tag_bulk::export_persons(db, tree.id, spec).await?);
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
        scopes.push(
            crate::service::access_scope::scope_persons(db, scope)
                .await?
                .into_iter()
                .collect(),
        );
    }
    let excluded = excluded_persons(db, tree.id, privacy).await?;
    Cut::plan(db, tree, &scopes, privacy, &excluded, page).await
}

/// The ids of the records of `table` of tree `tree_id` the export writes,
/// in id order, read `page` at a time: persons, families, sources or
/// repositories.
async fn kept_ids(
    db: &DatabaseConnection,
    tree_id: Uuid,
    cut: &Cut,
    table: Table,
    page: u64,
) -> Result<Vec<Uuid>, OxidGeneError> {
    let mut kept = Vec::new();
    let mut after = None;
    loop {
        let ids = match table {
            Table::Family => ExportRepo::family_ids(db, tree_id, after, page).await?,
            Table::Source => ExportRepo::source_ids(db, tree_id, after, page).await?,
            Table::Repository => ExportRepo::repository_ids(db, tree_id, after, page).await?,
            _ => ExportRepo::person_ids(db, tree_id, after, page).await?,
        };
        let Some(last) = ids.last() else {
            return Ok(kept);
        };
        after = Some(*last);
        kept.extend(ids.into_iter().filter(|id| cut.keeps(table, *id)));
    }
}

/// The media of tree `tree_id` the export writes, given to `builder` a page
/// at a time; and for a GEDZIP (`for_archive`) the archive entry of each
/// medium it packs, and what it packs, as (storage key, path inside the
/// archive).
///
/// A GEDZIP carries the bytes, so its `FILE` lines name entries inside the
/// archive rather than the paths whatever produced the record used. Media
/// we hold no bytes for keep their original value — there is nothing to
/// pack for them and nothing better to say.
async fn media_of(
    db: &DatabaseConnection,
    tree_id: Uuid,
    cut: &Cut,
    for_archive: bool,
    page: u64,
    builder: &mut ExportContextBuilder,
) -> Result<(HashMap<Uuid, String>, Vec<(String, String)>), OxidGeneError> {
    let mut media_paths = HashMap::new();
    let mut media_files = Vec::new();
    let mut after = None;
    loop {
        let mut media = ExportRepo::media_page(db, tree_id, after, page).await?;
        let Some(last) = media.last() else {
            return Ok((media_paths, media_files));
        };
        after = Some(last.id);
        media.retain(|medium| cut.keeps(Table::Media, medium.id));
        if !for_archive {
            builder.media(&media, ExportTarget::Gedcom);
            continue;
        }
        for medium in &media {
            if let (Some(path), Some(key)) = (archive_path(medium), medium.storage_key.clone()) {
                media_paths.insert(medium.id, path.clone());
                media_files.push((key, path));
            }
        }
        let target = ExportTarget::Gedzip {
            media_paths: &media_paths,
        };
        builder.media(&media, target);
    }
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

/// What a page builds.
#[derive(Debug)]
enum PagePart {
    Submitter,
    Individuals,
    Families,
    SharedNotes,
    Sources,
    Repositories,
    /// The pages of documents these ids name (sorted).
    Multimedia(Vec<Uuid>),
    Places,
    Vignettes,
}

/// A page of an export: the rows of its records and what they name, the
/// records it builds, and the kept GEDCOM of those records.
struct Page {
    rows: TreeRecords,
    part: PagePart,
    kept: Vec<GedcomKept>,
}

impl PagePart {
    /// The part's name, as the trace of a page gives it.
    fn name(&self) -> &'static str {
        match self {
            Self::Submitter => "submitter",
            Self::Individuals => "individuals",
            Self::Families => "families",
            Self::SharedNotes => "shared_notes",
            Self::Sources => "sources",
            Self::Repositories => "repositories",
            Self::Multimedia(_) => "multimedia",
            Self::Places => "places",
            Self::Vignettes => "vignettes",
        }
    }
}

impl Page {
    fn part(&self) -> ExportPart<'_> {
        match &self.part {
            PagePart::Submitter => ExportPart::Submitter,
            PagePart::Individuals => ExportPart::Individuals,
            PagePart::Families => ExportPart::Families,
            PagePart::SharedNotes => ExportPart::SharedNotes,
            PagePart::Sources => ExportPart::Sources,
            PagePart::Repositories => ExportPart::Repositories,
            PagePart::Multimedia(only) => ExportPart::Multimedia { only: Some(only) },
            PagePart::Places => ExportPart::Places,
            PagePart::Vignettes => ExportPart::Vignettes,
        }
    }
}

/// What goes from the reads to the writer.
enum Feed {
    Page(Box<Page>),
    /// Every page of a pass was sent.
    End,
}

/// `a` and `b`, rows read by two anchors, as one list in id order, each row
/// once.
fn merged<T>(mut a: Vec<T>, b: Vec<T>, id: impl Fn(&T) -> Uuid) -> Vec<T> {
    a.extend(b);
    a.sort_by_key(&id);
    a.dedup_by_key(|row| id(row));
    a
}

/// The ids `ids` names, each once, in order.
fn distinct(ids: impl IntoIterator<Item = Uuid>) -> Vec<Uuid> {
    let mut ids: Vec<Uuid> = ids.into_iter().collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// The records an export reads a page of ids at a time.
#[derive(Debug, Clone, Copy)]
enum Paged {
    Individuals,
    Families,
    Sources,
    Repositories,
    Multimedia,
}

/// Reads an export's pages.
struct Reader<'a> {
    db: &'a DatabaseConnection,
    plan: &'a ExportPlan,
    page_size: usize,
}

impl Reader<'_> {
    fn tree(&self) -> Uuid {
        self.plan.tree.id
    }

    /// Send every page of the export to `tx`, in the order the export
    /// writes them; false when the writer stopped taking them.
    async fn pass(&self, tx: &mpsc::Sender<Feed>) -> Result<bool, OxidGeneError> {
        let ctx = &self.plan.ctx;
        if !self.send(tx, self.submitter().await?).await {
            return Ok(false);
        }
        let paged = [
            (Paged::Individuals, ctx.persons().ids()),
            (Paged::Families, ctx.families().ids()),
        ];
        if !self.send_pages(tx, &paged).await? {
            return Ok(false);
        }
        if ctx.shared_note_count() > 0 && !self.send(tx, self.shared_notes().await?).await {
            return Ok(false);
        }
        let paged = [
            (Paged::Sources, ctx.sources().ids()),
            (Paged::Repositories, ctx.repositories().ids()),
            (Paged::Multimedia, ctx.media().ids()),
        ];
        let sent = self.send_pages(tx, &paged).await?
            && self.places(tx).await?
            && (!self.plan.choices.include_media || self.vignettes(tx).await?);
        Ok(sent && tx.send(Feed::End).await.is_ok())
    }

    /// Send the pages of the records of `paged`, a page of ids at a time;
    /// false when the writer stopped taking pages.
    async fn send_pages(
        &self,
        tx: &mpsc::Sender<Feed>,
        paged: &[(Paged, &[Uuid])],
    ) -> Result<bool, OxidGeneError> {
        let n = self.page_size.max(1);
        for (kind, ids) in paged {
            for ids in ids.chunks(n) {
                let page = match kind {
                    Paged::Individuals => self.individuals(ids).await?,
                    Paged::Families => self.families(ids).await?,
                    Paged::Sources => self.sources(ids).await?,
                    Paged::Repositories => self.repositories(ids).await?,
                    Paged::Multimedia => self.multimedia(ids).await?,
                };
                if !self.send(tx, page).await {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// Send `page`, cut; false when the writer stopped taking pages.
    async fn send(&self, tx: &mpsc::Sender<Feed>, mut page: Page) -> bool {
        tracing::debug!(export.part = page.part.name(), "export page read");
        self.plan.cut.apply(&mut page.rows);
        self.plan.cut.apply_kept(&mut page.kept);
        tx.send(Feed::Page(Box::new(page))).await.is_ok()
    }

    /// The submitter: the names of the "Who am I?" person.
    async fn submitter(&self) -> Result<Page, OxidGeneError> {
        let mut rows = TreeRecords::default();
        if let Some(person) = self.plan.tree.self_person_id {
            rows.person_names = ExportRepo::names_of(self.db, self.tree(), &[person]).await?;
        }
        let kept = match self.plan.kept.submitter() {
            Some(id) => ExportRepo::kept(self.db, KeptEntityKind::Submitter, &[id]).await?,
            None => Vec::new(),
        };
        Ok(Page {
            rows,
            part: PagePart::Submitter,
            kept,
        })
    }

    /// The persons `ids` and what their records hold: names, events (and
    /// the family events they witness, whose `ASSO` a 5.5.1 file writes
    /// beneath the witness), family links, citations, notes, media links and
    /// crops, with the places and media these name.
    async fn individuals(&self, ids: &[Uuid]) -> Result<Page, OxidGeneError> {
        let (db, tree) = (self.db, self.tree());
        let mut rows = TreeRecords {
            persons: merged(ExportRepo::persons(db, ids).await?, Vec::new(), |p| p.id),
            person_names: ExportRepo::names_of(db, tree, ids).await?,
            family_spouses: merged(
                ExportRepo::family_spouses(db, false, ids).await?,
                Vec::new(),
                |l| l.id,
            ),
            family_children: merged(
                ExportRepo::family_children(db, false, ids).await?,
                Vec::new(),
                |l| l.id,
            ),
            ..TreeRecords::default()
        };
        let own = self.events_of_persons(&mut rows, ids).await?;
        self.held(&mut rows, ExportAnchor::Person, ids, &own)
            .await?;
        let kept = ExportRepo::kept(db, KeptEntityKind::Person, ids).await?;
        Ok(Page {
            rows,
            part: PagePart::Individuals,
            kept,
        })
    }

    /// Into `rows`, the events of the persons `ids` and the family events
    /// they witness, with the witnesses of both; the ids of their own.
    async fn events_of_persons(
        &self,
        rows: &mut TreeRecords,
        ids: &[Uuid],
    ) -> Result<Vec<Uuid>, OxidGeneError> {
        let db = self.db;
        let own = ExportRepo::events_of_persons(db, ids).await?;
        let own_ids: Vec<Uuid> = own.iter().map(|e| e.id).collect();
        let witnesses = merged(
            ExportRepo::witnesses(db, true, &own_ids).await?,
            ExportRepo::witnesses(db, false, ids).await?,
            |w| w.id,
        );
        let own_set: HashSet<Uuid> = own_ids.iter().copied().collect();
        let witnessed = distinct(
            witnesses
                .iter()
                .map(|w| w.event_id)
                .filter(|event| !own_set.contains(event)),
        );
        let family_events: Vec<Event> = ExportRepo::events(db, &witnessed)
            .await?
            .into_iter()
            .filter(|e| e.person_id.is_none() && e.family_id.is_some())
            .collect();
        rows.events = merged(own, family_events, |e| e.id);
        rows.event_witnesses = witnesses;
        rows.event_witnesses.sort_by_key(|w| (w.sort_order, w.id));
        Ok(own_ids)
    }

    /// The families `ids` and what their records hold: spouse and child
    /// links (with the spouses, whose sex places them), events and their
    /// witnesses, citations, notes, media links and crops, with the places
    /// and media these name.
    async fn families(&self, ids: &[Uuid]) -> Result<Page, OxidGeneError> {
        let db = self.db;
        let spouses = merged(
            ExportRepo::family_spouses(db, true, ids).await?,
            Vec::new(),
            |l| l.id,
        );
        let spouse_ids = distinct(spouses.iter().map(|l| l.person_id));
        let events = merged(
            ExportRepo::events_of_families(db, ids).await?,
            Vec::new(),
            |e| e.id,
        );
        let event_ids: Vec<Uuid> = events.iter().map(|e| e.id).collect();
        let mut rows = TreeRecords {
            families: merged(ExportRepo::families(db, ids).await?, Vec::new(), |f| f.id),
            persons: merged(
                ExportRepo::persons(db, &spouse_ids).await?,
                Vec::new(),
                |p| p.id,
            ),
            family_spouses: spouses,
            family_children: merged(
                ExportRepo::family_children(db, true, ids).await?,
                Vec::new(),
                |l| l.id,
            ),
            event_witnesses: ExportRepo::witnesses(db, true, &event_ids).await?,
            events,
            ..TreeRecords::default()
        };
        rows.event_witnesses.sort_by_key(|w| (w.sort_order, w.id));
        self.held(&mut rows, ExportAnchor::Family, ids, &event_ids)
            .await?;
        let kept = ExportRepo::kept(db, KeptEntityKind::Family, ids).await?;
        Ok(Page {
            rows,
            part: PagePart::Families,
            kept,
        })
    }

    /// Into `rows`, what the records `ids` of `anchor` and their events
    /// hold: the citations and notes of the records and of their own events
    /// `own`, the media links and crops of the records and of every event of
    /// `rows`; then the places and media these name.
    async fn held(
        &self,
        rows: &mut TreeRecords,
        anchor: ExportAnchor,
        ids: &[Uuid],
        own: &[Uuid],
    ) -> Result<(), OxidGeneError> {
        let db = self.db;
        let events: Vec<Uuid> = rows.events.iter().map(|e| e.id).collect();
        let event = ExportAnchor::Event;
        rows.citations = merged(
            ExportRepo::citations(db, anchor, ids).await?,
            ExportRepo::citations(db, event, own).await?,
            |c| c.id,
        );
        rows.notes = merged(
            ExportRepo::notes(db, anchor, ids).await?,
            ExportRepo::notes(db, event, own).await?,
            |n| n.id,
        );
        rows.media_links = merged(
            ExportRepo::media_links(db, anchor, ids).await?,
            ExportRepo::media_links(db, event, &events).await?,
            |l| l.id,
        );
        rows.vignettes = merged(
            ExportRepo::vignettes(db, anchor, ids).await?,
            ExportRepo::vignettes(db, event, &events).await?,
            |v| v.id,
        );
        self.named(rows).await
    }

    /// The places the events of `rows` name, and the media its links and
    /// crops show, with every page of the documents among them.
    async fn named(&self, rows: &mut TreeRecords) -> Result<(), OxidGeneError> {
        let db = self.db;
        let places = distinct(rows.events.iter().filter_map(|e| e.place_id));
        rows.places = merged(ExportRepo::places(db, &places).await?, Vec::new(), |p| p.id);
        let shown = distinct(
            rows.media_links
                .iter()
                .map(|l| l.media_id)
                .chain(rows.vignettes.iter().map(|v| v.media_id)),
        );
        rows.media = self
            .with_pages(ExportRepo::media(db, &shown).await?)
            .await?;
        Ok(())
    }

    /// `media`, with every page of the documents among them and the
    /// document of every page, in id order.
    async fn with_pages(&self, media: Vec<Media>) -> Result<Vec<Media>, OxidGeneError> {
        let db = self.db;
        let have: HashSet<Uuid> = media.iter().map(|m| m.id).collect();
        let parents = distinct(
            media
                .iter()
                .filter_map(|m| m.parent_media_id)
                .filter(|parent| !have.contains(parent)),
        );
        let parents = ExportRepo::media(db, &parents).await?;
        let documents = distinct(
            media
                .iter()
                .chain(&parents)
                .filter(|m| m.is_document())
                .map(|m| m.id),
        );
        let pages = ExportRepo::pages_of(db, &documents).await?;
        let media = merged(media, parents, |m| m.id);
        Ok(merged(media, pages, |m| m.id))
    }

    /// The shared note records: their kept GEDCOM, the context holding
    /// their texts.
    async fn shared_notes(&self) -> Result<Page, OxidGeneError> {
        let groups = distinct(self.plan.ctx.shared_note_groups());
        let kept = ExportRepo::kept(self.db, KeptEntityKind::Note, &groups).await?;
        Ok(Page {
            rows: TreeRecords::default(),
            part: PagePart::SharedNotes,
            kept,
        })
    }

    /// The sources `ids`, their notes and their repository links.
    async fn sources(&self, ids: &[Uuid]) -> Result<Page, OxidGeneError> {
        let db = self.db;
        let mut source_repositories = ExportRepo::source_repositories(db, ids).await?;
        source_repositories.sort_by_key(|l| (l.sort_order, l.id));
        let rows = TreeRecords {
            sources: merged(ExportRepo::sources(db, ids).await?, Vec::new(), |s| s.id),
            notes: merged(
                ExportRepo::notes(db, ExportAnchor::Source, ids).await?,
                Vec::new(),
                |n| n.id,
            ),
            source_repositories,
            ..TreeRecords::default()
        };
        let kept = ExportRepo::kept(db, KeptEntityKind::Source, ids).await?;
        Ok(Page {
            rows,
            part: PagePart::Sources,
            kept,
        })
    }

    /// The repositories `ids` and their notes.
    async fn repositories(&self, ids: &[Uuid]) -> Result<Page, OxidGeneError> {
        let db = self.db;
        let rows = TreeRecords {
            repositories: merged(ExportRepo::repositories(db, ids).await?, Vec::new(), |r| {
                r.id
            }),
            notes: merged(
                ExportRepo::notes(db, ExportAnchor::Repository, ids).await?,
                Vec::new(),
                |n| n.id,
            ),
            ..TreeRecords::default()
        };
        let kept = ExportRepo::kept(db, KeptEntityKind::Repository, ids).await?;
        Ok(Page {
            rows,
            part: PagePart::Repositories,
            kept,
        })
    }

    /// The pages `ids` of documents, with their documents and the other
    /// pages of these (a page's title counts them), the notes of both, the
    /// crops of the pages and the places of the documents.
    async fn multimedia(&self, ids: &[Uuid]) -> Result<Page, OxidGeneError> {
        let db = self.db;
        let media = self.with_pages(ExportRepo::media(db, ids).await?).await?;
        let all: Vec<Uuid> = media.iter().map(|m| m.id).collect();
        let places = distinct(media.iter().filter_map(|m| m.place_id));
        let rows = TreeRecords {
            notes: merged(
                ExportRepo::notes(db, ExportAnchor::Media, &all).await?,
                Vec::new(),
                |n| n.id,
            ),
            vignettes: merged(
                ExportRepo::vignettes(db, ExportAnchor::Media, ids).await?,
                Vec::new(),
                |v| v.id,
            ),
            places: merged(ExportRepo::places(db, &places).await?, Vec::new(), |p| p.id),
            media,
            ..TreeRecords::default()
        };
        let kept = ExportRepo::kept(db, KeptEntityKind::Media, ids).await?;
        Ok(Page {
            rows,
            part: PagePart::Multimedia(ids.to_vec()),
            kept,
        })
    }

    /// The tagged places, a page at a time, with the events naming them:
    /// those no written event names are records of their own.
    async fn places(&self, tx: &mpsc::Sender<Feed>) -> Result<bool, OxidGeneError> {
        let (db, tree) = (self.db, self.tree());
        let mut after = None;
        loop {
            let mut places =
                ExportRepo::places_page(db, tree, after, self.page_size as u64).await?;
            let Some(last) = places.last() else {
                return Ok(true);
            };
            after = Some(last.id);
            places.retain(|place| !place.tags.is_empty());
            if places.is_empty() {
                continue;
            }
            let ids: Vec<Uuid> = places.iter().map(|p| p.id).collect();
            let events = merged(
                ExportRepo::events_naming_places(db, &ids).await?,
                Vec::new(),
                |e| e.id,
            );
            let rows = TreeRecords {
                places,
                events,
                ..TreeRecords::default()
            };
            let page = Page {
                rows,
                part: PagePart::Places,
                kept: Vec::new(),
            };
            if !self.send(tx, page).await {
                return Ok(false);
            }
        }
    }

    /// The crops, by the media they cut, a page at a time, with their media
    /// and events: those that cannot be written are warned of.
    async fn vignettes(&self, tx: &mpsc::Sender<Feed>) -> Result<bool, OxidGeneError> {
        let (db, tree) = (self.db, self.tree());
        let mut after = None;
        loop {
            let media = ExportRepo::media_ids(db, tree, after, self.page_size as u64).await?;
            let Some(last) = media.last() else {
                return Ok(true);
            };
            after = Some(*last);
            let vignettes = merged(
                ExportRepo::vignettes(db, ExportAnchor::Media, &media).await?,
                Vec::new(),
                |v| v.id,
            );
            if vignettes.is_empty() {
                continue;
            }
            let shown = distinct(vignettes.iter().map(|v| v.media_id));
            let events = distinct(vignettes.iter().filter_map(|v| v.event_id));
            let rows = TreeRecords {
                media: merged(ExportRepo::media(db, &shown).await?, Vec::new(), |m| m.id),
                events: merged(ExportRepo::events(db, &events).await?, Vec::new(), |e| e.id),
                vignettes,
                ..TreeRecords::default()
            };
            let page = Page {
                rows,
                part: PagePart::Vignettes,
                kept: Vec::new(),
            };
            if !self.send(tx, page).await {
                return Ok(false);
            }
        }
    }
}

/// Where an export is written.
#[derive(Debug, Clone)]
pub enum ExportOutput {
    /// GEDCOM text held whole: a tree duplicated through it.
    Text,
    /// A `.ged` file.
    Ged(PathBuf),
    /// A GEDZIP file, its `gedcom.ged` written through the file `spill`;
    /// its media are to add, then the archive to finish.
    Gedzip { path: PathBuf, spill: PathBuf },
}

/// What an export wrote: its text when held whole, the archive of a GEDZIP
/// with the media it is to pack, its warnings, and what a `.ged` lost for
/// its destination.
pub struct Exported {
    /// Whether the records were written as the pages gave them, rather
    /// than collected into one dataset.
    pub streamed: bool,
    pub text: Option<String>,
    pub archive: Option<GedzipArchiveWriter>,
    /// What a GEDZIP must contain, as (storage key, path inside the
    /// archive).
    pub media_files: Vec<(String, String)>,
    pub warnings: Vec<String>,
    pub report: Option<oxidgene_gedcom::DestinationReport>,
}

/// Write the export `plan` describes to `output`, reading the tree as
/// `paging` says: streamed when the destination streams, the pages read
/// twice, else collected into one dataset.
pub(super) async fn write(
    db: &DatabaseConnection,
    plan: Arc<ExportPlan>,
    output: ExportOutput,
    paging: ExportPaging,
) -> Result<Exported, OxidGeneError> {
    let streamed = !paging.whole
        && !matches!(output, ExportOutput::Text)
        && oxidgene_gedcom::export::streams(&plan.ctx, &plan.options());
    let (tx, rx) = mpsc::channel(PAGES_IN_FLIGHT);
    let writer_plan = Arc::clone(&plan);
    let span = tracing::info_span!("export.serialize", export.streamed = streamed);
    let writer = super::super::blocking::spawn_in(span, move || {
        write_pages(&writer_plan, rx, output, streamed)
    });
    let reader = Reader {
        db,
        plan: &plan,
        page_size: paging.page_size,
    };
    let mut read = Ok(());
    for _ in 0..if streamed { 2 } else { 1 } {
        match reader.pass(&tx).await {
            Ok(true) => {}
            Ok(false) => break,
            Err(error) => {
                read = Err(error);
                break;
            }
        }
    }
    drop(tx);
    let written = writer
        .await
        .map_err(|error| OxidGeneError::Internal(error.to_string()))?;
    read?;
    let mut exported = written?;
    let mut warnings = plan.warnings.clone();
    warnings.append(&mut exported.warnings);
    exported.warnings = warnings;
    Ok(exported)
}

/// Take the pages of one pass from `rx`, each to `page`.
fn take_pass(
    rx: &mut mpsc::Receiver<Feed>,
    mut page: impl FnMut(&Page) -> Result<(), OxidGeneError>,
) -> Result<(), OxidGeneError> {
    loop {
        match rx.blocking_recv() {
            Some(Feed::Page(p)) => page(&p)?,
            Some(Feed::End) => return Ok(()),
            None => return Err(OxidGeneError::Internal("the export's pages stopped".into())),
        }
    }
}

/// Build and write the pages `rx` gives, as [`write`] says: blocking work.
fn write_pages(
    plan: &ExportPlan,
    mut rx: mpsc::Receiver<Feed>,
    output: ExportOutput,
    streamed: bool,
) -> Result<Exported, OxidGeneError> {
    let export = PagedExport::new(&plan.ctx, plan.options(), &plan.kept);
    let mut exported = Exported {
        streamed,
        text: None,
        archive: None,
        media_files: Vec::new(),
        warnings: Vec::new(),
        report: None,
    };
    if streamed {
        write_streamed(&export, &mut rx, &output, &mut exported)?;
    } else {
        write_whole(&export, &mut rx, output, &mut exported)?;
    }
    if exported.archive.is_some() || exported.text.is_some() {
        exported.media_files = plan.media_files.clone();
    }
    Ok(exported)
}

/// The two passes of a streamed export: the survey, then the records
/// written into the `.ged` or the GEDZIP's `gedcom.ged` as they come.
fn write_streamed(
    export: &PagedExport<'_>,
    rx: &mut mpsc::Receiver<Feed>,
    output: &ExportOutput,
    exported: &mut Exported,
) -> Result<(), OxidGeneError> {
    let mut survey = export.survey()?;
    take_pass(rx, |p| {
        Ok(survey.page(&p.rows.export_records(), &[p.part()], &p.kept)?)
    })?;
    let survey = survey.into_survey()?;
    let (file, archive) = match output {
        ExportOutput::Ged(path) => (path, None),
        ExportOutput::Gedzip { path, spill } => (spill, Some(path)),
        ExportOutput::Text => {
            return Err(OxidGeneError::Internal(
                "a text held whole is not streamed".into(),
            ));
        }
    };
    let out = std::io::BufWriter::new(std::fs::File::create(file)?);
    let mut pass = export.stream(survey, out)?;
    take_pass(rx, |p| {
        Ok(pass.page(&p.rows.export_records(), &[p.part()], &p.kept)?)
    })?;
    let streamed = pass.finish()?;
    std::io::Write::flush(&mut { streamed.out })?;
    exported.warnings = streamed.warnings;
    exported.report = streamed.report;
    if let Some(path) = archive {
        let mut archive = Box::new(GedzipFileWriter::create(path)?);
        archive.write_gedcom_file(file)?;
        exported.archive = Some(archive);
    }
    Ok(())
}

/// The one pass of an export written whole: the pages collected into one
/// dataset, then written.
fn write_whole(
    export: &PagedExport<'_>,
    rx: &mut mpsc::Receiver<Feed>,
    output: ExportOutput,
    exported: &mut Exported,
) -> Result<(), OxidGeneError> {
    let mut pass = export.whole();
    take_pass(rx, |p| {
        Ok(pass.page(&p.rows.export_records(), &[p.part()], &p.kept)?)
    })?;
    let whole = pass.into_whole();
    match output {
        ExportOutput::Text => {
            let (text, report, warnings) = whole.into_text()?;
            exported.text = Some(text);
            exported.report = report;
            exported.warnings = warnings;
        }
        ExportOutput::Ged(path) => {
            let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
            let (report, warnings) = whole.write_ged(&mut out)?;
            std::io::Write::flush(&mut out)?;
            exported.report = report;
            exported.warnings = warnings;
        }
        ExportOutput::Gedzip { path, spill } => {
            let mut archive = Box::new(GedzipFileWriter::create(&path)?);
            exported.warnings = whole.write_gedzip(&mut archive, &spill)?;
            exported.archive = Some(archive);
        }
    }
    Ok(())
}
