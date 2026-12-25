//! The synchronisation of a desktop tree with the user's own Geneanet tree
//! (docs/geneanet-sync.md): linking a tree, a sync's reading, its review
//! and the application of its result to the tree.
//!
//! The server sends no request to Geneanet. A link and a sync are each a
//! conversation of steps with the client, which runs the requests of each
//! step in the Geneanet window and hands their answers back
//! (`oxidgene_contract::geneanet_sync`). The conversation's state is held
//! here, one per tree, in [`Sessions`]: what was read, then the review,
//! until the reader applies it, starts another, or unlinks the tree, or the
//! server stops. It is working state, not a cache: nothing of it is read in
//! place of the database (docs/geneanet-sync.md §6.1).
//!
//! The pieces: `records` reads a tree's records and gathers them for the
//! canonical form; `link` matches an export's persons to the tree's and
//! records the link; `sync` reads the histories and the records they
//! name; `review` merges each record and applies the reader's choices,
//! through `apply`, which writes a record of the canonical form into the
//! tree; `media` compares the media collection with the identities and
//! applies its changes as the import would; `held` keeps what Geneanet
//! holds of the media; `writes` sends what waits to Geneanet.

mod apply;
mod held;
mod import_base;
mod known;
mod link;
mod media;
mod records;
mod review;
mod sync;
mod writes;

use std::collections::HashMap;
use std::sync::Mutex;

use oxidgene_contract::geneanet_sync::{
    GeneanetAnswer, GeneanetApply, GeneanetLinkChoices, GeneanetLinkProposal, GeneanetLinkStart,
    GeneanetPush, GeneanetPushStart, GeneanetReceipt, GeneanetRequest, GeneanetRequestKind,
    GeneanetReview, GeneanetStatus, GeneanetStep, GeneanetSyncFailure, GeneanetSyncPhase,
};
use oxidgene_core::access::ViewerContext;
use oxidgene_core::error::OxidGeneError;
use oxidgene_core::history::{AuditCategory, AuditDetails};
use oxidgene_db::repo::{GeneanetLink, GeneanetRepo, TreeRepo};
use oxidgene_db::sea_orm::DatabaseConnection;
use uuid::Uuid;

use crate::media::MediaStore;

use crate::profile::ProfileService;
use crate::workdir::WorkDir;
pub(crate) use import_base::record_import_base;
pub(crate) use link::link_at_import;

/// The format the change history records a sync's writes under, with the
/// `import` category (docs/geneanet-sync.md §11.3).
pub const SYNC_FORMAT: &str = "geneanet_sync";

/// The language of the saisie API's labels, which the sync never shows.
const LANGUAGE: &str = "en";

/// What a link or a sync needs of the application.
pub struct SyncContext<'a> {
    pub db: &'a DatabaseConnection,
    pub profiles: &'a ProfileService,
    pub media: &'a dyn MediaStore,
    pub work_dir: &'a WorkDir,
    pub sessions: &'a Sessions,
}

/// The conversations under way, one per tree.
#[derive(Default)]
pub struct Sessions {
    open: Mutex<HashMap<Uuid, Session>>,
}

impl std::fmt::Debug for Sessions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("geneanet_sync::Sessions")
    }
}

/// A tree's conversation.
enum Session {
    Link(Box<link::LinkSession>),
    Sync(Box<sync::SyncSession>),
    Write(Box<writes::WriteSession>),
    /// A review applied that left nothing of Geneanet's: its tree may be
    /// replaced (§9.2).
    Applied,
}

impl Sessions {
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes a tree's session out, so that no lock is held while it works.
    fn take(&self, tree_id: Uuid) -> Option<Session> {
        self.open.lock().ok()?.remove(&tree_id)
    }

    fn put(&self, tree_id: Uuid, session: Session) {
        if let Ok(mut open) = self.open.lock() {
            open.insert(tree_id, session);
        }
    }

