//! The record-by-record writes of phase 3 (docs/geneanet-sync.md §9.1).
//!
//! The records to write are the ones whose base waits: OxidGene's state
//! differs from the one both sides last agreed on, which is also Geneanet's
//! as last read. Each is written alone, one request at a time:
//!
//! 1. read again on Geneanet; a record that changed there since its base
//!    (another `digest` for a person, another state for a family) is left
//!    waiting for the next sync, which merges it;
//! 2. written: OxidGene's state put onto the record read
//!    ([`oxidgene_geneanet::sync::outbound`]), or deleted;
//! 3. read once more, so that its base takes Geneanet's state and `digest`
//!    as written, which the next sync then knows as its own write (§6.2).
//!
//! A write Geneanet refuses keeps its base waiting with Geneanet's reason
//! (`refusal`); one OxidGene cannot make yet — a person not on Geneanet,
//! a change of spouse, a person whose families remain — keeps a reason of
//! its own, a code starting with `@`. Families are deleted before persons,
//! as the website does. Every write's base is saved as its answer arrives,
//! so that an interrupted pass loses nothing it wrote.
//!
//! The media follow the records ([`media`]): the persons a pass created are
//! then known on Geneanet, for their pictures to name.

use std::collections::{HashMap, HashSet, VecDeque};

use oxidgene_contract::geneanet_sync::{
    GeneanetAnswer, GeneanetRefusal, GeneanetRefusalReason, GeneanetRequestKind, GeneanetStep,
    GeneanetSyncFailure, GeneanetSyncPhase,
};
use oxidgene_core::error::OxidGeneError;
use oxidgene_db::entities::sea_enums::GeneanetBaseKind;
use oxidgene_db::html::sanitize_note_html;
use oxidgene_db::repo::{
    GeneanetBase, GeneanetIdentity, GeneanetLink, GeneanetRecord, GeneanetRepo, MediaRepo,
};
use oxidgene_db::sea_orm::DatabaseConnection;
use oxidgene_geneanet::key::RemoteKey;
use oxidgene_geneanet::script::HistoryFeed;
use oxidgene_geneanet::sync::canonical::{self, GwFamily, GwPerson, GwRef};
use oxidgene_geneanet::sync::outbound::{self, Links};
use oxidgene_geneanet::sync::proto::write;
use oxidgene_geneanet::sync::request::{self, Call};
use oxidgene_geneanet::sync::{local, remote};
use uuid::Uuid;

mod closing;
mod create;
pub(super) mod media;

use super::records::{Index, TreeRecords, remote_family, remote_person};
use super::review::refs_of;
use super::sync::{decoded, known_indexes};
use super::{Conversation, LANGUAGE, SyncContext, answer_failure};

/// Why OxidGene leaves a record unwritten, as `geneanet_base.refusal`
/// stores it: a code the client words, where Geneanet's refusals are its
/// own words.
pub(super) mod reason {
    /// The record names a person Geneanet does not hold yet.
    pub const NOT_ON_GENEANET: &str = "@not_on_geneanet";
    /// A family's spouses changed: no write of the family alone makes that.
    pub const SPOUSES_CHANGED: &str = "@spouses_changed";
    /// A person to delete still has families on Geneanet.
    pub const FAMILIES_REMAIN: &str = "@families_remain";
    /// Geneanet refused the write without saying why.
    pub const REFUSED: &str = "@refused";
    /// A family OxidGene created has one spouse only.
    pub const ONE_SPOUSE: &str = "@one_spouse";
}

/// What a write does to its record.
enum Change {
    /// Writes a person OxidGene holds.
    Person(Box<GwPerson>),
    /// Writes a family OxidGene holds, through one of its spouses.
    Family(GwFamily),
    /// Deletes a family OxidGene deleted.
    DeleteFamily,
    /// Deletes a person OxidGene deleted.
    DeletePerson,
    /// Creates a family OxidGene created, and its new spouses.
    Create(Box<create::FamilyToCreate>),
    /// Creates a child OxidGene created in a family Geneanet holds.
    AddChild(Box<create::ChildToCreate>),
}

impl Change {
    /// The order of a pass: families go before their spouses are deleted;
    /// a child created in a family Geneanet holds before a family of theirs
    /// is created, which then links them.
    const fn rank(&self) -> u8 {
        match self {
            Self::DeleteFamily => 0,
            Self::AddChild(_) => 1,
            Self::Create(_) => 2,
            Self::Person(_) => 3,
            Self::Family(_) => 4,
            Self::DeletePerson => 5,
        }
    }

    const fn creates(&self) -> bool {
        matches!(self, Self::Create(_) | Self::AddChild(_))
    }
}

