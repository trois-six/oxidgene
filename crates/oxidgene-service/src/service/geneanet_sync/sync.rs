//! A sync's reading of Geneanet (docs/geneanet-sync.md §6.2): both
//! histories back to their cursors, the index of each person the new
//! entries name for the first time, each person and family they name, and
//! the media collection when the media history moved, then the new media.
//! The review is built once everything is read ([`super::review`]).

use std::collections::{BTreeMap, HashMap, HashSet};

use oxidgene_contract::geneanet_sync::{
    GeneanetAnswer, GeneanetApply, GeneanetReceipt, GeneanetRequestKind, GeneanetStep,
    GeneanetSyncFailure, GeneanetSyncPhase,
};
use oxidgene_core::access::ViewerContext;
use oxidgene_core::error::OxidGeneError;
use oxidgene_db::repo::{
    GeneanetIdentity, GeneanetLink, GeneanetRecord, GeneanetRepo, HistoryCursor,
};
use oxidgene_db::sea_orm::DatabaseConnection;
use oxidgene_geneanet::key::RemoteKey;
use oxidgene_geneanet::script::HistoryFeed;
use oxidgene_geneanet::sync::history::{
    self, Cursor, Dated, EditChanges, EditEntry, MediaEntry, Page, Scan, Step,
};
use oxidgene_geneanet::sync::proto::{read, write};
use oxidgene_geneanet::sync::request;
use uuid::Uuid;

use super::known;
use super::media::{MediaRead, MediaSession};
use super::review::Review;
use super::{Conversation, LANGUAGE, SyncContext, answer_bytes, answer_failure, failed};

/// The cursor of a history the link found empty: before any entry.
pub(super) const BEFORE_ANY: Cursor = Cursor {
    at: chrono::NaiveDateTime::MIN,
    count: 0,
};

/// Where a history's walk stops. One the link found empty has no cursor:
/// every entry since is new, which a cursor before any date says.
pub(super) fn cursor_of(stored: Option<HistoryCursor>) -> Option<Cursor> {
    Some(stored.map_or(BEFORE_ANY, |c| Cursor {
        at: c.at,
        count: u32::try_from(c.count).unwrap_or(0),
    }))
}

/// What one request of a sync asked.
enum Ask {
    Page(HistoryFeed),
    Resolve(RemoteKey),
    Person(RemoteKey),
    Family(i32),
    Collection,
    Fetch(String),
}

impl Ask {
    /// What the request reads, for a log.
    const fn label(&self) -> &'static str {
        match self {
            Self::Page(HistoryFeed::Editing) => "edit history",
            Self::Page(HistoryFeed::Media) => "media history",
            Self::Resolve(_) => "graph by key",
            Self::Person(_) => "person",
            Self::Family(_) => "family",
            Self::Collection => "media collection",
            Self::Fetch(_) => "medium",
        }
    }
}

/// What the Geneanet side of a sync read.
#[derive(Default)]
pub(super) struct Read {
    /// The new entries of the edit history, newest first.
    pub edits: Vec<EditEntry>,
    /// The positions of those already known: their persons were read, or
    /// written, since (§6.2.2).
    pub known_edits: HashSet<usize>,
    /// The new entries of the media history, newest first.
    pub media_entries: Vec<MediaEntry>,
    /// The cursors to store once applied.
    pub editing_cursor: Option<Cursor>,
    pub media_cursor: Option<Cursor>,
    /// The records the new edit entries name.
    pub changes: EditChanges,
    /// Each person's index in the base, known or learned.
    pub indexes: HashMap<RemoteKey, i32>,
    /// The persons read, by key.
    pub persons: HashMap<RemoteKey, write::Person>,
    /// The families read, by index.
    pub families: BTreeMap<i32, write::Family>,
    /// The media read.
    pub media: Option<MediaRead>,
    /// The persons the edit history names that Geneanet did not find by
    /// their key: not read, and kept for the next sync (§6.2).
    pub not_found: Vec<RemoteKey>,
}

/// A sync under way.
pub(super) struct SyncSession {
    pub(super) link: GeneanetLink,
    call: request::Base,
    editing: Scan<EditEntry>,
    media_scan: Scan<MediaEntry>,
    conversation: Conversation<Ask>,
    phase: GeneanetSyncPhase,
    done: u32,
    total: u32,
    /// Whether the families of the records phase were asked for.
    families_asked: bool,
    pub(super) read: Read,
    media: Option<MediaSession>,
    /// The review, once everything is read.
    pub(super) review: Option<Review>,
}