    fn forget(&self, tree_id: Uuid) {
        if let Ok(mut open) = self.open.lock() {
            open.remove(&tree_id);
        }
    }

    fn has_review(&self, tree_id: Uuid) -> bool {
        self.open.lock().is_ok_and(
            |open| matches!(open.get(&tree_id), Some(Session::Sync(sync)) if sync.review.is_some()),
        )
    }

    /// Whether a review is held that lists nothing for OxidGene, or was just
    /// applied and left nothing of Geneanet's.
    fn review_settled(&self, tree_id: Uuid) -> bool {
        self.open.lock().is_ok_and(|open| match open.get(&tree_id) {
            Some(Session::Sync(sync)) => sync
                .review
                .as_ref()
                .is_some_and(review::Review::leaves_nothing_for_oxidgene),
            Some(Session::Applied) => true,
            _ => false,
        })
    }
}

/// The requests of a step, numbered, and what each one asked.
struct Conversation<A> {
    next: u32,
    pending: HashMap<u32, A>,
    requests: Vec<GeneanetRequest>,
}

impl<A> Default for Conversation<A> {
    fn default() -> Self {
        Self {
            next: 1,
            pending: HashMap::new(),
            requests: Vec::new(),
        }
    }
}

impl<A> Conversation<A> {
    fn ask(&mut self, ask: A, kind: GeneanetRequestKind, url: String, body: Option<String>) {
        let id = self.next;
        self.next += 1;
        self.pending.insert(id, ask);
        self.requests.push(GeneanetRequest {
            id,
            kind,
            url,
            body,
        });
    }

    fn saisie(&mut self, ask: A, call: &oxidgene_geneanet::sync::request::Call) {
        self.ask(
            ask,
            GeneanetRequestKind::Saisie,
            call.url.clone(),
            Some(call.body.clone()),
        );
    }

    fn take(&mut self, id: u32) -> Option<A> {
        self.pending.remove(&id)
    }

    fn idle(&self) -> bool {
        self.pending.is_empty()
    }

    fn step(&mut self, phase: GeneanetSyncPhase, done: u32, total: u32) -> GeneanetStep {
        GeneanetStep {
            phase,
            done,
            total,
            requests: std::mem::take(&mut self.requests),
            failure: None,
        }
    }
}

/// A step that ends the conversation.
fn failed(failure: GeneanetSyncFailure) -> GeneanetStep {
    GeneanetStep {
        phase: GeneanetSyncPhase::Ready,
        done: 0,
        total: 0,
        requests: Vec::new(),
        failure: Some(failure),
    }
}

/// Why an answer is no answer: Geneanet's refusal of a signed-out window,
/// a locked base, another HTTP error or a network failure.
fn answer_failure(answer: &GeneanetAnswer) -> Option<GeneanetSyncFailure> {
    match answer.status {
        Some(401 | 403) => Some(GeneanetSyncFailure::SignedOut),
        Some(409) => Some(GeneanetSyncFailure::Locked),
        Some(status) if !(200..300).contains(&status) => Some(GeneanetSyncFailure::Http),
        _ if answer.error.is_some() || answer.data.is_none() => Some(GeneanetSyncFailure::Http),
        _ => None,
    }
}

/// The bytes of a saisie answer.
fn answer_bytes(answer: &GeneanetAnswer) -> Option<Vec<u8>> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode(answer.data.as_deref()?)
        .ok()
}

/// The audit details of a sync's or a link's writes.
fn sync_details(count: usize) -> AuditDetails {
    AuditDetails {
        format: Some(SYNC_FORMAT.to_owned()),
        count: Some(count as u64),
        ..AuditDetails::default()
    }
}

/// The category of a sync's or a link's writes.
const SYNC_CATEGORY: AuditCategory = AuditCategory::Import;

