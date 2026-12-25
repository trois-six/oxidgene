//! What a linked tree holds of Geneanet's media, and what the review offers
//! to send there or delete there (docs/geneanet-sync.md §10.3).
//!
//! The identity of a medium or a link goes with its record. What Geneanet
//! holds is therefore also kept in `geneanet_held`, by its deposit and
//! reference alone: a row whose identity is gone is what the user deleted
//! in OxidGene.

use std::collections::{HashMap, HashSet};

use oxidgene_contract::geneanet_sync::{
    GeneanetApply, GeneanetEventLabel, GeneanetEventOf, GeneanetMediaRecord, GeneanetOrphanDeposit,
    GeneanetRecordKind,
};
use oxidgene_core::collections::sorted_unique;
use oxidgene_core::enums::DocumentCategory;
use oxidgene_core::error::OxidGeneError;
use oxidgene_core::types::{Event, Media, MediaLink, Vignette};
use oxidgene_db::repo::{
    EventRepo, FamilySpouseRepo, GeneanetHeld, GeneanetIdentity, GeneanetRecord, GeneanetRepo,
    MediaLinkRepo, MediaRepo, VignetteRepo,
};
use oxidgene_db::sea_orm::ConnectionTrait;
use oxidgene_geneanet::Manifest;
use uuid::Uuid;

use super::records::Index;

/// Records what the tree's identities say Geneanet holds, so that it
/// outlives them; with the media collection just read, `manifest`, forgets
/// what Geneanet no longer has.
pub(super) async fn reconcile(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    manifest: Option<&Manifest>,
) -> Result<(), OxidGeneError> {
    let identities = GeneanetRepo::identities_in_tree(db, tree_id).await?;
    let mut held = GeneanetRepo::held_in_tree(db, tree_id).await?;
    if let Some(manifest) = manifest {
        let (gone, kept): (Vec<_>, Vec<_>) = held
            .into_iter()
            .partition(|row| !on_geneanet(row, manifest));
        let ids: Vec<Uuid> = gone.iter().map(|row| row.id).collect();
        GeneanetRepo::delete_held(db, tree_id, &ids).await?;
        held = kept;
    }
    let mut rows: HashMap<(i64, Option<i64>), GeneanetHeld> = held
        .into_iter()
        .map(|row| ((row.deposit_id, row.reference.map(|(_, r)| r)), row))
        .collect();
    let mut changed = HashSet::new();
    for identity in &identities {
        let Some(deposit) = identity.deposit_id else {
            continue;
        };
        let reference = identity.view_id.zip(identity.reference_id);
        let slot = (deposit, reference.map(|(_, r)| r));
        let row = rows.entry(slot).or_insert_with(|| {
            changed.insert(slot);
            new_row(tree_id, deposit, reference, manifest)
        });
        let boxed = matches!(identity.record, GeneanetRecord::Vignette(_))
            && identity.reference_box.as_deref() != Some("");
        if boxed && !row.boxed {
            row.boxed = true;
            changed.insert(slot);
        }
        let title = manifest.and_then(|m| title_of(m, deposit));
        if reference.is_none() && title.is_some() && row.label != title {
            row.label = title;
            changed.insert(slot);
        }
    }
    let changed: Vec<GeneanetHeld> = changed
        .into_iter()
        .filter_map(|slot| rows.remove(&slot))
        .collect();
    GeneanetRepo::save_held(db, tree_id, &changed).await
}

fn title_of(manifest: &Manifest, deposit: i64) -> Option<String> {
    manifest
        .deposits
        .iter()
        .find(|d| d.id == deposit)
        .and_then(|d| d.title.clone())
}

fn on_geneanet(row: &GeneanetHeld, manifest: &Manifest) -> bool {
    let Some(deposit) = manifest.deposits.iter().find(|d| d.id == row.deposit_id) else {
        return false;
    };
    row.reference.is_none_or(|(_, reference)| {
        deposit
            .views
            .iter()
            .flat_map(|view| &view.references)
            .any(|r| r.id == Some(reference))
    })
}

