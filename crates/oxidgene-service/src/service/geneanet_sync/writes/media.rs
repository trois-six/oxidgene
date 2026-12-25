//! The media part of a pass of writes (docs/geneanet-sync.md §10.3), after
//! its records: references, boxes, transcripts, the media the user chose to
//! send and the deposits they confirmed the deletion of.
//!
//! What to write is what the tree and what Geneanet holds differ by
//! ([`plan`]). Each write saves what it did as its answer arrives, and the
//! next one is planned from there: an upload's links follow from the
//! deposit it made, and an interrupted pass goes on where it stopped.

use std::collections::{HashMap, HashSet};

use oxidgene_contract::geneanet_sync::{
    GeneanetAnswer, GeneanetChangedMedium, GeneanetOrphanDeposit, GeneanetUnsentMedium,
};
use oxidgene_core::error::OxidGeneError;
use oxidgene_core::types::{Media, MediaLink, Note, Vignette};
use oxidgene_db::html::plain_note_text;
use oxidgene_db::repo::{GeneanetHeld, GeneanetIdentity, GeneanetRecord, GeneanetRepo, NoteRepo};
use oxidgene_db::sea_orm::{ConnectionTrait, DatabaseConnection};
use oxidgene_geneanet::model::FacePosition;
use oxidgene_geneanet::sync::canonical::GwRef;
use oxidgene_geneanet::sync::local;
use oxidgene_geneanet::sync::media::{self as calls, Deposited, MediaCall, NewReference};
use uuid::Uuid;

use super::super::held::{self, MediaState};
use super::super::media::{box_text, hash};
use super::super::records::{Index, TreeRecords};
use super::reason;
use crate::media::{MediaStore, common_format};

/// How often a write Geneanet did not take is sent in one pass: a deposit
/// just made may not answer at once.
const ATTEMPTS: u8 = 3;

/// A page on Geneanet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct View {
    deposit: i64,
    view: i64,
}

/// One write of the media API.
#[derive(Clone, Debug)]
enum Write {
    DeleteDeposit(i64),
    Unlink(View, i64),
    ClearBox(View, i64),
    SetBox {
        at: View,
        reference: i64,
        vignette: Uuid,
        key: Option<String>,
        face: FacePosition,
    },
    Link {
        at: View,
        person: Uuid,
        key: String,
        links: Vec<Uuid>,
        boxed: Option<(Uuid, FacePosition)>,
    },
    Upload(Uuid),
    MakePrivate(i64, Uuid),
    Transcript {
        at: View,
        page: Uuid,
        text: String,
    },
}

impl Write {
    /// What tells a write from another of the same pass.
    fn name(&self) -> String {
        match self {
            Self::DeleteDeposit(deposit) => format!("delete {deposit}"),
            Self::Unlink(_, reference) => format!("unlink {reference}"),
            Self::ClearBox(_, reference) => format!("clear {reference}"),
            Self::SetBox { reference, .. } => format!("box {reference}"),
            Self::Link { at, person, .. } => format!("link {} {person}", at.view),
            Self::Upload(media) => format!("upload {media}"),
            Self::MakePrivate(deposit, _) => format!("private {deposit}"),
            Self::Transcript { page, .. } => format!("transcript {page}"),
        }
    }

    /// The deposit it changes; none for one that makes or deletes a deposit.
    const fn changes(&self) -> Option<i64> {
        match self {
            Self::Unlink(at, _)
            | Self::ClearBox(at, _)
            | Self::SetBox { at, .. }
            | Self::Link { at, .. }
            | Self::Transcript { at, .. } => Some(at.deposit),
            Self::DeleteDeposit(_) | Self::Upload(_) | Self::MakePrivate(..) => None,
        }
    }

    /// Whether what it removes being gone already is what it wanted.
    const fn removes(&self) -> bool {
        matches!(
            self,
            Self::DeleteDeposit(_) | Self::Unlink(..) | Self::ClearBox(..)
        )
    }
}

/// The writes that would make Geneanet's media what the tree has.
fn plan(state: &MediaState, notes: &[Note]) -> Vec<Write> {
    let planner = Planner::new(state);
    let mut writes = planner.removals();
    writes.extend(planner.boxes());
    writes.extend(planner.links());
    writes.extend(planner.transcripts(notes));
    writes.extend(state.identities.iter().filter_map(|identity| {
        match (identity.record, identity.deposit_id) {
            (GeneanetRecord::Media(media), None)
                if identity.chosen && !state.files_of(media).is_empty() =>
            {
                Some(Write::Upload(media))
            }
            _ => None,
        }
    }));
    writes
}

/// The records a reference of Geneanet's stands for in the tree.
struct Reference<'a> {
    at: View,
    key: Option<&'a str>,
    links: Vec<Uuid>,
    vignettes: Vec<(&'a Vignette, Option<&'a str>)>,
}

