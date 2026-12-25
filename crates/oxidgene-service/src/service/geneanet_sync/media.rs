//! A sync's media (docs/geneanet-sync.md §10.1, §10.2).
//!
//! When the media history moved, the media collection the import reads is
//! read again and compared with the tree's media identities and their base
//! (the person each reference names, its box, each page's transcript): new
//! deposits, new references of known pages, references removed or naming
//! another person, boxes redrawn, transcripts changed. A new deposit is
//! fetched through the window and imported as the import imports it; the
//! other changes are written to the links, boxes and notes the import made.
//! A base never recorded (media imported before the base existed) is taken
//! as it is, without a change.

use std::collections::{HashMap, HashSet};

use oxidgene_contract::geneanet_sync::{
    GeneanetAnswer, GeneanetMediaChange, GeneanetMediaChangeKind,
};
use oxidgene_core::collections::sorted_unique;
use oxidgene_core::error::OxidGeneError;
use oxidgene_db::repo::{
    GeneanetHeld, GeneanetIdentity, GeneanetRecord, GeneanetRepo, MediaLinkRepo, MediaRepo,
    NoteFilter, NoteRepo, VignettePatch, VignetteRepo,
};
use oxidgene_db::sea_orm::ConnectionTrait;
use oxidgene_geneanet::Manifest;
use oxidgene_geneanet::key::geneanet_key;
use oxidgene_geneanet::model::{FacePosition, ManifestDeposit};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::SyncContext;
use super::held::{Concern, MediaState};
use super::records::{Index, TreeRecords};
use crate::service::geneanet as import;
use crate::workdir::WorkDir;

/// The media collection read, while the new media are fetched.
pub(super) struct MediaSession {
    manifest: Manifest,
    changes: Vec<Change>,
    keys: Vec<String>,
    persons: Vec<Uuid>,
    staging: Option<tempfile::TempDir>,
    fetched: HashMap<String, String>,
    warnings: Vec<String>,
}

/// What a sync read of the media.
pub(super) struct MediaRead {
    manifest: Manifest,
    changes: Vec<Change>,
    keys: Vec<String>,
    persons: Vec<Uuid>,
    fetched: HashMap<String, String>,
    /// Where the fetched media wait, removed with the session.
    _staging: Option<tempfile::TempDir>,
    pub(super) warnings: Vec<String>,
}

/// One media change.
#[derive(Debug, Clone)]
struct Change {
    id: String,
    kind: GeneanetMediaChangeKind,
    title: Option<String>,
    person: Option<String>,
    action: Action,
}

#[derive(Debug, Clone)]
enum Action {
    NewDeposit(i64),
    NewLink {
        deposit: i64,
        view: i64,
        reference: i64,
        person: Uuid,
        key: String,
        face: Option<FacePosition>,
    },
    Remove(GeneanetIdentity),
    MoveBox {
        identity: GeneanetIdentity,
        face: FacePosition,
    },
    Transcript {
        identity: GeneanetIdentity,
        text: String,
    },
    /// No change, but a base to record.
    Adopt(GeneanetIdentity),
}

/// The base of a box: Geneanet's rectangle.
pub(super) fn box_text(face: &FacePosition) -> String {
    serde_json::to_string(&[face.x1, face.y1, face.x2, face.y2]).unwrap_or_default()
}

