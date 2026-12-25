//! The Geneanet import wizard's server side.
//!
//! Three halves meet here, and only here. The `.gw` export carries the tree
//! and the join key; a mapping collected from Geneanet's media API carries
//! which photo belongs to whom; the user's own data archives — read where they
//! lie, still zipped — carry the original bytes. See
//! `docs/geneanet-media-import.md` for why none of the three is
//! sufficient alone.
//!
//! The collection and the per-deposit byte lengths arrive already gathered:
//! the desktop wizard issues those requests inside the WebView the user signed
//! in to, so they come from a real browser on a real session rather than from
//! this process. What is left for the server is the part a browser cannot do —
//! reading the archives, joining, and writing rows.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, NaiveDate, Utc};
use futures_util::stream::StreamExt;
use oxidgene_contract::geneanet::MediaFidelity;
use oxidgene_core::OxidGeneError;
use oxidgene_core::enums::{EventType, Privacy};
use oxidgene_core::types::{Portrait, is_remote_url};
use oxidgene_db::repo::{
    GeneanetIdentity, GeneanetRecord, GeneanetRepo, MediaLinkRepo, MediaPatch, MediaRepo,
    NoteFilter, NoteRepo, PersonNamePieces, PersonNameRepo, PersonRepo, PlaceRepo, TreeRepo,
    UploadedMedia, UploadedMediaMetadata, VignetteInput, VignetteRepo,
};
use oxidgene_geneanet::Manifest;
use oxidgene_geneanet::archive::{ArchiveSet, ContentIndex, LocalOriginals};
use oxidgene_geneanet::join::{self, UnjoinedReason};
use oxidgene_geneanet::model::{GeneanetEvent, GeneanetTranscript, ManifestDeposit, ManifestView};
use sea_orm::ConnectionTrait;
use uuid::Uuid;

use crate::media::{self, MediaStore};

use super::background_job::{CancelToken, parse_off_thread};
use super::gedcom::{persist_import_result_in, persisted_entity_count};
pub use oxidgene_contract::geneanet::{GeneanetPreview, GwInspection, IndexedArchive, NeededMedia};
pub use oxidgene_contract::import::{GeneanetImportSummary, IsolatedPerson};

/// How many names each expandable list in the preview carries.
///
/// The counts are the point; the names are there so a user can recognise
/// whether the mismatch is a wrong file or a genuinely absent branch. A few
/// dozen answers that, and the whole list would be thousands of strings
/// crossing the wire for nobody to read.
const SAMPLE_LIMIT: usize = 50;

/// Below this share of keyed references finding a person, the `.gw` and the
/// Geneanet account are almost certainly not the same tree.
///
/// The wizard blocks on this rather than importing a tree with photos on
/// nobody: the failure it catches — picking last year's export, or a relative's
/// — is common and invisible until it is too late to undo cheaply.
const MISMATCH_THRESHOLD: f64 = 0.10;

/// Parses a `.gw` export and reports what it holds, writing nothing.
///
/// This is the first moment a user learns whether they picked the right file,
/// and it costs nothing — which is exactly why the wizard does it on selection
/// rather than at import time.
///
/// # Errors
///
/// Returns `Err` if no person could be read, which is what a `.ged` handed to
/// this function looks like.
pub fn inspect_gw(bytes: &[u8], file_name: &str) -> Result<GwInspection, OxidGeneError> {
    let (database, skipped_blocks) = oxidgene_geneanet::parse_gw(bytes, file_name)
        .map_err(|e| OxidGeneError::Validation(e.to_string()))?;

    Ok(GwInspection {
        person_count: database.persons.len(),
        family_count: database.families.len(),
        skipped_blocks,
    })
}

/// [`inspect_gw`] on the blocking pool: a `.gw` of tens of megabytes is
/// seconds of parsing, which would hold an async worker and every request
/// queued behind it.
///
/// # Errors
///
/// As [`inspect_gw`].
pub async fn inspect_gw_off_thread(
    bytes: impl AsRef<[u8]> + Send + 'static,
    file_name: String,
) -> Result<GwInspection, OxidGeneError> {
    let span = tracing::info_span!("geneweb.inspect", input.bytes = bytes.as_ref().len());
    super::blocking::run(span, move || inspect_gw(bytes.as_ref(), &file_name)).await?
}

/// [`index_archives`] on the blocking pool: opening each archive reads its
/// central directory from disk.
///
/// # Errors
///
/// Only when the blocking task itself fails; an archive that cannot be read
/// is reported in its own row.
pub async fn index_archives_off_thread(
    paths: Vec<String>,
) -> Result<(ArchiveSet, Vec<IndexedArchive>), OxidGeneError> {
    let span = tracing::info_span!("geneanet.archives.index", archive.count = paths.len());
    super::blocking::run(span, move || index_archives(&paths)).await
}

/// Indexes each archive's central directory, extracting nothing.
///
/// Paths, not bytes: the archives are gigabytes and the wizard only reaches
/// this code on desktop, where the server is in-process and the files are the
/// same filesystem's. Reading a few kilobytes per archive is the whole cost.
pub fn index_archives(paths: &[String]) -> (ArchiveSet, Vec<IndexedArchive>) {
    let mut set = ArchiveSet::new();
    let mut reports = Vec::with_capacity(paths.len());

    for path in paths {
        let path_buf = PathBuf::from(path);
        let file_name = file_name_of(&path_buf);

        match set.add(&path_buf) {
            // Already added — the user picked the same archive twice, which is
            // a slip rather than a decision, so it is dropped silently.
            Ok(None) => {}
            Ok(Some(info)) => reports.push(IndexedArchive {
                path: path.clone(),
                file_name,
                file_count: info.file_count,
                image_count: info.image_count,
                error: None,
            }),
            Err(err) => reports.push(IndexedArchive {
                path: path.clone(),
                file_name,
                file_count: 0,
                image_count: 0,
                error: Some(err.to_string()),
            }),
        }
    }

    (set, reports)
}

fn file_name_of(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into(),
    )
}

/// Counts a reference that found nobody, and samples its name.
fn count_unjoined(preview: &mut GeneanetPreview, unjoined: &join::Unjoined) {
    // Two very different situations, and telling a user they are the same
    // sends them looking for people who were never linked.
    let (count, sample) = match unjoined.reason {
        UnjoinedReason::NoKey => (
            &mut preview.unlinked_names,
            &mut preview.unlinked_names_sample,
        ),
        UnjoinedReason::NoSuchPerson => {
            (&mut preview.outside_tree, &mut preview.outside_tree_names)
        }
        UnjoinedReason::Ambiguous => (&mut preview.ambiguous, &mut preview.ambiguous_names),
    };
    *count += 1;
    if sample.len() < SAMPLE_LIMIT {
        sample.push(unjoined.name.clone());
    }
}

/// Counts a deposit to import: its pages, and where their bytes will
/// come from.
fn count_imported_deposit(
    preview: &mut GeneanetPreview,
    deposit: &ManifestDeposit,
    fidelity: MediaFidelity,
    deposit_sizes: &HashMap<i64, u64>,
    archives: &ArchiveSet,
) {
    let pages = deposit.views.len();
    // A document is still a document whichever bytes are kept for its
    // pages, and every one of them is imported either way.
    if pages > 1 {
        preview.documents += 1;
        preview.document_pages += pages;
    }
    if !fidelity.uses_archives() {
        // Renditions are fetched for every page and matched against
        // nothing, so there is one download per view and no local hit to
        // report.
        preview.to_download += pages;
    } else if pages > 1 {
        // Every page of a document is fetched, because a page has no byte
        // length to match an archive entry against — it is recognised
        // from its rendition instead, and that rendition has to be
        // retrieved first.
        preview.to_match += pages;
    } else if pages == 0 {
        // A deposit listing no view has nothing to fetch or match: the
        // collection is a request body, and may list a deposit twice,
        // once without its views.
    } else if held_locally(deposit, deposit_sizes, archives) {
        preview.in_archives += 1;
    } else {
        preview.to_download += 1;
    }
}

/// [`preview`] or [`plan`]: a join of [`JoinInputs`] once the archives are
/// indexed.
type Join<T> = fn(
    &[u8],
    &str,
    &str,
    &HashMap<i64, u64>,
    &ArchiveSet,
    MediaFidelity,
) -> Result<T, OxidGeneError>;

/// What the preview and the plan join: the `.gw`, the collection the login
/// window gathered and the local archives, owned so they can go to the
/// blocking pool.
pub struct JoinInputs {
    pub gw: Vec<u8>,
    pub file_name: String,
    pub collection: String,
    pub deposit_sizes: HashMap<i64, u64>,
    pub archive_paths: Vec<String>,
    pub fidelity: MediaFidelity,
}

impl JoinInputs {
    /// Index the archives and hand everything to `join`, on the blocking
    /// pool: the `.gw` parse and the ZIP indexes are seconds of work.
    async fn run_off_thread<T: Send + 'static>(
        self,
        span: tracing::Span,
        join: Join<T>,
    ) -> Result<T, OxidGeneError> {
        super::blocking::run(span, move || {
            let (archives, _) = index_archives(&self.archive_paths);
            join(
                &self.gw,
                &self.file_name,
                &self.collection,
                &self.deposit_sizes,
                &archives,
                self.fidelity,
            )
        })
        .await?
    }
}

/// [`preview`] of `inputs`, off the async workers.
///
/// # Errors
///
/// As [`preview`].
pub async fn preview_off_thread(inputs: JoinInputs) -> Result<GeneanetPreview, OxidGeneError> {
    let span = tracing::info_span!(
        "geneanet.preview",
        input.bytes = inputs.gw.len(),
        archive.count = inputs.archive_paths.len()
    );
    inputs.run_off_thread(span, preview).await
}

/// [`plan`] of `inputs`, off the async workers.
///
/// # Errors
///
/// As [`plan`].
pub async fn plan_off_thread(inputs: JoinInputs) -> Result<Vec<NeededMedia>, OxidGeneError> {
    let span = tracing::info_span!(
        "geneanet.plan",
        input.bytes = inputs.gw.len(),
        archive.count = inputs.archive_paths.len()
    );
    inputs.run_off_thread(span, plan).await
}

/// Joins the collected mapping onto the `.gw` and reports what would happen.
///
/// Nothing is written and nothing is fetched. `deposit_sizes` is the byte
/// length of each single-page deposit, gathered in the login window during
/// the login step — it is what decides whether a photo is already in the archives, and
/// [`MediaFidelity::Renditions`] therefore ignores it along with the archives.
///
/// # Errors
///
/// Returns `Err` if the `.gw` cannot be parsed or the collection is not the
/// shape the login window emits.
pub fn preview(
    gw_bytes: &[u8],
    file_name: &str,
    collection_json: &str,
    deposit_sizes: &HashMap<i64, u64>,
    archives: &ArchiveSet,
    fidelity: MediaFidelity,
) -> Result<GeneanetPreview, OxidGeneError> {
    let (database, _) = oxidgene_geneanet::parse_gw(gw_bytes, file_name)
        .map_err(|e| OxidGeneError::Validation(e.to_string()))?;
    let manifest = oxidgene_geneanet::manifest_from_collection(collection_json)
        .map_err(|e| OxidGeneError::Validation(e.to_string()))?;

    let index = join::PersonIndex::from_database(&database);
    let joined = join::join(&manifest, &index);

    let mut preview = GeneanetPreview {
        person_count: index.person_count(),
        photo_count: manifest.view_count,
        persons_with_photo: joined.person_count(),
        attachment_count: joined.attachments.len(),
        ..GeneanetPreview::default()
    };

    // A view carrying more than one attachment is a photo of several people —
    // the thing the export could not express at all.
    let mut per_view: BTreeMap<(i64, i64), usize> = BTreeMap::new();
    for attachment in &joined.attachments {
        *per_view
            .entry((attachment.deposit_id, attachment.view_id))
            .or_default() += 1;
    }
    preview.group_photos = per_view.values().filter(|n| **n > 1).count();

    for unjoined in &joined.unjoined {
        count_unjoined(&mut preview, unjoined);
    }

    // A deposit with any attached page is imported in full — a document comes
    // in whole, or a scanned dossier arrives as its cover page alone. So what
    // is counted here is deposits, and what is skipped is only the deposits
    // nobody attached to anybody at all.
    let attached = joined.imported_deposit_ids();
    for deposit in &manifest.deposits {
        if attached.contains(&deposit.id) {
            count_imported_deposit(&mut preview, deposit, fidelity, deposit_sizes, archives);
        } else {
            preview.unlinked_views += deposit.views.len();
        }
    }

    // Keyed references are the ones that *could* have found a person; a
    // reference with no key names somebody outside the tree and says nothing
    // about whether the two halves belong together.
    let keyed = joined.attachments.len()
        + joined
            .unjoined
            .iter()
            .filter(|u| u.reason != UnjoinedReason::NoKey)
            .count();
    preview.mismatch =
        keyed > 0 && (joined.attachments.len() as f64 / keyed as f64) < MISMATCH_THRESHOLD;

    Ok(preview)
}

/// Whether a view's bytes can be taken from the archives rather than fetched.
///
/// Only a single-page deposit can: it *is* the file, so its length identifies
/// it. A multi-page deposit downloads as an archive Geneanet streams without a
/// `Content-Length`, so no length is available to match on.
fn held_locally(
    deposit: &ManifestDeposit,
    deposit_sizes: &HashMap<i64, u64>,
    archives: &ArchiveSet,
) -> bool {
    if deposit.views.len() != 1 {
        return false;
    }
    // Which entry, not its bytes: inflating every matched photograph to
    // count it made the preview take minutes on a real account.
    deposit_sizes
        .get(&deposit.id)
        .is_some_and(|size| matches!(archives.locate_by_size(*size), Ok(Some(_))))
}

/// Lists what the login window has to fetch before an import can run.
///
/// The server never reaches Geneanet: every direct request is challenged
/// whatever the cookie, so anything it cannot find locally has to come through
/// the window the user signed in to. This is the question it asks first.
///
/// Under [`MediaFidelity::Renditions`] the rule is one line: every page of
/// every attached deposit, as its `normal` rendition. Nothing is matched, so
/// nothing smaller is fetched to match with.
///
/// Under [`MediaFidelity::Originals`] the rule per medium, in the order
/// `ByteLookup::resolve` applies it:
///
/// - resolvable from the archives by **exact byte length** → nothing needed
/// - otherwise, a **single-page** deposit → its original, which is exact
/// - otherwise, a **page of a document** → its largest rendition, which is
///   what a perceptual match against the archives runs on and, failing that,
///   what gets stored (downsized — Geneanet exposes no per-page original)
///
/// # Errors
///
/// Returns `Err` if the `.gw` cannot be parsed or the collection is not the
/// shape the login window emits.
pub fn plan(
    gw_bytes: &[u8],
    file_name: &str,
    collection_json: &str,
    deposit_sizes: &HashMap<i64, u64>,
    archives: &ArchiveSet,
    fidelity: MediaFidelity,
) -> Result<Vec<NeededMedia>, OxidGeneError> {
    let (database, _) = oxidgene_geneanet::parse_gw(gw_bytes, file_name)
        .map_err(|e| OxidGeneError::Validation(e.to_string()))?;
    let manifest = oxidgene_geneanet::manifest_from_collection(collection_json)
        .map_err(|e| OxidGeneError::Validation(e.to_string()))?;

    let index = join::PersonIndex::from_database(&database);
    let joined = join::join(&manifest, &index);

    // Deposits with at least one attached page. A document comes in whole, so
    // one linked page pulls in all of its siblings.
    let attached = joined.imported_deposit_ids();

    let mut needed = Vec::new();
    for deposit in &manifest.deposits {
        if !attached.contains(&deposit.id) {
            continue;
        }

        let single = deposit.views.len() == 1;
        let original = fidelity.uses_archives() && single;
        if original
            && deposit_sizes
                .get(&deposit.id)
                .is_some_and(|size| matches!(archives.locate_by_size(*size), Ok(Some(_))))
        {
            continue;
        }

        for view in pages_in_order(deposit) {
            let urls = if !fidelity.uses_archives() {
                // The one rendition that will be stored. The smaller sample
                // `rendition_urls` adds exists only to hash against an
                // archive, and there is no archive here.
                stored_rendition_url(view).into_iter().collect()
            } else if single {
                original_url(deposit).into_iter().collect()
            } else {
                rendition_urls(view)
            };
            for url in urls {
                needed.push(NeededMedia {
                    deposit_id: deposit.id,
                    view_id: view.id,
                    page: view.page,
                    url,
                    original,
                });
            }
        }
    }

    Ok(needed)
}