struct Planner<'a> {
    state: &'a MediaState,
    keys: HashMap<Uuid, &'a str>,
    person_of: HashMap<&'a str, Uuid>,
    /// Where each page is on Geneanet.
    views: HashMap<Uuid, View>,
    deposits: HashSet<i64>,
    references: HashMap<i64, Reference<'a>>,
    boxed: HashSet<i64>,
}

impl<'a> Planner<'a> {
    fn new(state: &'a MediaState) -> Self {
        let vignettes: HashMap<Uuid, &Vignette> =
            state.vignettes.iter().map(|v| (v.id, v)).collect();
        // Whom a reference names when its base does not say, an import
        // having recorded none: the person of its link or box.
        let shown: HashMap<GeneanetRecord, Uuid> = state
            .links
            .iter()
            .filter_map(|link| Some((GeneanetRecord::MediaLink(link.id), link.person_id?)))
            .chain(state.vignettes.iter().filter_map(|vignette| {
                Some((GeneanetRecord::Vignette(vignette.id), vignette.person_id?))
            }))
            .collect();
        let mut planner = Self {
            state,
            keys: state.keys(),
            person_of: HashMap::new(),
            views: HashMap::new(),
            deposits: state.deposits(),
            references: HashMap::new(),
            boxed: state
                .held
                .iter()
                .filter(|row| row.boxed)
                .filter_map(|row| row.reference.map(|(_, reference)| reference))
                .collect(),
        };
        for identity in &state.identities {
            if let (GeneanetRecord::Person(person), Some(key)) =
                (identity.record, identity.remote_key.as_deref())
            {
                planner.person_of.insert(key, person);
            }
            let (Some(deposit), Some(view)) = (identity.deposit_id, identity.view_id) else {
                continue;
            };
            let at = View { deposit, view };
            if let GeneanetRecord::Media(page) = identity.record {
                planner.views.insert(page, at);
            }
            let Some(reference) = identity.reference_id else {
                continue;
            };
            let entry = planner
                .references
                .entry(reference)
                .or_insert_with(|| Reference {
                    at,
                    key: identity
                        .reference_person
                        .as_deref()
                        .or_else(|| planner.keys.get(shown.get(&identity.record)?).copied()),
                    links: Vec::new(),
                    vignettes: Vec::new(),
                });
            match identity.record {
                GeneanetRecord::MediaLink(link) => entry.links.push(link),
                GeneanetRecord::Vignette(id) => {
                    if let Some(vignette) = vignettes.get(&id) {
                        let base = identity.reference_box.as_deref();
                        entry.vignettes.push((vignette, base));
                    }
                }
                _ => {}
            }
        }
        planner
    }

    /// Whether a box of `reference` now shows someone else: the reference
    /// goes, and the next plan makes the ones the tree has.
    fn renamed(&self, reference: &Reference<'_>) -> bool {
        let named = reference.key.and_then(|key| self.person_of.get(key));
        reference
            .vignettes
            .iter()
            .any(|(vignette, _)| match (vignette.person_id, named) {
                (None, _) => true,
                (Some(person), Some(named)) => person != *named,
                (Some(_), None) => false,
            })
    }

    fn removals(&self) -> Vec<Write> {
        let mut writes = Vec::new();
        for row in &self.state.held {
            let held = self.deposits.contains(&row.deposit_id);
            match row.reference {
                None if row.delete_confirmed && !held => {
                    writes.push(Write::DeleteDeposit(row.deposit_id));
                }
                Some((view, reference)) if held => {
                    let gone = self
                        .references
                        .get(&reference)
                        .is_none_or(|known| self.renamed(known));
                    if gone {
                        let at = View {
                            deposit: row.deposit_id,
                            view,
                        };
                        writes.push(Write::Unlink(at, reference));
                    }
                }
                _ => {}
            }
        }
        writes
    }

    /// The boxes removed, moved, or drawn again once cleared.
    fn boxes(&self) -> Vec<Write> {
        let mut writes = Vec::new();
        for (id, reference) in self.kept_references() {
            let Some((vignette, base)) = reference.vignettes.first() else {
                if self.boxed.contains(&id) {
                    writes.push(Write::ClearBox(reference.at, id));
                }
                continue;
            };
            let (Some(face), Some(base)) = (self.face(vignette), *base) else {
                continue;
            };
            if base.is_empty() {
                writes.push(Write::SetBox {
                    at: reference.at,
                    reference: id,
                    vignette: vignette.id,
                    key: None,
                    face,
                });
            } else if moved(base, &face) {
                writes.push(Write::ClearBox(reference.at, id));
            }
        }
        writes
    }