/// The base of a transcript: the hash of its text, the same for Geneanet's
/// plain text and the note OxidGene stores of it.
pub(super) fn hash(text: &str) -> String {
    Sha256::digest(oxidgene_db::html::plain_note_text(text).as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

impl MediaSession {
    pub(super) fn new(manifest: Manifest) -> Self {
        Self {
            manifest,
            changes: Vec::new(),
            keys: Vec::new(),
            persons: Vec::new(),
            staging: None,
            fetched: HashMap::new(),
            warnings: Vec::new(),
        }
    }

    /// Compares the collection with the identities; returns the renditions
    /// to fetch for the new deposits. Unless the tree takes the persons
    /// `outside_tree`, the identifications of a new deposit that name nobody
    /// of the Geneanet tree are left out: they create no person, and a
    /// deposit showing only such persons is no news.
    pub(super) async fn plan(
        &mut self,
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        outside_tree: bool,
    ) -> Result<Vec<String>, OxidGeneError> {
        let identities = GeneanetRepo::identities_in_tree(db, tree_id).await?;
        let held = GeneanetRepo::held_in_tree(db, tree_id).await?;
        let mut known = Known::of(&identities);
        known.hold(&held);
        self.keys.clone_from(&known.keys);
        self.persons.clone_from(&known.persons);
        if !outside_tree {
            let new = self.manifest.deposits.iter_mut();
            for view in new
                .filter(|deposit| !known.deposits.contains(&deposit.id))
                .flat_map(|deposit| &mut deposit.views)
            {
                view.references.retain(|r| r.geneweb_ref.is_some());
            }
        }
        let urls = self.new_deposits(&known);
        let mut changes = Vec::new();
        let mut present: HashSet<i64> = HashSet::new();
        for deposit in &self.manifest.deposits {
            if !known.deposits.contains(&deposit.id) {
                continue;
            }
            for view in &deposit.views {
                if let Some(page) = known.pages.get(&(deposit.id, view.id)) {
                    changes.extend(transcript_change(page, deposit, view));
                }
                for reference in &view.references {
                    present.extend(reference.id);
                    changes.extend(reference_changes(&known, deposit, view.id, reference));
                }
            }
        }
        changes.extend(removed_references(&identities, &present, &self.manifest));
        self.changes.extend(changes);
        Ok(urls)
    }

    /// The new deposits, listed, with the renditions to fetch.
    fn new_deposits(&mut self, known: &Known<'_>) -> Vec<String> {
        let sub = Manifest {
            deposits: self
                .manifest
                .deposits
                .iter()
                .filter(|deposit| !known.deposits.contains(&deposit.id))
                .cloned()
                .collect(),
            ..self.manifest.clone()
        };
        let urls = import::synced_media_urls(&sub, &self.keys);
        let mut deposits: Vec<i64> = urls.iter().map(|(deposit, _)| *deposit).collect();
        deposits.dedup();
        for deposit in deposits {
            let title = sub
                .deposits
                .iter()
                .find(|d| d.id == deposit)
                .and_then(|d| d.title.clone());
            self.changes.push(Change {
                id: format!("m:d{deposit}"),
                kind: GeneanetMediaChangeKind::NewMedium,
                title,
                person: None,
                action: Action::NewDeposit(deposit),
            });
        }
        urls.into_iter().map(|(_, url)| url).collect()
    }

    /// Takes one fetched medium: written beside the others, or a warning.
    pub(super) fn fetched(&mut self, work_dir: &WorkDir, url: &str, answer: &GeneanetAnswer) {
        use base64::Engine as _;
        let bytes = answer
            .data
            .as_deref()
            .filter(|_| answer.error.is_none())
            .and_then(|data| base64::engine::general_purpose::STANDARD.decode(data).ok());
        let Some(bytes) = bytes else {
            self.warnings
                .push(format!("a medium could not be fetched: {url}"));
            return;
        };
        if self.staging.is_none() {
            self.staging = work_dir.staged_directory("geneanet-sync-").ok();
        }
        let Some(staging) = &self.staging else {
            self.warnings
                .push("the fetched media could not be staged".to_owned());
            return;
        };
        let path = staging.path().join(format!("{:05}", self.fetched.len()));
        match std::fs::write(&path, bytes) {
            Ok(()) => {
                self.fetched
                    .insert(url.to_owned(), path.display().to_string());
            }
            Err(_) => self
                .warnings
                .push(format!("a medium could not be staged: {url}")),
        }
    }

    pub(super) fn finish(self) -> MediaRead {
        MediaRead {
            manifest: self.manifest,
            changes: self.changes,
            keys: self.keys,
            persons: self.persons,
            fetched: self.fetched,
            _staging: self.staging,
            warnings: self.warnings,
        }
    }
}

impl MediaRead {
    /// The collection read.
    pub(super) const fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The changes the review lists.
    pub(super) fn view(&self, state: &MediaState, index: &Index<'_>) -> Vec<GeneanetMediaChange> {
        self.changes
            .iter()
            .filter(|change| !matches!(change.action, Action::Adopt(_)))
            .map(|change| GeneanetMediaChange {
                id: change.id.clone(),
                kind: change.kind,
                title: change.title.clone(),
                person: change.person.clone(),
                records: state.records(index, &self.concerned(state, &change.action)),
            })
            .collect()
    }

    /// The persons and families of the tree a change is about.
    fn concerned(&self, state: &MediaState, action: &Action) -> Vec<Concern> {
        let person = |person: Uuid| Concern {
            record: GeneanetRecord::Person(person),
            events: Vec::new(),
        };
        match action {
            Action::NewDeposit(id) => {
                let deposit = self.manifest.deposits.iter().find(|d| d.id == *id);
                let named = deposit
                    .iter()
                    .flat_map(|deposit| &deposit.views)
                    .flat_map(|view| &view.references)
                    .filter_map(|reference| reference.geneweb_ref.as_ref());
                let persons = named
                    .filter_map(|key| self.keys.iter().position(|known| known == key))
                    .map(|at| self.persons[at]);
                sorted_unique(persons).into_iter().map(person).collect()
            }
            Action::NewLink { person: linked, .. } => vec![person(*linked)],
            Action::Remove(identity)
            | Action::MoveBox { identity, .. }
            | Action::Transcript { identity, .. }
            | Action::Adopt(identity) => state.concerned_at(identity.record),
        }
    }
}

fn adopt(identity: &GeneanetIdentity, set: impl FnOnce(&mut GeneanetIdentity)) -> Change {
    let mut identity = identity.clone();
    set(&mut identity);
    Change {
        id: format!("m:a{}", identity.id),
        kind: GeneanetMediaChangeKind::NewLink,
        title: None,
        person: None,
        action: Action::Adopt(identity),
    }
}

fn removal(
    identity: &GeneanetIdentity,
    deposit: &ManifestDeposit,
    person: Option<String>,
) -> Change {
    Change {
        id: format!("m:r{}", identity.id),
        kind: GeneanetMediaChangeKind::RemovedLink,
        title: deposit.title.clone(),
        person,
        action: Action::Remove(identity.clone()),
    }
}

fn name_of(first: Option<&str>, last: Option<&str>) -> Option<String> {
    let name = [first, last]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!name.is_empty()).then_some(name)
}

/// What the identities say of the media and the persons.
struct Known<'a> {
    /// The keys of the linked persons, `keys[i]` the key of `persons[i]`.
    keys: Vec<String>,
    persons: Vec<Uuid>,
    person_of: HashMap<String, Uuid>,
    deposits: HashSet<i64>,
    by_reference: HashMap<i64, Vec<&'a GeneanetIdentity>>,
    pages: HashMap<(i64, i64), &'a GeneanetIdentity>,
    /// The references whose link and box were deleted in OxidGene.
    unlinked: HashSet<i64>,
}