/// Imports the tree, then attaches every photo that joins onto it.
///
/// Order matters. The `.gw` goes in first through the shared
/// `persist_import_result_in` path, which is what assigns the person ids the
/// photo links need; the media pass then resolves each photo's bytes — from
/// the archives when a size matches, over the network when it does not — and
/// writes one `media` row per photo with one `media_link` per person on it.
///
/// `fidelity` decides whether the archives are consulted at all;
/// [`MediaFidelity::Renditions`] ignores `archive_paths` and `deposit_sizes`
/// and stores the `normal` rendition the login window fetched for each page.
///
/// `fetched` carries the bytes the login window retrieved, keyed by URL — no
/// direct request to Geneanet succeeds, so nothing here reaches the network.
///
/// Everything is written on `db`, the import's one transaction: the caller
/// commits it, or rolls it back, people and media alike. Besides the
/// summary, each person the import wrote by their reference in the `.gw`
/// (`@I<n>@`), which a link at the import pairs the export with.
///
/// # Errors
///
/// Returns `Err` if the tree does not exist, the `.gw` cannot be parsed, a
/// database write fails, or `progress`'s run is cancelled. A photo that
/// cannot be fetched or decoded is recorded in
/// [`GeneanetImportSummary::skipped`] rather than failing the run.
#[expect(
    clippy::too_many_arguments,
    reason = "the Geneanet import threads borrowed state of differently-owned sources (store, archives, manifest, indexes) through each step"
)]
#[tracing::instrument(name = "import.geneanet", skip_all)]
pub async fn import(
    db: &impl ConnectionTrait,
    store: &dyn MediaStore,
    tree_id: Uuid,
    gw_bytes: Vec<u8>,
    file_name: String,
    collection_json: String,
    deposit_sizes: &HashMap<i64, u64>,
    archive_paths: &[String],
    fetched: &HashMap<String, String>,
    fidelity: MediaFidelity,
    progress: &ImportProgress,
) -> Result<(GeneanetImportSummary, HashMap<String, Uuid>), OxidGeneError> {
    let _tree = TreeRepo::get(db, tree_id).await?;

    // Renditions keep what Geneanet re-encoded, so the archives take no part:
    // dropping the paths here is what turns off the byte-length match, the
    // perceptual index, and the archive reads all three depend on — rather
    // than each of them asking again further down.
    let archive_paths: &[String] = if fidelity.uses_archives() {
        archive_paths
    } else {
        &[]
    };

    // Parsing the `.gw` twice and joining it are seconds of CPU on a large
    // tree: off the async workers, as every file import's reader is.
    let (mut import_result, manifest, joined, keys) = parse_off_thread("geneanet", move || {
        let (database, _) = oxidgene_geneanet::parse_gw(&gw_bytes, &file_name)
            .map_err(|error| OxidGeneError::Validation(error.to_string()))?;
        let manifest = oxidgene_geneanet::manifest_from_collection(&collection_json)
            .map_err(|error| OxidGeneError::Validation(error.to_string()))?;
        let index = join::PersonIndex::from_database(&database);
        let joined = join::join(&manifest, &index);
        let keys: Vec<Option<String>> = database
            .persons
            .iter()
            .map(|person| {
                oxidgene_geneanet::key::identity_key(
                    &person.surname,
                    &person.first_name,
                    person.occ,
                )
            })
            .collect();
        let import_result =
            oxidgene_gedcom::geneweb::import_geneweb(&gw_bytes, &file_name, tree_id)
                .map_err(OxidGeneError::Gedcom)?;
        Ok((import_result, manifest, joined, keys))
    })
    .await?;

    // A `.gw` carries one `#image` per person — the portrait, as a URL that
    // 403s for anyone not logged in. We are about to import that very photo
    // properly, so keeping the URL would leave every portrait in the tree
    // twice: once as a stored medium and once as a dead link beside it.
    //
    // The URL *is* one of the renditions the collection lists, so this is an
    // exact match on the path, not a guess — and it tells us which view is the
    // person's portrait, which is the only place that fact exists.
    let event_matcher = GeneanetEventMatcher::from_import(&import_result);
    let portraits = take_portrait_urls(&mut import_result, &manifest);
    let person_by_xref = import_result.person_by_xref.clone();
    progress.begin(ImportPhase::People, persisted_entity_count(&import_result));
    progress.check_cancelled()?;
    let people = persist_import_result_in(db, import_result, &mut |inserted| {
        progress.advance_by(inserted);
        progress.check_cancelled()
    })
    .await?;
    GeneanetRepo::insert_identities(db, person_identities(tree_id, keys, &person_by_xref)).await?;

    let mut summary = GeneanetImportSummary {
        receipt: people,
        ..GeneanetImportSummary::default()
    };

    if joined.imported_deposit_ids().is_empty() {
        return Ok((summary, person_by_xref));
    }

    // Geneanet lets an owner identify somebody on a photograph who is not in
    // the GeneWeb tree — its manager labels them "hors de l'arbre". Those
    // identifications name a real person and carry real media, so rather than
    // dropping them the import creates each one as an isolated `Person`: no
    // events, no family links, just a name and their photographs. A photograph
    // naming nobody else is imported for them all the same.
    let isolated =
        create_isolated_people(db, tree_id, &joined, HashMap::new(), &mut summary).await?;

    let identities = Identities {
        person_by_xref: &person_by_xref,
        event_matcher: &event_matcher,
        isolated: &isolated,
        portraits: &portraits,
    };
    attach_media(
        db,
        store,
        tree_id,
        &manifest,
        &joined,
        &identities,
        deposit_sizes,
        archive_paths,
        fetched,
        progress,
        &mut summary,
    )
    .await?;
    progress.begin(ImportPhase::Finishing, 0);

    Ok((summary, person_by_xref))
}

/// The persons a synchronisation joins the media onto.
pub(crate) struct SyncedPersons<'a> {
    /// The GeneWeb keys of `persons`, in their order.
    pub keys: &'a [String],
    pub persons: &'a [Uuid],
    /// Those outside the Geneanet tree, by the key of their name.
    pub outside: HashMap<String, Uuid>,
}

/// Imports the deposits of `manifest` a synchronisation found new, as the
/// import imports them (docs/geneanet-sync.md §10.2): joined onto the
/// tree's persons by the keys their identities hold, each page stored from
/// the rendition `fetched` maps to a file, linked to the persons it names,
/// boxed where Geneanet boxed them, and each recorded as an identity. A
/// reference with no key names a person outside the tree, found by name or
/// created; an event a reference names is not looked for, the link going to
/// the person.
pub(crate) async fn import_synced_media(
    db: &impl ConnectionTrait,
    store: &dyn MediaStore,
    tree_id: Uuid,
    manifest: &Manifest,
    SyncedPersons {
        keys,
        persons,
        outside,
    }: SyncedPersons<'_>,
    fetched: &HashMap<String, String>,
) -> Result<GeneanetImportSummary, OxidGeneError> {
    let index = join::PersonIndex::from_keys(keys);
    let joined = join::join(manifest, &index);
    let mut summary = GeneanetImportSummary::default();
    let isolated = create_isolated_people(db, tree_id, &joined, outside, &mut summary).await?;
    let person_by_xref: HashMap<String, Uuid> = persons
        .iter()
        .enumerate()
        .map(|(position, person)| (format!("@I{}@", position + 1), *person))
        .collect();
    let identities = Identities {
        person_by_xref: &person_by_xref,
        event_matcher: &GeneanetEventMatcher {
            candidates_by_person: HashMap::new(),
        },
        isolated: &isolated,
        portraits: &HashMap::new(),
    };
    attach_media(
        db,
        store,
        tree_id,
        manifest,
        &joined,
        &identities,
        &HashMap::new(),
        &[],
        fetched,
        &ImportProgress::default(),
        &mut summary,
    )
    .await?;
    Ok(summary)
}

/// The deposits of `manifest` that would be imported onto the persons
/// `keys` name, with the rendition to fetch for each of their pages
/// (renditions kept, as [`plan`] plans them).
pub(crate) fn synced_media_urls(manifest: &Manifest, keys: &[String]) -> Vec<(i64, String)> {
    let joined = join::join(manifest, &join::PersonIndex::from_keys(keys));
    let attached = joined.imported_deposit_ids();
    manifest
        .deposits
        .iter()
        .filter(|deposit| attached.contains(&deposit.id))
        .flat_map(|deposit| {
            pages_in_order(deposit)
                .into_iter()
                .filter_map(stored_rendition_url)
                .map(|url| (deposit.id, url))
        })
        .collect()
}

/// Boxes `person` on page `media_id` where Geneanet drew `face`, as the
/// import does; `None` when the page has no size or the box no area.
pub(crate) async fn box_person(
    db: &impl ConnectionTrait,
    media_id: Uuid,
    face: &oxidgene_geneanet::model::FacePosition,
    person_id: Uuid,
    warnings: &mut Vec<String>,
) -> Result<Option<Uuid>, OxidGeneError> {
    let mut summary = GeneanetImportSummary::default();
    let vignette = add_vignette(db, media_id, face, person_id, &mut summary).await?;
    warnings.append(&mut summary.skipped);
    Ok(vignette)
}

/// The Geneanet identities of the persons a `.gw` import wrote
/// (docs/geneanet-sync.md §4): each person's GeneWeb key, `keys[i]` naming
/// the individual with xref `@I{i+1}@`, which is how the conversion numbers
/// the persons of a `.gw`. A person without a key, or that the import did
/// not write, has none. The index in the base is not in a `.gw`: a sync
/// reads it.
pub(crate) fn person_identities(
    tree_id: Uuid,
    keys: Vec<Option<String>>,
    person_by_xref: &HashMap<String, Uuid>,
) -> Vec<GeneanetIdentity> {
    keys.into_iter()
        .enumerate()
        .filter_map(|(index, key)| {
            let key = key?;
            let person_id = person_by_xref.get(&format!("@I{}@", index + 1))?;
            Some(GeneanetIdentity {
                remote_key: Some(key),
                ..GeneanetIdentity::new(tree_id, GeneanetRecord::Person(*person_id))
            })
        })
        .collect()
}

/// Record `identity`, what one medium, page, link or box the import wrote
/// is on Geneanet.
async fn record_identity(
    db: &impl ConnectionTrait,
    identity: GeneanetIdentity,
) -> Result<(), OxidGeneError> {
    GeneanetRepo::insert_identities(db, vec![identity]).await
}

/// The identity of `record`, a medium, page, link or box the import wrote,
/// by the deposit, view and reference it comes from.
fn media_identity(
    tree_id: Uuid,
    record: GeneanetRecord,
    deposit_id: i64,
    view_id: Option<i64>,
    reference_id: Option<i64>,
) -> GeneanetIdentity {
    GeneanetIdentity {
        deposit_id: Some(deposit_id),
        view_id,
        reference_id,
        ..GeneanetIdentity::new(tree_id, record)
    }
}

/// Report `error`, a failure to write one part of the media phase, as the
/// line `line` makes of it in `report`, and go on — unless it is a database
/// error. The whole import is one transaction, which a failed statement
/// leaves unusable on PostgreSQL: the import then fails and rolls back whole
/// rather than commit what a broken transaction would not keep.
fn report_unless_fatal(
    error: OxidGeneError,
    report: &mut Vec<String>,
    line: impl FnOnce(&OxidGeneError) -> String,
) -> Result<(), OxidGeneError> {
    if matches!(error, OxidGeneError::Database(_)) {
        return Err(error);
    }
    report.push(line(&error));
    Ok(())
}

/// Writes every attached medium and links it to the people on it.
///
/// Two shapes come out of this, because Geneanet has two:
///
/// - A **single-page deposit** is one photograph. One `media` row, one
///   `media_link` per person on it — a group photo is stored once and linked
///   several times, which is what `MediaLink` was always for.
/// - A **multi-page deposit is a document, and it comes in whole.** Links on
///   Geneanet attach to *pages*, and a user who scans a 144-page dossier
///   attaches the cover — so importing only linked pages would import a cover
///   and discard 143 pages of a naturalisation file. Measured on the reference
///   account, that is every one of the 235 "unlinked" views. So the deposit
///   becomes one document with every page beneath it in page
///   order, and the people any of its pages named are linked to the document.
///
/// A photo that cannot be read or stored is reported rather than failing
/// the run: one lost scan is no reason to give up the tree. A database error
/// ends it, as does a cancellation, checked at each medium.
#[expect(
    clippy::too_many_arguments,
    reason = "the Geneanet import threads borrowed state of differently-owned sources (store, archives, manifest, indexes) through each step"
)]
#[tracing::instrument(name = "import.media", skip_all, fields(import.format = "geneanet"))]
async fn attach_media(
    db: &impl ConnectionTrait,
    store: &dyn MediaStore,
    tree_id: Uuid,
    manifest: &Manifest,
    joined: &join::Join,
    identities: &Identities<'_>,
    deposit_sizes: &HashMap<i64, u64>,
    archive_paths: &[String],
    fetched: &HashMap<String, String>,
    progress: &ImportProgress,
    summary: &mut GeneanetImportSummary,
) -> Result<(), OxidGeneError> {
    // Shared with the blocking tasks that read, inflate and hash from them.
    let archives = Arc::new(index_archives_off_thread(archive_paths.to_vec()).await?.0);

    let deposits: HashMap<i64, &ManifestDeposit> =
        manifest.deposits.iter().map(|d| (d.id, d)).collect();

    // Group by *deposit*, not by view: whether a page is imported at all now
    // depends on what the rest of its deposit is. A deposit naming only people
    // outside the tree has no attachment, and is imported all the same.
    let mut by_deposit: BTreeMap<i64, Vec<&join::Attachment>> = joined
        .imported_deposit_ids()
        .into_iter()
        .map(|deposit_id| (deposit_id, Vec::new()))
        .collect();
    for attachment in &joined.attachments {
        by_deposit
            .entry(attachment.deposit_id)
            .or_default()
            .push(attachment);
    }
    let mut unjoined_by_deposit: HashMap<i64, Vec<&join::Unjoined>> = HashMap::new();
    for unjoined in &joined.unjoined {
        unjoined_by_deposit
            .entry(unjoined.deposit_id)
            .or_default()
            .push(unjoined);
    }
    // Every view of every attached deposit, which is what the media phase will
    // write — a document contributes all its pages, not just its linked ones.
    let media_total: usize = by_deposit
        .keys()
        .filter_map(|deposit_id| deposits.get(deposit_id))
        .map(|deposit| deposit.views.len())
        .sum();

    progress.begin(ImportPhase::Matching, 0);
    let hashes =
        build_content_index(&deposits, &by_deposit, deposit_sizes, &archives, fetched).await?;
    progress.begin(ImportPhase::Media, media_total);
    let mut places = place_keys(db, tree_id, summary).await?;

    // Every one-page deposit, decoded and stored ahead of the loop below.
    //
    // These are the bulk of an import — 378 of 386 deposits on the reference
    // account — and each is a full-size decode and a thumbnail. Done one at a
    // time inside the loop they used a single core; batched here they use the
    // machine. The loop then only has links left to write, which is ordering
    // work and stays sequential.
    let prepared = prepare_single_pages(
        db,
        store,
        tree_id,
        &deposits,
        &by_deposit,
        deposit_sizes,
        &archives,
        hashes.as_ref(),
        fetched,
        progress,
        &mut places,
        summary,
    )
    .await?;

    for (deposit_id, attachments) in by_deposit {
        progress.check_cancelled()?;
        let Some(deposit) = deposits.get(&deposit_id) else {
            summary
                .skipped
                .push(format!("deposit {deposit_id} is not in the collection"));
            continue;
        };
        let unjoined = unjoined_by_deposit.remove(&deposit_id).unwrap_or_default();
        let (people, references) =
            identities.of_deposit(deposit_id, &attachments, &unjoined, summary);

        // `owner` is what a person links to — the photograph, or the document
        // as a whole. `pages` is where each view's bytes actually landed,
        // which is where an identification box belongs: on the page somebody
        // was boxed on, not on the document that contains it.
        let stored = if deposit.views.len() == 1 {
            prepared.get(&deposit_id).cloned()
        } else {
            document(
                db,
                store,
                tree_id,
                deposit,
                deposit_sizes,
                &archives,
                hashes.as_ref(),
                fetched,
                progress,
                &mut places,
                summary,
            )
            .await?
        };
        let Some(stored) = stored else {
            continue;
        };
        let deposit = DepositRef {
            tree_id,
            deposit_id,
        };
        link_deposit(db, deposit, &stored, &people, &references, summary).await?;
    }
    Ok(())
}

/// The tree's places, by their folded name; none, with a warning, when they
/// cannot be listed.
async fn place_keys(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    summary: &mut GeneanetImportSummary,
) -> Result<HashMap<String, Uuid>, OxidGeneError> {
    match PlaceRepo::list_all_untagged(db, tree_id).await {
        Ok(places) => Ok(places
            .into_iter()
            .map(|place| (place_key(&place.name), place.id))
            .collect()),
        Err(err) => {
            report_unless_fatal(err, &mut summary.receipt.warnings, |err| {
                format!("could not list places: {err}")
            })?;
            Ok(HashMap::new())
        }
    }
}

/// Who the imported people are: what resolves a Geneanet reference to a
/// person, an event and a portrait.
struct Identities<'a> {
    person_by_xref: &'a HashMap<String, Uuid>,
    event_matcher: &'a GeneanetEventMatcher,
    /// Folded name → the person created for an out-of-tree identification.
    isolated: &'a HashMap<String, Uuid>,
    /// Person xref → the view the `.gw` named as their portrait.
    portraits: &'a HashMap<String, i64>,
}

impl Identities<'_> {
    /// Everyone any page of a deposit named, in first-seen order: who they
    /// are, whether this deposit holds their portrait, and where on the
    /// picture they were boxed; and the references to link.
    fn of_deposit(
        &self,
        deposit_id: i64,
        attachments: &[&join::Attachment],
        unjoined: &[&join::Unjoined],
        summary: &mut GeneanetImportSummary,
    ) -> (Vec<Attached>, Vec<LinkReference>) {
        let mut people: Vec<Attached> = Vec::new();
        let mut references: Vec<LinkReference> = Vec::new();
        for attachment in attachments {
            // `GwDatabase::persons[i]` becomes the individual with xref
            // `@I{i+1}@` — the positional correspondence the whole join rests
            // on, and the one place a drift would put photos on strangers.
            let xref = format!("@I{}@", attachment.person + 1);
            let Some(person_id) = self.person_by_xref.get(&xref).copied() else {
                summary.skipped.push(format!(
                    "deposit {deposit_id}: person {xref} was not imported"
                ));
                continue;
            };
            // The `.gw` named one view as this person's portrait. Nothing else
            // knows which of their photos that is.
            let is_portrait = self
                .portraits
                .get(&xref)
                .is_some_and(|view_id| *view_id == attachment.view_id);
            let event = attachment
                .event
                .as_ref()
                .and_then(|event| self.event_matcher.resolve(person_id, event));
            references.push(LinkReference {
                person_id,
                is_portrait,
                event,
            });
            people.push(Attached {
                person_id,
                is_portrait,
                view_id: attachment.view_id,
                reference_id: attachment.reference_id,
                couple: event
                    .and_then(|event| event.family_id)
                    .filter(|_| !is_portrait),
                face: attachment.face.clone(),
            });
        }
        // The identifications Geneanet marks "hors de l'arbre" name people we
        // created above; their media attach exactly like anyone else's.
        people.extend(unjoined.iter().filter_map(|unjoined| {
            let (lastname, firstname) = unjoined.outside_tree_name()?;
            let key = oxidgene_geneanet::key::geneanet_key(lastname, firstname, 0);
            Some(Attached {
                person_id: self.isolated.get(&key).copied()?,
                is_portrait: false,
                view_id: unjoined.view_id,
                reference_id: unjoined.reference_id,
                couple: None,
                face: unjoined.face.clone(),
            })
        }));
        (people, references)
    }
}

/// A deposit of the collection, in the tree it is imported into.
#[derive(Clone, Copy)]
struct DepositRef {
    tree_id: Uuid,
    deposit_id: i64,
}

