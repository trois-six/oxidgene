//! The histories a pass of writes reads, so that the next sync does not read
//! back what the pass itself wrote (docs/geneanet-sync.md §6.2.2): the edit
//! history once the pass is done, and the media history before the first
//! media write and after the last.

use std::collections::HashMap;

use oxidgene_contract::geneanet_sync::{GeneanetAnswer, GeneanetRequestKind};
use oxidgene_core::error::OxidGeneError;
use oxidgene_db::entities::sea_enums::GeneanetBaseKind;
use oxidgene_db::repo::{GeneanetBase, GeneanetLink, GeneanetRepo};
use oxidgene_db::sea_orm::DatabaseConnection;
use oxidgene_geneanet::key::RemoteKey;
use oxidgene_geneanet::script::HistoryFeed;
use oxidgene_geneanet::sync::canonical::{self, GwPerson};
use oxidgene_geneanet::sync::history::{self, EditEntry, MediaEntry, Scan, Scanned, Step};
use oxidgene_geneanet::sync::proto::write;
use oxidgene_geneanet::sync::remote;

use super::super::known::{self, Own, ReadUntil};
use super::super::records::remote_person;
use super::super::review::kept;
use super::super::sync::{BEFORE_ANY, cursor_of, history_page};
use super::{Ask, WriteSession};
use crate::service::geneanet_sync::answer_failure;

/// What a pass did, for the histories to be told apart from it.
#[derive(Default)]
pub(super) struct Done {
    pub(super) own: Own,
    /// The spouses read after their family's write, by key: the write may
    /// have given them another `digest`.
    spouses: HashMap<RemoteKey, (GwPerson, String)>,
    /// How many media writes Geneanet took.
    pub(super) media: usize,
    /// Whether the media history held nothing new before them.
    media_was_read: bool,
}

impl Done {
    /// A family written, `read` after.
    pub(super) fn family(&mut self, read: &write::Family) {
        let mut keys = Vec::new();
        for spouse in [&read.father, &read.mother] {
            if let Some(key) = remote::person_key(spouse) {
                let state = (remote_person(spouse), spouse.digest.clone());
                self.spouses.insert(key.clone(), state);
                keys.push(key);
            }
        }
        self.own.family(keys);
    }
}

/// The histories under reading.
pub(super) struct Histories {
    editing: Option<Scan<EditEntry>>,
    media: Option<Scan<MediaEntry>>,
    /// Whether the pass is done, or about to write media.
    last: bool,
}

impl WriteSession {
    /// Asks for the media history, before the first media write.
    pub(super) fn before_media(&mut self) {
        self.read_histories(false, true, false);
    }

    /// Asks, once nothing is left to write, for the histories that hold
    /// what the pass wrote; whether there are any.
    pub(super) fn after_writes(&mut self) -> bool {
        let edits = !self.did.own.is_empty();
        let media = self.did.media > 0 && self.did.media_was_read;
        if !edits && !media {
            return false;
        }
        self.read_histories(edits, media, true);
        true
    }

    fn read_histories(&mut self, edits: bool, media: bool, last: bool) {
        self.histories = Some(Histories {
            editing: edits
                .then(|| Scan::new(cursor_of(self.link.editing_cursor), history::PAGE_SIZE)),
            media: media.then(|| Scan::new(cursor_of(self.link.media_cursor), history::PAGE_SIZE)),
            last,
        });
        for (feed, read) in [(HistoryFeed::Editing, edits), (HistoryFeed::Media, media)] {
            if read {
                self.ask_page(feed, 0);
            }
        }
    }

    fn ask_page(&mut self, feed: HistoryFeed, offset: u32) {
        let url = feed.page_url(&self.call.name, history::PAGE_SIZE, offset);
        self.conversation
            .ask(Ask::Page(feed), GeneanetRequestKind::History, url, None);
    }