    fn kept_references(&self) -> Vec<(i64, &Reference<'a>)> {
        let mut kept: Vec<(i64, &Reference<'a>)> = self
            .references
            .iter()
            .filter(|(_, reference)| !self.renamed(reference))
            .map(|(id, reference)| (*id, reference))
            .collect();
        kept.sort_by_key(|(id, _)| *id);
        kept
    }

    /// A vignette's box, in percentages of its page.
    fn face(&self, vignette: &Vignette) -> Option<FacePosition> {
        let page = self.state.media.get(&vignette.media_id)?;
        let (width, height) = (page.width?, page.height?);
        if width <= 0 || height <= 0 {
            return None;
        }
        let percent = |value: i32, of: i32| f64::from(value) * 100.0 / f64::from(of);
        Some(calls::whole(&FacePosition {
            x1: percent(vignette.x, width),
            y1: percent(vignette.y, height),
            x2: percent(vignette.x + vignette.width, width),
            y2: percent(vignette.y + vignette.height, height),
        }))
    }

    /// The boxes and links no reference stands for: a reference each, or
    /// the box of the person's reference on the page.
    fn links(&self) -> Vec<Write> {
        let known = Referenced::of(&self.state.identities);
        let references = self.kept_references();
        let mut linked: HashSet<(i64, &str)> = references
            .iter()
            .filter_map(|(_, reference)| Some((reference.at.deposit, reference.key?)))
            .collect();
        let mut boxed: HashSet<(View, &str)> = references
            .iter()
            .filter(|(_, reference)| !reference.vignettes.is_empty())
            .filter_map(|(_, reference)| Some((reference.at, reference.key?)))
            .collect();
        let mut writes = Vec::new();
        for vignette in &self.state.vignettes {
            let (Some(at), Some((person, key)), Some(face)) = (
                self.views.get(&vignette.media_id).copied(),
                self.named(vignette.person_id),
                self.face(vignette),
            ) else {
                continue;
            };
            if known.records.contains(&vignette.id) || !boxed.insert((at, key)) {
                continue;
            }
            let own = references
                .iter()
                .find(|(_, reference)| reference.at == at && reference.key == Some(key));
            match own {
                // Its former box is cleared first.
                Some((id, _)) if self.boxed.contains(id) => {}
                Some((id, _)) => writes.push(Write::SetBox {
                    at,
                    reference: *id,
                    vignette: vignette.id,
                    key: Some(key.to_owned()),
                    face,
                }),
                None => {
                    linked.insert((at.deposit, key));
                    writes.push(Write::Link {
                        at,
                        person,
                        key: key.to_owned(),
                        links: self.links_of((person, key), at.deposit, &known),
                        boxed: Some((vignette.id, face)),
                    });
                }
            }
        }
        let ties = self.state.links.iter().flat_map(|link| {
            let persons = self.state.persons_of(link).into_iter();
            persons.map(move |person| (link, person))
        });
        for (link, person) in ties {
            let (Some(at), Some((person, key))) =
                (self.view_of(link.media_id), self.named(Some(person)))
            else {
                continue;
            };
            if known.holds(link, key) || !linked.insert((at.deposit, key)) {
                continue;
            }
            writes.push(Write::Link {
                at,
                person,
                key: key.to_owned(),
                links: self.links_of((person, key), at.deposit, &known),
                boxed: None,
            });
        }
        writes
    }

    fn named(&self, person: Option<Uuid>) -> Option<(Uuid, &'a str)> {
        let person = person?;
        Some((person, *self.keys.get(&person)?))
    }

    /// The page of Geneanet's a link on `media` names: its own, or its
    /// document's first.
    fn view_of(&self, media: Uuid) -> Option<View> {
        self.views.get(&media).copied().or_else(|| {
            let pages = self.state.pages.get(&media)?;
            pages.iter().find_map(|page| self.views.get(page).copied())
        })
    }

    /// The links of `person` on `deposit` no reference stands for.
    fn links_of(
        &self,
        (person, key): (Uuid, &str),
        deposit: i64,
        known: &Referenced<'_>,
    ) -> Vec<Uuid> {
        self.state
            .links
            .iter()
            .filter(|link| self.state.persons_of(link).contains(&person) && !known.holds(link, key))
            .filter(|link| {
                self.view_of(link.media_id)
                    .is_some_and(|at| at.deposit == deposit)
            })
            .map(|link| link.id)
            .collect()
    }

    /// The transcripts Geneanet holds that were rewritten or deleted in
    /// OxidGene. A note on a page without one is OxidGene's own, and stays.
    fn transcripts(&self, notes: &[Note]) -> Vec<Write> {
        let mut writes = Vec::new();
        for identity in &self.state.identities {
            let (GeneanetRecord::Media(page), Some(base)) =
                (identity.record, identity.transcript_hash.as_deref())
            else {
                continue;
            };
            let Some(at) = self.views.get(&page).copied() else {
                continue;
            };
            let mut own: Vec<&Note> = notes.iter().filter(|n| n.media_id == Some(page)).collect();
            own.sort_by_key(|note| note.id);
            if own.iter().any(|note| hash(&note.text) == base) {
                continue;
            }
            let text = match own.iter().find(|note| !note.confidential) {
                Some(note) => plain_note_text(&note.text),
                None if own.is_empty() => String::new(),
                None => continue,
            };
            writes.push(Write::Transcript { at, page, text });
        }
        writes
    }
}

/// The links and boxes a reference stands for.
struct Referenced<'a> {
    records: HashSet<Uuid>,
    /// With the person each reference names: a link to a family's event has
    /// one for each spouse.
    named: HashSet<(Uuid, &'a str)>,
}

impl<'a> Referenced<'a> {
    fn of(identities: &'a [GeneanetIdentity]) -> Self {
        let referenced = || identities.iter().filter(|i| i.reference_id.is_some());
        Self {
            records: referenced().map(|i| i.record.id()).collect(),
            named: referenced()
                .filter_map(|i| Some((i.record.id(), i.reference_person.as_deref()?)))
                .collect(),
        }
    }