/// Links a stored deposit to the events, couples and people it documents,
/// boxes each identification on its page, sets the portraits it holds, and
/// records what each link and box stands for on Geneanet.
async fn link_deposit(
    db: &impl ConnectionTrait,
    DepositRef {
        tree_id,
        deposit_id,
    }: DepositRef,
    (owner, pages): &StoredDeposit,
    people: &[Attached],
    references: &[LinkReference],
    summary: &mut GeneanetImportSummary,
) -> Result<(), OxidGeneError> {
    let owner = *owner;
    let plan = plan_deposit_links(references);
    let couple_links = link_events_and_couples(db, deposit_id, owner, &plan, summary).await?;
    let mut identities = Vec::new();
    let identity = |record, view_id, reference_id| {
        media_identity(tree_id, record, deposit_id, Some(view_id), reference_id)
    };

    // A person links to the document once, but every box remains on the
    // exact page where Geneanet drew it. The same person may therefore have
    // several identifications across a multi-page document.
    //
    // The boxes are cut before the links are written because a portrait
    // drawn on a boxed view *is* that box: Geneanet shows the face, not the
    // group photograph it was cut from, and the portrait has to name the
    // vignette that only exists once it has been created.
    let mut boxed: HashMap<(Uuid, i64), Uuid> = HashMap::new();
    for identification in page_identifications(people, pages) {
        if let Some(vignette_id) = add_vignette(
            db,
            identification.page_id,
            identification.face,
            identification.person_id,
            summary,
        )
        .await?
        {
            boxed.insert(
                (identification.person_id, identification.view_id),
                vignette_id,
            );
            identities.push(identity(
                GeneanetRecord::Vignette(vignette_id),
                identification.view_id,
                identification.reference_id,
            ));
        }
    }

    let mut person_links: HashMap<Uuid, Uuid> = HashMap::new();
    let own_links = linked_people(people)
        .into_iter()
        .filter(|(person_id, _)| !plan.filed_under_couple.contains(person_id));
    for (order, (person_id, portrait_view)) in own_links.enumerate() {
        let created = MediaLinkRepo::create(
            db,
            Uuid::now_v7(),
            owner,
            Some(person_id),
            None,
            None,
            None,
            i32::try_from(order).unwrap_or(0),
        )
        .await;
        let link = match created {
            Ok(link) => link,
            Err(err) => {
                report_unless_fatal(err, &mut summary.skipped, |err| {
                    format!("deposit {deposit_id}: {err}")
                })?;
                continue;
            }
        };
        summary.links_count += 1;
        person_links.insert(person_id, link.id);
        // The portrait is a property of the person, so this writes the
        // person rather than the link — one row, and "at most one portrait"
        // needs no clearing pass. Boxed on the view the `.gw` named, the
        // portrait is that box; otherwise it is the whole picture.
        if let Some(view_id) = portrait_view {
            let portrait = boxed
                .get(&(person_id, view_id))
                .copied()
                .map_or(Portrait::Media(link.media_id), Portrait::Vignette);
            match PersonRepo::set_portrait(db, person_id, portrait).await {
                Ok(_) => summary.portraits_count += 1,
                Err(err) => report_unless_fatal(err, &mut summary.skipped, |err| {
                    format!("deposit {deposit_id}: {err}")
                })?,
            }
        }
    }

    // Each reference is, on Geneanet, the link it became here: its couple's
    // for a couple event, its person's otherwise. A link standing for
    // several references — a couple's, or one person's on several pages —
    // holds an identity for each.
    for attached in people {
        let link = match attached.couple {
            Some(family_id) => couple_links.get(&family_id),
            None => person_links.get(&attached.person_id),
        };
        if let Some(link) = link {
            identities.push(identity(
                GeneanetRecord::MediaLink(*link),
                attached.view_id,
                attached.reference_id,
            ));
        }
    }
    GeneanetRepo::insert_identities(db, identities).await
}

/// Links a stored deposit, `owner`, to the events and couples of `plan`:
/// the link written for each couple, by family.
async fn link_events_and_couples(
    db: &impl ConnectionTrait,
    deposit_id: i64,
    owner: Uuid,
    plan: &DepositLinks,
    summary: &mut GeneanetImportSummary,
) -> Result<HashMap<Uuid, Uuid>, OxidGeneError> {
    for event_id in &plan.event_ids {
        match MediaLinkRepo::create(
            db,
            Uuid::now_v7(),
            owner,
            None,
            Some(*event_id),
            None,
            None,
            0,
        )
        .await
        {
            Ok(_) => summary.links_count += 1,
            Err(err) => report_unless_fatal(err, &mut summary.skipped, |err| {
                format!("deposit {deposit_id}: could not link event {event_id}: {err}")
            })?,
        }
    }
    let mut couple_links = HashMap::new();
    for (order, family_id) in plan.family_ids.iter().enumerate() {
        match MediaLinkRepo::create(
            db,
            Uuid::now_v7(),
            owner,
            None,
            None,
            None,
            Some(*family_id),
            i32::try_from(order).unwrap_or(0),
        )
        .await
        {
            Ok(link) => {
                summary.links_count += 1;
                couple_links.insert(*family_id, link.id);
            }
            Err(err) => report_unless_fatal(err, &mut summary.skipped, |err| {
                format!("deposit {deposit_id}: {err}")
            })?,
        }
    }
    Ok(couple_links)
}

/// One person attached to a deposit, and what we know about their place on it.
struct Attached {
    person_id: Uuid,
    /// The `.gw` named this view as their portrait.
    is_portrait: bool,
    /// The page they were identified on.
    view_id: i64,
    /// The Geneanet reference identifying them, by its id.
    reference_id: Option<i64>,
    /// The couple the reference is filed under: the family of the couple
    /// event it names (see [`plan_deposit_links`]).
    couple: Option<Uuid>,
    face: Option<oxidgene_geneanet::model::FacePosition>,
}

/// One Geneanet reference of a deposit, with the imported event it names.
struct LinkReference {
    person_id: Uuid,
    /// The `.gw` named this reference's view as the person's portrait.
    is_portrait: bool,
    event: Option<ResolvedEvent>,
}

/// What a deposit's references become beyond identifications.
#[derive(Debug, Default, PartialEq)]
struct DepositLinks {
    /// Events the media documents, each once, in first-seen order.
    event_ids: Vec<Uuid>,
    /// Couples the media belongs to, each once, in first-seen order.
    family_ids: Vec<Uuid>,
    /// People whose link the couple's replaces.
    filed_under_couple: HashSet<Uuid>,
}

/// Geneanet can only attach a media to people, so a wedding photograph comes
/// as a reference on each spouse, carrying the marriage. Such a reference
/// belongs to the couple: the media is filed under the family instead of the
/// spouse. A spouse keeps their own link when any other reference of theirs
/// on the deposit is not a couple event, or when the `.gw` names the
/// deposit their portrait. A face box is kept either way, as an
/// identification.
fn plan_deposit_links(references: &[LinkReference]) -> DepositLinks {
    let mut plan = DepositLinks::default();
    let mut keeps_own_link = HashSet::new();
    for reference in references {
        if let Some(event) = &reference.event
            && !plan.event_ids.contains(&event.id)
        {
            // Several people in a group photograph may each point at the
            // shared family event. The link belongs to the file, so it is
            // written once.
            plan.event_ids.push(event.id);
        }
        match reference.event.as_ref().and_then(|event| event.family_id) {
            Some(family_id) if !reference.is_portrait => {
                if !plan.family_ids.contains(&family_id) {
                    plan.family_ids.push(family_id);
                }
                plan.filed_under_couple.insert(reference.person_id);
            }
            _ => {
                keeps_own_link.insert(reference.person_id);
            }
        }
    }
    plan.filed_under_couple
        .retain(|person_id| !keeps_own_link.contains(person_id));
    plan
}

/// Each person this deposit names, once, with the view the `.gw` called their
/// portrait — the view id rather than a flag, because a box on that exact page
/// is what the portrait should point at.
fn linked_people(identifications: &[Attached]) -> Vec<(Uuid, Option<i64>)> {
    let mut people: Vec<(Uuid, Option<i64>)> = Vec::new();
    for identification in identifications {
        let portrait_view = identification.is_portrait.then_some(identification.view_id);
        if let Some((_, view_id)) = people
            .iter_mut()
            .find(|(person_id, _)| *person_id == identification.person_id)
        {
            *view_id = view_id.or(portrait_view);
        } else {
            people.push((identification.person_id, portrait_view));
        }
    }
    people
}

/// One face box, resolved to the page it was actually drawn on.
struct PageIdentification<'a> {
    page_id: Uuid,
    view_id: i64,
    reference_id: Option<i64>,
    person_id: Uuid,
    face: &'a oxidgene_geneanet::model::FacePosition,
}

fn page_identifications<'a>(
    identifications: &'a [Attached],
    pages: &HashMap<i64, Uuid>,
) -> Vec<PageIdentification<'a>> {
    identifications
        .iter()
        .filter_map(|identification| {
            Some(PageIdentification {
                page_id: *pages.get(&identification.view_id)?,
                view_id: identification.view_id,
                reference_id: identification.reference_id,
                person_id: identification.person_id,
                face: identification.face.as_ref()?,
            })
        })
        .collect()
}

/// Imported events indexed by the people whose media may document them.
/// Family events are indexed under both spouses because Geneanet puts its
/// marriage reference on each person while OxidGene stores one family event.
struct GeneanetEventMatcher {
    candidates_by_person: HashMap<Uuid, Vec<ImportedEvent>>,
}

struct ImportedEvent {
    id: Uuid,
    /// The couple, for a family event indexed under one of its spouses.
    family_id: Option<Uuid>,
    event_type: EventType,
    date: Option<NaiveDate>,
    place: Option<String>,
}

/// The imported event a Geneanet reference names.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ResolvedEvent {
    id: Uuid,
    /// Set when it is an event of a couple the referenced person is a
    /// spouse of.
    family_id: Option<Uuid>,
}

impl GeneanetEventMatcher {
    fn from_import(result: &oxidgene_gedcom::ImportResult) -> Self {
        let places: HashMap<Uuid, String> = result
            .places
            .iter()
            .map(|place| (place.id, place_key(&place.name)))
            .collect();
        let mut candidates_by_person: HashMap<Uuid, Vec<ImportedEvent>> = HashMap::new();
        let mut candidates_by_family: HashMap<Uuid, Vec<ImportedEvent>> = HashMap::new();

        for event in &result.events {
            let candidate = ImportedEvent {
                id: event.id,
                family_id: event.family_id.filter(|_| event.person_id.is_none()),
                event_type: event.event_type,
                date: event.date_sort,
                place: event.place_id.and_then(|id| places.get(&id).cloned()),
            };
            if let Some(person_id) = event.person_id {
                candidates_by_person
                    .entry(person_id)
                    .or_default()
                    .push(candidate);
            } else if let Some(family_id) = event.family_id {
                candidates_by_family
                    .entry(family_id)
                    .or_default()
                    .push(candidate);
            }
        }

        for spouse in &result.family_spouses {
            if let Some(events) = candidates_by_family.get(&spouse.family_id) {
                candidates_by_person
                    .entry(spouse.person_id)
                    .or_default()
                    .extend(events.iter().map(|event| ImportedEvent {
                        id: event.id,
                        family_id: event.family_id,
                        event_type: event.event_type,
                        date: event.date,
                        place: event.place.clone(),
                    }));
            }
        }

        Self {
            candidates_by_person,
        }
    }

    fn resolve(&self, person_id: Uuid, source: &GeneanetEvent) -> Option<ResolvedEvent> {
        let event_type = geneanet_event_type(source.name.as_deref())?;
        let date = source
            .date
            .as_deref()
            .and_then(|value| NaiveDate::parse_from_str(value, "%Y-%m-%d").ok())?;
        let place = source.location.as_deref().map(geneanet_place_key);
        let matches: Vec<&ImportedEvent> = self
            .candidates_by_person
            .get(&person_id)?
            .iter()
            .filter(|candidate| {
                candidate.event_type == event_type
                    && candidate.date == Some(date)
                    && place
                        .as_ref()
                        .is_none_or(|place| candidate.place.as_ref() == Some(place))
            })
            .collect();
        match matches.as_slice() {
            [candidate] => Some(ResolvedEvent {
                id: candidate.id,
                family_id: candidate.family_id,
            }),
            _ => None,
        }
    }
}

fn geneanet_event_type(name: Option<&str>) -> Option<EventType> {
    let name = name?.strip_prefix("gw_event_")?;
    Some(match name {
        "birth" => EventType::Birth,
        "death" => EventType::Death,
        "baptism" => EventType::Baptism,
        "confirmation" => EventType::Confirmation,
        "first_communion" => EventType::FirstCommunion,
        "bar_mitzvah" | "bat_mitzvah" => EventType::BarBatMitzvah,
        "military_service" => EventType::MilitaryService,
        "burial" => EventType::Burial,
        "cremation" => EventType::Cremation,
        "graduation" => EventType::Graduation,
        "immigration" => EventType::Immigration,
        "emigration" => EventType::Emigration,
        "naturalization" => EventType::Naturalization,
        "census" => EventType::Census,
        "occupation" => EventType::Occupation,
        "residence" => EventType::Residence,
        "retirement" => EventType::Retirement,
        "will" => EventType::Will,
        "probate" => EventType::Probate,
        "adoption" => EventType::Adoption,
        "caste_name" => EventType::CasteName,
        "physical_description" => EventType::PhysicalDescription,
        "education" => EventType::Education,
        "national_id" => EventType::NationalId,
        "national_origin" => EventType::NationalOrigin,
        "children_count" => EventType::ChildrenCount,
        "marriages_count" => EventType::MarriagesCount,
        "property" => EventType::Property,
        "religion" => EventType::Religion,
        "social_security_number" => EventType::SocialSecurityNumber,
        "nobility_title" => EventType::NobilityTitle,
        "fact" => EventType::Fact,
        "marriage" => EventType::Marriage,
        "divorce" => EventType::Divorce,
        "annulment" => EventType::Annulment,
        "engagement" => EventType::Engagement,
        "marriage_bann" => EventType::MarriageBann,
        "marriage_contract" => EventType::MarriageContract,
        "marriage_license" => EventType::MarriageLicense,
        "marriage_settlement" => EventType::MarriageSettlement,
        "civil_union" => EventType::CivilUnion,
        "separation" => EventType::Separation,
        "divorce_filed" => EventType::DivorceFiled,
        "blessing" => EventType::Blessing,
        "ordination" => EventType::Ordination,
        "christening" => EventType::Christening,
        "adult_christening" => EventType::AdultChristening,
        "accomplishment" => EventType::Accomplishment,
        "acquisition" => EventType::Acquisition,
        "membership" => EventType::Membership,
        "change_name" => EventType::ChangeName,
        "circumcision" => EventType::Circumcision,
        "award" => EventType::Award,
        "military_discharge" => EventType::MilitaryDischarge,
        "degree" => EventType::Degree,
        "distinction" => EventType::Distinction,
        "election" => EventType::Election,
        "excommunication" => EventType::Excommunication,
        "funeral" => EventType::Funeral,
        "hospitalization" => EventType::Hospitalization,
        "illness" => EventType::Illness,
        "passenger_list" => EventType::PassengerList,
        "military_distinction" => EventType::MilitaryDistinction,
        "military_promotion" => EventType::MilitaryPromotion,
        "military_mobilization" => EventType::MilitaryMobilization,
        "property_sale" => EventType::PropertySale,
        "endl" => EventType::Endowment,
        "dotationlds" => EventType::LdsDotation,
        "slgc" => EventType::SealingChild,
        "slgs" => EventType::SealingSpouse,
        "scellent_parent_lds" => EventType::SealingParent,
        "family_link_lds" => EventType::FamilyLinkLds,
        "unmarried" => EventType::NoMarriage,
        "nomen" => EventType::NoMention,
        "bapl" => EventType::LdsBaptism,
        "conl" => EventType::LdsConfirmation,
        _ => return None,
    })
}

fn geneanet_place_key(value: &str) -> String {
    place_key(
        &value
            .replace("&#39;", "'")
            .replace("&#x27;", "'")
            .replace("&amp;", "&"),
    )
}

/// Records Geneanet's identification box as a vignette on the stored picture.
///
/// Geneanet gives percentages, which is fortunate: they survive whichever
/// rendition or original ended up being stored. The conversion needs the
/// picture's own dimensions, so a medium we could not decode — a PDF page —
/// simply has no vignette, rather than one at a guessed size.
async fn add_vignette(
    db: &impl ConnectionTrait,
    media_id: Uuid,
    face: &oxidgene_geneanet::model::FacePosition,
    person_id: Uuid,
    summary: &mut GeneanetImportSummary,
) -> Result<Option<Uuid>, OxidGeneError> {
    let media = MediaRepo::get(db, media_id).await?;
    let (Some(width), Some(height)) = (media.width, media.height) else {
        return Ok(None);
    };
    let Some((x, y, w, h)) = face.to_pixels(width, height) else {
        return Ok(None);
    };

    let input = VignetteInput {
        media_id,
        x,
        y,
        width: w,
        height: h,
        person_id: Some(person_id),
        event_id: None,
    };

    match VignetteRepo::create(db, Uuid::now_v7(), input).await {
        Ok(vignette) => {
            summary.vignettes_count += 1;
            Ok(Some(vignette.id))
        }
        Err(err) => {
            report_unless_fatal(err, &mut summary.skipped, |err| {
                format!("identification box: {err}")
            })?;
            Ok(None)
        }
    }
}