impl SyncSession {
    pub(super) async fn start(
        db: &DatabaseConnection,
        link: GeneanetLink,
    ) -> Result<(Self, GeneanetStep), OxidGeneError> {
        let identities = GeneanetRepo::identities_in_tree(db, link.tree_id).await?;
        let mut session = Self {
            call: request::Base {
                name: link.base.clone(),
                lang: LANGUAGE.to_owned(),
                sosa_reference: None,
            },
            editing: Scan::new(cursor_of(link.editing_cursor), history::PAGE_SIZE),
            media_scan: Scan::new(cursor_of(link.media_cursor), history::PAGE_SIZE),
            conversation: Conversation::default(),
            phase: GeneanetSyncPhase::Histories,
            done: 0,
            total: 0,
            families_asked: false,
            read: Read {
                indexes: known_indexes(&identities),
                ..Read::default()
            },
            media: None,
            review: None,
            link,
        };
        session.ask_page(HistoryFeed::Editing, 0);
        session.ask_page(HistoryFeed::Media, 0);
        let step = session.step();
        Ok((session, step))
    }

    fn ask_page(&mut self, feed: HistoryFeed, offset: u32) {
        let url = feed.page_url(&self.call.name, history::PAGE_SIZE, offset);
        self.conversation
            .ask(Ask::Page(feed), GeneanetRequestKind::History, url, None);
    }

    fn step(&mut self) -> GeneanetStep {
        self.conversation.step(self.phase, self.done, self.total)
    }

    pub(super) async fn answer(
        &mut self,
        context: &SyncContext<'_>,
        tree_id: Uuid,
        answers: Vec<GeneanetAnswer>,
    ) -> Result<GeneanetStep, OxidGeneError> {
        if self.review.is_some() {
            return Ok(self.conversation.step(GeneanetSyncPhase::Ready, 0, 0));
        }
        for answer in answers {
            let Some(ask) = self.conversation.take(answer.id) else {
                continue;
            };
            // A medium that cannot be fetched is skipped, as the import
            // skips it; any other failure ends the sync.
            if let Ask::Fetch(url) = &ask {
                if let Some(media) = self.media.as_mut() {
                    media.fetched(context.work_dir, url, &answer);
                }
                self.done += 1;
                continue;
            }
            if let Err(failure) = self.take_answer(ask, &answer) {
                return Ok(failed(failure));
            }
        }
        if !self.conversation.idle() {
            return Ok(self.step());
        }
        self.next_phase(context, tree_id).await
    }

    /// Reads one answer, a failure logged by the request it answers.
    fn take_answer(
        &mut self,
        ask: Ask,
        answer: &GeneanetAnswer,
    ) -> Result<(), GeneanetSyncFailure> {
        let request = ask.label();
        if let Some(failure) = answer_failure(answer) {
            tracing::warn!(
                request,
                status = answer.status,
                window_error = answer.error.is_some(),
                "a request of a Geneanet sync failed"
            );
            return Err(failure);
        }
        self.take(ask, answer).inspect_err(|_| {
            tracing::warn!(
                request,
                bytes = answer.data.as_deref().map_or(0, str::len),
                "Geneanet's answer to a request of a sync was not understood"
            );
        })
    }

    /// Reads one answer.
    fn take(&mut self, ask: Ask, answer: &GeneanetAnswer) -> Result<(), GeneanetSyncFailure> {
        match ask {
            Ask::Page(feed) => self.take_page(feed, answer),
            Ask::Resolve(key) => self.take_graph(key, answer),
            Ask::Person(key) => {
                let person = decoded::<write::Person>(answer)?;
                self.read.indexes.insert(key.clone(), person.index);
                self.read.persons.insert(key, person);
                self.done += 1;
                Ok(())
            }
            Ask::Family(index) => {
                let family = decoded::<write::EditFamily>(answer)?.family;
                for spouse in [&family.father, &family.mother] {
                    if let Some(key) = oxidgene_geneanet::sync::remote::person_key(spouse) {
                        self.read.indexes.entry(key).or_insert(spouse.index);
                    }
                }
                self.read.families.insert(index, family);
                self.done += 1;
                Ok(())
            }
            Ask::Collection => {
                let json = answer.data.as_deref().unwrap_or("");
                let manifest =
                    oxidgene_geneanet::manifest_from_collection(json).map_err(|error| {
                        tracing::warn!(
                            error = error_kind(&error),
                            "the media collection of a sync was not read"
                        );
                        GeneanetSyncFailure::Refused
                    })?;
                self.media = Some(MediaSession::new(manifest));
                Ok(())
            }
            Ask::Fetch(_) => Ok(()),
        }
    }