/// One record to write.
struct Job {
    base: GeneanetBase,
    change: Change,
    /// The record's index on Geneanet, once known.
    index: Option<i32>,
    /// For a family, the spouse it is read and written through, once
    /// known; for a person, their own index.
    spouse: Option<i32>,
    /// The key a missing index is found by: the person's, or a family's
    /// spouse's.
    key: Option<RemoteKey>,
    /// For a family, its other spouse's key, whose node in the spouse's
    /// graph names the family.
    other: Option<RemoteKey>,
    /// The write sent, kept to send again once when the base was locked.
    sent: Option<Call>,
    retried: bool,
}

/// What a request of the pass asked about the job under way.
#[derive(Clone, Copy, Debug)]
enum Ask {
    Resolve,
    Read,
    Write,
    Reread,
    /// The child a family was created through, read for a parent.
    Parents,
    /// A write of the media API.
    Media,
    /// A page of a history, around the writes.
    Page(HistoryFeed),
}

impl Ask {
    const fn label(self) -> &'static str {
        match self {
            Self::Resolve => "graph by key before a write",
            Self::Read => "read before a write",
            Self::Write => "write",
            Self::Reread => "read after a write",
            Self::Parents => "child read after a creation",
            Self::Media => "media write",
            Self::Page(_) => "history around the writes",
        }
    }
}

/// The persons Geneanet holds that the records to write name, by
/// reference.
#[derive(Default)]
struct Known(HashMap<GwRef, write::PersonLink>);

impl Links for Known {
    fn link(&self, reference: &GwRef) -> Option<write::PersonLink> {
        self.0.get(reference).cloned()
    }
}

/// A pass of writes under way.
pub(super) struct WriteSession {
    tree_id: Uuid,
    link: GeneanetLink,
    call: request::Base,
    conversation: Conversation<Ask>,
    jobs: VecDeque<Job>,
    current: Option<Job>,
    known: Known,
    /// The identities of the persons written, by local person.
    identities: HashMap<Uuid, GeneanetIdentity>,
    /// The identities of the families, by local family.
    families: HashMap<Uuid, GeneanetIdentity>,
    /// The references of the persons this pass created: `@<person>` as the
    /// agreed records name them before, their key after.
    created: Vec<(GwRef, GwRef)>,
    /// The indexes of the persons on Geneanet, by key: those of the
    /// identities, and those each graph read shows.
    indexes: HashMap<RemoteKey, i32>,
    /// The indexes of the families the graphs read show, by their spouses.
    couples: HashMap<(RemoteKey, RemoteKey), i32>,
    /// The media writes, once the records are done.
    media: Option<media::MediaPass>,
    /// What the pass wrote, and the histories it reads around that.
    did: closing::Done,
    histories: Option<closing::Histories>,
    over: bool,
    done: u32,
    total: u32,
    /// How many records Geneanet took, and how many were left waiting.
    pub(super) written: u32,
    pub(super) left: u32,
}

impl WriteSession {
    /// Lists the records to write and asks for the first one.
    pub(super) async fn start(
        context: &SyncContext<'_>,
        link: &GeneanetLink,
    ) -> Result<(Self, GeneanetStep), OxidGeneError> {
        let db = context.db;
        let tree_id = link.tree_id;
        let bases = GeneanetRepo::base_of_tree(db, tree_id).await?;
        let identities = GeneanetRepo::identities_in_tree(db, tree_id).await?;
        let tree = TreeRecords::load(db, tree_id).await?;
        let index = Index::new(&tree);
        let refs = refs_of(&identities);
        let named = |person: Uuid| refs.of(person);
        let index_of: HashMap<String, i32> = identities
            .iter()
            .filter_map(|identity| {
                let key = identity.remote_key.clone()?;
                Some((key, i32::try_from(identity.remote_index?).ok()?))
            })
            .collect();

        let based: HashSet<Uuid> = bases.iter().map(|base| base.entity_id).collect();
        let held_families = held_families(&bases);
        let mut jobs: Vec<Job> = bases
            .into_iter()
            // Only what the user chose is sent. A base with Geneanet's state
            // still to review is the next sync's.
            .filter(|base| base.waiting && base.chosen && base.remote_record.is_none())
            .filter_map(|base| job_of(base, &index, &named, &index_of))
            .collect();
        let (creations, unplaced) =
            create::creations(&identities, &based, &held_families, &index, &named);
        jobs.extend(creations);
        jobs.sort_by_key(|job| job.change.rank());

        let indexes = known_indexes(&identities);
        let known = known_links(&jobs, &index, &refs, &identities, &named);
        let (identities, families) = by_record(db, identities, unplaced).await?;
        let total = u32::try_from(jobs.len()).unwrap_or(u32::MAX);
        let mut session = Self {
            tree_id,
            call: request::Base {
                name: link.base.clone(),
                lang: LANGUAGE.to_owned(),
                sosa_reference: None,
            },
            conversation: Conversation::default(),
            jobs: jobs.into(),
            current: None,
            known,
            identities,
            families,
            created: Vec::new(),
            indexes,
            couples: HashMap::new(),
            media: None,
            did: closing::Done::default(),
            histories: None,
            link: link.clone(),
            over: false,
            done: 0,
            total,
            written: 0,
            left: 0,
        };
        let step = session.next_job();
        let step = session.or_media(context, step).await?;
        Ok((session, step))
    }