/// Stores every one-page deposit, several at a time.
///
/// Decoding and thumbnailing is what an import spends its minutes on, and each
/// deposit is independent of the others — so they are read and ingested the
/// width of the machine at a time, and only the database writes are
/// sequential, in deposit order.
///
/// A bounded window rather than all at once because every medium in flight
/// holds its file and a full-size decoded image: a few hundred scans read at
/// once would be gigabytes. The window slides — the next deposit is read as
/// soon as one is written — so a slow scan holds back no batch behind it.
///
/// Returns `deposit id → (media id, view id → media id)`, the same shape
/// [`document`] returns, so the caller does not care which kind it was.
#[expect(
    clippy::too_many_arguments,
    reason = "the Geneanet import threads borrowed state of differently-owned sources (store, archives, manifest, indexes) through each step"
)]
#[tracing::instrument(name = "import.media.prepare", skip_all)]
async fn prepare_single_pages(
    db: &impl ConnectionTrait,
    store: &dyn MediaStore,
    tree_id: Uuid,
    deposits: &HashMap<i64, &ManifestDeposit>,
    by_deposit: &BTreeMap<i64, Vec<&join::Attachment>>,
    deposit_sizes: &HashMap<i64, u64>,
    archives: &Arc<ArchiveSet>,
    hashes: Option<&Arc<ContentIndex>>,
    fetched: &HashMap<String, String>,
    progress: &ImportProgress,
    places: &mut HashMap<String, Uuid>,
    summary: &mut GeneanetImportSummary,
) -> Result<HashMap<i64, StoredDeposit>, OxidGeneError> {
    let single: Vec<(&ManifestDeposit, &ManifestView, &str)> = by_deposit
        .iter()
        .filter_map(|(deposit_id, attachments)| {
            let deposit = deposits.get(deposit_id)?;
            let [view] = deposit.views.as_slice() else {
                return None;
            };
            let extension = attachments.first().map_or("jpg", |a| a.extension.as_str());
            Some((*deposit, view, extension))
        })
        .collect();

    let sources = ByteSources {
        deposit_sizes,
        archives,
        hashes,
        fetched,
    };
    let mut prepared = HashMap::with_capacity(single.len());
    let mut ingests = futures_util::stream::iter(single)
        .map(|(deposit, view, extension)| {
            let name = photo_file_name(deposit, view, extension);
            sources.ingest(store, tree_id, deposit, view, name)
        })
        .buffered(ingest_width())
        // Boxed, or the compiler cannot prove the worker's future `Send`
        // through the stream's closure (rust-lang/rust#102211).
        .boxed();

    while let Some((deposit, view, name, outcome)) = ingests.next().await {
        progress.advance();
        progress.check_cancelled()?;
        let ingested = match outcome {
            Ok(Ok(ingested)) => ingested,
            Ok(Err(err)) => {
                summary.skipped.push(format!("{name}: {err}"));
                continue;
            }
            Err(err) => {
                summary
                    .skipped
                    .push(format!("deposit {}: {err}", deposit.id));
                continue;
            }
        };
        if let Some(id) = store_single_page(db, tree_id, deposit, ingested, places, summary).await?
        {
            prepared.insert(deposit.id, (id, HashMap::from([(view.id, id)])));
        }
    }

    Ok(prepared)
}

/// Writes one-page `deposit`, its picture `ingested`: the document, its
/// page and the page's transcript. The page's id, or `None` when it could not
/// be written.
async fn store_single_page(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    deposit: &ManifestDeposit,
    ingested: media::IngestedMedia,
    places: &mut HashMap<String, Uuid>,
    summary: &mut GeneanetImportSummary,
) -> Result<Option<Uuid>, OxidGeneError> {
    let classification = media_classification(deposit);
    let privacy = geneanet_privacy(deposit);
    let created_at = geneanet_created_at(deposit);

    // A one-view deposit is still a document, holding a single page:
    // a photograph is not a different kind of thing from a register.
    let Some((document_id, metadata)) =
        deposit_document(db, tree_id, deposit, created_at, places, summary).await?
    else {
        return Ok(None);
    };
    let write = MediaWrite {
        document_id,
        ingested,
        title: deposit.title.clone(),
        classification,
        privacy,
        created_at,
        metadata: &metadata,
    };
    let page = write_media(db, tree_id, write, summary).await?;
    summary
        .receipt
        .media
        .add_record(usize::from(page.is_some()));
    let Some(id) = page else {
        return Ok(None);
    };
    let view = deposit.views.first();
    // The page is the deposit's only view on Geneanet.
    let identity = media_identity(
        tree_id,
        GeneanetRecord::Media(id),
        deposit.id,
        view.map(|view| view.id),
        None,
    );
    record_identity(db, identity).await?;
    let transcript = view.and_then(|view| view.last_transcript.as_ref());
    import_transcript(db, tree_id, id, transcript, summary).await?;
    Ok(Some(id))
}

/// A stored deposit: the medium its people link to, and the medium each of
/// its views, by id, landed in.
type StoredDeposit = (Uuid, HashMap<i64, Uuid>);

/// Writes the document `deposit` becomes, created at `created_at`, with its
/// date, place and classification: its id and metadata, or `None` when it
/// could not be written, which is reported. A document whose metadata could
/// not be written is stored all the same, without a page, and counted.
async fn deposit_document(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    deposit: &ManifestDeposit,
    created_at: DateTime<Utc>,
    places: &mut HashMap<String, Uuid>,
    summary: &mut GeneanetImportSummary,
) -> Result<Option<(Uuid, MediaMetadata)>, OxidGeneError> {
    let metadata = media_metadata(db, tree_id, deposit, places, summary).await?;
    let document_id = Uuid::now_v7();
    let written = match MediaRepo::create_document(
        db,
        document_id,
        tree_id,
        deposit.title.clone(),
        created_at,
    )
    .await
    {
        Ok(_) => {
            // The document is the deposit on Geneanet.
            let identity = media_identity(
                tree_id,
                GeneanetRecord::Media(document_id),
                deposit.id,
                None,
                None,
            );
            record_identity(db, identity).await?;
            let classification = media_classification(deposit);
            let privacy = geneanet_privacy(deposit);
            let updated =
                update_media_metadata(db, document_id, classification, privacy, &metadata).await;
            if updated.is_err() {
                // Stored, without a page.
                summary.receipt.media.add_record(0);
            }
            updated
        }
        Err(err) => Err(err),
    };
    match written {
        Ok(()) => Ok(Some((document_id, metadata))),
        Err(err) => {
            report_unless_fatal(err, &mut summary.skipped, |err| {
                format!("deposit {}: {err}", deposit.id)
            })?;
            Ok(None)
        }
    }
}

/// A view of a deposit, the name it was ingested under, and how that went:
/// see [`ByteSources::ingest`].
type IngestOutcome<'d> = (
    &'d ManifestDeposit,
    &'d ManifestView,
    String,
    Result<Result<media::IngestedMedia, OxidGeneError>, String>,
);

/// Where the bytes of a medium come from: the archives, by size or by
/// content, or what the login window fetched.
#[derive(Clone, Copy)]
struct ByteSources<'a> {
    deposit_sizes: &'a HashMap<i64, u64>,
    archives: &'a Arc<ArchiveSet>,
    hashes: Option<&'a Arc<ContentIndex>>,
    fetched: &'a HashMap<String, String>,
}

impl ByteSources<'_> {
    /// `view` of `deposit` read, then ingested as `name`, handed back with
    /// its outcome: `Err` when it could not be read, the ingest's outcome
    /// otherwise. The bytes live no longer than this call, which is what bounds
    /// an import's memory by the number of media in flight rather than by the
    /// size of a deposit.
    async fn ingest<'d>(
        self,
        store: &dyn MediaStore,
        tree_id: Uuid,
        deposit: &'d ManifestDeposit,
        view: &'d ManifestView,
        name: String,
    ) -> IngestOutcome<'d> {
        let lookup = ByteLookup::of(deposit, view, self.deposit_sizes, self.fetched);
        let archives = Arc::clone(self.archives);
        let hashes = self.hashes.cloned();
        // Reading, inflating and hashing are disk and CPU: on the blocking
        // pool, so the views in flight are read in parallel rather than one
        // at a time on this worker.
        let read = super::blocking::spawn(move || lookup.resolve(&archives, hashes.as_deref()))
            .await
            .unwrap_or_else(|_| Err("reading it did not finish".to_string()));
        let outcome = match read {
            Ok(bytes) => Ok(media::ingest(store, tree_id, &name, bytes).await),
            Err(err) => Err(err),
        };
        (deposit, view, name, outcome)
    }
}

/// Stores a multi-page deposit as a document with every page beneath it.
///
/// Page order is the deposit's own, not the order the pages happen to arrive
/// in: a page is indexed by how many pages are already there, so the pages
/// are sorted by their Geneanet page number before any of them is written.
#[expect(
    clippy::too_many_arguments,
    reason = "the Geneanet import threads borrowed state of differently-owned sources (store, archives, manifest, indexes) through each step"
)]
async fn document(
    db: &impl ConnectionTrait,
    store: &dyn MediaStore,
    tree_id: Uuid,
    deposit: &ManifestDeposit,
    deposit_sizes: &HashMap<i64, u64>,
    archives: &Arc<ArchiveSet>,
    hashes: Option<&Arc<ContentIndex>>,
    fetched: &HashMap<String, String>,
    progress: &ImportProgress,
    places: &mut HashMap<String, Uuid>,
    summary: &mut GeneanetImportSummary,
) -> Result<Option<StoredDeposit>, OxidGeneError> {
    let classification = media_classification(deposit);
    let privacy = geneanet_privacy(deposit);
    let created_at = geneanet_created_at(deposit);
    let Some((document_id, metadata)) =
        deposit_document(db, tree_id, deposit, created_at, places, summary).await?
    else {
        return Ok(None);
    };

    // Pages are read and ingested several at a time. Decoding and
    // thumbnailing is what an import spends its minutes on — a 144-page
    // dossier is 144 full-size decodes — and each page is independent of the
    // others, so one at a time wastes every core but one. Only a window of
    // them is in flight: reading the whole document first would hold every
    // page's bytes at once, and a dossier of scans is hundreds of megabytes.
    //
    // The *writes* stay sequential and in page order: a page is indexed by
    // how many pages are already there, so racing them would shuffle the
    // document.
    let sources = ByteSources {
        deposit_sizes,
        archives,
        hashes,
        fetched,
    };
    let mut ingests = futures_util::stream::iter(pages_in_order(deposit))
        .map(|view| {
            let name = photo_file_name(deposit, view, "jpg");
            sources.ingest(store, tree_id, deposit, view, name)
        })
        .buffered(ingest_width())
        // Boxed, or the compiler cannot prove the worker's future `Send`
        // through the stream's closure (rust-lang/rust#102211).
        .boxed();
    let mut prepared_pages = Vec::new();
    while let Some((_, view, name, outcome)) = ingests.next().await {
        progress.advance();
        progress.check_cancelled()?;
        let ingested = match outcome {
            Ok(Ok(ingested)) => ingested,
            Ok(Err(err)) => {
                summary.skipped.push(format!("{name}: {err}"));
                continue;
            }
            // A page that cannot be fetched leaves a gap, and the pages after
            // it move up one — so the number is recorded, or the document
            // would silently claim to be complete.
            Err(err) => {
                let page = view.page.unwrap_or(0);
                summary
                    .skipped
                    .push(format!("deposit {} page {page}: {err}", deposit.id));
                continue;
            }
        };
        let write = MediaWrite {
            document_id,
            ingested,
            title: None,
            classification,
            privacy,
            created_at,
            metadata: &metadata,
        };
        if let Some(page_id) = write_media(db, tree_id, write, summary).await? {
            // The page is one view of the deposit on Geneanet.
            let identity = media_identity(
                tree_id,
                GeneanetRecord::Media(page_id),
                deposit.id,
                Some(view.id),
                None,
            );
            record_identity(db, identity).await?;
            prepared_pages.push((view, page_id));
        }
    }
    summary.receipt.media.add_record(prepared_pages.len());

    // The pages were written already attached, in the deposit's own page
    // order, so their indices are settled; the document only needs its count
    // brought in line with what it holds.
    let mut pages: HashMap<i64, Uuid> = HashMap::new();
    if let Err(err) = MediaRepo::refresh_page_count(db, document_id).await {
        report_unless_fatal(err, &mut summary.skipped, |err| {
            format!("deposit {} pages: {err}", deposit.id)
        })?;
        return Ok(Some((document_id, pages)));
    }
    for (view, page_id) in &prepared_pages {
        pages.insert(view.id, *page_id);
        let transcript = view.last_transcript.as_ref();
        import_transcript(db, tree_id, *page_id, transcript, summary).await?;
    }

    if prepared_pages.is_empty() {
        summary.skipped.push(format!(
            "deposit {}: none of its {} pages could be fetched",
            deposit.id,
            deposit.views.len()
        ));
    }

    Ok(Some((document_id, pages)))
}

/// Creates a `Person` for each identification Geneanet marks as outside the
/// tree, so their photographs have somewhere to hang.
///
/// These are the references that carry a name but no GeneWeb key. Geneanet's
/// media manager labels them "hors de l'arbre", and that is a deliberate
/// statement by the owner: the person on the photograph is *not* the person of
/// that name in their tree. Matching them onto a namesake would therefore be
/// wrong, and is why [`oxidgene_geneanet::join`] refuses to.
///
/// But they are real people with real photographs, and dropping them loses
/// both. So each distinct name becomes an isolated person — no events, no
/// family links — and the media attach to them normally. On the reference
/// account that is 19 people carrying 33 identifications.
///
/// Keyed by folded name so the same person named on six photographs is created
/// once, and one the tree has already (`known`) not again. Sex is unknown: Geneanet's identification records a name and nothing
/// else about them.
#[tracing::instrument(name = "import.identities", skip_all)]
async fn create_isolated_people(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    joined: &join::Join,
    known: HashMap<String, Uuid>,
    summary: &mut GeneanetImportSummary,
) -> Result<HashMap<String, Uuid>, OxidGeneError> {
    let mut created = known;

    for unjoined in &joined.unjoined {
        let Some((lastname, firstname)) = unjoined.outside_tree_name() else {
            continue;
        };

        let key = oxidgene_geneanet::key::geneanet_key(lastname, firstname, 0);
        if created.contains_key(&key) {
            continue;
        }

        let person_id = Uuid::now_v7();
        if let Err(err) =
            PersonRepo::create(db, person_id, tree_id, oxidgene_core::Sex::Unknown).await
        {
            report_unless_fatal(err, &mut summary.skipped, |err| {
                format!("{}: {err}", unjoined.name)
            })?;
            continue;
        }

        let pieces = PersonNamePieces {
            given_names: Some(firstname.to_string()),
            surname: Some(lastname.to_string()),
            ..PersonNamePieces::default()
        };
        if let Err(err) = PersonNameRepo::create(
            db,
            Uuid::now_v7(),
            person_id,
            oxidgene_core::NameType::Birth,
            pieces,
            true,
            0,
        )
        .await
        {
            report_unless_fatal(err, &mut summary.skipped, |err| {
                format!("{}: {err}", unjoined.name)
            })?;
            continue;
        }

        created.insert(key, person_id);
        summary.isolated_count += 1;
        summary.isolated_people.push(IsolatedPerson {
            person_id,
            surname: lastname.to_string(),
            given_names: firstname.to_string(),
        });
    }

    Ok(created)
}

/// Drops the `.gw`'s portrait URLs and says which view each named.
///
/// GeneWeb records a person's portrait as `#image <url>`, which the importer
/// turns into a *remote* medium — a row pointing at a URL we never fetch. For
/// a Geneanet import that is exactly the photo we are importing properly, so
/// the remote row is removed here and the stored one takes its place, marked
/// as the person's profile photo.
///
/// The match is on the rendition path with its cache-busting query stripped,
/// against every rendition the collection lists — so it holds whichever size
/// the export happened to reference, and it is an equality, not a heuristic.
///
/// Returns `person xref → view id`.
fn take_portrait_urls(
    result: &mut oxidgene_gedcom::ImportResult,
    manifest: &Manifest,
) -> HashMap<String, i64> {
    let replaced = portrait_pages(result, manifest);
    if replaced.is_empty() {
        return HashMap::new();
    }
    let emptied = emptied_documents(result, &replaced);

    // The link is what says whose portrait it was, and a link names the
    // document, never the page inside it.
    let person_xref: HashMap<Uuid, &String> = result
        .person_by_xref
        .iter()
        .map(|(xref, id)| (*id, xref))
        .collect();
    let portraits: HashMap<String, i64> = result
        .media_links
        .iter()
        .filter_map(|link| {
            let view_id = emptied
                .get(&link.media_id)
                .or_else(|| replaced.get(&link.media_id))?;
            let xref = person_xref.get(&link.person_id?)?;
            Some(((*xref).clone(), *view_id))
        })
        .collect();

    let removed = |id: &Uuid| replaced.contains_key(id) || emptied.contains_key(id);
    result.media.retain(|medium| !removed(&medium.id));
    result.media_links.retain(|link| !removed(&link.media_id));
    result
        .notes
        .retain(|note| !note.media_id.is_some_and(|id| removed(&id)));
    for person in &mut result.persons {
        if person.portrait_media_id.is_some_and(|id| removed(&id)) {
            person.portrait_media_id = None;
        }
    }
    portraits
}

/// The pages that are portraits about to be replaced, with their view.
///
/// Only a page names a file, so only a page can carry the `#image` URL — the
/// document above it holds the description and no address at all.
fn portrait_pages(
    result: &oxidgene_gedcom::ImportResult,
    manifest: &Manifest,
) -> HashMap<Uuid, i64> {
    // Every rendition of every view, so whichever one the `.gw` names is found.
    let mut view_of: HashMap<&str, i64> = HashMap::new();
    let mut known: HashSet<i64> = HashSet::new();
    for view in manifest.deposits.iter().flat_map(|d| &d.views) {
        known.insert(view.id);
        for url in view.files.values() {
            view_of.insert(strip_query(url), view.id);
        }
    }
    result
        .media
        .iter()
        .filter_map(|medium| {
            let path = strip_query(&medium.file_path);
            // Host-relative in the manifest, absolute in the export.
            let tail = path.find("/public/").map_or(path, |at| &path[at..]);
            // Measured on a real export: 163 of 225 portraits name a rendition
            // path outright, and the other 62 name the *original* file
            // (`130436018.png` rather than `medium.jpg`). Both carry the view
            // id in the same place, so the id is the fallback and together
            // they account for every portrait.
            let view_id = view_of
                .get(tail)
                .copied()
                .or_else(|| view_id_in_path(tail).filter(|id| known.contains(id)))?;
            Some((medium.id, view_id))
        })
        .collect()
}

/// The documents all of whose pages are `replaced`, with the view of the
/// first.
///
/// Removing the page alone would leave its document behind: an empty shell
/// in the gallery, named after a file nobody holds, beside the very
/// photograph it was replaced by. A document goes only when every one of its
/// pages goes with it — a regrouped `_OXIDGENE_DOC` could hold pages we are
/// keeping.
fn emptied_documents(
    result: &oxidgene_gedcom::ImportResult,
    replaced: &HashMap<Uuid, i64>,
) -> HashMap<Uuid, i64> {
    // Per document: its pages, those replaced, and the first one's view.
    let mut pages_of: HashMap<Uuid, (usize, usize, Option<i64>)> = HashMap::new();
    for medium in &result.media {
        let Some(document_id) = medium.parent_media_id else {
            continue;
        };
        let counted = pages_of.entry(document_id).or_insert((0, 0, None));
        counted.0 += 1;
        if let Some(&view_id) = replaced.get(&medium.id) {
            counted.1 += 1;
            counted.2 = counted.2.or(Some(view_id));
        }
    }
    result
        .media
        .iter()
        .filter(|medium| medium.is_document())
        .filter_map(|document| {
            let (pages, gone, view_id) = pages_of.get(&document.id).copied()?;
            (pages > 0 && pages == gone).then_some((document.id, view_id?))
        })
        .collect()
}