    /// A page of a history, fed to its walk.
    fn take_page(
        &mut self,
        feed: HistoryFeed,
        answer: &GeneanetAnswer,
    ) -> Result<(), GeneanetSyncFailure> {
        let json = answer.data.as_deref().unwrap_or("");
        let next = match feed {
            HistoryFeed::Editing => {
                let page = history_page::<EditEntry>(feed, json)?;
                self.editing.feed(page)
            }
            HistoryFeed::Media => {
                let page = history_page::<MediaEntry>(feed, json)?;
                self.media_scan.feed(page)
            }
        };
        if let Step::Next { offset } = next {
            self.ask_page(feed, offset);
        }
        Ok(())
    }

    /// A graph read to find `key`: the index of the person asked for, and
    /// of every relative it shows.
    fn take_graph(
        &mut self,
        key: RemoteKey,
        answer: &GeneanetAnswer,
    ) -> Result<(), GeneanetSyncFailure> {
        // A graph not understood leaves its person unread, listed for the
        // next sync, rather than ending the sync for all the others.
        let Ok(graph) = decoded::<read::GraphTree>(answer) else {
            self.read.not_found.push(key);
            self.done += 1;
            return Ok(());
        };
        let located = request::indexes(&graph);
        let asked = located
            .iter()
            .find(|node| node.key.as_ref() == Some(&key))
            .or(located.first());
        match asked {
            Some(node) => {
                self.read.indexes.insert(key, node.index);
            }
            None => self.read.not_found.push(key),
        }
        for node in located {
            if let Some(found) = node.key {
                self.read.indexes.entry(found).or_insert(node.index);
            }
        }
        self.done += 1;
        Ok(())
    }

    /// Everything of a phase is read: asks for the next phase's requests,
    /// or builds the review.
    async fn next_phase(
        &mut self,
        context: &SyncContext<'_>,
        tree_id: Uuid,
    ) -> Result<GeneanetStep, OxidGeneError> {
        loop {
            match self.phase {
                GeneanetSyncPhase::Histories => self.histories_read(context.db, tree_id).await?,
                GeneanetSyncPhase::Keys => self.keys_read(),
                GeneanetSyncPhase::Records if !self.families_asked => self.persons_read(),
                GeneanetSyncPhase::Records => self.records_read(),
                GeneanetSyncPhase::Media => self.media_read(context.db, tree_id).await?,
                GeneanetSyncPhase::Fetching => {
                    self.phase = GeneanetSyncPhase::Ready;
                    self.read.media = self.media.take().map(MediaSession::finish);
                    let review = Review::build(context.db, &self.link, &self.read).await?;
                    // What the review need not ask is known from now on,
                    // whatever becomes of the review.
                    known::save(context.db, tree_id, &review.known(&self.read)).await?;
                    self.review = Some(review);
                }
                // A sync never writes: its pass of writes is a session of
                // its own.
                GeneanetSyncPhase::Ready | GeneanetSyncPhase::Writing => return Ok(self.step()),
            }
            if !self.conversation.idle() {
                return Ok(self.step());
            }
        }
    }