    /// Whether the pass is over: no request is left to answer.
    pub(super) const fn finished(&self) -> bool {
        self.over
    }

    /// `step`, or once the records are done the first media write.
    async fn or_media(
        &mut self,
        context: &SyncContext<'_>,
        step: GeneanetStep,
    ) -> Result<GeneanetStep, OxidGeneError> {
        if step.failure.is_some() || self.current.is_some() || !self.jobs.is_empty() {
            return Ok(step);
        }
        let media = media::MediaPass::new(context.db, self.tree_id).await?;
        let writes = media.writes();
        self.media = Some(media);
        if writes {
            self.before_media();
            return Ok(self.step());
        }
        self.next_media(context).await
    }

    /// Asks for the next media write, or ends the pass.
    async fn next_media(
        &mut self,
        context: &SyncContext<'_>,
    ) -> Result<GeneanetStep, OxidGeneError> {
        let call = match self.media.as_mut() {
            Some(pass) => pass.next(context.db, context.media).await?,
            None => None,
        };
        if let Some(call) = call {
            let form = serde_json::to_string(&call.form)
                .map_err(|error| OxidGeneError::Internal(error.to_string()))?;
            self.conversation
                .ask(Ask::Media, GeneanetRequestKind::Media, call.url, Some(form));
        } else {
            self.over = !self.after_writes();
        }
        let left = self.media.as_ref().map_or(0, |pass| pass.left);
        self.total = self.done.saturating_add(left);
        Ok(self.step())
    }

    /// Takes the answers of a media write and asks for the next one. A
    /// signed-out window or a network failure ends the pass; any other
    /// refusal leaves the write alone.
    async fn answer_media(
        &mut self,
        context: &SyncContext<'_>,
        answers: Vec<GeneanetAnswer>,
    ) -> Result<GeneanetStep, OxidGeneError> {
        for answer in answers {
            if self.conversation.take(answer.id).is_none() {
                continue;
            }
            let failure = match answer.status {
                None => Some(GeneanetSyncFailure::Http),
                Some(401) => Some(GeneanetSyncFailure::SignedOut),
                Some(_) => None,
            };
            if let Some(failure) = failure {
                self.over = true;
                return Ok(super::failed(failure));
            }
            let Some(pass) = self.media.as_mut() else {
                continue;
            };
            match pass.answered(context.db, &answer).await? {
                media::Taken::Written => {
                    self.written += 1;
                    self.did.media += 1;
                }
                media::Taken::Left => {
                    self.left += 1;
                    tracing::warn!(status = answer.status, "Geneanet refused a media write");
                }
            }
            self.done += 1;
        }
        self.next_media(context).await
    }

    /// Takes the answers of the last step and says what to send next.
    pub(super) async fn answer(
        &mut self,
        context: &SyncContext<'_>,
        answers: Vec<GeneanetAnswer>,
    ) -> Result<GeneanetStep, OxidGeneError> {
        if self.histories.is_some() {
            return match self.answer_histories(context.db, answers).await? {
                None => Ok(self.step()),
                Some(false) => self.next_media(context).await,
                Some(true) => {
                    self.over = true;
                    Ok(self.step())
                }
            };
        }
        if self.media.is_some() {
            return self.answer_media(context, answers).await;
        }
        let step = Box::pin(self.answer_records(context.db, answers)).await?;
        self.or_media(context, step).await
    }

    fn step(&mut self) -> GeneanetStep {
        let phase = if self.finished() {
            GeneanetSyncPhase::Ready
        } else {
            GeneanetSyncPhase::Writing
        };
        self.conversation.step(phase, self.done, self.total)
    }

    /// Asks for the next record's first request, or ends the pass.
    fn next_job(&mut self) -> GeneanetStep {
        if let Some(mut job) = self.jobs.pop_front() {
            self.locate(&mut job);
            if job.change.creates() {
                match self.advance(job) {
                    Outcome::Asked(job) => self.current = Some(job),
                    _ => {
                        self.left += 1;
                        self.done += 1;
                        return self.next_job();
                    }
                }
                return self.step();
            }
            match (job.spouse, job.index, job.key.clone()) {
                (Some(_), Some(_), _) => {
                    let call = self.read_call(&job);
                    self.conversation.saisie(Ask::Read, &call);
                }
                (_, _, Some(key)) => {
                    let call = self.call.resolve_key(&key);
                    self.conversation.saisie(Ask::Resolve, &call);
                }
                // Neither its index nor a key to find it by: the next
                // sync reads it.
                _ => {
                    self.left += 1;
                    self.done += 1;
                    return self.next_job();
                }
            }
            self.current = Some(job);
        }
        self.step()
    }