impl<'a> Known<'a> {
    fn of(identities: &'a [GeneanetIdentity]) -> Self {
        let mut known = Self {
            keys: Vec::new(),
            persons: Vec::new(),
            person_of: HashMap::new(),
            deposits: HashSet::new(),
            by_reference: HashMap::new(),
            pages: HashMap::new(),
            unlinked: HashSet::new(),
        };
        for identity in identities {
            known.add(identity);
        }
        known
    }

    /// What the tree held and deleted is no news from Geneanet: its
    /// deposits are known, its references wait to be removed there
    /// (docs/geneanet-sync.md §10.3).
    fn hold(&mut self, held: &[GeneanetHeld]) {
        for row in held {
            self.deposits.insert(row.deposit_id);
            if let Some((_, reference)) = row.reference
                && !self.by_reference.contains_key(&reference)
            {
                self.unlinked.insert(reference);
            }
        }
    }

    fn add(&mut self, identity: &'a GeneanetIdentity) {
        match (identity.record, identity.remote_key.as_deref()) {
            (GeneanetRecord::Person(person), Some(key))
                if !identity.local_only && !self.person_of.contains_key(key) =>
            {
                self.person_of.insert(key.to_owned(), person);
                self.keys.push(key.to_owned());
                self.persons.push(person);
            }
            (GeneanetRecord::Media(_), _) => {
                self.deposits.extend(identity.deposit_id);
                if let (Some(deposit), Some(view)) = (identity.deposit_id, identity.view_id) {
                    self.pages.insert((deposit, view), identity);
                }
            }
            _ => {}
        }
        if let Some(reference) = identity.reference_id {
            self.by_reference
                .entry(reference)
                .or_default()
                .push(identity);
        }
    }
}