    /// Whether a reference stands for `link` with the person of `key`.
    fn holds(&self, link: &MediaLink, key: &str) -> bool {
        if link.person_id.is_some() {
            self.records.contains(&link.id)
        } else {
            self.named.contains(&(link.id, key))
        }
    }
}

/// Whether a box is elsewhere than its base, Geneanet's whole percentages
/// apart.
fn moved(base: &str, face: &FacePosition) -> bool {
    let Ok([x1, y1, x2, y2]) = serde_json::from_str::<[f64; 4]>(base) else {
        return false;
    };
    let (left, right) = (x1.min(x2), x1.max(x2));
    let (top, bottom) = (y1.min(y2), y1.max(y2));
    [
        (left, face.x1),
        (top, face.y1),
        (right, face.x2),
        (bottom, face.y2),
    ]
    .into_iter()
    .any(|(before, now)| (before - now).abs() > 1.0)
}

async fn planned(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
) -> Result<(MediaState, Vec<Write>), OxidGeneError> {
    let state = MediaState::load(db, tree_id).await?;
    let writes = plan_of(db, tree_id, &state).await?;
    Ok((state, writes))
}

async fn plan_of(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    state: &MediaState,
) -> Result<Vec<Write>, OxidGeneError> {
    let transcribed: Vec<Uuid> = state
        .identities
        .iter()
        .filter(|identity| identity.transcript_hash.is_some())
        .map(|identity| identity.record.id())
        .filter(|page| state.media.contains_key(page))
        .collect();
    let notes = NoteRepo::list_by_medias(db, tree_id, &transcribed).await?;
    Ok(plan(state, &notes))
}

/// The writes the user chose and the state they are planned from: the
/// media chosen alone, nothing being read when there is none. The status
/// asks it each time the settings open, a pass before each write.
async fn planned_chosen(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
) -> Result<(MediaState, Vec<Write>), OxidGeneError> {
    let media = GeneanetRepo::chosen_media(db, tree_id).await?;
    if media.is_empty() && !GeneanetRepo::deletion_confirmed(db, tree_id).await? {
        return Ok((MediaState::default(), Vec::new()));
    }
    let state = MediaState::load_of(db, tree_id, &media).await?;
    let writes = plan_of(db, tree_id, &state).await?;
    let writes = chosen(&state, writes);
    Ok((state, writes))
}

/// The writes the user chose: every upload and deletion planned, which are
/// planned once chosen only, and the changes of the deposits chosen.
fn chosen(state: &MediaState, writes: Vec<Write>) -> Vec<Write> {
    let chosen: HashSet<i64> = state
        .identities
        .iter()
        .filter(|identity| identity.chosen && matches!(identity.record, GeneanetRecord::Media(_)))
        .filter_map(|identity| identity.deposit_id)
        .collect();
    writes
        .into_iter()
        .filter(|write| {
            write
                .changes()
                .is_none_or(|deposit| chosen.contains(&deposit))
        })
        .collect()
}

/// How many media writes of tree `tree_id` the user chose, not sent yet.
pub(in super::super) async fn waiting(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
) -> Result<u32, OxidGeneError> {
    let (_, writes) = planned_chosen(db, tree_id).await?;
    Ok(u32::try_from(writes.len()).unwrap_or(u32::MAX))
}

/// The tree's media, and the deposits OxidGene changed something of.
pub(in super::super) async fn changed_deposits(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
) -> Result<(MediaState, HashSet<i64>), OxidGeneError> {
    let (state, writes) = planned(db, tree_id).await?;
    let changed = writes.iter().filter_map(Write::changes).collect();
    Ok((state, changed))
}

/// What a review offers to send of the media.
pub(in super::super) struct Offered {
    pub(in super::super) unsent: Vec<GeneanetUnsentMedium>,
    pub(in super::super) changed: Vec<GeneanetChangedMedium>,
    pub(in super::super) orphans: Vec<GeneanetOrphanDeposit>,
}

/// The media of tree `tree_id`, and what the review offers to send of them,
/// each with the records of `index` it is about.
pub(in super::super) async fn offered(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    index: &Index<'_>,
) -> Result<(MediaState, Offered), OxidGeneError> {
    let (state, writes) = planned(db, tree_id).await?;
    let mut changes: HashMap<i64, u32> = HashMap::new();
    for deposit in writes.iter().filter_map(Write::changes) {
        *changes.entry(deposit).or_default() += 1;
    }
    let concerned = state.concerned();
    let mut listed = HashSet::new();
    let mut changed = Vec::new();
    for identity in &state.identities {
        let (GeneanetRecord::Media(media), Some(deposit)) = (identity.record, identity.deposit_id)
        else {
            continue;
        };
        let (Some(document), Some(count)) = (state.document(media), changes.get(&deposit)) else {
            continue;
        };
        if !listed.insert(document) {
            continue;
        }
        let concerns = concerned.get(&document).map_or(&[][..], Vec::as_slice);
        changed.push(GeneanetChangedMedium {
            media_id: document.into(),
            title: state.title(document),
            records: state.records(index, concerns),
            changes: *count,
            chosen: identity.chosen,
        });
    }
    let mut unsent: Vec<GeneanetUnsentMedium> = state
        .unsent()
        .into_iter()
        .map(|medium| GeneanetUnsentMedium {
            media_id: medium.document.into(),
            title: state.title(medium.document),
            records: state.records(index, &medium.concerns),
            pages: medium.pages,
            chosen: medium.chosen,
        })
        .collect();
    changed.sort_by(|a, b| (&a.title, a.media_id.uuid()).cmp(&(&b.title, b.media_id.uuid())));
    unsent.sort_by(|a, b| (&a.title, a.media_id.uuid()).cmp(&(&b.title, b.media_id.uuid())));
    let offered = Offered {
        unsent,
        changed,
        orphans: state.orphans(),
    };
    Ok((state, offered))
}

/// How Geneanet names a person on a medium.
struct Named {
    first_name: String,
    surname: String,
    public: bool,
}

/// What became of a write's answer.
pub(super) enum Taken {
    /// Geneanet took it.
    Written,
    /// It did not; the write may be sent again.
    Left,
}

/// The media writes of a pass.
pub(super) struct MediaPass {
    tree_id: Uuid,
    persons: HashMap<Uuid, Named>,
    /// How often each write was sent.
    sent: HashMap<String, u8>,
    current: Option<Write>,
    /// What the write under way asks to follow it.
    follow: Option<Write>,
    writes: bool,
    /// How many writes are left, the next included.
    pub(super) left: u32,
}

impl MediaPass {
    pub(super) async fn new(db: &DatabaseConnection, tree_id: Uuid) -> Result<Self, OxidGeneError> {
        let mut pass = Self {
            tree_id,
            persons: HashMap::new(),
            sent: HashMap::new(),
            current: None,
            follow: None,
            writes: false,
            left: 0,
        };
        if planned_chosen(db, tree_id).await?.1.is_empty() {
            return Ok(pass);
        }
        pass.writes = true;
        held::reconcile(db, tree_id, None).await?;
        let tree = TreeRecords::load(db, tree_id).await?;
        let index = Index::new(&tree);
        let named = |person: Uuid| GwRef(format!("@{person}"));
        pass.persons = tree
            .persons
            .iter()
            .filter_map(|person| {
                let record = local::person(&index.local_person(person.id, &named)?);
                Some((
                    person.id,
                    Named {
                        public: record.dead && !record.private,
                        first_name: record.first_name,
                        surname: record.surname,
                    },
                ))
            })
            .collect();
        Ok(pass)
    }