    /// Gives a job the indexes learned since it was listed, which spares the
    /// graph that would find them.
    fn locate(&self, job: &mut Job) {
        let Some(key) = job.key.as_ref().filter(|_| !job.change.creates()) else {
            return;
        };
        let index = self.indexes.get(key).copied();
        job.spouse = job.spouse.or(index);
        if matches!(job.change, Change::Person(_) | Change::DeletePerson) {
            job.index = job.index.or(index);
        } else if let (None, Some(other)) = (job.index, &job.other) {
            let couple = (key.clone(), other.clone());
            let family = self
                .couples
                .get(&couple)
                .or_else(|| self.couples.get(&(couple.1, couple.0)));
            job.index = family.copied();
        }
        job.base.remote_index = job.index.map(i64::from).or(job.base.remote_index);
    }

    /// Keeps the indexes a graph shows of the person `asked` for and of
    /// their relatives: the records written after, in this pass or another,
    /// are read without a graph of their own.
    async fn learn(
        &mut self,
        db: &DatabaseConnection,
        asked: Option<&RemoteKey>,
        located: &[request::Located],
    ) -> Result<(), OxidGeneError> {
        let mut learned: HashMap<String, i64> = HashMap::new();
        for node in located {
            let Some(key) = &node.key else { continue };
            if self.indexes.insert(key.clone(), node.index).is_none() {
                learned.insert(key.to_string(), i64::from(node.index));
            }
            if let (Some(asked), Some(family)) = (asked, node.family_index)
                && let Ok(family) = i32::try_from(family)
            {
                self.couples.insert((asked.clone(), key.clone()), family);
            }
        }
        if learned.is_empty() {
            return Ok(());
        }
        for identity in self.identities.values_mut() {
            let index = identity.remote_key.as_ref().and_then(|k| learned.get(k));
            if let (None, Some(index)) = (identity.remote_index, index) {
                identity.remote_index = Some(*index);
                GeneanetRepo::update_identity(db, identity).await?;
            }
        }
        Ok(())
    }

    fn read_call(&self, job: &Job) -> Call {
        let (spouse, index) = (job.spouse.unwrap_or(-1), job.index.unwrap_or(-1));
        match job.change {
            Change::Person(_) | Change::DeletePerson | Change::AddChild(_) => {
                self.call.read_person(index)
            }
            Change::Family(_) | Change::DeleteFamily | Change::Create(_) => {
                self.call.read_family(spouse, index)
            }
        }
    }

    /// The graph of the person a missing index is found by: their index,
    /// and for a family the index its other spouse's node names. A record
    /// Geneanet does not find so waits for the next sync.
    async fn resolved(
        &mut self,
        db: &DatabaseConnection,
        mut job: Job,
        answer: &GeneanetAnswer,
    ) -> Result<Outcome, OxidGeneError> {
        let graph = match decoded::<oxidgene_geneanet::sync::proto::read::GraphTree>(answer) {
            Ok(graph) => graph,
            Err(failure) => return Ok(Outcome::Failed(failure)),
        };
        let located = request::indexes(&graph);
        self.learn(db, job.key.as_ref(), &located).await?;
        let index_of = |key: &RemoteKey| located.iter().find(|node| node.key.as_ref() == Some(key));
        let Some(asked) = job.key.as_ref().and_then(index_of) else {
            self.left += 1;
            return Ok(Outcome::Done);
        };
        job.spouse = Some(asked.index);
        match job.change {
            Change::Person(_) | Change::DeletePerson => job.index = Some(asked.index),
            Change::Create(_) | Change::AddChild(_) => return Ok(Outcome::Done),
            Change::Family(_) | Change::DeleteFamily => {
                job.index = job.index.or_else(|| {
                    job.other
                        .as_ref()
                        .and_then(index_of)
                        .and_then(|other| other.family_index)
                        .and_then(|family| i32::try_from(family).ok())
                });
            }
        }
        if job.index.is_none() {
            self.left += 1;
            return Ok(Outcome::Done);
        }
        job.base.remote_index = job.index.map(i64::from);
        let call = self.read_call(&job);
        self.conversation.saisie(Ask::Read, &call);
        Ok(Outcome::Asked(job))
    }

    async fn answer_records(
        &mut self,
        db: &DatabaseConnection,
        answers: Vec<GeneanetAnswer>,
    ) -> Result<GeneanetStep, OxidGeneError> {
        for answer in answers {
            let Some(ask) = self.conversation.take(answer.id) else {
                continue;
            };
            let Some(mut job) = self.current.take() else {
                continue;
            };
            if let Some(failure) = answer_failure(&answer) {
                // A base another write holds: the write is sent again once
                // (§6.4).
                if failure == GeneanetSyncFailure::Locked
                    && matches!(ask, Ask::Write)
                    && !job.retried
                    && let Some(call) = job.sent.clone()
                {
                    job.retried = true;
                    self.conversation.saisie(Ask::Write, &call);
                    self.current = Some(job);
                    continue;
                }
                tracing::warn!(
                    request = ask.label(),
                    status = answer.status,
                    window_error = answer.error.is_some(),
                    "a request of a Geneanet write failed"
                );
                return Ok(super::failed(failure));
            }
            match self.outcome(db, ask, job, &answer).await? {
                Outcome::Asked(job) => self.current = Some(job),
                Outcome::Kept(job, why) => {
                    self.left += 1;
                    self.keep(db, job, why).await?;
                    self.done += 1;
                    return Ok(self.next_job());
                }
                Outcome::Done => {
                    self.done += 1;
                    return Ok(self.next_job());
                }
                Outcome::Failed(failure) => return Ok(super::failed(failure)),
            }
        }
        Ok(self.step())
    }