/// A page's transcript, changed on Geneanet or never recorded.
fn transcript_change(
    page: &GeneanetIdentity,
    deposit: &ManifestDeposit,
    view: &oxidgene_geneanet::model::ManifestView,
) -> Option<Change> {
    let text = view
        .last_transcript
        .as_ref()
        .map(|t| t.content.trim().to_owned())
        .filter(|t| !t.is_empty())?;
    let now = hash(&text);
    match &page.transcript_hash {
        None => Some(adopt(page, |i| i.transcript_hash = Some(now))),
        Some(base) if *base != now => Some(Change {
            id: format!("m:t{}", view.id),
            kind: GeneanetMediaChangeKind::Transcript,
            title: deposit.title.clone(),
            person: None,
            action: Action::Transcript {
                identity: page.clone(),
                text,
            },
        }),
        Some(_) => None,
    }
}

/// A reference of a known page: new, naming another person, or boxed
/// elsewhere.
fn reference_changes(
    known: &Known<'_>,
    deposit: &ManifestDeposit,
    view: i64,
    reference: &oxidgene_geneanet::model::ManifestReference,
) -> Vec<Change> {
    let Some(reference_id) = reference.id else {
        return Vec::new();
    };
    if known.unlinked.contains(&reference_id) {
        return Vec::new();
    }
    let key = reference.geneweb_ref.clone();
    let name = name_of(
        reference.firstname.as_deref(),
        reference.lastname.as_deref(),
    );
    let held = known
        .by_reference
        .get(&reference_id)
        .cloned()
        .unwrap_or_default();
    let mut changes = Vec::new();
    let mut relink = false;
    for identity in &held {
        match identity.record {
            GeneanetRecord::MediaLink(_) => match &identity.reference_person {
                None => changes.push(adopt(identity, |i| i.reference_person.clone_from(&key))),
                Some(base) => relink |= Some(base) != key.as_ref(),
            },
            GeneanetRecord::Vignette(_) => {
                changes.extend(box_change(identity, deposit, reference, name.clone()));
            }
            _ => {}
        }
    }
    if relink {
        changes.extend(
            held.iter()
                .map(|identity| removal(identity, deposit, name.clone())),
        );
    }
    let person = key.as_ref().and_then(|k| known.person_of.get(k));
    if let (true, Some(person)) = (held.is_empty() || relink, person) {
        changes.push(Change {
            id: format!("m:l{reference_id}"),
            kind: GeneanetMediaChangeKind::NewLink,
            title: deposit.title.clone(),
            person: name,
            action: Action::NewLink {
                deposit: deposit.id,
                view,
                reference: reference_id,
                person: *person,
                key: key.unwrap_or_default(),
                face: reference.face.clone(),
            },
        });
    }
    changes
}