    /// The histories are read: the records their new entries name, and the
    /// keys to find first.
    async fn histories_read(
        &mut self,
        db: &DatabaseConnection,
        tree_id: Uuid,
    ) -> Result<(), OxidGeneError> {
        let editing = std::mem::replace(&mut self.editing, Scan::new(None, 1)).finish();
        let media = std::mem::replace(&mut self.media_scan, Scan::new(None, 1)).finish();
        let identities = GeneanetRepo::identities_in_tree(db, tree_id).await?;
        let held: HashSet<RemoteKey> = identities
            .iter()
            .filter(|identity| matches!(identity.record, GeneanetRecord::Person(_)))
            .filter_map(|identity| identity.remote_key.as_deref().and_then(RemoteKey::parse))
            .collect();
        let until = known::read_until(&identities);
        let (seen, new): (Vec<_>, Vec<_>) = editing
            .entries
            .iter()
            .enumerate()
            .partition(|(_, entry)| known::is_known(&until, entry));
        let new: Vec<EditEntry> = new.into_iter().map(|(_, entry)| entry.clone()).collect();
        tracing::info!(
            edit_entries = editing.entries.len(),
            known_entries = seen.len(),
            media_entries = media.entries.len(),
            editing_cursor = ?self.link.editing_cursor.map(|c| c.at),
            media_cursor = ?self.link.media_cursor.map(|c| c.at),
            "a Geneanet sync read its histories"
        );
        self.read.changes = history::group_edits(&new, |key| held.contains(key));
        self.read.known_edits = seen.into_iter().map(|(at, _)| at).collect();
        self.read.edits = editing.entries;
        self.read.editing_cursor = editing.cursor.filter(|c| *c != BEFORE_ANY);
        self.read.media_entries = media.entries;
        self.read.media_cursor = media.cursor.filter(|c| *c != BEFORE_ANY);
        self.phase = GeneanetSyncPhase::Keys;
        let unknown: Vec<RemoteKey> = self
            .keys_to_read()
            .into_iter()
            .filter(|key| !self.read.indexes.contains_key(key))
            .collect();
        self.done = 0;
        self.total = u32::try_from(unknown.len()).unwrap_or(u32::MAX);
        for key in unknown {
            let call = self.call.resolve_key(&key);
            self.conversation.saisie(Ask::Resolve(key), &call);
        }
        Ok(())
    }

    /// The keys are found: the persons to read.
    fn keys_read(&mut self) {
        self.phase = GeneanetSyncPhase::Records;
        let keys: Vec<(RemoteKey, i32)> = self
            .keys_to_read()
            .into_iter()
            .filter_map(|key| {
                let index = *self.read.indexes.get(&key)?;
                Some((key, index))
            })
            .collect();
        self.done = 0;
        self.total = u32::try_from(keys.len()).unwrap_or(u32::MAX);
        for (key, index) in keys {
            let call = self.call.read_person(index);
            self.conversation.saisie(Ask::Person(key), &call);
        }
    }

    /// The persons are read: the families of those a family change is
    /// listed under, each read once, through that person.
    fn persons_read(&mut self) {
        self.families_asked = true;
        let mut asked: BTreeMap<i32, i32> = BTreeMap::new();
        for key in &self.read.changes.families {
            let Some(person) = self.read.persons.get(key) else {
                continue;
            };
            for family in &person.families {
                asked.entry(*family).or_insert(person.index);
            }
        }
        self.total = self
            .total
            .saturating_add(u32::try_from(asked.len()).unwrap_or(u32::MAX));
        for (family, person) in asked {
            let call = self.call.read_family(person, family);
            self.conversation.saisie(Ask::Family(family), &call);
        }
    }

    /// The records are read: the media collection, when the media history
    /// moved.
    fn records_read(&mut self) {
        self.phase = GeneanetSyncPhase::Media;
        if !self.read.media_entries.is_empty() {
            self.conversation.ask(
                Ask::Collection,
                GeneanetRequestKind::MediaCollection,
                String::new(),
                None,
            );
        }
    }

    /// The collection is read: the new media to fetch.
    async fn media_read(
        &mut self,
        db: &DatabaseConnection,
        tree_id: Uuid,
    ) -> Result<(), OxidGeneError> {
        self.phase = GeneanetSyncPhase::Fetching;
        let Some(media) = self.media.as_mut() else {
            return Ok(());
        };
        let urls = media.plan(db, tree_id, self.link.outside_tree).await?;
        self.done = 0;
        self.total = u32::try_from(urls.len()).unwrap_or(u32::MAX);
        for url in urls {
            self.conversation.ask(
                Ask::Fetch(url.clone()),
                GeneanetRequestKind::Fetch,
                url,
                None,
            );
        }
        Ok(())
    }

    /// The persons to read: those the new entries name, and those under
    /// whom a family changed.
    fn keys_to_read(&self) -> Vec<RemoteKey> {
        let mut keys = self.read.changes.persons.clone();
        for key in &self.read.changes.families {
            if !keys.contains(key) {
                keys.push(key.clone());
            }
        }
        keys
    }