fn new_row(
    tree_id: Uuid,
    deposit_id: i64,
    reference: Option<(i64, i64)>,
    manifest: Option<&Manifest>,
) -> GeneanetHeld {
    GeneanetHeld {
        id: Uuid::now_v7(),
        tree_id,
        deposit_id,
        reference,
        label: manifest
            .filter(|_| reference.is_none())
            .and_then(|m| title_of(m, deposit_id)),
        boxed: false,
        delete_confirmed: false,
    }
}

/// A tree's media beside what Geneanet holds of them.
#[derive(Default)]
pub(super) struct MediaState {
    pub identities: Vec<GeneanetIdentity>,
    pub held: Vec<GeneanetHeld>,
    /// The media rows read, by id: documents and pages.
    pub media: HashMap<Uuid, Media>,
    /// The pages of each document, in order.
    pub pages: HashMap<Uuid, Vec<Uuid>>,
    pub links: Vec<MediaLink>,
    pub vignettes: Vec<Vignette>,
    /// The events with a medium.
    pub events: HashMap<Uuid, Event>,
    /// Whose each of them is: its person, or the spouses of its family.
    pub event_persons: HashMap<Uuid, Vec<Uuid>>,
}

/// A person or family a medium is about, and those of its events the medium
/// is linked to.
pub(super) struct Concern {
    pub record: GeneanetRecord,
    pub events: Vec<Uuid>,
}

/// Whose each of `events` is.
async fn persons_of_events(
    db: &impl ConnectionTrait,
    events: &[Event],
) -> Result<HashMap<Uuid, Vec<Uuid>>, OxidGeneError> {
    let families: Vec<Uuid> = events.iter().filter_map(|event| event.family_id).collect();
    let mut spouses: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for spouse in FamilySpouseRepo::list_by_families(db, &sorted_unique(families)).await? {
        spouses
            .entry(spouse.family_id)
            .or_default()
            .push(spouse.person_id);
    }
    Ok(events
        .iter()
        .map(|event| {
            let persons = match (event.person_id, event.family_id) {
                (Some(person), _) => vec![person],
                (None, Some(family)) => spouses.get(&family).cloned().unwrap_or_default(),
                (None, None) => Vec::new(),
            };
            (event.id, persons)
        })
        .collect())
}