/// A box redrawn on Geneanet, or never recorded.
fn box_change(
    identity: &GeneanetIdentity,
    deposit: &ManifestDeposit,
    reference: &oxidgene_geneanet::model::ManifestReference,
    person: Option<String>,
) -> Option<Change> {
    let face = reference.face.as_ref()?;
    let now = box_text(face);
    match &identity.reference_box {
        None => Some(adopt(identity, |i| i.reference_box = Some(now))),
        Some(base) if *base != now => Some(Change {
            id: format!("m:b{}", reference.id.unwrap_or_default()),
            kind: GeneanetMediaChangeKind::MovedBox,
            title: deposit.title.clone(),
            person,
            action: Action::MoveBox {
                identity: identity.clone(),
                face: face.clone(),
            },
        }),
        Some(_) => None,
    }
}

/// The references the tree holds that the collection no longer has.
fn removed_references(
    identities: &[GeneanetIdentity],
    present: &HashSet<i64>,
    manifest: &Manifest,
) -> Vec<Change> {
    identities
        .iter()
        .filter(|identity| identity.reference_id.is_some_and(|r| !present.contains(&r)))
        .map(|identity| {
            let title = manifest
                .deposits
                .iter()
                .find(|d| Some(d.id) == identity.deposit_id)
                .and_then(|d| d.title.clone());
            Change {
                id: format!("m:r{}", identity.id),
                kind: GeneanetMediaChangeKind::RemovedLink,
                title,
                person: None,
                action: Action::Remove(identity.clone()),
            }
        })
        .collect()
}

/// Applies the media changes `taken` names; returns how many were applied
/// and how many left alone.
pub(super) async fn apply(
    context: &SyncContext<'_>,
    txn: &impl ConnectionTrait,
    tree_id: Uuid,
    media: &MediaRead,
    taken: &[String],
    warnings: &mut Vec<String>,
) -> Result<(u32, u32), OxidGeneError> {
    let taken: HashSet<&str> = taken.iter().map(String::as_str).collect();
    let (mut applied, mut left) = (0u32, 0u32);
    warnings.extend(media.warnings.iter().cloned());
    let identities = GeneanetRepo::identities_in_tree(txn, tree_id).await?;
    let mut new_deposits = Vec::new();
    for change in &media.changes {
        // A base to record is no change: nothing to ask.
        let adopted = matches!(change.action, Action::Adopt(_));
        if !adopted && !taken.contains(change.id.as_str()) {
            left += 1;
            continue;
        }
        let applier = Applier {
            txn,
            tree_id,
            identities: &identities,
        };
        match &change.action {
            Action::NewDeposit(deposit) => new_deposits.push(*deposit),
            Action::Adopt(identity) => GeneanetRepo::update_identity(txn, identity).await?,
            Action::NewLink { .. } => applier.new_link(&change.action, warnings).await?,
            Action::Remove(identity) => applier.remove(identity).await?,
            Action::MoveBox { identity, face } => applier.move_box(identity, face).await?,
            Action::Transcript { identity, text } => applier.transcript(identity, text).await?,
        }
        applied += u32::from(!adopted);
    }
    if !new_deposits.is_empty() {
        import_new(context, txn, tree_id, media, &new_deposits, warnings).await?;
    }
    Ok((applied, left))
}

/// Writes one media change.
struct Applier<'a, C> {
    txn: &'a C,
    tree_id: Uuid,
    identities: &'a [GeneanetIdentity],
}