    /// What an answer leaves of the record under way.
    async fn outcome(
        &mut self,
        db: &DatabaseConnection,
        ask: Ask,
        job: Job,
        answer: &GeneanetAnswer,
    ) -> Result<Outcome, OxidGeneError> {
        if job.change.creates() {
            return Box::pin(self.creation_answer(db, ask, job, answer)).await;
        }
        match ask {
            Ask::Resolve => self.resolved(db, job, answer).await,
            Ask::Read => Ok(self.read(job, answer)),
            Ask::Write => self.written(db, job, answer).await,
            Ask::Reread | Ask::Parents | Ask::Media | Ask::Page(_) => {
                self.reread(db, job, answer).await
            }
        }
    }

    /// The agreed record of a write, the persons this pass created named by
    /// the keys Geneanet gave them rather than by `@<person>`.
    fn settle(&self, change: &mut Change) {
        if self.created.is_empty() {
            return;
        }
        fn renamed<T: canonical::Canonical>(record: &T, created: &[(GwRef, GwRef)]) -> T {
            let mut json = canonical::to_json(record);
            for (before, after) in created {
                json = json.replace(&format!("\"{}\"", before.0), &format!("\"{}\"", after.0));
            }
            canonical::from_json(&json, canonical::FORMAT_VERSION)
                .unwrap_or_else(|_| record.clone())
        }
        match change {
            Change::Person(person) => **person = renamed(&**person, &self.created),
            Change::Family(family) => *family = renamed(family, &self.created),
            _ => {}
        }
    }

    /// A record left waiting with why: on its base for a record Geneanet
    /// holds, on its identity for one to create there.
    async fn keep(
        &mut self,
        db: &DatabaseConnection,
        job: Job,
        why: String,
    ) -> Result<(), OxidGeneError> {
        let identity = match &job.change {
            Change::Create(creation) => self.families.get_mut(&creation.family),
            Change::AddChild(new) => self.identities.get_mut(&new.child.person),
            _ => {
                let row = GeneanetBase {
                    waiting: true,
                    chosen: true,
                    refusal: Some(why),
                    ..job.base
                };
                return GeneanetRepo::save_base(db, self.tree_id, &[row]).await;
            }
        };
        if let Some(identity) = identity {
            identity.refusal = Some(why);
            GeneanetRepo::update_identity(db, identity).await?;
        }
        Ok(())
    }

    /// The record read before its write: unchanged since its base, it is
    /// written; changed, it waits for the next sync.
    fn read(&mut self, mut job: Job, answer: &GeneanetAnswer) -> Outcome {
        self.settle(&mut job.change);
        let call = match &job.change {
            Change::Create(_) | Change::AddChild(_) => return Outcome::Done,
            Change::Person(_) | Change::DeletePerson => {
                let read = match decoded::<write::Person>(answer) {
                    Ok(read) => read,
                    Err(failure) => return Outcome::Failed(failure),
                };
                if job
                    .base
                    .digest
                    .as_deref()
                    .is_some_and(|digest| digest != read.digest)
                {
                    self.left += 1;
                    return Outcome::Done;
                }
                match &job.change {
                    Change::Person(agreed) => {
                        match outbound::person(&read, agreed, &self.known, &sanitize_note_html) {
                            Ok(person) => self.call.write_person(&person),
                            Err(_) => {
                                return Outcome::Kept(job, reason::NOT_ON_GENEANET.to_owned());
                            }
                        }
                    }
                    _ if !read.families.is_empty() => {
                        return Outcome::Kept(job, reason::FAMILIES_REMAIN.to_owned());
                    }
                    _ => self.call.delete_person(job.index.unwrap_or(-1)),
                }
            }
            Change::Family(_) | Change::DeleteFamily => {
                let read = match decoded::<write::EditFamily>(answer) {
                    Ok(read) => read.family,
                    Err(failure) => return Outcome::Failed(failure),
                };
                let current = remote_family(&read);
                let base =
                    canonical::from_json::<GwFamily>(&job.base.record, job.base.format_version)
                        .ok();
                if base.as_ref() != Some(&current) {
                    self.left += 1;
                    return Outcome::Done;
                }
                match &job.change {
                    Change::Family(agreed) => {
                        if current.father != agreed.father || current.mother != agreed.mother {
                            return Outcome::Kept(job, reason::SPOUSES_CHANGED.to_owned());
                        }
                        match outbound::family(&read, agreed, &self.known, &sanitize_note_html) {
                            Ok(family) => self.call.write_family(job.spouse.unwrap_or(-1), family),
                            Err(_) => {
                                return Outcome::Kept(job, reason::NOT_ON_GENEANET.to_owned());
                            }
                        }
                    }
                    _ => self
                        .call
                        .delete_family(job.spouse.unwrap_or(-1), job.index.unwrap_or(-1)),
                }
            }
        };
        self.conversation.saisie(Ask::Write, &call);
        job.sent = Some(call);
        Outcome::Asked(job)
    }

