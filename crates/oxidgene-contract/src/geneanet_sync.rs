//! The synchronisation with the user's own Geneanet tree (docs/api.md,
//! Geneanet synchronisation; docs/geneanet-sync.md).
//!
//! The server never talks to Geneanet: every request runs in the desktop's
//! Geneanet window. A link or a sync is therefore a conversation in steps.
//! The server answers each with a [`GeneanetStep`], the requests the window
//! is to send; the client sends them, and hands their answers back
//! ([`GeneanetAnswer`]); the step after says what to send next, until a step
//! asks for nothing more: the link's matching ([`GeneanetLinkProposal`]) or
//! the sync's review ([`GeneanetReview`]) is then ready.

use chrono::{DateTime, Utc};
use oxidgene_core::id::Id;
use serde::{Deserialize, Serialize};

/// What a request of the window does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlGeneanetRequestKind")
)]
#[serde(rename_all = "snake_case")]
pub enum GeneanetRequestKind {
    /// A `POST` of the saisie API on `gw.geneanet.org`: `url` is its path
    /// with its query, `body` its form body; answered with the answer's
    /// bytes, base64-encoded.
    Saisie,
    /// A page of one of the two histories on `gw.geneanet.org`: `url` is its
    /// path with its query; answered with the page's JSON.
    History,
    /// The media collection, read on `www.geneanet.org` as the import reads
    /// it; answered with the collection's JSON.
    MediaCollection,
    /// A medium's bytes: `url` is absolute, on a Geneanet host; answered
    /// with the bytes, base64-encoded.
    Fetch,
    /// A write of the media API on `www.geneanet.org`: `url` is its path,
    /// `body` its method, fields and files as JSON; answered with the
    /// answer's text, empty when Geneanet answers none.
    Media,
}

/// One request for the window to send.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetRequest")
)]
pub struct GeneanetRequest {
    /// The request's number in the conversation, which its answer repeats.
    pub id: u32,
    pub kind: GeneanetRequestKind,
    /// See [`GeneanetRequestKind`]; empty for the media collection.
    pub url: String,
    /// The form body of a saisie request, the JSON of a media write.
    pub body: Option<String>,
}

/// What the window answered to one request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "GeneanetAnswerInput")
)]
pub struct GeneanetAnswer {
    /// The request's [`GeneanetRequest::id`].
    pub id: u32,
    /// The HTTP status, absent after a network failure.
    #[serde(default)]
    pub status: Option<u16>,
    /// The answer, as [`GeneanetRequestKind`] says.
    #[serde(default)]
    pub data: Option<String>,
    /// What went wrong, for a failed request.
    #[serde(default)]
    pub error: Option<String>,
}

/// The answers of one step's requests.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "GeneanetAnswersInput")
)]
pub struct GeneanetAnswers {
    pub answers: Vec<GeneanetAnswer>,
}

/// What a link or a sync is reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlGeneanetSyncPhase")
)]
#[serde(rename_all = "snake_case")]
pub enum GeneanetSyncPhase {
    /// The two histories, and at a link the tree's configuration.
    Histories,
    /// The indexes of the persons known by their key alone.
    Keys,
    /// The persons and families the histories name: `done` of `total`.
    Records,
    /// The media collection.
    Media,
    /// The new media's bytes: `done` of `total`.
    Fetching,
    /// The record-by-record writes on Geneanet: `done` of `total`
    /// (docs/geneanet-sync.md §9.1).
    Writing,
    /// Nothing more to read: the matching or the review is ready.
    Ready,
}