/// A URL without its `?t=…` cache buster.
fn strip_query(url: &str) -> &str {
    url.split('?').next().unwrap_or(url)
}

/// The view id a CDN path carries.
///
/// Geneanet shards these as `…/deposits[/private]/<xx>/<yy>/<viewId>/…`, so
/// the id is the long numeric segment that follows a two-character one. That
/// shape is what distinguishes it from the original filename further along the
/// path, which is also numeric on some deposits.
fn view_id_in_path(path: &str) -> Option<i64> {
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

    segments.iter().enumerate().find_map(|(index, segment)| {
        let follows_a_shard = index > 0 && segments[index - 1].len() == 2;
        let looks_like_an_id = segment.len() >= 6 && segment.chars().all(|c| c.is_ascii_digit());
        (follows_a_shard && looks_like_an_id)
            .then(|| segment.parse::<i64>().ok())
            .flatten()
    })
}

/// Where the window wrote every rendition this run could query the index
/// with.
///
/// Only multi-page deposits contribute: a single-page one is recognised by its
/// byte length and never reaches the perceptual matcher.
fn hashable_rendition_paths(
    deposits: &HashMap<i64, &ManifestDeposit>,
    by_deposit: &BTreeMap<i64, Vec<&join::Attachment>>,
    fetched: &HashMap<String, String>,
) -> Vec<String> {
    by_deposit
        .keys()
        .filter_map(|deposit_id| deposits.get(deposit_id))
        .filter(|deposit| deposit.views.len() > 1)
        .flat_map(|deposit| &deposit.views)
        .filter_map(|view| fetched.get(&rendition_url(view)?).cloned())
        .collect()
}

/// The renditions at `paths` that read; one that does not is left out.
fn read_renditions(paths: &[String]) -> Vec<Vec<u8>> {
    paths
        .iter()
        .filter_map(|path| std::fs::read(path).ok())
        .collect()
}

/// The distinct dimensions of `renditions`.
///
/// A rendition that does not decode contributes nothing. It can never be
/// hashed — [`oxidgene_geneanet::archive::image_dimensions`] and
/// `phash::hash_image` open the same decoder, so failing one means failing the
/// other — therefore it can never be matched, and admitting it as a target of
/// unknown size would widen the filter to accept every entry in the archive.
fn target_dimensions(renditions: &[Vec<u8>]) -> std::collections::BTreeSet<(u32, u32)> {
    renditions
        .iter()
        .filter_map(|bytes| oxidgene_geneanet::archive::image_dimensions(bytes))
        .collect()
}

/// Hashes the archive entries a document page might be, and only those.
///
/// Decoding is what this costs — several hundred full-size photographs — so it
/// is done once, before the loop, and over as few entries as possible:
///
/// - nothing at all unless some page of a **multi-page** deposit has a
///   rendition this run can actually hash, since that rendition is the only
///   thing the index is ever queried with and a single-page deposit is
///   recognised by its byte length instead;
/// - never an entry that byte length has *already* accounted for, which on
///   the reference archive removes 379 of 623 before a single decode;
/// - and never an entry whose aspect ratio matches no target, which only the
///   header is read to establish.
///
/// The renditions are read and the entries hashed on the blocking pool:
/// it is seconds of CPU, which would otherwise pin a runtime worker — and
/// with it the job's progress heartbeat, the tree list and the page the user
/// goes back to.
#[tracing::instrument(name = "import.media.index", skip_all)]
async fn build_content_index(
    deposits: &HashMap<i64, &ManifestDeposit>,
    by_deposit: &BTreeMap<i64, Vec<&join::Attachment>>,
    deposit_sizes: &HashMap<i64, u64>,
    archives: &Arc<ArchiveSet>,
    fetched: &HashMap<String, String>,
) -> Result<Option<Arc<ContentIndex>>, OxidGeneError> {
    if archives.is_empty() {
        return Ok(None);
    }
    let paths = hashable_rendition_paths(deposits, by_deposit, fetched);
    let claimed = claimed_by_size(deposits, by_deposit, deposit_sizes, archives);
    let candidates: Vec<usize> = (0..archives.entry_count())
        .filter(|position| !claimed.contains(position))
        .collect();
    let archives = Arc::clone(archives);
    let index = super::blocking::run(tracing::Span::current(), move || {
        // The renditions the run will look up. They are what decides where
        // the coarse tier stops: an entry falls to the fine tier precisely
        // because no page claimed it cheaply.
        let queries = read_renditions(&paths);
        let target_dimensions: Vec<_> = target_dimensions(&queries).into_iter().collect();
        // Nothing hashable to match against: every rendition this import
        // could query the index with is absent or undecodable, so the index
        // would be built and never asked a question.
        (!target_dimensions.is_empty())
            .then(|| index_unclaimed_entries(&archives, &candidates, &target_dimensions, &queries))
    })
    .await?;
    Ok(index.map(Arc::new))
}

/// Hashes the archive `candidates` no single-page deposit claims by its
/// byte length, for the pages' `target_dimensions` and renditions, and logs
/// how many it filtered and hashed.
fn index_unclaimed_entries(
    archives: &ArchiveSet,
    candidates: &[usize],
    target_dimensions: &[(u32, u32)],
    queries: &[Vec<u8>],
) -> ContentIndex {
    let index = ContentIndex::build(archives, candidates, target_dimensions, queries);
    let (coarse, fine) = index.hashed_counts();
    tracing::info!(
        candidates = candidates.len(),
        target_dimensions = target_dimensions.len(),
        filtered = index.filtered_count(),
        hashed_coarse = coarse,
        hashed_full = fine,
        undecodable = index.undecodable_count(),
        "built Geneanet archive perceptual index"
    );
    index
}

/// The archive entries single-page deposits are recognised as by their byte
/// length, which need no hashing.
fn claimed_by_size(
    deposits: &HashMap<i64, &ManifestDeposit>,
    by_deposit: &BTreeMap<i64, Vec<&join::Attachment>>,
    deposit_sizes: &HashMap<i64, u64>,
    archives: &ArchiveSet,
) -> std::collections::BTreeSet<usize> {
    let mut claimed: std::collections::BTreeSet<usize> = std::collections::BTreeSet::new();
    for deposit_id in by_deposit.keys() {
        let Some(deposit) = deposits.get(deposit_id) else {
            continue;
        };
        if deposit.views.len() <= 1
            && let Some(size) = deposit_sizes.get(deposit_id)
            && let Ok(Some(position)) = archives.locate_by_size(*size)
        {
            claimed.insert(position);
        }
    }
    claimed
}

/// The rendition bytes of every page that could be looked up by content.
///
/// A deposit's pages in the order they should be read.
///
/// Sorted by Geneanet's own page number rather than left in whatever order the
/// collection produced, because that order is what the reader sees:
/// each page is indexed by how many are already there, `list_pages`
/// reads back by that index, and the gallery renders that. So the sort here is
/// the only thing standing between a scanned dossier and a shuffled one — the
/// order pages are *fetched* in is irrelevant and must not leak into it.
///
/// A view with no page number sorts last, keeping the numbered ones in
/// sequence rather than interleaving an unknown among them.
fn pages_in_order(deposit: &ManifestDeposit) -> Vec<&ManifestView> {
    let mut pages: Vec<&ManifestView> = deposit.views.iter().collect();
    pages.sort_by_key(|view| (view.page.unwrap_or(i64::MAX), view.id));
    pages
}

/// Where an import records how far it has got.
///
/// An import writes ten thousand people and several hundred pictures, and the
/// pictures are minutes of decoding. Without this the wizard shows a bar that
/// cannot move and a user cannot tell a long import from a hung one — which is
/// exactly the report that prompted it.
///
/// Shared rather than returned because the run holds the request open for its
/// whole duration; the wizard asks a second endpoint how it is going.
#[derive(Debug, Default)]
pub struct ImportProgress {
    /// Units completed in the current phase.
    done: std::sync::atomic::AtomicUsize,
    /// Units expected in the current phase, or zero when it is not measurable.
    total: std::sync::atomic::AtomicUsize,
    /// What the run is doing, for a line above the bar.
    phase: std::sync::Mutex<ImportPhase>,
    /// Whether the run was asked to stop.
    cancel: CancelToken,
}

/// The stages an import passes through, in order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportPhase {
    #[default]
    Starting,
    /// Writing people, families and events in measured database batches.
    People,
    /// Hashing the archives so document pages can be recognised.
    Matching,
    /// Storing pictures, counted per processed medium.
    Media,
    /// Rebuilding the projections the tree is read through.
    Finishing,
}

impl ImportProgress {
    /// The progress of a run that stops once `cancel` is cancelled.
    pub(crate) fn cancellable(cancel: CancelToken) -> Self {
        Self {
            cancel,
            ..Self::default()
        }
    }

    /// `Err` once the run was asked to stop: checked between two units of
    /// work, each batch of persons and each medium.
    pub(crate) fn check_cancelled(&self) -> Result<(), OxidGeneError> {
        #[cfg(test)]
        self.cancel.reach(&format!("{:?}", self.read().0))?;
        self.cancel.check()
    }

    pub fn begin(&self, phase: ImportPhase, total: usize) {
        if let Ok(mut current) = self.phase.lock() {
            *current = phase;
        }
        self.done.store(0, std::sync::atomic::Ordering::Relaxed);
        self.total
            .store(total, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn advance(&self) {
        self.advance_by(1);
    }

    pub fn advance_by(&self, amount: usize) {
        self.done
            .fetch_add(amount, std::sync::atomic::Ordering::Relaxed);
    }

    /// What to show: the phase and its current measured progress.
    #[must_use]
    pub fn read(&self) -> (ImportPhase, usize, usize) {
        (
            self.phase.lock().map(|p| *p).unwrap_or_default(),
            self.done.load(std::sync::atomic::Ordering::Relaxed),
            self.total.load(std::sync::atomic::Ordering::Relaxed),
        )
    }
}

/// How many media to read and decode at once.
///
/// Decoding and thumbnailing is CPU-bound and each medium is independent, so
/// this is the machine's parallelism — capped, because every one in flight
/// holds its file and a full-size decoded image in memory, and a scanned page
/// is tens of megabytes decoded.
fn ingest_width() -> usize {
    oxidgene_core::resources::decode_worker_limit()
}

struct MediaWrite<'a> {
    /// The document this becomes a page of. Every set of bytes is a page.
    document_id: Uuid,
    ingested: crate::media::IngestedMedia,
    title: Option<String>,
    classification: (
        oxidgene_core::enums::SourceMediaType,
        Option<oxidgene_core::enums::DocumentCategory>,
    ),
    privacy: Privacy,
    created_at: DateTime<Utc>,
    metadata: &'a MediaMetadata,
}

/// Writes the `media` row for something already ingested.
async fn write_media(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    media: MediaWrite<'_>,
    summary: &mut GeneanetImportSummary,
) -> Result<Option<Uuid>, OxidGeneError> {
    let MediaWrite {
        document_id,
        ingested,
        title,
        classification,
        privacy,
        created_at,
        metadata,
    } = media;
    let upload = UploadedMedia {
        created_at,
        metadata: UploadedMediaMetadata {
            privacy,
            source_media_type: classification.0,
            document_category: classification.1,
            date_value: metadata.date.value.clone(),
            date_value2: metadata.date.value2.clone(),
            date_qualifier: metadata.date.qualifier,
            calendar: metadata.date.calendar,
            date_sort: metadata.date.sort,
            place_id: metadata.place_id,
        },
        ..ingested.into_upload(title, None)
    };

    match MediaRepo::create_uploaded(db, Uuid::now_v7(), tree_id, Some(document_id), upload).await {
        Ok(row) => Ok(Some(row.id)),
        Err(err) => {
            report_unless_fatal(err, &mut summary.skipped, |err| format!("{err}"))?;
            Ok(None)
        }
    }
}

async fn import_transcript(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    media_id: Uuid,
    transcript: Option<&GeneanetTranscript>,
    summary: &mut GeneanetImportSummary,
) -> Result<(), OxidGeneError> {
    let Some(transcript) = transcript else {
        return Ok(());
    };
    let content = transcript.content.trim();
    if content.is_empty() {
        return Ok(());
    }

    match NoteRepo::create(
        db,
        Uuid::now_v7(),
        tree_id,
        content.to_string(),
        false,
        &NoteFilter {
            media_id: Some(media_id),
            ..NoteFilter::default()
        },
    )
    .await
    {
        Ok(_) => summary.receipt.notes_count += 1,
        Err(error @ OxidGeneError::Database(_)) => return Err(error),
        // Geneanet's deposit, view and transcript identifiers are external
        // archive references, and the error text may quote the transcript:
        // only the failure's category is logged.
        Err(error) => tracing::warn!(
            error.kind = crate::error_contract::error_kind(&error),
            "could not import Geneanet transcript"
        ),
    }
    Ok(())
}

/// Returns Geneanet's source creation timestamp when it is an RFC 3339 date.
///
/// Collection data is intentionally lenient: a missing or malformed value
/// must not discard a medium, so it keeps the normal OxidGene creation time.
fn geneanet_created_at(deposit: &ManifestDeposit) -> DateTime<Utc> {
    deposit
        .date_create
        .as_deref()
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .map(|value| value.with_timezone(&Utc))
        .unwrap_or_else(Utc::now)
}

/// Date and place attached to a Geneanet deposit, in OxidGene's normal model.
#[derive(Debug, Clone)]
struct MediaMetadata {
    date: oxidgene_gedcom::date::ImportedDate,
    place_id: Option<Uuid>,
}

async fn media_metadata(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    deposit: &ManifestDeposit,
    places: &mut HashMap<String, Uuid>,
    summary: &mut GeneanetImportSummary,
) -> Result<MediaMetadata, OxidGeneError> {
    let place_id = match deposit
        .location
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        Some(name) => {
            let key = place_key(name);
            if let Some(id) = places.get(&key).copied() {
                Some(id)
            } else {
                match PlaceRepo::create(db, Uuid::now_v7(), tree_id, name.to_string(), None, None)
                    .await
                {
                    Ok(place) => {
                        places.insert(key, place.id);
                        summary.receipt.places_count += 1;
                        Some(place.id)
                    }
                    Err(err) => {
                        report_unless_fatal(err, &mut summary.receipt.warnings, |err| {
                            format!("deposit {} place {name:?}: {err}", deposit.id)
                        })?;
                        None
                    }
                }
            }
        }
        None => None,
    };

    Ok(MediaMetadata {
        date: geneanet_media_date(deposit),
        place_id,
    })
}

fn place_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Converts Geneanet's ISO-like partial date to the GEDCOM phrase the rest of
/// OxidGene parses, validates and sorts. Geneanet exposes no calendar, so the
/// source is Gregorian; the resulting fields remain editable with the normal
/// calendar-aware media date widget.
fn geneanet_media_date(deposit: &ManifestDeposit) -> oxidgene_gedcom::date::ImportedDate {
    let Some(raw) = deposit
        .date
        .as_deref()
        .map(str::trim)
        .filter(|date| !date.is_empty())
    else {
        return oxidgene_gedcom::date::ImportedDate::default();
    };

    let parts: Vec<&str> = raw.split('-').collect();
    let normalized = match parts.as_slice() {
        [year, month, day] if year.len() == 4 => match (month.parse::<u32>(), day.parse::<u32>()) {
            (Ok(0), Ok(0)) => (*year).to_string(),
            (Ok(month), Ok(0)) if (1..=12).contains(&month) => {
                format!("{} {year}", month_name(month))
            }
            (Ok(month), Ok(day)) if (1..=12).contains(&month) && (1..=31).contains(&day) => {
                format!("{day} {} {year}", month_name(month))
            }
            _ => raw.to_string(),
        },
        _ => raw.to_string(),
    };
    oxidgene_gedcom::date::parse(&normalized)
}

fn month_name(month: u32) -> &'static str {
    [
        "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
    ][(month - 1) as usize]
}

async fn update_media_metadata(
    db: &impl ConnectionTrait,
    media_id: Uuid,
    (source_media_type, document_category): (
        oxidgene_core::enums::SourceMediaType,
        Option<oxidgene_core::enums::DocumentCategory>,
    ),
    privacy: Privacy,
    metadata: &MediaMetadata,
) -> Result<(), OxidGeneError> {
    MediaRepo::update(
        db,
        media_id,
        MediaPatch {
            source_media_type: Some(source_media_type),
            document_category: Some(document_category),
            privacy: Some(privacy),
            date_value: Some(metadata.date.value.clone()),
            date_value2: Some(metadata.date.value2.clone()),
            date_qualifier: Some(metadata.date.qualifier),
            calendar: Some(metadata.date.calendar),
            date_sort: Some(metadata.date.sort),
            place_id: Some(metadata.place_id),
            ..MediaPatch::default()
        },
    )
    .await
    .map(|_| ())
}

/// Preserve the category Geneanet assigned to the record and its GEDCOM
/// physical medium. A label already in GEDCOM's vocabulary is a medium;
/// Geneanet-only labels use the richer document category instead.
fn media_classification(
    deposit: &ManifestDeposit,
) -> (
    oxidgene_core::enums::SourceMediaType,
    Option<oxidgene_core::enums::DocumentCategory>,
) {
    use oxidgene_core::enums::{DocumentCategory, SourceMediaType};

    let kind = deposit.kind.as_deref().unwrap_or_default().trim();
    if let Some(source_media_type) = SourceMediaType::parse(kind) {
        return (source_media_type, None);
    }

    let category = match kind.to_ascii_lowercase().as_str() {
        "portrait" | "portraits" => Some(DocumentCategory::Portrait),
        "photo_groupe" | "photo de groupe" | "photos de groupe" => {
            Some(DocumentCategory::GroupPhoto)
        }
        "archive_familiale" | "documents familiaux" | "document familial" => {
            Some(DocumentCategory::FamilyDocument)
        }
        "etat_civil" | "état civil" | "etat civil" => Some(DocumentCategory::CivilRecord),
        "registre paroissial" => Some(DocumentCategory::ParishRecord),
        "doc_notarial" | "archive notariée" | "archive notariale" => {
            Some(DocumentCategory::NotarialArchive)
        }
        "doc_militaire" | "archive militaire" => Some(DocumentCategory::MilitaryArchive),
        "recensement" | "recensements" => Some(DocumentCategory::Census),
        "blason" | "blasons" => Some(DocumentCategory::CoatOfArms),
        "tombes" | "tombe" | "tombeau" | "pierre tombale" => Some(DocumentCategory::Grave),
        "autres" | "other" | "" => Some(DocumentCategory::Other),
        // Geneanet's API is undocumented. Keep an unexpected value visibly
        // unclassified rather than claiming a medium it did not state.
        _ => Some(DocumentCategory::Other),
    };

    let source_media_type =
        category.map_or(SourceMediaType::Other, DocumentCategory::implied_medium);
    (source_media_type, category)
}