/// Whether and how tree `tree_id` is linked.
pub async fn status(
    db: &DatabaseConnection,
    sessions: &Sessions,
    tree_id: Uuid,
) -> Result<GeneanetStatus, OxidGeneError> {
    TreeRepo::get(db, tree_id).await?;
    let Some(link) = GeneanetRepo::link(db, tree_id).await? else {
        return Ok(GeneanetStatus::default());
    };
    let waiting = review::waiting_count(db, tree_id).await?;
    let waiting_media = media_waiting(db, &link).await?;
    Ok(GeneanetStatus {
        linked: true,
        base: Some(link.base),
        synced_at: link.synced_at,
        waiting,
        waiting_media,
        review: sessions.has_review(tree_id),
        can_replace: link.replaced_at.is_none() && sessions.review_settled(tree_id),
        replaced_at: link.replaced_at,
        record_writes: link.record_writes,
        outside_tree: link.outside_tree,
        refused: writes::refusals(db, tree_id).await?,
    })
}

/// The media writes the user chose for `link`'s tree, not sent yet.
async fn media_waiting(
    db: &impl oxidgene_db::sea_orm::ConnectionTrait,
    link: &GeneanetLink,
) -> Result<u32, OxidGeneError> {
    writes::media::waiting(db, link.tree_id).await
}

/// Turns tree `tree_id`'s record-by-record writes on or off
/// (docs/geneanet-sync.md §11.1), and answers the status it then has.
pub async fn set_record_writes(
    db: &DatabaseConnection,
    sessions: &Sessions,
    tree_id: Uuid,
    enabled: bool,
) -> Result<GeneanetStatus, OxidGeneError> {
    change_link(db, sessions, tree_id, |link| link.record_writes = enabled).await
}

/// Says whether the syncs of tree `tree_id` import the persons Geneanet's
/// media name outside the tree (docs/geneanet-sync.md §10.1), and answers
/// the status it then has.
pub async fn set_outside_tree(
    db: &DatabaseConnection,
    sessions: &Sessions,
    tree_id: Uuid,
    enabled: bool,
) -> Result<GeneanetStatus, OxidGeneError> {
    change_link(db, sessions, tree_id, |link| link.outside_tree = enabled).await
}

async fn change_link(
    db: &DatabaseConnection,
    sessions: &Sessions,
    tree_id: Uuid,
    change: impl FnOnce(&mut GeneanetLink),
) -> Result<GeneanetStatus, OxidGeneError> {
    TreeRepo::get(db, tree_id).await?;
    let txn = crate::service::scope::begin_tree_write(db, tree_id).await?;
    let Some(mut link) = GeneanetRepo::link(&txn, tree_id).await? else {
        return Err(not_linked());
    };
    change(&mut link);
    GeneanetRepo::save_link(&txn, &link).await?;
    crate::service::scope::commit_tx(txn).await?;
    status(db, sessions, tree_id).await
}

/// Starts linking tree `tree_id` to the Geneanet tree `start` names: reads
/// its export, and asks the window for the starting cursors and the tree's
/// configuration (docs/geneanet-sync.md §5). A tree whose Geneanet tree is
/// being replaced is linked again, to the same account's tree, after the
/// replacement (§9.2).
pub async fn start_link(
    context: &SyncContext<'_>,
    tree_id: Uuid,
    start: GeneanetLinkStart,
) -> Result<GeneanetStep, OxidGeneError> {
    TreeRepo::get(context.db, tree_id).await?;
    let relink = match GeneanetRepo::link(context.db, tree_id).await? {
        None => false,
        Some(link) if link.replaced_at.is_some() => {
            if link.base != start.base {
                return Ok(failed(GeneanetSyncFailure::WrongTree));
            }
            true
        }
        Some(_) => {
            return Err(OxidGeneError::Conflict(
                "the tree is already linked to a Geneanet tree".to_owned(),
            ));
        }
    };
    context.sessions.forget(tree_id);
    if GeneanetRepo::link_of_base(context.db, &start.base)
        .await?
        .is_some_and(|other| other.tree_id != tree_id)
    {
        return Ok(failed(GeneanetSyncFailure::LinkedElsewhere));
    }
    let (session, step) = link::LinkSession::start(tree_id, start, relink).await?;
    context
        .sessions
        .put(tree_id, Session::Link(Box::new(session)));
    Ok(step)
}