    /// Whether it has something to send.
    pub(super) const fn writes(&self) -> bool {
        self.writes
    }

    /// The next write's request, `None` once nothing is left to send.
    pub(super) async fn next(
        &mut self,
        db: &DatabaseConnection,
        store: &dyn MediaStore,
    ) -> Result<Option<MediaCall>, OxidGeneError> {
        loop {
            let (state, writes) = planned_chosen(db, self.tree_id).await?;
            let unsent: HashSet<i64> = writes.iter().filter_map(Write::changes).collect();
            let mut open: Vec<Write> = self
                .follow
                .take()
                .into_iter()
                .chain(writes)
                .filter(|write| self.attempts(write) < limit(write))
                .collect();
            open.sort_by_key(|write| self.attempts(write));
            self.left = u32::try_from(open.len()).unwrap_or(u32::MAX);
            let Some(write) = open.into_iter().next() else {
                settled(db, &state, &unsent).await?;
                return Ok(None);
            };
            *self.sent.entry(write.name()).or_default() += 1;
            if let Some(call) = self.call(store, &state, &write).await? {
                self.current = Some(write);
                return Ok(Some(call));
            }
        }
    }

    fn attempts(&self, write: &Write) -> u8 {
        self.sent.get(&write.name()).copied().unwrap_or(0)
    }