    /// Geneanet's answer to a write: refused, the record keeps waiting with
    /// Geneanet's reason; taken, a deleted record's base goes, and a
    /// written one is read once more.
    async fn written(
        &mut self,
        db: &DatabaseConnection,
        job: Job,
        answer: &GeneanetAnswer,
    ) -> Result<Outcome, OxidGeneError> {
        let status = match decoded::<write::ModificationStatus>(answer) {
            Ok(status) => status,
            Err(failure) => return Ok(Outcome::Failed(failure)),
        };
        if !status.is_base_updated {
            let why = if status.base_warnings.is_empty() {
                reason::REFUSED.to_owned()
            } else {
                status.base_warnings.join("\n")
            };
            return Ok(Outcome::Kept(job, why));
        }
        if matches!(job.change, Change::DeleteFamily | Change::DeletePerson) {
            GeneanetRepo::delete_base(db, self.tree_id, &[job.base.id]).await?;
            self.written += 1;
            return Ok(Outcome::Done);
        }
        let call = self.read_call(&job);
        self.conversation.saisie(Ask::Reread, &call);
        Ok(Outcome::Asked(job))
    }

    /// The record read after its write: its base takes Geneanet's state
    /// and `digest` as written, waiting still when they differ from
    /// OxidGene's: the difference is asked again at the next review.
    async fn reread(
        &mut self,
        db: &DatabaseConnection,
        mut job: Job,
        answer: &GeneanetAnswer,
    ) -> Result<Outcome, OxidGeneError> {
        self.settle(&mut job.change);
        let row = match &job.change {
            Change::Create(_) | Change::AddChild(_) => return Ok(Outcome::Done),
            Change::Person(agreed) => {
                let read = match decoded::<write::Person>(answer) {
                    Ok(read) => read,
                    Err(failure) => return Ok(Outcome::Failed(failure)),
                };
                let state = remote_person(&read);
                let key = remote::person_key(&read);
                if let Some(key) = &key {
                    self.did.own.person(key.clone());
                }
                let key = key.map(|key| key.to_string());
                self.rekey(db, job.base.entity_id, key.clone(), read.index)
                    .await?;
                GeneanetBase {
                    record: canonical::to_json(&state),
                    format_version: canonical::FORMAT_VERSION,
                    digest: Some(read.digest),
                    remote_key: key,
                    waiting: state != **agreed,
                    refusal: None,
                    remote_record: None,
                    chosen: false,
                    ..job.base
                }
            }
            Change::Family(agreed) => {
                let read = match decoded::<write::EditFamily>(answer) {
                    Ok(read) => read.family,
                    Err(failure) => return Ok(Outcome::Failed(failure)),
                };
                self.did.family(&read);
                let state = remote_family(&read);
                GeneanetBase {
                    record: canonical::to_json(&state),
                    format_version: canonical::FORMAT_VERSION,
                    waiting: state != *agreed,
                    refusal: None,
                    remote_record: None,
                    chosen: false,
                    ..job.base
                }
            }
            Change::DeleteFamily | Change::DeletePerson => return Ok(Outcome::Done),
        };
        if row.waiting {
            self.left += 1;
        } else {
            self.written += 1;
        }
        GeneanetRepo::save_base(db, self.tree_id, &[row]).await?;
        Ok(Outcome::Done)
    }

    /// A person written holds the key their write gave them, renamed or
    /// not, and the index the pass found them by.
    async fn rekey(
        &mut self,
        db: &DatabaseConnection,
        person: Uuid,
        key: Option<String>,
        index: i32,
    ) -> Result<(), OxidGeneError> {
        let Some(identity) = self.identities.get_mut(&person) else {
            return Ok(());
        };
        let index = Some(i64::from(index));
        if (key.is_none() || identity.remote_key == key)
            && identity.remote_index == index
            && !identity.chosen
        {
            return Ok(());
        }
        // Held there now: what waits is on its base.
        identity.chosen = false;
        if key.is_some() {
            identity.remote_key = key;
        }
        identity.remote_index = index;
        GeneanetRepo::update_identity(db, identity).await
    }
}