/// Geneanet's flag is an explicit visibility choice, not a request to follow
/// the tree default, so both values map to explicit OxidGene variants.
fn geneanet_privacy(deposit: &ManifestDeposit) -> Privacy {
    if deposit.private {
        Privacy::Private
    } else {
        Privacy::Public
    }
}

/// Where the bytes of one view may come from, looked up ahead: everything
/// [`ByteLookup::resolve`] needs, owned, so that it can run on the blocking
/// pool.
struct ByteLookup {
    /// The deposit's byte length, when it is a single page that states one.
    size: Option<u64>,
    /// Where the window wrote the rendition the view is recognised by.
    sample: Option<String>,
    /// Where the window wrote a copy worth keeping: the original first, then
    /// the rendition to store.
    copies: [Option<String>; 2],
}

impl ByteLookup {
    fn of(
        deposit: &ManifestDeposit,
        view: &ManifestView,
        deposit_sizes: &HashMap<i64, u64>,
        fetched: &HashMap<String, String>,
    ) -> Self {
        let path = |url: Option<String>| fetched.get(&url?).cloned();
        Self {
            size: (deposit.views.len() == 1)
                .then(|| deposit_sizes.get(&deposit.id).copied())
                .flatten(),
            sample: path(rendition_url(view)),
            copies: [
                path(original_url(deposit)),
                path(stored_rendition_url(view)),
            ],
        }
    }

    /// Gets a medium's bytes, preferring a copy the user already has.
    ///
    /// Three sources, most exact first:
    ///
    /// 1. **Exact byte length** — only a single-page deposit states one, and it
    ///    identifies the file outright.
    /// 2. **The same picture, recognised by content** — a page of a multi-page
    ///    deposit has no length to match on, so its rendition is hashed against
    ///    the archive. `fetched` carries that rendition, because the window is the
    ///    only thing that can retrieve it (see below).
    /// 3. **The bytes themselves**, when the window had to fetch the original.
    ///
    /// Nothing here reaches the network. Every direct request to Geneanet is
    /// challenged by Cloudflare whatever the cookie, so the bytes arrive already
    /// fetched by the login window and are handed in through `fetched`, keyed by
    /// URL. A medium that none of the three can supply is reported and skipped.
    fn resolve(
        self,
        archives: &ArchiveSet,
        hashes: Option<&ContentIndex>,
    ) -> Result<Vec<u8>, String> {
        // 1. A single-page deposit *is* the file, so its length names it.
        if let Some(size) = self.size
            && let Ok(Some(bytes)) = archives.resolve(size)
        {
            return Ok(bytes);
        }

        // 2. Recognise it in the archive from its rendition. A rendition we
        // cannot decode is not a failure — it just cannot be matched, and the
        // fetched bytes below still stand.
        let sample = self.sample.and_then(|path| std::fs::read(path).ok());
        if let Some(sample) = &sample
            && !archives.is_empty()
            && let Some(index) = hashes
            && let Ok(Some(bytes)) = index.resolve(archives, sample)
        {
            return Ok(bytes);
        }

        // 3. Whatever the window fetched for this view, original preferred.
        self.copies
            .into_iter()
            .flatten()
            .find_map(|path| std::fs::read(path).ok())
            .or(sample)
            .ok_or_else(|| {
                "not in the archives, and the Geneanet window fetched no copy of it".to_string()
            })
    }
}

/// The URL a deposit's original is downloaded from.
///
/// Deposit-level on purpose: it is one file when the deposit has a single page
/// and a ZIP of every page when it has several, which is why a page of a
/// multi-page deposit is recognised by content instead.
fn original_url(deposit: &ManifestDeposit) -> Option<String> {
    (!deposit.original.is_empty()).then(|| deposit.original.clone())
}

/// Picks the rendition to fetch for a page.
///
/// `medium` keeps pHash decoding cheap: the hash reduces its input to 32x32,
/// while decoding a `normal` page can involve millions of pixels. A separate
/// `normal` request supplies the bytes retained when archive matching fails.
fn rendition_url(view: &ManifestView) -> Option<String> {
    rendition_url_in_order(view, ["medium", "normal", "screen", "thumbnail"])
}

/// Picks the best per-page rendition to retain when no archive entry matches.
fn stored_rendition_url(view: &ManifestView) -> Option<String> {
    rendition_url_in_order(view, ["normal", "medium", "screen", "thumbnail"])
}

/// Returns the distinct pHash sample and stored fallback URLs for one page.
fn rendition_urls(view: &ManifestView) -> Vec<String> {
    let mut urls = Vec::new();
    for url in [rendition_url(view), stored_rendition_url(view)]
        .into_iter()
        .flatten()
    {
        if !urls.contains(&url) {
            urls.push(url);
        }
    }
    urls
}

fn rendition_url_in_order(view: &ManifestView, order: [&str; 4]) -> Option<String> {
    for rendition in order {
        if let Some(path) = view.files.get(rendition) {
            // Manifest paths are host-relative and served from the gw
            // subdomain, not the www one the API lives on.
            return Some(if is_remote_url(path) {
                path.trim().to_owned()
            } else {
                format!("{}{path}", oxidgene_geneanet::RENDITION_BASE_URL)
            });
        }
    }
    None
}