/// Why a link or a sync stopped. The client words it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlGeneanetSyncFailure")
)]
#[serde(rename_all = "snake_case")]
pub enum GeneanetSyncFailure {
    /// Geneanet answered as to someone signed out (401, 403).
    SignedOut,
    /// The base is locked by another write (409).
    Locked,
    /// Another HTTP error, or a network failure.
    Http,
    /// Geneanet answered a request with something other than its answer:
    /// the mode was refused or renamed (docs/geneanet-sync.md §12, V10).
    Refused,
    /// The window is signed in to another account than the linked tree's:
    /// a Geneanet account holds one tree.
    WrongTree,
    /// The tree of the account the window is signed in to is already
    /// linked to another tree: an account's one tree is linked to one tree
    /// at a time (docs/geneanet-sync.md §5).
    LinkedElsewhere,
    /// No link or sync is under way: the server restarted, or another one
    /// replaced it.
    NoSession,
    /// The Geneanet tree cannot be replaced yet: no review is held from a
    /// sync, or the one held lists changes for OxidGene, which the
    /// replacement would lose (docs/geneanet-sync.md §9.2).
    ReviewPending,
    /// The Geneanet tree is being replaced: the tree is linked again after
    /// the replacement, or the replacement cancelled, before it syncs.
    ReplacementPending,
}

/// The next requests of a link or a sync, or its end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetStep")
)]
pub struct GeneanetStep {
    pub phase: GeneanetSyncPhase,
    /// What is read so far of the phase's records or media.
    pub done: u32,
    /// How many the phase reads; 0 when not known.
    pub total: u32,
    /// What the window sends next; none once the phase is
    /// [`GeneanetSyncPhase::Ready`] or the conversation failed.
    pub requests: Vec<GeneanetRequest>,
    /// Why the conversation stopped, which ends it.
    pub failure: Option<GeneanetSyncFailure>,
}

/// Whether and how a tree is linked.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetStatus")
)]
pub struct GeneanetStatus {
    pub linked: bool,
    /// The GeneWeb base name of the Geneanet tree.
    pub base: Option<String>,
    /// When the last synchronisation ended.
    pub synced_at: Option<DateTime<Utc>>,
    /// The persons and families the user chose to send to Geneanet, not
    /// sent yet.
    pub waiting: u32,
    /// The media writes the user chose, not sent yet
    /// (docs/geneanet-sync.md §10.3).
    pub waiting_media: u32,
    /// Whether a review is held, to show again until the next sync.
    pub review: bool,
    /// Whether the Geneanet tree can be replaced now: a review is held
    /// that lists nothing for OxidGene, and no replacement is pending
    /// (docs/geneanet-sync.md §9.2).
    pub can_replace: bool,
    /// When OxidGene handed the user the file replacing the Geneanet tree,
    /// until the link after the replacement or its cancellation.
    pub replaced_at: Option<DateTime<Utc>>,
    /// Whether OxidGene writes its changes on Geneanet record by record,
    /// a switch the user turns on themselves (docs/geneanet-sync.md §11.1).
    pub record_writes: bool,
    /// Whether a sync imports the persons Geneanet's media name outside
    /// the tree, and the media that show only them; off, it leaves them
    /// out (docs/geneanet-sync.md §10.1).
    pub outside_tree: bool,
    /// The waiting records the last writes left unwritten, and why
    /// (docs/geneanet-sync.md §9.1).
    pub refused: Vec<GeneanetRefusal>,
}

/// A waiting record the record-by-record writes left unwritten.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetRefusal")
)]
pub struct GeneanetRefusal {
    /// The person, family or medium in the tree; its last state once
    /// deleted.
    pub entity_id: Id,
    /// A person's name and years, a family's two spouses.
    pub label: String,
    /// Why it was left.
    pub reason: GeneanetRefusalReason,
    /// Geneanet's own words, when it refused the write.
    pub message: Option<String>,
}

/// Why a waiting record was left unwritten.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlGeneanetRefusalReason")
)]
#[serde(rename_all = "snake_case")]
pub enum GeneanetRefusalReason {
    /// Geneanet refused the write.
    Geneanet,
    /// The record names a person Geneanet does not hold yet.
    NotOnGeneanet,
    /// A family's spouses changed, which no write of the family makes.
    SpousesChanged,
    /// A person to delete still has families on Geneanet.
    FamiliesRemain,
    /// A family to create has one spouse only.
    OneSpouse,
}