/// The matching of the link under way.
pub fn link_proposal(
    sessions: &Sessions,
    tree_id: Uuid,
) -> Result<GeneanetLinkProposal, OxidGeneError> {
    let open = sessions
        .open
        .lock()
        .map_err(|_| OxidGeneError::Internal("the sync sessions are poisoned".to_owned()))?;
    match open.get(&tree_id) {
        Some(Session::Link(link)) => link
            .proposal()
            .ok_or_else(|| OxidGeneError::Conflict("the matching is not ready yet".to_owned())),
        _ => Err(no_session()),
    }
}

/// Records the link under way, with the reader's choices on its matching.
pub async fn confirm_link(
    viewer: &ViewerContext,
    context: &SyncContext<'_>,
    tree_id: Uuid,
    choices: GeneanetLinkChoices,
) -> Result<GeneanetStatus, OxidGeneError> {
    let Some(Session::Link(session)) = context.sessions.take(tree_id) else {
        return Err(no_session());
    };
    let result = session.confirm(viewer, context, tree_id, &choices).await;
    if result.is_err() {
        context.sessions.put(tree_id, Session::Link(session));
    }
    result?;
    status(context.db, context.sessions, tree_id).await
}

/// Unlinks tree `tree_id`: deletes the synchronisation's state, and nothing
/// of the tree.
pub async fn unlink(
    db: &DatabaseConnection,
    sessions: &Sessions,
    tree_id: Uuid,
) -> Result<(), OxidGeneError> {
    TreeRepo::get(db, tree_id).await?;
    sessions.forget(tree_id);
    let txn = crate::service::scope::begin_tree_write(db, tree_id).await?;
    GeneanetRepo::unlink(&txn, tree_id).await?;
    crate::service::scope::commit_tx(txn).await
}

/// Starts a sync of tree `tree_id`: asks the window for the newest pages of
/// both histories (docs/geneanet-sync.md §6.1). `base` is the base name the
/// window read, which must be the linked tree's.
pub async fn start_sync(
    context: &SyncContext<'_>,
    tree_id: Uuid,
    base: &str,
) -> Result<GeneanetStep, OxidGeneError> {
    TreeRepo::get(context.db, tree_id).await?;
    let Some(link) = GeneanetRepo::link(context.db, tree_id).await? else {
        return Err(not_linked());
    };
    context.sessions.forget(tree_id);
    if link.replaced_at.is_some() {
        return Ok(failed(GeneanetSyncFailure::ReplacementPending));
    }
    if link.base != base {
        return Ok(failed(GeneanetSyncFailure::WrongTree));
    }
    let (session, step) = sync::SyncSession::start(context.db, link).await?;
    context
        .sessions
        .put(tree_id, Session::Sync(Box::new(session)));
    Ok(step)
}

/// Takes the answers to the last step's requests and says what to send
/// next.
pub async fn answer(
    viewer: &ViewerContext,
    context: &SyncContext<'_>,
    tree_id: Uuid,
    answers: Vec<GeneanetAnswer>,
) -> Result<GeneanetStep, OxidGeneError> {
    let Some(session) = context.sessions.take(tree_id) else {
        return Ok(failed(GeneanetSyncFailure::NoSession));
    };
    let (session, step) = match session {
        Session::Link(mut link) => {
            let step = link.answer(context, tree_id, answers).await;
            (Session::Link(link), step)
        }
        Session::Sync(mut sync) => {
            let step = sync.answer(context, tree_id, answers).await;
            (Session::Sync(sync), step)
        }
        Session::Write(mut writes) => {
            let step = Box::pin(writes.answer(context, answers)).await;
            if writes.finished() {
                tracing::info!(
                    written = writes.written,
                    left = writes.left,
                    "a pass of Geneanet writes ended"
                );
                if writes.written > 0 && step.as_ref().is_ok_and(|s| s.failure.is_none()) {
                    record_writes_entry(viewer, context.db, tree_id, writes.written).await?;
                }
                return step;
            }
            (Session::Write(writes), step)
        }
        Session::Applied => return Ok(failed(GeneanetSyncFailure::NoSession)),
    };
    match step {
        Ok(step) if step.failure.is_none() => {
            context.sessions.put(tree_id, session);
            Ok(step)
        }
        other => other,
    }
}