    pub(super) async fn apply(
        &mut self,
        viewer: &ViewerContext,
        context: &SyncContext<'_>,
        tree_id: Uuid,
        choices: &GeneanetApply,
    ) -> Result<GeneanetReceipt, OxidGeneError> {
        let Some(review) = self.review.as_mut() else {
            return Err(OxidGeneError::Conflict(
                "the review is not ready yet".to_owned(),
            ));
        };
        review
            .apply(viewer, context, tree_id, &self.link, &self.read, choices)
            .await
    }
}

/// A saisie answer as the message its mode answers; a refused mode
/// otherwise (docs/geneanet-sync.md §12, V10).
pub(super) fn decoded<M: oxidgene_geneanet::sync::proto::Message + Default>(
    answer: &GeneanetAnswer,
) -> Result<M, GeneanetSyncFailure> {
    let message = std::any::type_name::<M>().rsplit("::").next().unwrap_or("");
    let Some(bytes) = answer_bytes(answer) else {
        tracing::warn!(message, "a saisie answer of a Geneanet sync is not base64");
        return Err(GeneanetSyncFailure::Refused);
    };
    // Geneanet may hand a binary answer back converted to text, every byte
    // over 127 written as UTF-8 (docs/geneanet-sync.md §3): undone, the
    // bytes are the message again.
    let undone = || {
        let restored = request::undo_text_conversion(&bytes)?;
        let decoded = request::decode::<M>(&restored).ok()?;
        tracing::info!(message, "a saisie answer converted to text was read back");
        Some(decoded)
    };
    request::decode::<M>(&bytes)
        .or_else(|error| undone().ok_or(error))
        .map_err(|error| {
            // The decoder's chain names the field and the wire problem, never
            // a value; the first byte says how the answer starts, as a field
            // of a message or as text.
            let first = bytes.first().copied().unwrap_or_default();
            tracing::warn!(
                message,
                bytes = bytes.len(),
                error = format!("{error:#}"),
                first_field = first >> 3,
                first_wire = first & 7,
                text_like = matches!(first, b'<' | b'{' | b'['),
                // Protobuf bytes with varints over 127 are seldom UTF-8 whole:
                // when they are, a text conversion went through them.
                whole_utf8 = std::str::from_utf8(&bytes).is_ok(),
                high_bytes = bytes.iter().filter(|b| **b >= 0x80).count(),
                outline = request::wire_outline(&bytes, 600),
                "a saisie answer of a Geneanet sync was not decoded"
            );
            GeneanetSyncFailure::Refused
        })
}

/// One page of a history, read from its JSON; what it held is logged by
/// count and edit dates only, a failure by its category and position.
pub(super) fn history_page<E>(feed: HistoryFeed, json: &str) -> Result<Page<E>, GeneanetSyncFailure>
where
    E: serde::de::DeserializeOwned + Dated,
{
    let page = serde_json::from_str::<Page<E>>(json).map_err(|error| {
        tracing::warn!(
            feed = feed.path(),
            bytes = json.len(),
            category = ?error.classify(),
            line = error.line(),
            column = error.column(),
            starts_as_json = json.trim_start().starts_with('{'),
            "a Geneanet history page was not understood"
        );
        GeneanetSyncFailure::Refused
    })?;
    tracing::info!(
        feed = feed.path(),
        elements = page.elements.len(),
        total = page.total_elements,
        newest = ?page.elements.first().map(Dated::at),
        oldest = ?page.elements.last().map(Dated::at),
        "a Geneanet history page was read"
    );
    Ok(page)
}

/// An error's type, the only part of it a log keeps.
fn error_kind<T>(_: &T) -> &'static str {
    std::any::type_name::<T>()
}

/// The indexes the identities hold, by key.
pub(super) fn known_indexes(identities: &[GeneanetIdentity]) -> HashMap<RemoteKey, i32> {
    identities
        .iter()
        .filter_map(|identity| {
            let GeneanetRecord::Person(_) = identity.record else {
                return None;
            };
            let key = RemoteKey::parse(identity.remote_key.as_deref()?)?;
            let index = i32::try_from(identity.remote_index?).ok()?;
            Some((key, index))
        })
        .collect()
}