    async fn call(
        &self,
        store: &dyn MediaStore,
        state: &MediaState,
        write: &Write,
    ) -> Result<Option<MediaCall>, OxidGeneError> {
        Ok(Some(match write {
            Write::DeleteDeposit(deposit) => calls::delete_deposit(*deposit),
            Write::Unlink(at, reference) => calls::unlink(at.deposit, at.view, *reference),
            Write::ClearBox(at, reference) => calls::clear_box(at.deposit, at.view, *reference),
            Write::SetBox {
                at,
                reference,
                face,
                ..
            } => calls::set_box(at.deposit, at.view, *reference, face),
            Write::Link {
                at,
                person,
                key,
                boxed,
                ..
            } => {
                let Some(named) = self.persons.get(person) else {
                    return Ok(None);
                };
                let person = calls::Referenced {
                    first_name: &named.first_name,
                    surname: &named.surname,
                    key,
                    public: named.public,
                };
                calls::link(
                    at.deposit,
                    at.view,
                    &person,
                    boxed.as_ref().map(|(_, face)| face),
                )
            }
            Write::Upload(media) => {
                let files = files(store, &state.files_of(*media)).await?;
                calls::upload(&state.title(*media), state.category(*media), files)
            }
            Write::MakePrivate(deposit, media) => {
                calls::make_private(*deposit, &state.title(*media), state.category(*media))
            }
            Write::Transcript { at, text, .. } => calls::transcript(at.deposit, at.view, text),
        }))
    }

    /// Geneanet's answer to the write under way: what it did is saved.
    pub(super) async fn answered(
        &mut self,
        db: &DatabaseConnection,
        answer: &GeneanetAnswer,
    ) -> Result<Taken, OxidGeneError> {
        let Some(write) = self.current.take() else {
            return Ok(Taken::Left);
        };
        let ok = answer.status.is_some_and(|s| (200..300).contains(&s));
        let gone = answer.status == Some(404) && write.removes();
        if !ok && !gone {
            let why = answer.data.as_deref().and_then(calls::refusal);
            self.refused(db, &write, why).await?;
            return Ok(Taken::Left);
        }
        let data = answer.data.as_deref().unwrap_or("");
        self.save(db, write, data).await
    }

    /// An upload Geneanet refused says so in the settings, with `why` when
    /// Geneanet told; any other write stays planned for the next pass.
    async fn refused(
        &self,
        db: &DatabaseConnection,
        write: &Write,
        why: Option<String>,
    ) -> Result<(), OxidGeneError> {
        let Write::Upload(media) = write else {
            return Ok(());
        };
        let why = why.unwrap_or_else(|| reason::REFUSED.to_owned());
        for identity in GeneanetRepo::identities_of(db, GeneanetRecord::Media(*media)).await? {
            let identity = GeneanetIdentity {
                refusal: Some(why.clone()),
                ..identity
            };
            GeneanetRepo::update_identity(db, &identity).await?;
        }
        Ok(())
    }

    async fn save(
        &mut self,
        db: &DatabaseConnection,
        write: Write,
        data: &str,
    ) -> Result<Taken, OxidGeneError> {
        let tree_id = self.tree_id;
        match write {
            Write::DeleteDeposit(deposit) => {
                forget(db, tree_id, |row| row.deposit_id == deposit).await?;
            }
            Write::Unlink(_, reference) => unlinked(db, tree_id, reference).await?,
            Write::ClearBox(_, reference) => {
                mark_boxed(db, tree_id, reference, false).await?;
                rebase(db, tree_id, reference, "").await?;
            }
            Write::SetBox {
                at,
                reference,
                vignette,
                key,
                face,
            } => {
                mark_boxed(db, tree_id, reference, true).await?;
                if key.is_some() {
                    let record = GeneanetRecord::Vignette(vignette);
                    let identity = referenced(tree_id, record, at, reference, key);
                    GeneanetRepo::insert_identities(db, vec![identity]).await?;
                }
                rebase(db, tree_id, reference, &box_text(&face)).await?;
            }
            Write::Link {
                at,
                key,
                links,
                boxed,
                ..
            } => {
                let Ok(made) = serde_json::from_str::<NewReference>(data) else {
                    return Ok(Taken::Left);
                };
                let identity = |record| referenced(tree_id, record, at, made.id, Some(key.clone()));
                linked(db, tree_id, identity, links, boxed).await?;
            }
            Write::Upload(media) => return self.uploaded(db, media, data).await,
            Write::MakePrivate(..) => {}
            Write::Transcript { page, text, .. } => {
                for identity in GeneanetRepo::identities_of(db, GeneanetRecord::Media(page)).await?
                {
                    let identity = GeneanetIdentity {
                        transcript_hash: (!text.is_empty()).then(|| hash(&text)),
                        ..identity
                    };
                    GeneanetRepo::update_identity(db, &identity).await?;
                }
            }
        }
        Ok(Taken::Written)
    }