/// Records, in the tree's history, the entry of a pass of writes: what
/// left the tree for Geneanet, as an export does (docs/geneanet-sync.md
/// §11.3). The writes change nothing in the tree.
async fn record_writes_entry(
    viewer: &ViewerContext,
    db: &DatabaseConnection,
    tree_id: Uuid,
    written: u32,
) -> Result<(), OxidGeneError> {
    crate::service::history::Change::new(
        viewer,
        tree_id,
        oxidgene_core::history::AuditAction::Export,
        oxidgene_core::history::AuditEntity::Tree,
        tree_id,
    )
    .about_tree()
    .category(AuditCategory::Export)
    .details(sync_details(usize::try_from(written).unwrap_or(usize::MAX)))
    .record_unversioned(db)
    .await
    .map(|_| ())
}

/// Starts writing tree `tree_id`'s waiting records on Geneanet, one at a
/// time (docs/geneanet-sync.md §9.1). `base` is the base name the window
/// read, which must be the linked tree's; the record-by-record writes must
/// be on. A review held is dropped: the writes change the bases it was
/// built on.
pub async fn start_writes(
    context: &SyncContext<'_>,
    tree_id: Uuid,
    base: &str,
) -> Result<GeneanetStep, OxidGeneError> {
    TreeRepo::get(context.db, tree_id).await?;
    let Some(link) = GeneanetRepo::link(context.db, tree_id).await? else {
        return Err(not_linked());
    };
    if !link.record_writes {
        return Err(OxidGeneError::Conflict(
            "the record-by-record writes on Geneanet are off".to_owned(),
        ));
    }
    context.sessions.forget(tree_id);
    if link.replaced_at.is_some() {
        return Ok(failed(GeneanetSyncFailure::ReplacementPending));
    }
    if link.base != base {
        return Ok(failed(GeneanetSyncFailure::WrongTree));
    }
    let (session, step) = Box::pin(writes::WriteSession::start(context, &link)).await?;
    if !session.finished() {
        context
            .sessions
            .put(tree_id, Session::Write(Box::new(session)));
    }
    Ok(step)
}

/// The review of the sync under way.
pub fn review(sessions: &Sessions, tree_id: Uuid) -> Result<GeneanetReview, OxidGeneError> {
    let open = sessions
        .open
        .lock()
        .map_err(|_| OxidGeneError::Internal("the sync sessions are poisoned".to_owned()))?;
    match open.get(&tree_id) {
        Some(Session::Sync(sync)) => sync
            .review
            .as_ref()
            .map(review::Review::view)
            .ok_or_else(|| OxidGeneError::Conflict("the review is not ready yet".to_owned())),
        _ => Err(no_session()),
    }
}

/// Applies the review with the reader's choices: Geneanet's changes are
/// written to the tree in one transaction, and the cursors and bases
/// advance (docs/geneanet-sync.md §6.1, steps 5 and 6).
pub async fn apply(
    viewer: &ViewerContext,
    context: &SyncContext<'_>,
    tree_id: Uuid,
    choices: GeneanetApply,
) -> Result<GeneanetReceipt, OxidGeneError> {
    let Some(Session::Sync(mut session)) = context.sessions.take(tree_id) else {
        return Err(no_session());
    };
    let result = session.apply(viewer, context, tree_id, &choices).await;
    let keep = match &result {
        Ok(receipt) => receipt.review_changed,
        Err(_) => true,
    };
    if keep {
        context.sessions.put(tree_id, Session::Sync(session));
    } else if result.as_ref().is_ok_and(|receipt| receipt.can_replace) {
        context.sessions.put(tree_id, Session::Applied);
    }
    result
}