/// What an answer leaves of the record under way.
enum Outcome {
    /// Another request was asked about it.
    Asked(Job),
    /// Left waiting, with why.
    Kept(Job, String),
    /// Done with: written, or left for the next sync.
    Done,
    /// The pass ends.
    Failed(GeneanetSyncFailure),
}

/// The families Geneanet holds, with their index when known.
fn held_families(bases: &[GeneanetBase]) -> HashMap<Uuid, Option<i32>> {
    bases
        .iter()
        .filter(|base| base.kind == GeneanetBaseKind::Family)
        .map(|base| {
            let index = base.remote_index.and_then(|i| i32::try_from(i).ok());
            (base.entity_id, index)
        })
        .collect()
}

/// The identities of persons and of families, by local record; what no
/// creation can reach is saved waiting, saying why.
async fn by_record(
    db: &DatabaseConnection,
    identities: Vec<GeneanetIdentity>,
    unplaced: Vec<(GeneanetRecord, &'static str)>,
) -> Result<
    (
        HashMap<Uuid, GeneanetIdentity>,
        HashMap<Uuid, GeneanetIdentity>,
    ),
    OxidGeneError,
> {
    let mut persons = HashMap::new();
    let mut families = HashMap::new();
    for identity in identities {
        match identity.record {
            GeneanetRecord::Person(person) => {
                persons.insert(person, identity);
            }
            GeneanetRecord::Family(family) => {
                families.insert(family, identity);
            }
            _ => {}
        }
    }
    for (record, why) in unplaced {
        let identity = match record {
            GeneanetRecord::Person(person) => persons.get_mut(&person),
            GeneanetRecord::Family(family) => families.get_mut(&family),
            _ => None,
        };
        if let Some(identity) = identity
            && identity.refusal.as_deref() != Some(why)
        {
            identity.refusal = Some(why.to_owned());
            GeneanetRepo::update_identity(db, identity).await?;
        }
    }
    Ok((persons, families))
}

/// The job a waiting base makes, `None` for a record the pass cannot
/// name on Geneanet: a person without a key, a family without a spouse
/// Geneanet knows.
fn job_of(
    base: GeneanetBase,
    index: &Index<'_>,
    named: &impl Fn(Uuid) -> GwRef,
    index_of: &HashMap<String, i32>,
) -> Option<Job> {
    let entity = base.entity_id;
    let remote_index = base.remote_index.and_then(|i| i32::try_from(i).ok());
    let (change, spouse, key, other) = match base.kind {
        GeneanetBaseKind::Person => {
            let change = match index.local_person(entity, named) {
                Some(record) => Change::Person(Box::new(local::person(&record))),
                None if index.has_person(entity) => return None,
                None => Change::DeletePerson,
            };
            let key = base.remote_key.as_deref().and_then(RemoteKey::parse);
            if remote_index.is_none() && key.is_none() {
                return None;
            }
            (change, remote_index, key, None)
        }
        GeneanetBaseKind::Family => {
            let agreed =
                canonical::from_json::<GwFamily>(&base.record, base.format_version).ok()?;
            let spouses: Vec<RemoteKey> = [&agreed.father, &agreed.mother]
                .into_iter()
                .flatten()
                .filter_map(|spouse| RemoteKey::parse(&spouse.0))
                .collect();
            let first = spouses.first()?.clone();
            let other = spouses.get(1).cloned();
            let spouse = remote_index.and(index_of.get(&first.to_string()).copied());
            let change = match index.local_family(entity, named) {
                Some(record) => Change::Family(local::family(&record)),
                None => Change::DeleteFamily,
            };
            (change, spouse, Some(first), other)
        }
    };
    Some(Job {
        index: remote_index,
        base,
        change,
        spouse,
        key,
        other,
        sent: None,
        retried: false,
    })
}

fn known_links(
    jobs: &[Job],
    index: &Index<'_>,
    refs: &super::apply::Refs,
    identities: &[GeneanetIdentity],
    named: &impl Fn(Uuid) -> GwRef,
) -> Known {
    let mut wanted: HashSet<GwRef> = HashSet::new();
    for job in jobs {
        match &job.change {
            Change::Person(person) => {
                for event in &person.events {
                    wanted.extend(event.witnesses.iter().map(|w| w.person.clone()));
                }
                wanted.extend(person.related_parents.iter().map(|p| p.parent.clone()));
            }
            Change::Family(family) => {
                wanted.extend(family.children.iter().cloned());
                for event in &family.events {
                    wanted.extend(event.witnesses.iter().map(|w| w.person.clone()));
                }
            }
            Change::DeleteFamily
            | Change::DeletePerson
            | Change::Create(_)
            | Change::AddChild(_) => {}
        }
    }
    let index_of: HashMap<Uuid, i32> = identities
        .iter()
        .filter_map(|identity| match identity.record {
            GeneanetRecord::Person(person) => {
                Some((person, i32::try_from(identity.remote_index?).ok()?))
            }
            _ => None,
        })
        .collect();
    let mut known = Known::default();
    for reference in wanted {
        let Some(person) = refs.person(&reference) else {
            continue;
        };
        let (Some(&remote), Some(record)) =
            (index_of.get(&person), index.local_person(person, named))
        else {
            continue;
        };
        let projected = local::person(&record);
        known.0.insert(
            reference,
            write::PersonLink {
                create_link: write::CreateOrLink::Link as i32,
                index: remote,
                sex: projected.sex as i32,
                lastname: projected.surname,
                firstname: projected.first_name,
                occ: None,
                dates: None,
            },
        );
    }
    known
}

/// The waiting records of tree `tree_id` the last writes left unwritten,
/// with why, for the status: the records Geneanet holds by their base
/// (`geneanet_base.refusal`), the ones to create by their identity.
pub(super) async fn refusals(
    db: &DatabaseConnection,
    tree_id: Uuid,
) -> Result<Vec<GeneanetRefusal>, OxidGeneError> {
    let (refused, to_create) = GeneanetRepo::refused(db, tree_id).await?;
    if refused.is_empty() && to_create.is_empty() {
        return Ok(Vec::new());
    }
    let identities = GeneanetRepo::identities_in_tree(db, tree_id).await?;
    let tree = TreeRecords::load(db, tree_id).await?;
    let index = Index::new(&tree);
    let refs = refs_of(&identities);
    let labels = Labels {
        index: &index,
        refs: &refs,
    };
    let mut out: Vec<GeneanetRefusal> = refused
        .into_iter()
        .map(|base| {
            let label = labels.of_base(&base);
            refusal_of(base.entity_id, label, base.refusal.unwrap_or_default())
        })
        .collect();
    for identity in to_create {
        let (record, refusal) = (identity.record, identity.refusal.unwrap_or_default());
        if let GeneanetRecord::Media(media) = record {
            let medium = MediaRepo::get(db, media).await?;
            let label = medium.title.unwrap_or(medium.file_name);
            out.push(refusal_of(media, label, refusal));
        } else if let Some((entity, label)) = labels.of_record(record) {
            out.push(refusal_of(entity, label, refusal));
        }
    }
    Ok(out)
}

/// How a refusal names its record.
struct Labels<'a> {
    index: &'a Index<'a>,
    refs: &'a super::apply::Refs,
}