/// Names a stored photo after its deposit, page and type.
///
/// Geneanet's own upload names collide (several `Photo.jpg`) and say nothing
/// about origin, so the ids lead — the same reasoning as the CLI's downloaded
/// file names.
fn photo_file_name(deposit: &ManifestDeposit, view: &ManifestView, extension: &str) -> String {
    match view.page {
        Some(page) if deposit.views.len() > 1 => {
            format!("geneanet-{}-p{page}.{extension}", deposit.id)
        }
        _ => format!("geneanet-{}.{extension}", deposit.id),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use oxidgene_geneanet::model::ManifestView;

    /// A job stores its receipt and its status reads it back: the shared
    /// counts flattened into it must survive the trip.
    #[test]
    fn a_stored_receipt_reads_back_whole() {
        let mut summary = GeneanetImportSummary {
            links_count: 3,
            isolated_count: 1,
            isolated_people: vec![IsolatedPerson {
                person_id: Uuid::now_v7(),
                surname: "BRANCH_C".into(),
                given_names: "person_c".into(),
            }],
            skipped: vec!["deposit 1: fixture".into()],
            ..GeneanetImportSummary::default()
        };
        summary.receipt.persons_count = 2;
        summary.receipt.media.add_record(1);
        summary.receipt.media.add_record(3);
        summary.receipt.warnings.push("fixture".into());
        let stored = serde_json::to_value(&summary).unwrap();
        let read: GeneanetImportSummary = serde_json::from_value(stored.clone()).unwrap();
        assert_eq!(serde_json::to_value(&read).unwrap(), stored);
        assert_eq!(stored["images_count"], 1);
        assert_eq!(stored["documents_count"], 1);
        assert_eq!(stored["document_pages_count"], 3);
    }

    /// The dimensions the index of a run would be built for.
    fn hashable_target_dimensions(
        deposits: &HashMap<i64, &ManifestDeposit>,
        by_deposit: &BTreeMap<i64, Vec<&join::Attachment>>,
        fetched: &HashMap<String, String>,
    ) -> std::collections::BTreeSet<(u32, u32)> {
        let paths = hashable_rendition_paths(deposits, by_deposit, fetched);
        target_dimensions(&read_renditions(&paths))
    }

    fn view(id: i64, page: Option<i64>) -> ManifestView {
        ManifestView {
            id,
            page,
            files: BTreeMap::from([("normal".to_string(), "/a/b/normal.png".to_string())]),
            last_transcript: None,
            references: Vec::new(),
        }
    }

    fn deposit(id: i64, views: Vec<ManifestView>) -> ManifestDeposit {
        ManifestDeposit {
            id,
            original: format!("https://www.geneanet.org/media/download/?deposits[]={id}"),
            title: Some("a title".to_string()),
            kind: Some("portraits".to_string()),
            private: true,
            date_create: None,
            date: None,
            location: None,
            local_file: None,
            views,
        }
    }

    /// A view whose only rendition is `url`, so a test can point each page at
    /// a file of its own. An absolute URL is used verbatim.
    fn view_with_rendition(id: i64, url: &str) -> ManifestView {
        ManifestView {
            id,
            page: Some(id),
            files: BTreeMap::from([("normal".to_string(), url.to_string())]),
            last_transcript: None,
            references: Vec::new(),
        }
    }

    fn png_bytes(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbImage::from_fn(width, height, |x, y| {
            let v = ((x * 7 + y * 13) % 251) as u8;
            image::Rgb([v, v, v])
        });
        let mut buffer = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image)
            .write_to(&mut buffer, image::ImageFormat::Png)
            .expect("encodes");
        buffer.into_inner()
    }

    #[test]
    fn an_undecodable_rendition_does_not_erase_the_readable_targets() {
        // A multi-page deposit whose pages include a scanned document the
        // image decoder cannot read. That page can never be matched by content
        // whatever we do, and letting it stand for "any dimensions" turned the
        // aspect-ratio filter off for the whole archive — several hundred
        // full-resolution decodes for nothing.
        let dir = tempfile::tempdir().expect("scratch directory");
        let readable = dir.path().join("page1.png");
        std::fs::write(&readable, png_bytes(40, 30)).expect("writes the readable page");
        let undecodable = dir.path().join("page2.bin");
        std::fs::write(&undecodable, b"not an image at all").expect("writes the broken page");

        let readable_url = "http://archive.invalid/page1.png";
        let undecodable_url = "http://archive.invalid/page2.bin";
        let scanned = deposit(
            7,
            vec![
                view_with_rendition(1, readable_url),
                view_with_rendition(2, undecodable_url),
            ],
        );

        let deposits = HashMap::from([(7i64, &scanned)]);
        let by_deposit = BTreeMap::from([(7i64, Vec::new())]);
        let fetched = HashMap::from([
            (
                readable_url.to_string(),
                readable.to_string_lossy().into_owned(),
            ),
            (
                undecodable_url.to_string(),
                undecodable.to_string_lossy().into_owned(),
            ),
        ]);

        let dimensions = hashable_target_dimensions(&deposits, &by_deposit, &fetched);

        assert_eq!(dimensions.iter().copied().collect::<Vec<_>>(), [(40, 30)]);
    }

    #[tokio::test]
    async fn a_content_index_builds_on_a_current_thread_runtime() {
        // It was built under `block_in_place`, which panics on such a
        // runtime and froze the job's progress on any other.
        use std::io::Write as _;
        let dir = tempfile::tempdir().expect("scratch directory");
        let archive = dir.path().join("photos.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).expect("creates"));
        zip.start_file("scan.png", zip::write::SimpleFileOptions::default())
            .expect("starts the entry");
        zip.write_all(&png_bytes(40, 30)).expect("writes the entry");
        zip.finish().expect("closes the archive");
        let page = dir.path().join("page.png");
        std::fs::write(&page, png_bytes(40, 30)).expect("writes the rendition");
        let (first, second) = (
            "http://archive.invalid/p1.png",
            "http://archive.invalid/p2.png",
        );
        let scanned = deposit(
            7,
            vec![
                view_with_rendition(1, first),
                view_with_rendition(2, second),
            ],
        );
        let deposits = HashMap::from([(7i64, &scanned)]);
        let by_deposit = BTreeMap::from([(7i64, Vec::new())]);
        let page = page.to_string_lossy().into_owned();
        let fetched = HashMap::from([
            (first.to_string(), page.clone()),
            (second.to_string(), page),
        ]);
        let archives = Arc::new(index_archives(&[archive.to_string_lossy().into_owned()]).0);

        let index =
            build_content_index(&deposits, &by_deposit, &HashMap::new(), &archives, &fetched)
                .await
                .expect("builds");

        assert!(index.is_some());
    }

    #[test]
    fn a_run_with_no_hashable_rendition_has_no_targets() {
        // And therefore builds no index: there would be nothing to query it
        // with.
        let dir = tempfile::tempdir().expect("scratch directory");
        let undecodable = dir.path().join("page1.bin");
        std::fs::write(&undecodable, b"not an image at all").expect("writes the broken page");

        let url = "http://archive.invalid/page1.bin";
        let scanned = deposit(
            7,
            vec![view_with_rendition(1, url), view_with_rendition(2, url)],
        );

        let deposits = HashMap::from([(7i64, &scanned)]);
        let by_deposit = BTreeMap::from([(7i64, Vec::new())]);
        let fetched =
            HashMap::from([(url.to_string(), undecodable.to_string_lossy().into_owned())]);

        assert!(hashable_target_dimensions(&deposits, &by_deposit, &fetched).is_empty());
    }

    #[test]
    fn a_single_page_deposit_is_never_a_perceptual_target() {
        // It is recognised by its exact byte length instead, so hashing
        // anything on its behalf would be wasted work.
        let dir = tempfile::tempdir().expect("scratch directory");
        let page = dir.path().join("only.png");
        std::fs::write(&page, png_bytes(40, 30)).expect("writes the page");

        let url = "http://archive.invalid/only.png";
        let portrait = deposit(7, vec![view_with_rendition(1, url)]);

        let deposits = HashMap::from([(7i64, &portrait)]);
        let by_deposit = BTreeMap::from([(7i64, Vec::new())]);
        let fetched = HashMap::from([(url.to_string(), page.to_string_lossy().into_owned())]);

        assert!(hashable_target_dimensions(&deposits, &by_deposit, &fetched).is_empty());
    }

    #[test]
    fn one_person_keeps_identifications_on_several_document_pages() {
        let person_id = Uuid::now_v7();
        let first_page_id = Uuid::now_v7();
        let second_page_id = Uuid::now_v7();
        let identifications = vec![
            Attached {
                person_id,
                is_portrait: false,
                view_id: 222,
                reference_id: Some(1),
                couple: None,
                face: Some(oxidgene_geneanet::model::FacePosition {
                    x1: 10.0,
                    y1: 20.0,
                    x2: 30.0,
                    y2: 40.0,
                }),
            },
            Attached {
                person_id,
                is_portrait: true,
                view_id: 223,
                reference_id: Some(2),
                couple: None,
                face: Some(oxidgene_geneanet::model::FacePosition {
                    x1: 50.0,
                    y1: 60.0,
                    x2: 70.0,
                    y2: 80.0,
                }),
            },
        ];
        let pages = HashMap::from([(222, first_page_id), (223, second_page_id)]);

        assert_eq!(
            linked_people(&identifications),
            vec![(person_id, Some(223))]
        );
        let targets = page_identifications(&identifications, &pages);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].page_id, first_page_id);
        assert_eq!(targets[0].person_id, person_id);
        assert_eq!(targets[1].page_id, second_page_id);
        assert_eq!(targets[1].person_id, person_id);
        // The portrait names the page it was drawn on, so the box cut there —
        // and not the other page's box, nor the whole document — becomes it.
        assert_eq!(targets[1].view_id, 223);
    }

    #[test]
    fn a_person_boxed_on_a_page_that_is_not_their_portrait_keeps_no_portrait_view() {
        // A face on somebody else's photograph must not promote that
        // photograph to the boxed person's portrait.
        let person_id = Uuid::now_v7();
        let identifications = vec![Attached {
            person_id,
            is_portrait: false,
            view_id: 222,
            reference_id: None,
            couple: None,
            face: Some(oxidgene_geneanet::model::FacePosition {
                x1: 10.0,
                y1: 20.0,
                x2: 30.0,
                y2: 40.0,
            }),
        }];

        assert_eq!(linked_people(&identifications), vec![(person_id, None)]);
    }

    #[tokio::test]
    async fn transcript_becomes_a_note_on_the_given_media_record() {
        let db = oxidgene_db::repo::connect("sqlite::memory:")
            .await
            .expect("connects");
        oxidgene_db::repo::run_migrations(&db)
            .await
            .expect("migrates");
        let tree_id = Uuid::now_v7();
        TreeRepo::create(&db, tree_id, "Sample tree".to_string(), None)
            .await
            .expect("creates tree");
        let media_id = Uuid::now_v7();
        MediaRepo::create_document(&db, media_id, tree_id, None, Utc::now())
            .await
            .expect("creates media");
        let mut summary = GeneanetImportSummary::default();

        import_transcript(
            &db,
            tree_id,
            media_id,
            Some(&GeneanetTranscript {
                id: 333,
                content: "  Page transcript  ".to_string(),
            }),
            &mut summary,
        )
        .await
        .expect("imports the transcript");
        import_transcript(
            &db,
            tree_id,
            media_id,
            Some(&GeneanetTranscript {
                id: 334,
                content: String::new(),
            }),
            &mut summary,
        )
        .await
        .expect("skips an empty transcript");

        let notes = NoteRepo::list_by_entity(&db, tree_id, None, None, None, None, Some(media_id))
            .await
            .expect("lists notes");
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].media_id, Some(media_id));
        assert_eq!(notes[0].text, "Page transcript");
        assert_eq!(summary.receipt.notes_count, 1);
    }

    /// A photograph whose only identification is "hors de l'arbre" was once
    /// skipped whole: the person was created, and the one picture that was the
    /// reason to create them never arrived.
    #[tokio::test]
    async fn a_photograph_naming_only_somebody_outside_the_tree_is_imported_for_them() {
        let db = oxidgene_db::repo::connect("sqlite::memory:")
            .await
            .expect("connects");
        oxidgene_db::repo::run_migrations(&db)
            .await
            .expect("migrates");
        let tree_id = Uuid::now_v7();
        TreeRepo::create(&db, tree_id, "Sample tree".to_string(), None)
            .await
            .expect("creates tree");

        let dir = tempfile::tempdir().expect("scratch directory");
        let photo = dir.path().join("normal.png");
        std::fs::write(&photo, png_bytes(40, 30)).expect("writes the rendition");
        let url = "https://example.invalid/deposit/normal.png";
        let collection = serde_json::json!({
            "deposits": [{"id": 1, "views": [{"id": 10, "page": 1, "files": {"normal": url}}]}],
            "references": [{
                "deposit": {"id": 1, "views": [{"id": 10}]},
                "firstname": "person_c",
                "lastname": "BRANCH_C",
            }],
        })
        .to_string();
        let store = crate::media::store::FsStore::new(dir.path().join("store"));

        let (summary, _) = import(
            &db,
            &store,
            tree_id,
            b"encoding: utf-8\n\nfam BRANCH_A person_a.0 + BRANCH_B person_b.0\n".to_vec(),
            "family.gw".to_string(),
            collection,
            &HashMap::new(),
            &[],
            &HashMap::from([(url.to_string(), photo.to_string_lossy().into_owned())]),
            MediaFidelity::Renditions,
            &ImportProgress::default(),
        )
        .await
        .expect("imports");

        assert_eq!(summary.receipt.persons_count, 2);
        assert_eq!(summary.isolated_count, 1);
        assert_eq!(summary.isolated_people.len(), 1);
        assert_eq!(summary.isolated_people[0].surname, "BRANCH_C");
        assert_eq!(summary.isolated_people[0].given_names, "person_c");
        assert_eq!(
            summary.receipt.media,
            crate::service::gedcom::MediaCounts {
                images_count: 1,
                ..Default::default()
            },
            "skipped: {:?}",
            summary.skipped
        );
        assert_eq!(summary.links_count, 1);

        let links = MediaLinkRepo::list_for_tree(&db, tree_id)
            .await
            .expect("lists links");
        let [link] = links.as_slice() else {
            panic!("one link expected, got {links:?}");
        };
        assert_eq!(link.entity_id, summary.isolated_people[0].person_id);
        let names = PersonNameRepo::list_by_person(&db, link.entity_id)
            .await
            .expect("lists names");
        assert_eq!(names[0].surname.as_deref(), Some("BRANCH_C"));
        assert_eq!(names[0].given_names.as_deref(), Some("person_c"));
    }

    /// The receipt once disagreed with what the import stored: a document
    /// counted itself as a picture beside its pages, and the place a deposit
    /// names and the link to the event it documents were written uncounted.
    #[tokio::test]
    async fn the_receipt_counts_what_the_import_stored() {
        use oxidgene_db::sea_orm::{ColumnTrait as _, EntityTrait as _, QueryFilter as _};

        let db = oxidgene_db::repo::connect("sqlite::memory:")
            .await
            .expect("connects");
        oxidgene_db::repo::run_migrations(&db)
            .await
            .expect("migrates");
        let tree_id = Uuid::now_v7();
        TreeRepo::create(&db, tree_id, "Sample tree".to_string(), None)
            .await
            .expect("creates tree");

        let dir = tempfile::tempdir().expect("scratch directory");
        let mut fetched = HashMap::new();
        for page in 1..=2 {
            let path = dir.path().join(format!("page{page}.png"));
            std::fs::write(&path, png_bytes(40 + page, 30)).expect("writes a page");
            fetched.insert(
                format!("https://example.invalid/deposit/page{page}.png"),
                path.to_string_lossy().into_owned(),
            );
        }
        let collection = serde_json::json!({
            "deposits": [{
                "id": 1, "title": "t", "type": "civil", "private": true,
                "location": "Example City",
                "views": [
                    {"id": 10, "page": 1, "files": {"normal": "https://example.invalid/deposit/page1.png"}},
                    {"id": 11, "page": 2, "files": {"normal": "https://example.invalid/deposit/page2.png"}},
                ],
            }],
            "references": [],
            "view_references": {"1:10": [{
                "lastname": "BRANCH_A", "firstname": "person_a",
                "reference_extra_geneweb": {"ref": "branch a|person a|"},
                "event": {"id": 5, "name": "gw_event_birth", "date": "1900-04-03"},
            }]},
        })
        .to_string();
        let store = crate::media::store::FsStore::new(dir.path().join("store"));

        let (summary, _) = import(
            &db,
            &store,
            tree_id,
            b"encoding: utf-8\n\nfam BRANCH_A person_a.0 3/4/1900 + BRANCH_B person_b.0\n".to_vec(),
            "family.gw".to_string(),
            collection,
            &HashMap::new(),
            &[],
            &fetched,
            MediaFidelity::Renditions,
            &ImportProgress::default(),
        )
        .await
        .expect("imports");
        assert!(summary.skipped.is_empty(), "{:?}", summary.skipped);

        let media = oxidgene_db::entities::media::Entity::find()
            .filter(oxidgene_db::entities::media::Column::TreeId.eq(tree_id))
            .all(&db)
            .await
            .expect("lists media");
        let pictures = media.iter().filter(|row| row.storage_key.is_some()).count();
        assert_eq!((media.len(), pictures), (3, 2), "a document and its pages");
        let stored = crate::service::gedcom::MediaCounts::of_rows(
            media.iter().map(|row| (row.id, row.parent_media_id)),
        );
        assert_eq!(
            summary.receipt.media, stored,
            "the receipt counts what is stored"
        );
        assert_eq!(
            stored,
            crate::service::gedcom::MediaCounts {
                images_count: 0,
                documents_count: 1,
                document_pages_count: 2,
            }
        );

        let links = MediaLinkRepo::list_for_tree(&db, tree_id)
            .await
            .expect("lists links");
        assert_eq!(links.len(), 2, "the person and the birth: {links:?}");
        assert_eq!(summary.links_count, links.len());

        let places = PlaceRepo::list_all(&db, tree_id)
            .await
            .expect("lists places");
        assert_eq!(places.len(), 1, "the deposit's place");
        assert_eq!(summary.receipt.places_count, places.len());
    }

    #[tokio::test]
    async fn a_document_longer_than_the_ingest_window_keeps_its_page_order() {
        // Pages go through a window of `ingest_width()` at a time, and finish
        // in whatever order their decodes do; the document must still read in
        // page order across every window. Page `n` is `n` pixels wider than
        // the first, listed in reverse, and one page cannot be read.
        use oxidgene_db::sea_orm::{ColumnTrait as _, EntityTrait as _, QueryFilter as _};

        let db = oxidgene_db::repo::connect("sqlite::memory:")
            .await
            .expect("connects");
        oxidgene_db::repo::run_migrations(&db)
            .await
            .expect("migrates");
        let tree_id = Uuid::now_v7();
        TreeRepo::create(&db, tree_id, "Sample tree".to_string(), None)
            .await
            .expect("creates tree");

        let pages = 2 * ingest_width() as i64 + 3;
        let missing = 5;
        let dir = tempfile::tempdir().expect("scratch directory");
        let mut fetched = HashMap::new();
        let mut views = Vec::new();
        for page in (1..=pages).rev() {
            let url = format!("https://example.invalid/deposit/page{page}.png");
            if page != missing {
                let path = dir.path().join(format!("page{page}.png"));
                std::fs::write(&path, png_bytes(20 + page as u32, 10)).expect("writes a page");
                fetched.insert(url.clone(), path.to_string_lossy().into_owned());
            }
            views.push(
                serde_json::json!({"id": 100 + page, "page": page, "files": {"normal": url}}),
            );
        }
        let collection = serde_json::json!({
            "deposits": [{"id": 1, "title": "t", "type": "civil", "views": views}],
            "references": [],
            "view_references": {"1:101": [{
                "lastname": "BRANCH_A", "firstname": "person_a",
                "reference_extra_geneweb": {"ref": "branch a|person a|"},
            }]},
        })
        .to_string();
        let store = crate::media::store::FsStore::new(dir.path().join("store"));

        let (summary, _) = import(
            &db,
            &store,
            tree_id,
            b"encoding: utf-8\n\nfam BRANCH_A person_a.0 + BRANCH_B person_b.0\n".to_vec(),
            "family.gw".to_string(),
            collection,
            &HashMap::new(),
            &[],
            &fetched,
            MediaFidelity::Renditions,
            &ImportProgress::default(),
        )
        .await
        .expect("imports");

        assert_eq!(
            summary.skipped,
            [format!(
                "deposit 1 page {missing}: not in the archives, and the Geneanet window fetched no copy of it"
            )]
        );
        assert_eq!(
            summary.receipt.media.document_pages_count,
            pages as usize - 1
        );
        let document = oxidgene_db::entities::media::Entity::find()
            .filter(oxidgene_db::entities::media::Column::TreeId.eq(tree_id))
            .filter(oxidgene_db::entities::media::Column::ParentMediaId.is_null())
            .one(&db)
            .await
            .expect("reads the document")
            .expect("one document");
        let widths: Vec<i32> = MediaRepo::list_pages(&db, document.id)
            .await
            .expect("lists the pages")
            .iter()
            .filter_map(|page| page.width)
            .collect();
        let expected: Vec<i32> = (1..=pages)
            .filter(|page| *page != missing)
            .map(|page| 20 + page as i32)
            .collect();
        assert_eq!(widths, expected);
    }

    #[test]
    fn import_progress_is_determinate_and_resets_between_phases() {
        let progress = ImportProgress::default();

        progress.begin(ImportPhase::People, 250);
        progress.advance_by(100);
        assert_eq!(progress.read(), (ImportPhase::People, 100, 250));

        progress.advance_by(150);
        assert_eq!(progress.read(), (ImportPhase::People, 250, 250));

        progress.begin(ImportPhase::Matching, 0);
        assert_eq!(progress.read(), (ImportPhase::Matching, 0, 0));

        progress.begin(ImportPhase::Media, 12);
        progress.advance();
        assert_eq!(progress.read(), (ImportPhase::Media, 1, 12));
    }

    #[test]
    fn geneanet_metadata_keeps_its_physical_medium_and_privacy() {
        let portrait = deposit(1, vec![view(10, Some(1))]);
        assert_eq!(
            media_classification(&portrait),
            (
                oxidgene_core::enums::SourceMediaType::Photo,
                Some(oxidgene_core::enums::DocumentCategory::Portrait),
            )
        );

        let mut census = deposit(2, vec![view(20, Some(1))]);
        census.kind = Some("Archive notariée".to_string());
        assert_eq!(
            media_classification(&census),
            (
                oxidgene_core::enums::SourceMediaType::Manuscript,
                Some(oxidgene_core::enums::DocumentCategory::NotarialArchive),
            )
        );

        let mut civil = deposit(6, vec![view(60, Some(1))]);
        civil.kind = Some("etat_civil".to_string());
        assert_eq!(
            media_classification(&civil).1,
            Some(oxidgene_core::enums::DocumentCategory::CivilRecord),
        );

        let mut unknown = deposit(3, vec![view(30, Some(1))]);
        unknown.kind = Some("autres".to_string());
        assert_eq!(
            media_classification(&unknown).0,
            oxidgene_core::enums::SourceMediaType::Other,
        );
        assert_eq!(
            media_classification(&unknown).1,
            Some(oxidgene_core::enums::DocumentCategory::Other),
        );

        let mut gedcom = deposit(4, vec![view(40, Some(1))]);
        gedcom.kind = Some("video".to_string());
        assert_eq!(
            media_classification(&gedcom),
            (oxidgene_core::enums::SourceMediaType::Video, None),
        );

        assert_eq!(geneanet_privacy(&portrait), Privacy::Private);
        let mut public = deposit(5, vec![view(50, Some(1))]);
        public.private = false;
        assert_eq!(geneanet_privacy(&public), Privacy::Public);
    }

    #[test]
    fn geneanet_creation_date_is_preserved_in_utc() {
        let mut deposit = deposit(1, vec![view(10, Some(1))]);
        deposit.date_create = Some("2023-08-17T19:22:56+02:00".to_string());

        assert_eq!(
            geneanet_created_at(&deposit).to_rfc3339(),
            "2023-08-17T17:22:56+00:00"
        );
    }

    #[test]
    fn geneanet_historical_dates_use_the_media_date_model() {
        let mut deposit = deposit(1, vec![view(10, Some(1))]);
        deposit.date = Some("1924-00-00".to_string());
        let date = geneanet_media_date(&deposit);

        assert_eq!(date.calendar, oxidgene_core::Calendar::Gregorian);
        assert_eq!(date.qualifier, oxidgene_core::DateQualifier::Exact);
        assert_eq!(date.value.as_deref(), Some("1924"));
        assert_eq!(date.sort, chrono::NaiveDate::from_ymd_opt(1924, 1, 1));

        deposit.date = Some("1946-09-03".to_string());
        let date = geneanet_media_date(&deposit);
        assert_eq!(date.value.as_deref(), Some("3 SEP 1946"));
        assert_eq!(date.sort, chrono::NaiveDate::from_ymd_opt(1946, 9, 3));
    }

    #[test]
    fn a_gedcom_handed_to_step_one_is_rejected() {
        // The commonest wrong turn: Geneanet offers both exports and only the
        // .gw carries the occurrence number the join needs.
        let gedcom = b"0 HEAD\n1 SOUR OxidGene\n0 @I1@ INDI\n1 NAME A /BRANCH_A/\n0 TRLR\n";

        assert!(inspect_gw(gedcom, "tree.ged").is_err());
    }

    #[test]
    fn step_one_counts_what_the_file_holds() {
        let gw = b"encoding: utf-8\n\nfam BRANCH_A person_a.0 + BRANCH_B person_b.0\n";

        let inspection = inspect_gw(gw, "tree.gw").expect("parses");

        assert_eq!(inspection.person_count, 2);
        assert_eq!(inspection.family_count, 1);
        assert_eq!(inspection.skipped_blocks, 0);
    }

    #[test]
    fn a_single_page_deposit_whose_size_matches_needs_no_download() {
        let deposit = deposit(1, vec![view(10, Some(1))]);
        let sizes = HashMap::from([(1, 5)]);

        // An empty archive set cannot hold it, so it must be downloaded.
        assert!(!held_locally(&deposit, &sizes, &ArchiveSet::new()));
    }

    #[test]
    fn a_multi_page_deposit_is_never_taken_from_the_archives() {
        // Its download is a streamed ZIP with no Content-Length, so there is no
        // length to match on — claiming otherwise would attach the wrong bytes.
        let deposit = deposit(1, vec![view(10, Some(1)), view(11, Some(2))]);
        let sizes = HashMap::from([(1, 5)]);

        assert!(!held_locally(&deposit, &sizes, &ArchiveSet::new()));
    }

    fn collection_with(deposits: &str) -> String {
        format!(r#"{{"deposits":[{deposits}],"references":[],"view_references":{{}}}}"#)
    }

    #[test]
    fn a_cache_buster_does_not_stop_a_portrait_matching() {
        // The `.gw` writes `…/medium.jpg?t=1785419513` and the collection
        // writes the same path with a different `t`. Comparing them whole
        // would never match, and every portrait would stay a dead URL beside
        // the photo we imported.
        assert_eq!(
            strip_query("/public/img/media/deposits/private/f2/29/9224/h/medium.jpg?t=178"),
            "/public/img/media/deposits/private/f2/29/9224/h/medium.jpg"
        );
        assert_eq!(strip_query("/a/b.jpg"), "/a/b.jpg");
    }

    #[test]
    fn a_view_id_is_read_out_of_a_cdn_path() {
        // The fallback for the portraits that name the original file rather
        // than a rendition — 62 of 225 on a real export.
        assert_eq!(
            view_id_in_path("/public/img/media/deposits/private/70/96/92668479/hash/130436018.png"),
            Some(92668479)
        );
        // Public deposits have no `private` segment, and the shape still holds.
        assert_eq!(
            view_id_in_path("/public/img/media/deposits/18/eb/92241319/129860128.png"),
            Some(92241319)
        );
    }

    #[test]
    fn a_filename_is_not_mistaken_for_a_view_id() {
        // `130436018.png` is numeric and long, and it is not the id. What
        // separates them is the two-character shard directory before the id.
        assert_eq!(view_id_in_path("/public/img/1234567890.png"), None);
        assert_eq!(view_id_in_path("/a/b/c.jpg"), None);
    }

    #[test]
    fn a_portrait_url_is_matched_whichever_rendition_the_export_named() {
        // A `.gw` references whichever size Geneanet gave it — `medium` on one
        // account, `normal` on another — so all four are candidates.
        let deposit = deposit(1, vec![view(10, Some(1))]);
        let renditions: Vec<&String> = deposit.views[0].files.values().collect();

        assert!(
            !renditions.is_empty(),
            "a view lists its renditions, and each is a way the export could name it"
        );
    }

    /// The `.gw` above, imported, plus the collection listing the very
    /// rendition its `#image` names.
    fn portrait_case() -> (oxidgene_gedcom::ImportResult, Manifest) {
        let gw: &[u8] = b"encoding: utf-8\n\nfam BRANCH_A person_a.0 #image http://gw.geneanet.org/public/img/media/deposits/12/34/9224/h/medium.jpg?t=1785419513 + BRANCH_B person_b.0\n";
        let result = oxidgene_gedcom::geneweb::import_geneweb(gw, "tree.gw", Uuid::now_v7())
            .expect("the .gw parses");
        let manifest = oxidgene_geneanet::manifest_from_collection(&collection_with(
            r#"{"id":1,"title":"t","type":"portraits","private":true,
                "views":[{"id":10,"page":1,"files":{
                  "medium":"/public/img/media/deposits/12/34/9224/h/medium.jpg"}}]}"#,
        ))
        .expect("the collection parses");
        (result, manifest)
    }

    #[test]
    fn the_portrait_case_really_does_import_a_url_medium() {
        // Everything below rests on this: a `.gw` whose `#image` produced no
        // media at all would make a correct removal indistinguishable from a
        // parser that never read the field.
        let (result, _) = portrait_case();

        let page = result
            .media
            .iter()
            .find(|medium| !medium.is_document())
            .expect("the #image became a page");
        assert!(page.file_path.contains("medium.jpg"));
        assert_eq!(
            result.media.iter().filter(|m| m.is_document()).count(),
            1,
            "one OBJE is one document"
        );
    }

    #[test]
    fn a_replaced_portrait_takes_its_document_with_it() {
        // One `OBJE` is two rows: the page that names the URL and the document
        // that describes it. Dropping the page alone would leave an empty
        // document in the gallery — "file not held", named after a photograph —
        // standing beside the very photograph the media import brings in.
        let (mut result, manifest) = portrait_case();

        take_portrait_urls(&mut result, &manifest);

        assert!(
            result.media.is_empty(),
            "both the page and its document are gone: {:?}",
            result.media
        );
        assert!(result.media_links.is_empty(), "no link is left dangling");
    }

    #[test]
    fn a_replaced_portrait_names_the_view_that_replaces_it() {
        // The link names the document, never the page inside it, so reading
        // the person off the page's id finds nobody — and every portrait the
        // import then stores is left unchosen.
        let (mut result, manifest) = portrait_case();

        let portraits = take_portrait_urls(&mut result, &manifest);

        assert_eq!(
            portraits.get("@I1@"),
            Some(&10),
            "the person whose #image it was gets the view that replaces it"
        );
    }

    #[test]
    fn a_document_with_a_linked_page_counts_all_its_pages_not_one() {
        // What the preview promises has to be what the import does. It brings
        // a document in whole, so counting only the linked page would tell the
        // user 9 photos where 244 pages are coming.
        let single = deposit(1, vec![view(10, Some(1))]);
        let multi = deposit(
            2,
            vec![view(20, Some(1)), view(21, Some(2)), view(22, Some(3))],
        );

        assert_eq!(single.views.len(), 1);
        assert_eq!(pages_in_order(&multi).len(), 3);
    }

    #[test]
    fn the_plan_asks_for_every_page_of_an_attached_document() {
        // A page has no byte length to match an archive entry against, so each
        // one's rendition has to be fetched before it can be recognised.
        let multi = deposit(2, vec![view(20, Some(1)), view(21, Some(2))]);
        let urls: Vec<Option<String>> = pages_in_order(&multi)
            .iter()
            .map(|view| rendition_url(view))
            .collect();

        assert_eq!(urls.len(), 2);
        assert!(urls.iter().all(Option::is_some));
    }

    #[test]
    fn the_plan_asks_for_nothing_when_no_deposit_is_attached() {
        // Nothing joined, so nothing is imported, so the login window is not
        // asked to fetch a single byte.
        let gw = b"encoding: utf-8\n\nfam BRANCH_A person_a.0 + BRANCH_B person_b.0\n";
        let collection = collection_with(
            r#"{"id":1,"title":"t","type":"portraits","private":true,
                "views":[{"id":10,"page":1,"files":{"normal":"/n.jpg"}}]}"#,
        );

        for fidelity in [MediaFidelity::Renditions, MediaFidelity::Originals] {
            let needed = plan(
                gw,
                "tree.gw",
                &collection,
                &HashMap::new(),
                &ArchiveSet::new(),
                fidelity,
            )
            .expect("plans");

            assert!(
                needed.is_empty(),
                "{fidelity:?} planned an unattached deposit"
            );
        }
    }

    /// A `.gw` and a collection whose one deposit is attached to a person of
    /// it, so a plan and a preview both have something to say about them.
    ///
    /// `deposit` is spliced in verbatim: the caller decides whether it is a
    /// single photograph or a document. The link is placed through
    /// `view_references`, which pins it to a page — the bulk endpoint cannot,
    /// which is why the collection carries both shapes.
    fn attached_case(deposit: &str) -> (&'static [u8], String) {
        let gw: &[u8] = b"encoding: utf-8\n\nfam BRANCH_A person_a.0 + BRANCH_B person_b.0\n";
        let collection = format!(
            r#"{{"deposits":[{deposit}],
                 "references":[],
                 "view_references":{{"1:10":[
                   {{"lastname":"BRANCH_A","firstname":"person_a",
                     "reference_extra_geneweb":{{"ref":"branch a|person a|"}}}}
                 ]}}}}"#
        );
        (gw, collection)
    }

    #[test]
    fn the_shared_attached_case_really_does_attach() {
        // Every assertion below rests on this: a case whose reference joined
        // nobody would make an empty plan look like a correct one.
        let (gw, collection) = attached_case(
            r#"{"id":1,"title":"t","type":"portraits","private":true,
                "views":[{"id":10,"page":1,"files":{"normal":"/n1.jpg"}}]}"#,
        );

        let stats = preview(
            gw,
            "tree.gw",
            &collection,
            &HashMap::new(),
            &ArchiveSet::new(),
            MediaFidelity::Renditions,
        )
        .expect("previews");

        assert_eq!(stats.attachment_count, 1);
        assert_eq!(stats.unlinked_views, 0);
    }

    #[test]
    fn renditions_ask_for_one_normal_per_page_and_never_an_original() {
        // The whole point of the mode: no archive to match against, so no
        // original download and no smaller sample to hash — one fetch per
        // view, and it is the one whose bytes get stored.
        let (gw, collection) = attached_case(
            r#"{"id":1,"title":"t","type":"portraits","private":true,
                "views":[{"id":10,"page":1,"files":{"normal":"/n1.jpg","medium":"/m1.jpg"}},
                         {"id":11,"page":2,"files":{"normal":"/n2.jpg","medium":"/m2.jpg"}}]}"#,
        );

        let needed = plan(
            gw,
            "tree.gw",
            &collection,
            &HashMap::new(),
            &ArchiveSet::new(),
            MediaFidelity::Renditions,
        )
        .expect("plans");

        let urls: Vec<&str> = needed.iter().map(|item| item.url.as_str()).collect();
        assert_eq!(
            urls,
            [
                "https://gw.geneanet.org/n1.jpg",
                "https://gw.geneanet.org/n2.jpg"
            ]
        );
        assert!(needed.iter().all(|item| !item.original));
    }

    #[test]
    fn renditions_ignore_a_size_that_would_have_matched_an_archive() {
        // Originals skip a deposit whose length names an archive entry.
        // Renditions have no archive in play at all, so the same deposit is
        // still fetched — and as its rendition, not its original.
        let (gw, collection) = attached_case(
            r#"{"id":1,"title":"t","type":"portraits","private":true,
                "views":[{"id":10,"page":1,"files":{"normal":"/n1.jpg"}}]}"#,
        );

        let needed = plan(
            gw,
            "tree.gw",
            &collection,
            &HashMap::from([(1i64, 4096u64)]),
            &ArchiveSet::new(),
            MediaFidelity::Renditions,
        )
        .expect("plans");

        assert_eq!(needed.len(), 1);
        assert_eq!(needed[0].url, "https://gw.geneanet.org/n1.jpg");
    }

    #[test]
    fn originals_still_ask_for_the_deposit_download_of_a_single_page() {
        let (gw, collection) = attached_case(
            r#"{"id":1,"title":"t","type":"portraits","private":true,
                "views":[{"id":10,"page":1,"files":{"normal":"/n1.jpg"}}]}"#,
        );

        let needed = plan(
            gw,
            "tree.gw",
            &collection,
            &HashMap::new(),
            &ArchiveSet::new(),
            MediaFidelity::Originals,
        )
        .expect("plans");

        assert_eq!(needed.len(), 1);
        assert!(needed[0].url.contains("deposits[]=1"));
        assert!(needed[0].original);
    }

    #[test]
    fn a_rendition_path_is_host_relative_unless_it_is_a_web_address() {
        let mut page = view(10, None);
        page.files = BTreeMap::from([("normal".to_string(), "httpdocs/n.png".to_string())]);
        assert_eq!(
            rendition_url(&page),
            Some(format!(
                "{}httpdocs/n.png",
                oxidgene_geneanet::RENDITION_BASE_URL
            ))
        );

        page.files = BTreeMap::from([(
            "normal".to_string(),
            " https://cdn.example.invalid/n.png".to_string(),
        )]);
        assert_eq!(
            rendition_url(&page).as_deref(),
            Some("https://cdn.example.invalid/n.png")
        );
    }

    #[test]
    fn a_deposit_listed_again_without_its_views_is_counted_once() {
        // The collection is a request body: a deposit listed a second time
        // with no view once indexed its first view, which does not exist.
        let (gw, collection) = attached_case(
            r#"{"id":1,"title":"t","type":"portraits","private":true,
                "views":[{"id":10,"page":1,"files":{"normal":"/n1.jpg"}}]},
               {"id":1,"title":"t","type":"portraits","private":true,"views":[]}"#,
        );

        let stats = preview(
            gw,
            "tree.gw",
            &collection,
            &HashMap::new(),
            &ArchiveSet::new(),
            MediaFidelity::Originals,
        )
        .expect("previews");

        assert_eq!(stats.to_download, 1);
        assert_eq!(stats.in_archives, 0);
        assert_eq!(stats.to_match, 0);
    }

    #[test]
    fn a_renditions_preview_counts_every_page_as_a_download_and_matches_none() {
        // Nothing is held locally and nothing is recognised by content, so
        // reporting either would promise work this mode does not do — while
        // the deposit is still a document with both its pages.
        let (gw, collection) = attached_case(
            r#"{"id":1,"title":"t","type":"documents","private":true,
                "views":[{"id":10,"page":1,"files":{"normal":"/n1.jpg"}},
                         {"id":11,"page":2,"files":{"normal":"/n2.jpg"}}]}"#,
        );

        let stats = preview(
            gw,
            "tree.gw",
            &collection,
            &HashMap::new(),
            &ArchiveSet::new(),
            MediaFidelity::Renditions,
        )
        .expect("previews");

        assert_eq!(stats.to_download, 2);
        assert_eq!(stats.to_match, 0);
        assert_eq!(stats.in_archives, 0);
        assert_eq!(stats.documents, 1);
        assert_eq!(stats.document_pages, 2);
    }

    #[test]
    fn a_plan_entry_names_where_the_window_should_fetch_from() {
        // The two shapes: a single-page deposit yields its exact original, a
        // document's page yields the rendition a content match runs on.
        let single = deposit(1, vec![view(10, Some(1))]);
        let multi = deposit(2, vec![view(20, Some(1)), view(21, Some(2))]);

        assert!(original_url(&single).is_some_and(|u| u.contains("deposits[]=1")));
        assert!(
            rendition_url(&multi.views[1])
                .is_some_and(|u| u.starts_with(oxidgene_geneanet::RENDITION_BASE_URL))
        );
    }

    #[test]
    fn a_documents_pages_are_ordered_by_their_page_number_not_their_arrival() {
        // The order the collection happens to list views in, or the order the
        // window fetches them in, must not reach the reader. Page indexing
        // indexes by how many pages are already there, so whatever order this
        // returns is the order the gallery shows.
        let shuffled = deposit(
            1,
            vec![view(30, Some(3)), view(10, Some(1)), view(20, Some(2))],
        );

        let pages: Vec<i64> = pages_in_order(&shuffled)
            .iter()
            .map(|view| view.page.unwrap_or(0))
            .collect();

        assert_eq!(pages, vec![1, 2, 3]);
    }

    #[test]
    fn a_page_with_no_number_sorts_last_rather_than_among_the_numbered() {
        let odd = deposit(
            1,
            vec![view(30, None), view(10, Some(1)), view(20, Some(2))],
        );

        let ids: Vec<i64> = pages_in_order(&odd).iter().map(|view| view.id).collect();

        assert_eq!(ids, vec![10, 20, 30]);
    }

    fn geneanet_event(name: &str, date: &str, location: Option<&str>) -> GeneanetEvent {
        GeneanetEvent {
            id: 1,
            name: Some(name.to_string()),
            kind: None,
            date: Some(date.to_string()),
            location: location.map(str::to_string),
        }
    }

    fn event_matcher(person_id: Uuid, candidates: Vec<ImportedEvent>) -> GeneanetEventMatcher {
        GeneanetEventMatcher {
            candidates_by_person: HashMap::from([(person_id, candidates)]),
        }
    }

    #[test]
    fn geneanet_event_names_cover_individual_and_family_vocabularies() {
        assert_eq!(
            geneanet_event_type(Some("gw_event_burial")),
            Some(EventType::Burial)
        );
        assert_eq!(
            geneanet_event_type(Some("gw_event_civil_union")),
            Some(EventType::CivilUnion)
        );
        assert_eq!(
            geneanet_event_type(Some("gw_event_military_promotion")),
            Some(EventType::MilitaryPromotion)
        );
        assert_eq!(geneanet_event_type(Some("gw_event_future")), None);
    }

    #[test]
    fn a_geneanet_event_link_requires_one_exact_imported_event() {
        let person_id = Uuid::now_v7();
        let event_id = Uuid::now_v7();
        let matcher = event_matcher(
            person_id,
            vec![ImportedEvent {
                id: event_id,
                family_id: None,
                event_type: EventType::Marriage,
                date: NaiveDate::from_ymd_opt(1912, 6, 15),
                place: Some(place_key("Paris, France")),
            }],
        );

        assert_eq!(
            matcher
                .resolve(
                    person_id,
                    &geneanet_event("gw_event_marriage", "1912-06-15", Some("Paris, France")),
                )
                .map(|event| event.id),
            Some(event_id)
        );
        assert_eq!(
            matcher.resolve(
                person_id,
                &geneanet_event("gw_event_marriage", "1912-06-15", Some("Lyon, France")),
            ),
            None
        );
    }

    #[test]
    fn an_ambiguous_geneanet_event_link_is_not_imported() {
        let person_id = Uuid::now_v7();
        let candidates = (0..2)
            .map(|_| ImportedEvent {
                id: Uuid::now_v7(),
                family_id: None,
                event_type: EventType::Death,
                date: NaiveDate::from_ymd_opt(1944, 8, 20),
                place: None,
            })
            .collect();
        let matcher = event_matcher(person_id, candidates);

        assert_eq!(
            matcher.resolve(
                person_id,
                &geneanet_event("gw_event_death", "1944-08-20", None),
            ),
            None
        );
    }

    #[test]
    fn a_marriage_resolves_to_its_couple_from_either_spouse() {
        let gw: &[u8] =
            b"encoding: utf-8\n\nfam BRANCH_A person_a.0 +12/5/1890 BRANCH_B person_b.0\n";
        let result = oxidgene_gedcom::geneweb::import_geneweb(gw, "tree.gw", Uuid::now_v7())
            .expect("the .gw parses");
        let family_id = result.families[0].id;
        let matcher = GeneanetEventMatcher::from_import(&result);
        let marriage = geneanet_event("gw_event_marriage", "1890-05-12", None);

        for xref in ["@I1@", "@I2@"] {
            let spouse = result.person_by_xref[xref];
            let resolved = matcher.resolve(spouse, &marriage).expect(xref);
            assert_eq!(resolved.family_id, Some(family_id), "{xref}");
        }
    }

    fn couple_event(family_id: Uuid, event_id: Uuid) -> Option<ResolvedEvent> {
        Some(ResolvedEvent {
            id: event_id,
            family_id: Some(family_id),
        })
    }

    #[test]
    fn a_wedding_photograph_is_filed_under_the_couple_not_the_spouses() {
        let (husband, wife, guest) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
        let (family, marriage) = (Uuid::now_v7(), Uuid::now_v7());
        let references = [
            LinkReference {
                person_id: husband,
                is_portrait: false,
                event: couple_event(family, marriage),
            },
            LinkReference {
                person_id: wife,
                is_portrait: false,
                event: couple_event(family, marriage),
            },
            LinkReference {
                person_id: guest,
                is_portrait: false,
                event: None,
            },
        ];

        let plan = plan_deposit_links(&references);

        assert_eq!(plan.event_ids, vec![marriage]);
        assert_eq!(plan.family_ids, vec![family]);
        assert_eq!(plan.filed_under_couple, HashSet::from([husband, wife]));
    }

    #[test]
    fn a_spouse_keeps_their_link_for_another_reference_or_a_portrait() {
        let (husband, wife) = (Uuid::now_v7(), Uuid::now_v7());
        let (family, marriage, birth) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
        let references = [
            // A family record: the marriage on one page, the husband's own
            // birth on another.
            LinkReference {
                person_id: husband,
                is_portrait: false,
                event: couple_event(family, marriage),
            },
            LinkReference {
                person_id: husband,
                is_portrait: false,
                event: Some(ResolvedEvent {
                    id: birth,
                    family_id: None,
                }),
            },
            // The wedding photograph is also the wife's portrait.
            LinkReference {
                person_id: wife,
                is_portrait: true,
                event: couple_event(family, marriage),
            },
        ];

        let plan = plan_deposit_links(&references);

        assert_eq!(plan.event_ids, vec![marriage, birth]);
        assert_eq!(plan.family_ids, vec![family]);
        assert!(plan.filed_under_couple.is_empty());
    }

    #[test]
    fn an_individual_event_keeps_the_media_on_the_person() {
        let person = Uuid::now_v7();
        let birth = Uuid::now_v7();
        let plan = plan_deposit_links(&[LinkReference {
            person_id: person,
            is_portrait: false,
            event: Some(ResolvedEvent {
                id: birth,
                family_id: None,
            }),
        }]);

        assert!(plan.family_ids.is_empty());
        assert!(plan.filed_under_couple.is_empty());
    }

    #[test]
    fn pages_sharing_a_number_keep_a_stable_order() {
        // Two views claiming the same page would otherwise sort
        // unpredictably, and a document that reorders itself between imports
        // is worse than one that is merely wrong once.
        let clash = deposit(1, vec![view(30, Some(1)), view(10, Some(1))]);

        let ids: Vec<i64> = pages_in_order(&clash).iter().map(|view| view.id).collect();

        assert_eq!(ids, vec![10, 30]);
    }

    #[test]
    fn a_page_of_a_document_is_named_after_its_page() {
        let single = deposit(1, vec![view(10, Some(1))]);
        assert_eq!(
            photo_file_name(&single, &single.views[0], "jpg"),
            "geneanet-1.jpg"
        );

        let multi = deposit(2, vec![view(10, Some(1)), view(11, Some(2))]);
        assert_eq!(
            photo_file_name(&multi, &multi.views[1], "jpg"),
            "geneanet-2-p2.jpg"
        );
    }

    #[test]
    fn a_rendition_path_is_absolutised_onto_the_gw_subdomain() {
        assert_eq!(
            rendition_url(&view(1, Some(1))).as_deref(),
            Some("https://gw.geneanet.org/a/b/normal.png")
        );
    }

    #[test]
    fn phash_and_storage_use_separate_page_renditions() {
        let mut page = view(1, Some(1));
        page.files
            .insert("medium".to_string(), "/a/b/medium.png".to_string());

        assert_eq!(
            rendition_url(&page).as_deref(),
            Some("https://gw.geneanet.org/a/b/medium.png")
        );
        assert_eq!(
            stored_rendition_url(&page).as_deref(),
            Some("https://gw.geneanet.org/a/b/normal.png")
        );
        assert_eq!(
            rendition_urls(&page),
            vec![
                "https://gw.geneanet.org/a/b/medium.png",
                "https://gw.geneanet.org/a/b/normal.png"
            ]
        );
    }

    #[test]
    fn a_missing_phash_rendition_does_not_duplicate_the_stored_fallback() {
        let page = view(1, Some(1));

        assert_eq!(
            rendition_url(&page).as_deref(),
            Some("https://gw.geneanet.org/a/b/normal.png")
        );
        assert_eq!(rendition_urls(&page).len(), 1);
    }

    #[test]
    fn indexing_a_missing_archive_reports_it_without_losing_the_others() {
        let (set, reports) = index_archives(&["/nonexistent/archive.zip".to_string()]);

        assert!(set.is_empty());
        assert_eq!(reports.len(), 1);
        assert!(reports[0].error.is_some());
        assert_eq!(reports[0].file_name, "archive.zip");
    }
}