impl<C: ConnectionTrait> Applier<'_, C> {
    /// The identity of a deposit's medium: the document, else the page.
    fn medium(&self, deposit: i64, view: Option<i64>) -> Option<&GeneanetIdentity> {
        self.identities.iter().find(|i| {
            matches!(i.record, GeneanetRecord::Media(_))
                && i.deposit_id == Some(deposit)
                && i.view_id == view
        })
    }

    async fn new_link(
        &self,
        action: &Action,
        warnings: &mut Vec<String>,
    ) -> Result<(), OxidGeneError> {
        let Action::NewLink {
            deposit,
            view,
            reference,
            person,
            key,
            face,
        } = action
        else {
            return Ok(());
        };
        let page = self.medium(*deposit, Some(*view));
        let Some(owner) = self.medium(*deposit, None).or(page) else {
            warnings.push(format!("deposit {deposit} is not in the tree"));
            return Ok(());
        };
        let identity = |record| GeneanetIdentity {
            deposit_id: Some(*deposit),
            view_id: Some(*view),
            reference_id: Some(*reference),
            reference_person: Some(key.clone()),
            ..GeneanetIdentity::new(self.tree_id, record)
        };
        let mut inserts = Vec::new();
        let link = MediaLinkRepo::create(
            self.txn,
            Uuid::now_v7(),
            owner.record.id(),
            Some(*person),
            None,
            None,
            None,
            0,
        )
        .await;
        match link {
            Ok(link) => inserts.push(identity(GeneanetRecord::MediaLink(link.id))),
            Err(error @ OxidGeneError::Database(_)) => return Err(error),
            Err(error) => warnings.push(format!("deposit {deposit}: {error}")),
        }
        if let (Some(face), Some(page)) = (face, page)
            && let Some(vignette) =
                import::box_person(self.txn, page.record.id(), face, *person, warnings).await?
        {
            inserts.push(GeneanetIdentity {
                reference_box: Some(box_text(face)),
                ..identity(GeneanetRecord::Vignette(vignette))
            });
        }
        GeneanetRepo::insert_identities(self.txn, inserts).await
    }

    /// A reference removed: its identity, and its link or box unless
    /// another reference holds it.
    async fn remove(&self, identity: &GeneanetIdentity) -> Result<(), OxidGeneError> {
        GeneanetRepo::delete_identities(self.txn, self.tree_id, &[identity.id]).await?;
        let shared = self
            .identities
            .iter()
            .any(|i| i.id != identity.id && i.record == identity.record);
        match identity.record {
            GeneanetRecord::MediaLink(link) if !shared => {
                MediaLinkRepo::delete(self.txn, link).await
            }
            GeneanetRecord::Vignette(vignette) => VignetteRepo::delete(self.txn, vignette).await,
            _ => Ok(()),
        }
    }

    async fn move_box(
        &self,
        identity: &GeneanetIdentity,
        face: &FacePosition,
    ) -> Result<(), OxidGeneError> {
        let GeneanetRecord::Vignette(vignette) = identity.record else {
            return Ok(());
        };
        let current = VignetteRepo::get(self.txn, vignette).await?;
        let page = MediaRepo::get(self.txn, current.media_id).await?;
        let rect = match (page.width, page.height) {
            (Some(width), Some(height)) => face.to_pixels(width, height),
            _ => None,
        };
        if let Some(rect) = rect {
            let patch = VignettePatch {
                rect: Some(rect),
                ..VignettePatch::default()
            };
            VignetteRepo::update(self.txn, vignette, patch).await?;
        }
        let identity = GeneanetIdentity {
            reference_box: Some(box_text(face)),
            ..identity.clone()
        };
        GeneanetRepo::update_identity(self.txn, &identity).await
    }

    /// A page's transcript: the note the import wrote of it, found by its
    /// base's hash, takes the new text; without one a note is written.
    async fn transcript(
        &self,
        identity: &GeneanetIdentity,
        text: &str,
    ) -> Result<(), OxidGeneError> {
        let page = identity.record.id();
        let notes = NoteRepo::list_by_medias(self.txn, self.tree_id, &[page]).await?;
        let previous = notes
            .iter()
            .find(|note| identity.transcript_hash.as_deref() == Some(hash(&note.text).as_str()));
        match previous {
            Some(note) => {
                NoteRepo::update(self.txn, note.id, Some(text.to_owned()), None).await?;
            }
            None => {
                let owner = NoteFilter {
                    media_id: Some(page),
                    ..NoteFilter::default()
                };
                NoteRepo::create(
                    self.txn,
                    Uuid::now_v7(),
                    self.tree_id,
                    text.to_owned(),
                    false,
                    &owner,
                )
                .await?;
            }
        }
        let identity = GeneanetIdentity {
            transcript_hash: Some(hash(text)),
            ..identity.clone()
        };
        GeneanetRepo::update_identity(self.txn, &identity).await
    }
}