    /// The deposit an upload made: its document's and its pages' identities.
    async fn uploaded(
        &mut self,
        db: &DatabaseConnection,
        media: Uuid,
        data: &str,
    ) -> Result<Taken, OxidGeneError> {
        let tree_id = self.tree_id;
        let Ok(mut made) = serde_json::from_str::<Deposited>(data) else {
            return Ok(Taken::Left);
        };
        made.views.sort_by_key(|view| view.page);
        let state = MediaState::load_of(db, tree_id, &[media]).await?;
        let chosen: Vec<Uuid> = GeneanetRepo::identities_of(db, GeneanetRecord::Media(media))
            .await?
            .into_iter()
            .map(|identity| identity.id)
            .collect();
        GeneanetRepo::delete_identities(db, tree_id, &chosen).await?;
        let page = |record, view: Option<i64>| GeneanetIdentity {
            deposit_id: Some(made.id),
            view_id: view,
            // Its links and boxes follow.
            chosen: true,
            ..GeneanetIdentity::new(tree_id, GeneanetRecord::Media(record))
        };
        let files = state.files_of(media);
        let mut rows: Vec<GeneanetIdentity> = files
            .iter()
            .zip(&made.views)
            .map(|(file, view)| page(file.id, Some(view.id)))
            .collect();
        if files.iter().all(|file| file.id != media) {
            rows.push(page(media, None));
        }
        GeneanetRepo::insert_identities(db, rows).await?;
        held::reconcile(db, tree_id, None).await?;
        let title = state.title(media);
        label(db, tree_id, made.id, &title).await?;
        if !made.private {
            tracing::warn!("Geneanet answered an upload as public: making it private");
            self.follow = Some(Write::MakePrivate(made.id, media));
        }
        Ok(Taken::Written)
    }
}

/// Forgets the choice of the deposits all of whose changes are sent: a later
/// change is chosen again. Those of `unsent` keep it for the next pass.
async fn settled(
    db: &DatabaseConnection,
    state: &MediaState,
    unsent: &HashSet<i64>,
) -> Result<(), OxidGeneError> {
    for identity in &state.identities {
        if identity.chosen && identity.deposit_id.is_some_and(|d| !unsent.contains(&d)) {
            let identity = GeneanetIdentity {
                chosen: false,
                ..identity.clone()
            };
            GeneanetRepo::update_identity(db, &identity).await?;
        }
    }
    Ok(())
}

/// Forgets a reference removed on Geneanet, and the identities it left.
async fn unlinked(
    db: &DatabaseConnection,
    tree_id: Uuid,
    reference: i64,
) -> Result<(), OxidGeneError> {
    let ids: Vec<Uuid> = GeneanetRepo::identities_in_tree(db, tree_id)
        .await?
        .into_iter()
        .filter(|identity| identity.reference_id == Some(reference))
        .map(|identity| identity.id)
        .collect();
    GeneanetRepo::delete_identities(db, tree_id, &ids).await?;
    forget(db, tree_id, |row| names(row, reference)).await
}

/// Records the links and the box a new reference stands for, each under
/// the `identity` it has there.
async fn linked(
    db: &DatabaseConnection,
    tree_id: Uuid,
    identity: impl Fn(GeneanetRecord) -> GeneanetIdentity,
    links: Vec<Uuid>,
    boxed: Option<(Uuid, FacePosition)>,
) -> Result<(), OxidGeneError> {
    let mut rows: Vec<GeneanetIdentity> = links
        .into_iter()
        .map(|link| identity(GeneanetRecord::MediaLink(link)))
        .collect();
    rows.extend(boxed.map(|(vignette, face)| GeneanetIdentity {
        reference_box: Some(box_text(&face)),
        ..identity(GeneanetRecord::Vignette(vignette))
    }));
    GeneanetRepo::insert_identities(db, rows).await?;
    held::reconcile(db, tree_id, None).await
}

/// How often a pass sends `write`: an upload once, a second one would make
/// a second deposit.
const fn limit(write: &Write) -> u8 {
    match write {
        Write::Upload(_) => 1,
        _ => ATTEMPTS,
    }
}

/// Writes the title of the deposit an upload made on its held row.
async fn label(
    db: &DatabaseConnection,
    tree_id: Uuid,
    deposit: i64,
    title: &str,
) -> Result<(), OxidGeneError> {
    let titled: Vec<GeneanetHeld> = GeneanetRepo::held_in_tree(db, tree_id)
        .await?
        .into_iter()
        .filter(|row| row.deposit_id == deposit && row.reference.is_none())
        .map(|row| GeneanetHeld {
            label: Some(title.to_owned()),
            ..row
        })
        .collect();
    GeneanetRepo::save_held(db, tree_id, &titled).await
}

/// The formats Geneanet takes (`docs/geneanet-upload-api.md` §3.2). A page
/// of another one, JPEG XL first, is sent converted.
const TAKEN: [&str; 4] = ["image/jpeg", "image/png", "image/gif", "application/pdf"];

/// The files of a deposit: each one's name, type and bytes in base64.
async fn files(
    store: &dyn MediaStore,
    pages: &[&Media],
) -> Result<Vec<(String, String, String)>, OxidGeneError> {
    use base64::Engine as _;
    let mut files = Vec::with_capacity(pages.len());
    for page in pages {
        let bytes = store.get(page.storage_key.as_deref().unwrap_or("")).await?;
        let (name, mime, bytes) = taken(page, bytes).await;
        files.push((
            name,
            mime,
            base64::engine::general_purpose::STANDARD.encode(bytes),
        ));
    }
    Ok(files)
}

/// A page's name, type and bytes in a format Geneanet takes. One that cannot
/// be converted goes as it is: Geneanet refuses it, which the settings say,
/// and the other writes go on.
async fn taken(page: &Media, bytes: Vec<u8>) -> (String, String, Vec<u8>) {
    let own = (page.file_name.clone(), page.mime_type.clone());
    if TAKEN.contains(&page.mime_type.as_str()) {
        return (own.0, own.1, bytes);
    }
    match common_format(bytes.clone()).await {
        Ok(made) => {
            let stem = own.0.rsplit_once('.').map_or(own.0.as_str(), |(s, _)| s);
            let name = format!("{stem}.{}", made.extension);
            (name, made.mime_type.to_owned(), made.bytes)
        }
        Err(error) => {
            tracing::warn!(%error, "a page could not be converted for Geneanet");
            (own.0, own.1, bytes)
        }
    }
}

fn referenced(
    tree_id: Uuid,
    record: GeneanetRecord,
    at: View,
    reference: i64,
    key: Option<String>,
) -> GeneanetIdentity {
    GeneanetIdentity {
        deposit_id: Some(at.deposit),
        view_id: Some(at.view),
        reference_id: Some(reference),
        reference_person: key,
        ..GeneanetIdentity::new(tree_id, record)
    }
}

fn names(row: &GeneanetHeld, reference: i64) -> bool {
    row.reference.is_some_and(|(_, held)| held == reference)
}

/// Drops the held rows `gone` tells.
async fn forget(
    db: &DatabaseConnection,
    tree_id: Uuid,
    gone: impl Fn(&GeneanetHeld) -> bool,
) -> Result<(), OxidGeneError> {
    let ids: Vec<Uuid> = GeneanetRepo::held_in_tree(db, tree_id)
        .await?
        .iter()
        .filter(|row| gone(row))
        .map(|row| row.id)
        .collect();
    GeneanetRepo::delete_held(db, tree_id, &ids).await
}

async fn mark_boxed(
    db: &DatabaseConnection,
    tree_id: Uuid,
    reference: i64,
    boxed: bool,
) -> Result<(), OxidGeneError> {
    let rows: Vec<GeneanetHeld> = GeneanetRepo::held_in_tree(db, tree_id)
        .await?
        .into_iter()
        .filter(|row| names(row, reference))
        .map(|row| GeneanetHeld { boxed, ..row })
        .collect();
    GeneanetRepo::save_held(db, tree_id, &rows).await
}

/// Writes the base of the boxes `reference` stands for; empty, Geneanet
/// has none.
async fn rebase(
    db: &DatabaseConnection,
    tree_id: Uuid,
    reference: i64,
    base: &str,
) -> Result<(), OxidGeneError> {
    for identity in GeneanetRepo::identities_in_tree(db, tree_id).await? {
        if identity.reference_id == Some(reference)
            && matches!(identity.record, GeneanetRecord::Vignette(_))
        {
            let identity = GeneanetIdentity {
                reference_box: Some(base.to_owned()),
                ..identity
            };
            GeneanetRepo::update_identity(db, &identity).await?;
        }
    }
    Ok(())
}