impl Labels<'_> {
    fn name(&self, reference: &GwRef) -> String {
        match self.refs.person(reference) {
            Some(person) if self.index.has_person(person) => self.index.label(person),
            _ => reference.0.replace('|', " ").trim().to_owned(),
        }
    }

    fn couple(&self, family: &GwFamily) -> String {
        let spouse =
            |r: &Option<GwRef>| r.as_ref().map_or_else(|| "?".to_owned(), |r| self.name(r));
        format!("{} & {}", spouse(&family.father), spouse(&family.mother))
    }

    /// A record Geneanet holds, by its base.
    fn of_base(&self, base: &GeneanetBase) -> String {
        match base.kind {
            GeneanetBaseKind::Person if self.index.has_person(base.entity_id) => {
                self.index.label(base.entity_id)
            }
            GeneanetBaseKind::Person => base
                .remote_key
                .as_deref()
                .unwrap_or_default()
                .replace('|', " ")
                .trim()
                .to_owned(),
            GeneanetBaseKind::Family => {
                canonical::from_json::<GwFamily>(&base.record, base.format_version)
                    .map(|family| self.couple(&family))
                    .unwrap_or_default()
            }
        }
    }

    /// A record OxidGene created, by its local state.
    fn of_record(&self, record: GeneanetRecord) -> Option<(Uuid, String)> {
        let named = |person: Uuid| self.refs.of(person);
        match record {
            GeneanetRecord::Person(person) if self.index.has_person(person) => {
                Some((person, self.index.label(person)))
            }
            GeneanetRecord::Family(family) => {
                let local = self.index.local_family(family, &named)?;
                Some((family, self.couple(&local::family(&local))))
            }
            _ => None,
        }
    }
}

fn refusal_of(entity: Uuid, label: String, refusal: String) -> GeneanetRefusal {
    let (reason, message) = match refusal.as_str() {
        reason::NOT_ON_GENEANET => (GeneanetRefusalReason::NotOnGeneanet, None),
        reason::SPOUSES_CHANGED => (GeneanetRefusalReason::SpousesChanged, None),
        reason::FAMILIES_REMAIN => (GeneanetRefusalReason::FamiliesRemain, None),
        reason::ONE_SPOUSE => (GeneanetRefusalReason::OneSpouse, None),
        reason::REFUSED => (GeneanetRefusalReason::Geneanet, None),
        _ => (GeneanetRefusalReason::Geneanet, Some(refusal)),
    };
    GeneanetRefusal {
        entity_id: entity.into(),
        label,
        reason,
        message,
    }
}
