//! The pages of an export of a tree read by pages (docs/architecture.md
//! §6.2), read back from their spools ([`super::export_read`]) in the order
//! the export writes them: the submitter, then the persons, the families,
//! the shared notes, the sources, the repositories, the pages of documents,
//! the tagged places and the crops. A page's rows come from its spool, the
//! places and media they name from what the read held; they are cut as
//! planned and put in the order of the tree read whole
//! ([`TreeRecords::order`]), so that a record is built alike either way.

use oxidgene_core::OxidGeneError;
use oxidgene_core::types::GedcomKept;
use oxidgene_gedcom::export::ExportPart;
use uuid::Uuid;

use super::TreeRecords;
use super::export_plan::ExportPlan;
use super::export_read::{Bucket, Read, Row, distinct};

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
pub(super) struct Page {
    pub(super) rows: TreeRecords,
    part: PagePart,
    pub(super) kept: Vec<GedcomKept>,
}

impl Page {
    /// The part of the export the page builds.
    pub(super) fn part(&self) -> ExportPart<'_> {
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

/// Hand each page of the export `plan` describes, read by pages from
/// `read`, to `each`, in the order the export writes them.
pub(super) fn each_page(
    plan: &ExportPlan,
    read: &Read,
    mut each: impl FnMut(Page) -> Result<(), OxidGeneError>,
) -> Result<(), OxidGeneError> {
    let buckets = buckets(plan, read);
    // The pages are read back and decoded on a thread of their own, two
    // ahead of the one built and written.
    std::thread::scope(|scope| {
        let (tx, rx) = std::sync::mpsc::sync_channel::<Result<Page, OxidGeneError>>(2);
        scope.spawn(move || {
            for (bucket, part) in buckets {
                let decoded = page(plan, read, bucket, part).map(|mut page| {
                    plan.cut.apply(&mut page.rows);
                    page.rows.order();
                    page
                });
                let failed = decoded.is_err();
                if tx.send(decoded).is_err() || failed {
                    return;
                }
            }
        });
        for page in rx {
            each(page?)?;
        }
        Ok(())
    })
}

/// The spools of the pages of the export `plan` describes, read by pages
/// from `read`, with what each builds, in the order they are written.
fn buckets(plan: &ExportPlan, read: &Read) -> Vec<(Bucket, PagePart)> {
    let layout = &read.layout;
    let mut buckets = vec![(Bucket::Submitter, PagePart::Submitter)];
    for n in 0..layout.count(&layout.persons) {
        buckets.push((Bucket::Individuals(n), PagePart::Individuals));
    }
    for n in 0..layout.count(&layout.families) {
        buckets.push((Bucket::Families(n), PagePart::Families));
    }
    if plan.ctx.shared_note_count() > 0 {
        buckets.push((Bucket::SharedNotes, PagePart::SharedNotes));
    }
    if plan.choices.include_notes_and_sources {
        for n in 0..layout.count(&layout.sources) {
            buckets.push((Bucket::Sources(n), PagePart::Sources));
        }
        for n in 0..layout.count(&layout.repositories) {
            buckets.push((Bucket::Repositories(n), PagePart::Repositories));
        }
    }
    if plan.choices.include_media {
        for (n, ids) in (0u32..).zip(layout.pages.chunks(layout.size)) {
            buckets.push((Bucket::Multimedia(n), PagePart::Multimedia(ids.to_vec())));
        }
    }
    for n in 0..layout.count(&layout.tagged) {
        buckets.push((Bucket::Places(n), PagePart::Places));
    }
    if plan.choices.include_media {
        for n in 0..layout.count(&read.media) {
            buckets.push((Bucket::Vignettes(n), PagePart::Vignettes));
        }
    }
    buckets
}

/// How many OxidGene place records the export `plan` describes writes,
/// from the pages of its tagged places: what the survey of a streamed
/// export declares before any page is written.
pub(super) fn standalone_places(plan: &ExportPlan, read: &Read) -> Result<usize, OxidGeneError> {
    let mut count = 0;
    for n in 0..read.layout.count(&read.layout.tagged) {
        let mut page = page(plan, read, Bucket::Places(n), PagePart::Places)?;
        plan.cut.apply(&mut page.rows);
        page.rows.order();
        count +=
            oxidgene_gedcom::export::standalone_place_count(&plan.ctx, &page.rows.export_records());
    }
    Ok(count)
}

/// The page of `bucket`: its rows read back, with the places and media
/// they name.
fn page(
    plan: &ExportPlan,
    read: &Read,
    bucket: Bucket,
    part: PagePart,
) -> Result<Page, OxidGeneError> {
    let mut rows = TreeRecords::default();
    let mut kept = Vec::new();
    for row in read.partition.rows(bucket)? {
        match row {
            Row::Person(r) => rows.persons.push(r),
            Row::Name(r) => rows.person_names.push(r),
            Row::Family(r) => rows.families.push(r),
            Row::Spouse(r) => rows.family_spouses.push(r),
            Row::Child(r) => rows.family_children.push(r),
            Row::Event(r) => rows.events.push(r),
            Row::Witness(r) => rows.event_witnesses.push(r),
            Row::Citation(r) => rows.citations.push(r),
            Row::Note(r) => rows.notes.push(r),
            Row::Link(r) => rows.media_links.push(r),
            Row::Crop(r) => rows.vignettes.push(r),
            Row::Source(r) => rows.sources.push(r),
            Row::Repository(r) => rows.repositories.push(r),
            Row::SourceRepository(r) => rows.source_repositories.push(r),
            Row::Kept(r) => kept.push(r),
        }
    }
    match &part {
        PagePart::Multimedia(ids) => {
            rows.media = plan.media_with_pages(read, ids);
            let places = distinct(rows.media.iter().filter_map(|m| m.place_id));
            rows.places = plan.places(read, &places);
        }
        PagePart::Places => {
            let Bucket::Places(n) = bucket else {
                unreachable!("a page of places has a spool of places")
            };
            let size = read.layout.size;
            let start = n as usize * size;
            let ids = read.layout.tagged.iter().skip(start).take(size).copied();
            rows.places = plan.places(read, &ids.collect::<Vec<_>>());
        }
        _ => {
            let places = distinct(rows.events.iter().filter_map(|e| e.place_id));
            rows.places = plan.places(read, &places);
            let shown = distinct(
                rows.media_links
                    .iter()
                    .map(|l| l.media_id)
                    .chain(rows.vignettes.iter().map(|v| v.media_id)),
            );
            rows.media = plan.media_with_pages(read, &shown);
        }
    }
    Ok(Page { rows, part, kept })
}