/// What starts the replacement of the Geneanet tree.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "GeneanetPushInput")
)]
pub struct GeneanetPushStart {
    /// The Geneanet tree's export kept before the replacement, a `.gw` file
    /// or the ZIP archive Geneanet downloads it in, base64-encoded: read
    /// again, to say how many persons the replacement replaces.
    #[serde(default)]
    pub backup_base64: Option<String>,
}

/// The file that replaces the Geneanet tree, or why there is none
/// (docs/geneanet-sync.md §9.2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetPush")
)]
pub struct GeneanetPush {
    /// The tree as a GeneWeb `.gw` file, each person under their GeneWeb
    /// key, for the user to send with Geneanet's "Remplacer l'arbre";
    /// `None` when refused.
    pub gw: Option<String>,
    /// The name to save it under.
    pub file_name: Option<String>,
    /// How many persons the file holds.
    pub persons: u32,
    /// How many the backup of the Geneanet tree holds, when one was given.
    pub persons_on_geneanet: Option<u32>,
    /// What the file could not hold, one line each.
    pub warnings: Vec<String>,
    /// Why there is no file.
    pub failure: Option<GeneanetSyncFailure>,
}

/// What starts a link: the Geneanet tree's GeneWeb export and what the
/// window read of the tree's page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "GeneanetLinkInput")
)]
pub struct GeneanetLinkStart {
    /// The `.gw` file, or the ZIP archive Geneanet downloads it in,
    /// base64-encoded.
    pub gw_base64: String,
    pub file_name: String,
    /// The GeneWeb base name.
    pub base: String,
    /// The base's Sosa reference (`indexZ`), when the page gave it.
    #[serde(default)]
    pub sosa_reference: Option<i32>,
}

/// A person of one side that the matching did not pair.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetUnmatched")
)]
pub struct GeneanetUnmatched {
    /// The remote person's GeneWeb key; `None` for a local person, and for
    /// a remote person GeneWeb names by no key (`? ?`), which can only be
    /// created in the tree.
    pub key: Option<String>,
    /// The local person; `None` for a remote person.
    pub person_id: Option<Id>,
    /// Their name and years, as the matching read them.
    pub label: String,
}

/// The matching of a link (docs/geneanet-sync.md §5, step 3).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetLinkProposal")
)]
pub struct GeneanetLinkProposal {
    /// The GeneWeb base name the link records.
    pub base: String,
    /// Persons of the export.
    pub remote_count: u32,
    /// Matched by the identity an import recorded.
    pub by_identity: u32,
    /// Matched by their key, years and parents.
    pub by_key: u32,
    /// Matched by their place among the families.
    pub by_structure: u32,
    /// The export's persons left unmatched: created in the tree unless
    /// matched by hand.
    pub remote_unmatched: Vec<GeneanetUnmatched>,
    /// The tree's persons left unmatched: waiting to be created on Geneanet
    /// unless matched by hand or kept local.
    pub local_unmatched: Vec<GeneanetUnmatched>,
    /// The tree's persons Geneanet identifies on its media outside its
    /// tree, which an import of its media created: no person of the
    /// export, kept in OxidGene only (docs/geneanet-sync.md §5, step 3).
    pub outside_tree: u32,
}

/// A remote person matched by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "GeneanetManualMatchInput")
)]
pub struct GeneanetManualMatch {
    pub key: String,
    pub person_id: Id,
}

/// The reader's choices on the matching, which record the link.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "GeneanetLinkChoicesInput")
)]
#[serde(default)]
pub struct GeneanetLinkChoices {
    /// Remote persons matched by hand to a person of the tree.
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub matches: Vec<GeneanetManualMatch>,
    /// Local persons left out of the synchronisation.
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub local_only: Vec<Id>,
}

/// One side of the synchronisation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlGeneanetSide")
)]
#[serde(rename_all = "snake_case")]
pub enum GeneanetSide {
    Oxidgene,
    Geneanet,
}