impl MediaState {
    pub(super) async fn load(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<Self, OxidGeneError> {
        let rows = MediaRepo::list_all(db, tree_id).await?;
        Self::of(db, tree_id, rows).await
    }

    /// The state of the documents of `media` alone, each with all its
    /// pages: what a write of theirs needs, whatever the tree holds.
    pub(super) async fn load_of(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        media: &[Uuid],
    ) -> Result<Self, OxidGeneError> {
        let named = MediaRepo::get_many(db, &sorted_unique(media.iter().copied())).await?;
        let documents = sorted_unique(named.iter().map(|m| m.parent_media_id.unwrap_or(m.id)));
        let mut rows = MediaRepo::get_many(db, &documents).await?;
        rows.extend(MediaRepo::list_pages_for(db, &documents).await?);
        Self::of(db, tree_id, rows).await
    }

    async fn of(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        rows: Vec<Media>,
    ) -> Result<Self, OxidGeneError> {
        let identities = GeneanetRepo::identities_in_tree(db, tree_id).await?;
        let held = GeneanetRepo::held_in_tree(db, tree_id).await?;
        let ids: Vec<Uuid> = rows.iter().map(|media| media.id).collect();
        let mut links = MediaLinkRepo::list_by_medias(db, &ids).await?;
        links.sort_by_key(|link| link.id);
        let vignettes = VignetteRepo::list_for_medias(db, &ids).await?;
        let events = sorted_unique(links.iter().filter_map(|link| link.event_id));
        let events = EventRepo::get_many_untagged(db, &events).await?;
        let event_persons = persons_of_events(db, &events).await?;
        let mut ordered: Vec<&Media> = rows.iter().collect();
        ordered.sort_by_key(|media| (media.page_index, media.id));
        let mut pages: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
        for page in ordered {
            if let Some(document) = page.parent_media_id {
                pages.entry(document).or_default().push(page.id);
            }
        }
        Ok(Self {
            identities,
            held,
            media: rows.into_iter().map(|media| (media.id, media)).collect(),
            pages,
            links,
            vignettes,
            events: events.into_iter().map(|event| (event.id, event)).collect(),
            event_persons,
        })
    }

    /// The key of each person Geneanet holds.
    pub(super) fn keys(&self) -> HashMap<Uuid, &str> {
        let mut keys = HashMap::new();
        for identity in &self.identities {
            if let (GeneanetRecord::Person(person), Some(key), false) = (
                identity.record,
                identity.remote_key.as_deref(),
                identity.local_only,
            ) {
                keys.entry(person).or_insert(key);
            }
        }
        keys
    }

    /// The deposits the tree still has a medium of.
    pub(super) fn deposits(&self) -> HashSet<i64> {
        self.identities
            .iter()
            .filter(|identity| matches!(identity.record, GeneanetRecord::Media(_)))
            .filter_map(|identity| identity.deposit_id)
            .collect()
    }

    /// The pages of `document` whose bytes OxidGene holds, itself when it
    /// has none; empty when one of them is held elsewhere.
    pub(super) fn files_of(&self, document: Uuid) -> Vec<&Media> {
        let own = [document];
        let ids = self.pages.get(&document).map_or(&own[..], Vec::as_slice);
        let files: Vec<&Media> = ids.iter().filter_map(|id| self.media.get(id)).collect();
        if files.iter().all(|page| page.storage_key.is_some()) {
            files
        } else {
            Vec::new()
        }
    }

    /// Whom a link ties its medium to: the person it names, else those of
    /// the event it names. Geneanet links a medium to persons only.
    pub(super) fn persons_of(&self, link: &MediaLink) -> Vec<Uuid> {
        match (link.person_id, link.event_id) {
            (Some(person), _) => vec![person],
            (None, Some(event)) => self.event_persons.get(&event).cloned().unwrap_or_default(),
            (None, None) => Vec::new(),
        }
    }

    /// The document of a medium: itself, unless it is a page.
    pub(super) fn document(&self, media: Uuid) -> Option<Uuid> {
        let row = self.media.get(&media)?;
        Some(row.parent_media_id.unwrap_or(row.id))
    }

    /// The person or family a link is about, by one of their events or not.
    fn concerned_by(&self, link: &MediaLink) -> Option<(GeneanetRecord, Option<Uuid>)> {
        if let Some(person) = link.person_id {
            return Some((GeneanetRecord::Person(person), None));
        }
        let event = self.events.get(&link.event_id?)?;
        let record = event
            .person_id
            .map(GeneanetRecord::Person)
            .or(event.family_id.map(GeneanetRecord::Family))?;
        Some((record, Some(event.id)))
    }

    /// The persons and families that Geneanet holds each document is about,
    /// a family held by one of its spouses.
    pub(super) fn concerned(&self) -> HashMap<Uuid, Vec<Concern>> {
        let keys = self.keys();
        let linked = self
            .links
            .iter()
            .filter(|link| self.persons_of(link).iter().any(|p| keys.contains_key(p)))
            .filter_map(|link| Some((link.media_id, self.concerned_by(link)?)));
        let boxed = self.vignettes.iter().filter_map(|vignette| {
            let person = vignette.person_id.filter(|p| keys.contains_key(p))?;
            Some((vignette.media_id, (GeneanetRecord::Person(person), None)))
        });
        let mut concerned: HashMap<Uuid, Vec<Concern>> = HashMap::new();
        for (media, concern) in linked.chain(boxed) {
            if let Some(document) = self.document(media) {
                add(concerned.entry(document).or_default(), concern);
            }
        }
        concerned
    }

    /// Whom the change of an identity is about: the record of its link or
    /// box, or all those of its page's document.
    pub(super) fn concerned_at(&self, record: GeneanetRecord) -> Vec<Concern> {
        let mut concerns = Vec::new();
        match record {
            GeneanetRecord::Media(page) => {
                let document = self.document(page);
                return document
                    .and_then(|document| self.concerned().remove(&document))
                    .unwrap_or_default();
            }
            GeneanetRecord::MediaLink(id) => {
                let link = self.links.iter().find(|link| link.id == id);
                if let Some(concern) = link.and_then(|link| self.concerned_by(link)) {
                    add(&mut concerns, concern);
                }
            }
            GeneanetRecord::Vignette(id) => {
                let vignette = self.vignettes.iter().find(|vignette| vignette.id == id);
                if let Some(person) = vignette.and_then(|vignette| vignette.person_id) {
                    add(&mut concerns, (GeneanetRecord::Person(person), None));
                }
            }
            GeneanetRecord::Person(_) | GeneanetRecord::Family(_) => {}
        }
        concerns
    }

    /// `concerns` as the review shows them, those `index` knows.
    pub(super) fn records(
        &self,
        index: &Index<'_>,
        concerns: &[Concern],
    ) -> Vec<GeneanetMediaRecord> {
        let events = |concern: &Concern| {
            let events = concern.events.iter().filter_map(|id| self.events.get(id));
            events.map(event_of).collect()
        };
        concerns
            .iter()
            .filter_map(|concern| match concern.record {
                GeneanetRecord::Person(person) if index.has_person(person) => {
                    Some(GeneanetMediaRecord {
                        record: format!("p:{person}"),
                        kind: GeneanetRecordKind::Person,
                        entity_id: person.into(),
                        label: index.label(person),
                        events: events(concern),
                    })
                }
                GeneanetRecord::Family(family) if index.is_family(family) => {
                    Some(GeneanetMediaRecord {
                        record: format!("f:{family}"),
                        kind: GeneanetRecordKind::Family,
                        entity_id: family.into(),
                        label: index.couple_label(family),
                        events: events(concern),
                    })
                }
                _ => None,
            })
            .collect()
    }

    /// The media without a deposit that are about someone Geneanet holds:
    /// how many pages each would send, and whether it is chosen already.
    pub(super) fn unsent(&self) -> Vec<Unsent> {
        let (mut sent, mut chosen) = (HashSet::new(), HashSet::new());
        for identity in &self.identities {
            if let GeneanetRecord::Media(media) = identity.record
                && let Some(document) = self.document(media)
            {
                if identity.deposit_id.is_some() {
                    sent.insert(document);
                } else if identity.chosen {
                    chosen.insert(document);
                }
            }
        }
        self.concerned()
            .into_iter()
            .filter(|(document, _)| !sent.contains(document))
            .filter_map(|(document, concerns)| {
                let pages = u32::try_from(self.files_of(document).len()).ok()?;
                (pages > 0).then(|| Unsent {
                    document,
                    concerns,
                    pages,
                    chosen: chosen.contains(&document),
                })
            })
            .collect()
    }

    /// What kind of document a medium is.
    pub(super) fn category(&self, media: Uuid) -> Option<DocumentCategory> {
        self.media.get(&media)?.document_category
    }

    /// A medium's title, else its file's name.
    pub(super) fn title(&self, media: Uuid) -> String {
        let Some(row) = self.media.get(&media) else {
            return String::new();
        };
        let title = row.title.as_deref().map(str::trim);
        title
            .filter(|title| !title.is_empty())
            .unwrap_or(&row.file_name)
            .to_owned()
    }

    /// The deposits whose medium was deleted in OxidGene, a confirmed
    /// deletion apart.
    pub(super) fn orphans(&self) -> Vec<GeneanetOrphanDeposit> {
        let deposits = self.deposits();
        self.held
            .iter()
            .filter(|row| {
                row.reference.is_none()
                    && !row.delete_confirmed
                    && !deposits.contains(&row.deposit_id)
            })
            .map(|row| GeneanetOrphanDeposit {
                id: orphan_id(row.deposit_id),
                title: row.label.clone(),
            })
            .collect()
    }
}

/// A medium of the tree Geneanet does not hold.
pub(super) struct Unsent {
    pub document: Uuid,
    pub concerns: Vec<Concern>,
    pub pages: u32,
    pub chosen: bool,
}

/// Adds a record, and the event it is concerned by, to `concerns`, each once.
fn add(concerns: &mut Vec<Concern>, (record, event): (GeneanetRecord, Option<Uuid>)) {
    let at = concerns
        .iter()
        .position(|concern| concern.record == record)
        .unwrap_or_else(|| {
            let events = Vec::new();
            concerns.push(Concern { record, events });
            concerns.len() - 1
        });
    let events = &mut concerns[at].events;
    if let Some(event) = event.filter(|event| !events.contains(event)) {
        events.push(event);
    }
}

fn event_of(event: &Event) -> GeneanetEventOf {
    let named = event.event_type == oxidgene_core::enums::EventType::Other;
    GeneanetEventOf {
        event: GeneanetEventLabel {
            event_type: event.event_type,
            description: event.description.clone().filter(|_| named),
        },
        date_value: event.date_value.clone(),
        date_value2: event.date_value2.clone(),
        date_qualifier: event.date_qualifier,
        calendar: event.calendar,
    }
}

fn orphan_id(deposit: i64) -> String {
    format!("m:o{deposit}")
}

/// Records which media the user sends, new ones and changes alike, and which
/// deposits they confirmed the deletion of, for the next pass of writes. A
/// medium the choices leave out is not sent, one an earlier review chose
/// included; a choice the tree no longer offers is left out.
pub(super) async fn choose(
    txn: &impl ConnectionTrait,
    tree_id: Uuid,
    choices: &GeneanetApply,
) -> Result<(), OxidGeneError> {
    let wanted: HashSet<Uuid> = choices.send_media.iter().map(|id| id.uuid()).collect();
    let (state, changed) = super::writes::media::changed_deposits(txn, tree_id).await?;
    let mut offered: HashSet<Uuid> = state
        .unsent()
        .into_iter()
        .map(|medium| medium.document)
        .filter(|id| wanted.contains(id))
        .collect();
    let mut dropped = Vec::new();
    for identity in &state.identities {
        let GeneanetRecord::Media(media) = identity.record else {
            continue;
        };
        let asked = state
            .document(media)
            .is_some_and(|document| wanted.contains(&document));
        let chosen = match identity.deposit_id {
            Some(deposit) => asked && changed.contains(&deposit),
            None if asked => {
                offered.remove(&media);
                true
            }
            None => {
                dropped.push(identity.id);
                continue;
            }
        };
        if identity.chosen != chosen {
            let identity = GeneanetIdentity {
                chosen,
                ..identity.clone()
            };
            GeneanetRepo::update_identity(txn, &identity).await?;
        }
    }
    GeneanetRepo::delete_identities(txn, tree_id, &dropped).await?;
    let send = offered
        .into_iter()
        .map(|id| GeneanetIdentity {
            chosen: true,
            ..GeneanetIdentity::new(tree_id, GeneanetRecord::Media(id))
        })
        .collect();
    GeneanetRepo::insert_identities(txn, send).await?;
    let deposits = state.deposits();
    let delete: Vec<GeneanetHeld> = state
        .held
        .into_iter()
        .filter(|row| {
            row.reference.is_none()
                && !deposits.contains(&row.deposit_id)
                && choices.delete_deposits.contains(&orphan_id(row.deposit_id))
        })
        .map(|row| GeneanetHeld {
            delete_confirmed: true,
            ..row
        })
        .collect();
    GeneanetRepo::save_held(txn, tree_id, &delete).await
}