    /// Takes pages of the histories; `Some` once they are read, whether the
    /// pass is then done. What was written is written: a history that cannot
    /// be read only makes the next sync read the records again.
    pub(super) async fn answer_histories(
        &mut self,
        db: &DatabaseConnection,
        answers: Vec<GeneanetAnswer>,
    ) -> Result<Option<bool>, OxidGeneError> {
        let Some(mut read) = self.histories.take() else {
            return Ok(Some(true));
        };
        for answer in answers {
            let Some(Ask::Page(feed)) = self.conversation.take(answer.id) else {
                continue;
            };
            match feed_page(&mut read, feed, &answer) {
                Some(Step::Next { offset }) => self.ask_page(feed, offset),
                Some(Step::Done) => {}
                None => {
                    tracing::warn!(
                        feed = feed.path(),
                        "a pass of Geneanet writes did not read a history"
                    );
                    match feed {
                        HistoryFeed::Editing => read.editing = None,
                        HistoryFeed::Media => read.media = None,
                    }
                }
            }
        }
        if !self.conversation.idle() {
            self.histories = Some(read);
            return Ok(None);
        }
        if read.last {
            if let Some(editing) = read.editing {
                self.edits_known(db, &editing.finish().entries).await?;
            }
            if let Some(media) = read.media {
                self.media_known(db, media.finish()).await?;
            }
        } else {
            self.did.media_was_read = read
                .media
                .is_some_and(|media| media.finish().entries.is_empty());
        }
        Ok(Some(read.last))
    }

    /// Records the persons whose new entries are the pass's own writes.
    async fn edits_known(
        &self,
        db: &DatabaseConnection,
        entries: &[EditEntry],
    ) -> Result<(), OxidGeneError> {
        let identities = GeneanetRepo::identities_in_tree(db, self.tree_id).await?;
        let before = known::read_until(&identities);
        let fresh: Vec<&EditEntry> = entries
            .iter()
            .filter(|entry| !known::is_known(&before, entry))
            .collect();
        let mut until = self.did.own.known(&fresh);
        self.spouses_known(db, &mut until).await?;
        tracing::info!(
            new_entries = fresh.len(),
            known_persons = until.len(),
            "a pass of Geneanet writes read back its own entries"
        );
        known::save(db, self.tree_id, &until).await
    }

    /// Gives the bases of the spouses of the families written the `digest`
    /// they then have. One whose state is no longer their base's changed on
    /// Geneanet: they are left for the next sync to read.
    async fn spouses_known(
        &self,
        db: &DatabaseConnection,
        until: &mut ReadUntil,
    ) -> Result<(), OxidGeneError> {
        if self.did.spouses.is_empty() {
            return Ok(());
        }
        let bases: HashMap<String, GeneanetBase> = GeneanetRepo::base_of_tree(db, self.tree_id)
            .await?
            .into_iter()
            .filter(|base| base.kind == GeneanetBaseKind::Person)
            .filter_map(|base| Some((base.remote_key.clone()?, base)))
            .collect();
        let mut moved = Vec::new();
        for (key, (state, digest)) in &self.did.spouses {
            let base = bases.get(&key.to_string()).filter(|base| {
                canonical::from_json::<GwPerson>(&base.record, base.format_version)
                    .is_ok_and(|record| record == *state)
            });
            match base {
                Some(base) if base.digest.as_ref() == Some(digest) => {}
                Some(base) => moved.push(GeneanetBase {
                    digest: Some(digest.clone()),
                    ..base.clone()
                }),
                None => {
                    until.remove(key);
                }
            }
        }
        GeneanetRepo::save_base(db, self.tree_id, &moved).await
    }

    /// Moves the media history's cursor past the pass's own entries: it held
    /// nothing new before the pass, and holds no more now than what the pass
    /// wrote.
    async fn media_known(
        &self,
        db: &DatabaseConnection,
        read: Scanned<MediaEntry>,
    ) -> Result<(), OxidGeneError> {
        if read.entries.len() > self.did.media {
            return Ok(());
        }
        let Some(cursor) = read.cursor.filter(|cursor| *cursor != BEFORE_ANY) else {
            return Ok(());
        };
        // The link as it is now: its settings may have changed meanwhile.
        let Some(link) = GeneanetRepo::link(db, self.tree_id).await? else {
            return Ok(());
        };
        GeneanetRepo::save_link(
            db,
            &GeneanetLink {
                media_cursor: kept(Some(cursor)),
                ..link
            },
        )
        .await
    }
}

/// Feeds a page to its walk; `None` when it cannot be read.
fn feed_page(read: &mut Histories, feed: HistoryFeed, answer: &GeneanetAnswer) -> Option<Step> {
    if answer_failure(answer).is_some() {
        return None;
    }
    let json = answer.data.as_deref().unwrap_or("");
    match feed {
        HistoryFeed::Editing => Some(read.editing.as_mut()?.feed(history_page(feed, json).ok()?)),
        HistoryFeed::Media => Some(read.media.as_mut()?.feed(history_page(feed, json).ok()?)),
    }
}