/// What a changed field or element does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlGeneanetChangeKind")
)]
#[serde(rename_all = "snake_case")]
pub enum GeneanetChangeKind {
    /// Changed in OxidGene only: waits to be sent to Geneanet.
    ToGeneanet,
    /// Changed on Geneanet only: applied to OxidGene.
    ToOxidgene,
    /// Changed alike on both sides.
    Same,
    /// Changed differently on both sides: the reader settles it.
    Conflict,
}

/// What became of a record as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlGeneanetRecordChange")
)]
#[serde(rename_all = "snake_case")]
pub enum GeneanetRecordChange {
    /// Changed on one side or both.
    Changed,
    /// Created on Geneanet: created in OxidGene once confirmed.
    CreatedOnGeneanet,
    /// Created in OxidGene: waits to be created on Geneanet.
    CreatedInOxidgene,
    /// Deleted on Geneanet: deleted in OxidGene once confirmed.
    DeletedOnGeneanet,
    /// Deleted in OxidGene: waits to be deleted on Geneanet.
    DeletedInOxidgene,
    /// Merged into another person on Geneanet.
    MergedOnGeneanet,
}

/// A person or a family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlGeneanetRecordKind")
)]
#[serde(rename_all = "snake_case")]
pub enum GeneanetRecordKind {
    Person,
    Family,
}

/// One changed field or list element of a record, with its three values
/// as text, `None` where it is absent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetReviewLine")
)]
pub struct GeneanetReviewLine {
    /// Where, as `field`, `list[element]` or `list[element].field`; empty
    /// for the whole record.
    pub path: String,
    /// The field's name, the last part of `path` without its element.
    pub field: String,
    pub kind: GeneanetChangeKind,
    /// Each side's value as text; an event without its type, which
    /// `*_event` gives.
    pub base: Option<String>,
    pub oxidgene: Option<String>,
    pub geneanet: Option<String>,
    /// The type of each side's value when it is an event or an event's
    /// type, which the reader's language names.
    #[serde(default)]
    pub base_event: Option<GeneanetEventLabel>,
    #[serde(default)]
    pub oxidgene_event: Option<GeneanetEventLabel>,
    #[serde(default)]
    pub geneanet_event: Option<GeneanetEventLabel>,
    /// The event the changed field belongs to: a note, a date, a place, a
    /// source or the witnesses of an event.
    #[serde(default)]
    pub of_event: Option<GeneanetEventOf>,
}

/// The event a line's field belongs to: its type and date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetEventOf")
)]
pub struct GeneanetEventOf {
    pub event: GeneanetEventLabel,
    /// Its date, in the columns an event stores it in.
    pub date_value: Option<String>,
    pub date_value2: Option<String>,
    pub date_qualifier: oxidgene_core::enums::DateQualifier,
    pub calendar: oxidgene_core::enums::Calendar,
}

/// An event's type in a line of the review: OxidGene's type, and the
/// description of an event of no type of OxidGene's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetEventLabel")
)]
pub struct GeneanetEventLabel {
    pub event_type: oxidgene_core::enums::EventType,
    pub description: Option<String>,
}

/// A person or a family that changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetReviewRecord")
)]
pub struct GeneanetReviewRecord {
    /// The record's id in the review, which a resolution names.
    pub id: String,
    pub kind: GeneanetRecordKind,
    pub change: GeneanetRecordChange,
    /// The person's name and years, or the spouses' names.
    pub label: String,
    /// The local person or family, when it exists.
    pub entity_id: Option<Id>,
    /// Whether both sides changed the same thing, or one deleted what the
    /// other changed: either direction gives up a change.
    pub conflict: bool,
    /// Whether it can go to OxidGene: Geneanet has something it has not.
    pub to_oxidgene: bool,
    /// Whether it can go to Geneanet: OxidGene has something it has not.
    pub to_geneanet: bool,
    /// Whether the user already chose to send it, and it is not sent yet.
    pub chosen: bool,
    /// Whether OxidGene changed it again while the review was open: its
    /// lines were read again.
    pub marked: bool,
    /// The editor and date of its newest Geneanet history entry.
    pub editor: Option<String>,
    pub edited_at: Option<DateTime<Utc>>,
    pub lines: Vec<GeneanetReviewLine>,
}

