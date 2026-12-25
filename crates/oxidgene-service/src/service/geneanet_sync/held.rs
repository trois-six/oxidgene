//! What a linked tree holds of Geneanet's media, and what the review offers
//! to send there or delete there (docs/geneanet-sync.md §10.3).
//!
//! The identity of a medium or a link goes with its record. What Geneanet
//! holds is therefore also kept in `geneanet_held`, by its deposit and
//! reference alone: a row whose identity is gone is what the user deleted
//! in OxidGene.

use std::collections::{HashMap, HashSet};

use oxidgene_contract::geneanet_sync::{
    GeneanetApply, GeneanetOrphanDeposit, GeneanetUnsentMedium,
};
use oxidgene_core::collections::sorted_unique;
use oxidgene_core::error::OxidGeneError;
use oxidgene_core::types::{Media, MediaLink, Vignette};
use oxidgene_db::repo::{
    EventRepo, FamilySpouseRepo, GeneanetHeld, GeneanetIdentity, GeneanetRecord, GeneanetRepo,
    MediaLinkRepo, MediaRepo, VignetteRepo,
};
use oxidgene_db::sea_orm::ConnectionTrait;
use oxidgene_geneanet::Manifest;
use uuid::Uuid;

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
    /// Whose each event with a medium is: its person, or the spouses of
    /// its family.
    pub event_persons: HashMap<Uuid, Vec<Uuid>>,
}

/// Whose each of `events` is.
async fn persons_of_events(
    db: &impl ConnectionTrait,
    events: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Uuid>>, OxidGeneError> {
    let events = EventRepo::get_many_untagged(db, events).await?;
    let families: Vec<Uuid> = events.iter().filter_map(|event| event.family_id).collect();
    let mut spouses: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for spouse in FamilySpouseRepo::list_by_families(db, &sorted_unique(families)).await? {
        spouses
            .entry(spouse.family_id)
            .or_default()
            .push(spouse.person_id);
    }
    Ok(events
        .into_iter()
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

    /// The persons each document shows that Geneanet holds.
    pub(super) fn shown(&self) -> HashMap<Uuid, Vec<Uuid>> {
        let keys = self.keys();
        let linked = self.links.iter().flat_map(|link| {
            let persons = self.persons_of(link).into_iter();
            persons.map(|person| (link.media_id, person))
        });
        let boxed = self
            .vignettes
            .iter()
            .filter_map(|vignette| Some((vignette.media_id, vignette.person_id?)));
        let mut shown: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
        for (media, person) in linked.chain(boxed) {
            if let Some(document) = self.document(media)
                && keys.contains_key(&person)
            {
                let persons = shown.entry(document).or_default();
                if !persons.contains(&person) {
                    persons.push(person);
                }
            }
        }
        shown
    }

    /// The media without a deposit that show a person Geneanet holds, each
    /// person named by `name`.
    pub(super) fn unsent(&self, name: impl Fn(Uuid) -> String) -> Vec<GeneanetUnsentMedium> {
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
        let mut unsent: Vec<GeneanetUnsentMedium> = self
            .shown()
            .into_iter()
            .filter(|(id, _)| !sent.contains(id))
            .filter_map(|(id, persons)| {
                let pages = u32::try_from(self.files_of(id).len()).ok()?;
                (pages > 0).then(|| GeneanetUnsentMedium {
                    media_id: id.into(),
                    title: self.title(id),
                    persons: persons.into_iter().map(&name).collect(),
                    pages,
                    chosen: chosen.contains(&id),
                })
            })
            .collect();
        unsent.sort_by(|a, b| {
            (a.title.as_str(), a.media_id.uuid()).cmp(&(b.title.as_str(), b.media_id.uuid()))
        });
        unsent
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
        .unsent(|_| String::new())
        .into_iter()
        .map(|medium| medium.media_id.uuid())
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