/// The persons of the tree identified outside the Geneanet tree, by the key
/// of the name they have.
async fn outside_by_name(
    txn: &impl ConnectionTrait,
    tree_id: Uuid,
) -> Result<HashMap<String, Uuid>, OxidGeneError> {
    let tree = TreeRecords::load(txn, tree_id).await?;
    let identities = GeneanetRepo::identities_in_tree(txn, tree_id).await?;
    let outside = super::link::outside_of(txn, &tree, &identities).await?;
    let names = tree.names.iter().filter(|name| name.is_primary);
    Ok(names
        .filter(|name| outside.contains(&name.person_id))
        .filter_map(|name| {
            let key = geneanet_key(&name.full_surname()?, name.given_names.as_deref()?, 0);
            Some((key, name.person_id))
        })
        .collect())
}

/// Imports the new deposits as the import does, then records the base of
/// their pages' transcripts. The persons they identify outside the tree,
/// left only when the tree takes them ([`MediaSession::plan`]), are the
/// tree's own of that name outside it, or created, and kept local.
async fn import_new(
    context: &SyncContext<'_>,
    txn: &impl ConnectionTrait,
    tree_id: Uuid,
    media: &MediaRead,
    deposits: &[i64],
    warnings: &mut Vec<String>,
) -> Result<(), OxidGeneError> {
    let manifest = Manifest {
        deposits: media
            .manifest
            .deposits
            .iter()
            .filter(|d| deposits.contains(&d.id))
            .cloned()
            .collect(),
        ..media.manifest.clone()
    };
    let names_outside = manifest
        .deposits
        .iter()
        .flat_map(|deposit| &deposit.views)
        .flat_map(|view| &view.references)
        .any(|reference| reference.geneweb_ref.is_none());
    let outside = if names_outside {
        outside_by_name(txn, tree_id).await?
    } else {
        HashMap::new()
    };
    let summary = import::import_synced_media(
        txn,
        context.media,
        tree_id,
        &manifest,
        import::SyncedPersons {
            keys: &media.keys,
            persons: &media.persons,
            outside,
        },
        &media.fetched,
    )
    .await?;
    let kept_local = summary
        .isolated_people
        .iter()
        .map(|person| GeneanetIdentity {
            local_only: true,
            ..GeneanetIdentity::new(tree_id, GeneanetRecord::Person(person.person_id))
        });
    GeneanetRepo::insert_identities(txn, kept_local.collect()).await?;
    warnings.extend(summary.skipped);
    warnings.extend(summary.receipt.warnings);
    for identity in GeneanetRepo::identities_in_tree(txn, tree_id).await? {
        let (GeneanetRecord::Media(_), Some(deposit), Some(view)) =
            (identity.record, identity.deposit_id, identity.view_id)
        else {
            continue;
        };
        let text = manifest
            .deposits
            .iter()
            .find(|d| d.id == deposit)
            .and_then(|d| d.views.iter().find(|v| v.id == view))
            .and_then(|v| v.last_transcript.as_ref())
            .map(|t| t.content.trim().to_owned())
            .filter(|t| !t.is_empty());
        if let Some(text) = text {
            let identity = GeneanetIdentity {
                transcript_hash: Some(hash(&text)),
                ..identity
            };
            GeneanetRepo::update_identity(txn, &identity).await?;
        }
    }
    Ok(())
}