/// What changed in a medium on Geneanet (docs/geneanet-sync.md §10.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlGeneanetMediaChangeKind")
)]
#[serde(rename_all = "snake_case")]
pub enum GeneanetMediaChangeKind {
    /// A new deposit, imported with its links.
    NewMedium,
    /// A new reference of a known page: a new link, boxed when it is.
    NewLink,
    /// A reference removed: its link or box removed.
    RemovedLink,
    /// A box redrawn.
    MovedBox,
    /// A page's transcript changed.
    Transcript,
}

/// One media change from Geneanet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetMediaChange")
)]
pub struct GeneanetMediaChange {
    /// The change's id in the review, which a postponement names.
    pub id: String,
    pub kind: GeneanetMediaChangeKind,
    /// The medium's title on Geneanet.
    pub title: Option<String>,
    /// The person concerned, by name, as Geneanet names them.
    pub person: Option<String>,
    /// The persons and families of the tree it is about, none when it shows
    /// nobody of the tree.
    pub records: Vec<GeneanetMediaRecord>,
}

/// A person or a family of the tree a medium of the review is about
/// (docs/geneanet-sync.md §10.3): one it is linked to or shows, or whose
/// event it is linked to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetMediaRecord")
)]
pub struct GeneanetMediaRecord {
    /// The id the record has in the review, [`GeneanetReviewRecord::id`],
    /// whether or not it is listed there.
    pub record: String,
    pub kind: GeneanetRecordKind,
    pub entity_id: Id,
    /// The person's name and years, or the spouses' names.
    pub label: String,
    /// The events of the record the medium is linked to.
    pub events: Vec<GeneanetEventOf>,
}

/// A medium of the tree Geneanet does not hold, which the user may choose
/// to send there (docs/geneanet-sync.md §10.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetUnsentMedium")
)]
pub struct GeneanetUnsentMedium {
    /// The medium in the tree.
    pub media_id: Id,
    /// Its title, else its file's name.
    pub title: String,
    /// The persons and families Geneanet holds that it is about.
    pub records: Vec<GeneanetMediaRecord>,
    /// How many pages would be sent.
    pub pages: u32,
    /// Whether the user already chose to send it, and it is not sent yet.
    pub chosen: bool,
}

/// A medium Geneanet holds whose links, boxes or transcripts OxidGene
/// changed: sent only once the user chooses it (docs/geneanet-sync.md
/// §10.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetChangedMedium")
)]
pub struct GeneanetChangedMedium {
    /// The medium in the tree.
    pub media_id: Id,
    /// Its title, else its file's name.
    pub title: String,
    /// The persons and families Geneanet holds that it is about.
    pub records: Vec<GeneanetMediaRecord>,
    /// How many writes would send its changes.
    pub changes: u32,
    /// Whether the user already chose to send them, and they are not sent
    /// yet.
    pub chosen: bool,
}

/// A deposit of Geneanet's whose medium was deleted in OxidGene: deleted
/// there only once the user confirms it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetOrphanDeposit")
)]
pub struct GeneanetOrphanDeposit {
    /// The deposit's id in the review, which a confirmation names.
    pub id: String,
    /// Its title on Geneanet.
    pub title: Option<String>,
}

/// The review of a sync (docs/ui-settings.md §10b).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetReview")
)]
pub struct GeneanetReview {
    /// The records that changed, the conflicts first. None is applied
    /// unless the user gives it a direction.
    pub records: Vec<GeneanetReviewRecord>,
    /// The media changes from Geneanet, none taken unless chosen.
    pub media: Vec<GeneanetMediaChange>,
    /// The media Geneanet does not hold, none sent unless chosen.
    #[serde(default)]
    pub unsent_media: Vec<GeneanetUnsentMedium>,
    /// The media Geneanet holds that OxidGene changed, none sent unless
    /// chosen.
    #[serde(default)]
    pub changed_media: Vec<GeneanetChangedMedium>,
    /// The deposits whose medium was deleted in OxidGene, none deleted
    /// unless confirmed.
    #[serde(default)]
    pub orphan_deposits: Vec<GeneanetOrphanDeposit>,
    /// Links of the media history to Geneanet's indexed records, for
    /// information (§10.4).
    pub indexed_records: u32,
    /// What the sync read from Geneanet (docs/geneanet-sync.md §6.2).
    #[serde(default)]
    pub read: GeneanetRead,
}