/// The file that replaces tree `tree_id`'s Geneanet tree
/// (docs/geneanet-sync.md §9.2): the tree as a GeneWeb `.gw`, every person
/// under their GeneWeb key, without the persons left out of the
/// synchronisation. Refused (`review_pending`) unless the review of the sync
/// just run lists nothing for OxidGene, or was applied and left nothing of
/// Geneanet's, which the replacement would lose; and (`replacement_pending`) while a replacement is pending.
/// Marks the replacement pending: the tree syncs again once linked again
/// after it, or the replacement cancelled. The backup `start` gives is read
/// first: one that cannot be is none, and nothing is replaced.
pub async fn start_push(
    db: &DatabaseConnection,
    sessions: &Sessions,
    tree_id: Uuid,
    start: GeneanetPushStart,
) -> Result<GeneanetPush, OxidGeneError> {
    TreeRepo::get(db, tree_id).await?;
    let Some(link) = GeneanetRepo::link(db, tree_id).await? else {
        return Err(not_linked());
    };
    let refused = |failure| GeneanetPush {
        failure: Some(failure),
        ..GeneanetPush::default()
    };
    if link.replaced_at.is_some() {
        return Ok(refused(GeneanetSyncFailure::ReplacementPending));
    }
    if !sessions.review_settled(tree_id) {
        return Ok(refused(GeneanetSyncFailure::ReviewPending));
    }
    let persons_on_geneanet = match &start.backup_base64 {
        Some(backup) => Some(link::persons_of(backup).await?),
        None => None,
    };
    let left_out = GeneanetRepo::identities_in_tree(db, tree_id)
        .await?
        .into_iter()
        .filter(|identity| identity.local_only)
        .filter_map(|identity| match identity.record {
            oxidgene_db::repo::GeneanetRecord::Person(person) => Some(person),
            _ => None,
        })
        .collect();
    let exported = crate::service::gedcom::geneweb_file(db, tree_id, left_out).await?;
    let persons = link::count_persons(exported.text.clone().into_bytes()).await?;
    let txn = crate::service::scope::begin_tree_write(db, tree_id).await?;
    GeneanetRepo::set_replaced(&txn, tree_id, Some(chrono::Utc::now())).await?;
    crate::service::scope::commit_tx(txn).await?;
    sessions.forget(tree_id);
    Ok(GeneanetPush {
        gw: Some(exported.text),
        file_name: Some(format!("{}.gw", link.base)),
        persons,
        persons_on_geneanet,
        warnings: exported.warnings,
        failure: None,
    })
}

/// Cancels the replacement of tree `tree_id`'s Geneanet tree: the user did
/// not send the file, and the tree syncs as before.
pub async fn cancel_push(
    db: &DatabaseConnection,
    sessions: &Sessions,
    tree_id: Uuid,
) -> Result<GeneanetStatus, OxidGeneError> {
    TreeRepo::get(db, tree_id).await?;
    if GeneanetRepo::link(db, tree_id).await?.is_none() {
        return Err(not_linked());
    }
    let txn = crate::service::scope::begin_tree_write(db, tree_id).await?;
    GeneanetRepo::set_replaced(&txn, tree_id, None).await?;
    crate::service::scope::commit_tx(txn).await?;
    status(db, sessions, tree_id).await
}

fn not_linked() -> OxidGeneError {
    OxidGeneError::Conflict("the tree is not linked to a Geneanet tree".to_owned())
}

fn no_session() -> OxidGeneError {
    OxidGeneError::Conflict("no Geneanet link or synchronisation is under way".to_owned())
}