/// What a sync read from Geneanet, so that a review listing nothing says
/// what it compared (docs/geneanet-sync.md §6.2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetRead")
)]
pub struct GeneanetRead {
    /// Where the edit history was read back to: the date of the cursor the
    /// sync started from; none when the history was read whole.
    pub since: Option<DateTime<Utc>>,
    /// The new entries of the edit history.
    pub edit_entries: u32,
    /// The new entries of the media history.
    pub media_entries: u32,
    /// The persons read.
    pub persons: u32,
    /// The families read.
    pub families: u32,
    /// The persons the edit history names that Geneanet did not find by
    /// their key, by that key (`n|p|oc`): not read, and read again at the
    /// next sync, whose history starts before them.
    pub not_found: Vec<String>,
}

/// The reader's choice on one record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "GeneanetFieldChoiceInput")
)]
pub struct GeneanetFieldChoice {
    pub path: String,
    pub side: GeneanetSide,
}

/// The direction the reader gave one record. A record without one is left
/// as it is on both sides, and comes back at the next sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "GeneanetResolutionInput")
)]
pub struct GeneanetResolution {
    /// The record's [`GeneanetReviewRecord::id`].
    pub record: String,
    /// The side whose changes go to the other: `geneanet` brings the
    /// record to OxidGene, `oxidgene` sends it to Geneanet. A conflict
    /// `fields` does not name keeps this side.
    #[serde(default)]
    pub side: Option<GeneanetSide>,
    /// The side each conflict keeps.
    #[serde(default)]
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub fields: Vec<GeneanetFieldChoice>,
}

/// What Apply sends: every choice of the review. What it does not name is
/// left as it is, a choice of an earlier review not sent yet included.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "GeneanetApplyInput")
)]
#[serde(default)]
pub struct GeneanetApply {
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub resolutions: Vec<GeneanetResolution>,
    /// The media changes of Geneanet to take, of
    /// [`GeneanetReview::media`].
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub take_media: Vec<String>,
    /// The media to send to Geneanet, of [`GeneanetReview::unsent_media`]
    /// and [`GeneanetReview::changed_media`].
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub send_media: Vec<Id>,
    /// The deposits to delete on Geneanet, of
    /// [`GeneanetReview::orphan_deposits`].
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub delete_deposits: Vec<String>,
}

/// What Apply did, or why it did nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGeneanetReceipt")
)]
pub struct GeneanetReceipt {
    /// Nothing was applied: OxidGene changed records of the plan while the
    /// review was open, and the review, read again, marks them.
    pub review_changed: bool,
    /// Persons created, changed and deleted in OxidGene.
    pub persons_created: u32,
    pub persons_changed: u32,
    pub persons_deleted: u32,
    /// Families created, changed and deleted in OxidGene.
    pub families_created: u32,
    pub families_changed: u32,
    pub families_deleted: u32,
    /// Media changes applied in OxidGene.
    pub media_changes: u32,
    /// Records chosen to be sent to Geneanet.
    pub waiting: u32,
    /// Media writes chosen to be sent to Geneanet.
    pub waiting_media: u32,
    /// Records and media changes of Geneanet left as they were.
    pub untouched: u32,
    /// Whether the Geneanet tree can now be replaced: nothing Geneanet
    /// changed was left out, which the replacement would lose.
    pub can_replace: bool,
    /// What could not be applied, one line each.
    pub warnings: Vec<String>,
}
