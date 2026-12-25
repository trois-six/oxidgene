//! Reading Geneanet's two histories (docs/geneanet-sync.md §6.2).
//!
//! The edit history (`/my-tree/api/history/editing`) and the media history
//! (`/my-tree/api/history/media`) are JSON, newest first, paged by offset
//! with no date filter ([`crate::script::ipc_history`] reads one page).
//! [`Scan`] walks the pages from the newest back to the cursor the last sync
//! stored and says when to stop; [`group_edits`] and [`group_media`] turn the
//! new entries into the records to read.
//!
//! The edit history dates its entries with their offset and its cursor keeps
//! them in UTC; the media history writes Geneanet's local time without an
//! offset and its cursor keeps it as written. Either way an entry's date is
//! a [`NaiveDateTime`] by the time it is compared.

use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta};
use serde::{Deserialize, Deserializer};

use crate::key::RemoteKey;

/// The entries one history request asks for, the website's own page size.
pub const PAGE_SIZE: u32 = 25;

/// The newest entry a sync read of one history: its date and how many
/// entries of that date it read (`geneanet_link.*_cursor_at` and
/// `*_cursor_count`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    /// UTC for the edit history, Geneanet's local time for the media history.
    pub at: NaiveDateTime,
    /// How many entries dated `at` the sync read.
    pub count: u32,
}

/// The cursor that makes the next walk read again `entries[position]` and
/// every newer entry: what is stored when the reader postpones the record
/// that entry names (docs/geneanet-sync.md §8.2), so that it comes back at
/// the next sync.
///
/// `entries` are a finished scan's, newest first, and `stored` the cursor
/// the scan started from. The cursor counts the entries of its date already
/// read, which are the oldest of that date: here those after `position` in
/// `entries`, and, when the date is the stored cursor's, the ones the
/// stored cursor counted. The stored cursor when `position` is past the
/// end.
pub fn cursor_before<E: Dated>(
    entries: &[E],
    position: usize,
    stored: Option<Cursor>,
) -> Option<Cursor> {
    let Some(entry) = entries.get(position) else {
        return stored;
    };
    let at = entry.at();
    let later = entries[position + 1..]
        .iter()
        .filter(|other| other.at() == at)
        .count();
    let before = stored
        .filter(|cursor| cursor.at == at)
        .map_or(0, |c| c.count);
    Some(Cursor {
        at,
        count: u32::try_from(later)
            .unwrap_or(u32::MAX)
            .saturating_add(before),
    })
}

/// An entry of either history, by its date.
pub trait Dated {
    /// The date the cursor compares.
    fn at(&self) -> NaiveDateTime;
}

/// One page of a history, as the JSON has it.
#[derive(Clone, Debug, Deserialize)]
pub struct Page<E> {
    /// The entries, newest first.
    pub elements: Vec<E>,
    /// How many entries the whole history holds, when the page says.
    #[serde(default)]
    pub total_elements: Option<u64>,
}

/// What [`Scan::feed`] asks for next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Read the page starting at this offset.
    Next {
        /// The `offset` of the next request.
        offset: u32,
    },
    /// Every new entry has been read.
    Done,
}

/// What a finished scan found.
#[derive(Clone, Debug, PartialEq)]
pub struct Scanned<E> {
    /// The entries after the cursor, newest first.
    pub entries: Vec<E>,
    /// The cursor to store once the sync is applied: the newest entry read,
    /// or the stored one when the history had nothing at all.
    pub cursor: Option<Cursor>,
}

/// The walk of one history back to its cursor, fed one page at a time.
///
/// With a cursor, an entry is new when it is dated after the cursor, or of
/// the cursor's date and newer than the `count` entries of that date the
/// last sync read: entries of one second keep their order, the newest
/// first, so those are the first of that date. The walk stops at the first
/// entry older than the cursor, or at the end of the history.
///
/// Without a cursor (the link, §5) nothing is new: the walk only counts the
/// entries of the newest date, the starting cursor.
///
/// The media history's dates are local time: across the autumn's change of
/// time an entry of the repeated hour may look older than one before it,
/// and the walk then stops there. The entries it misses are of the minutes
/// before the cursor's, and the media collection that follows (§10.1)
/// compares everything anyway.
#[derive(Clone, Debug)]
pub struct Scan<E> {
    cursor: Option<Cursor>,
    limit: u32,
    read: u32,
    newer: Vec<E>,
    at_cursor: Vec<E>,
    newest: Option<Cursor>,
    done: bool,
}

impl<E: Dated> Scan<E> {
    /// A walk from the newest entry back to `cursor`, reading pages of
    /// `limit` entries.
    pub fn new(cursor: Option<Cursor>, limit: u32) -> Self {
        Self {
            cursor,
            limit: limit.max(1),
            read: 0,
            newer: Vec::new(),
            at_cursor: Vec::new(),
            newest: None,
            done: false,
        }
    }

    /// The offset of the first page.
    pub fn first(&self) -> Step {
        Step::Next { offset: 0 }
    }

    /// Takes the next page and says what to read after it.
    pub fn feed(&mut self, page: Page<E>) -> Step {
        let length = u32::try_from(page.elements.len()).unwrap_or(u32::MAX);
        for entry in page.elements {
            if self.done {
                break;
            }
            self.take(entry);
        }
        self.read = self.read.saturating_add(length);
        let exhausted = length < self.limit
            || page
                .total_elements
                .is_some_and(|total| u64::from(self.read) >= total);
        if exhausted {
            self.done = true;
        }
        if self.done {
            Step::Done
        } else {
            Step::Next { offset: self.read }
        }
    }

    fn take(&mut self, entry: E) {
        let at = entry.at();
        match &mut self.newest {
            None => self.newest = Some(Cursor { at, count: 1 }),
            Some(newest) if newest.at == at => newest.count += 1,
            Some(_) => {}
        }
        match self.cursor {
            Some(cursor) if at > cursor.at => self.newer.push(entry),
            Some(cursor) if at == cursor.at => self.at_cursor.push(entry),
            Some(_) => self.done = true,
            None => {
                if self.newest.is_some_and(|newest| at < newest.at) {
                    self.done = true;
                }
            }
        }
    }

    /// The new entries, newest first, and the cursor to store.
    pub fn finish(self) -> Scanned<E> {
        let mut entries = self.newer;
        if let Some(cursor) = self.cursor {
            let seen = usize::try_from(cursor.count).unwrap_or(usize::MAX);
            let fresh = self.at_cursor.len().saturating_sub(seen);
            entries.extend(self.at_cursor.into_iter().take(fresh));
        }
        Scanned {
            entries,
            cursor: self.newest.or(self.cursor),
        }
    }
}

/// An edit history entry's `modification_type`, `ModificationType` of the
/// plugin's `api.proto`; a number it does not list is kept as it came.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EditKind {
    PersonAdded,
    PersonModified,
    PersonDeleted,
    PersonMerged,
    ImageReceived,
    ImageDeleted,
    FamilyAdded,
    FamilyModified,
    FamilyDeleted,
    FamilyInverted,
    FamilyMerged,
    ChangedChildrenNames,
    ParentsAdded,
    NotesModified,
    PlaceModified,
    SourceModified,
    OccupationModified,
    /// A value `api.proto` does not have.
    Other(i64),
}

impl EditKind {
    /// Every kind `api.proto` lists, with its number.
    pub const KNOWN: [(i64, Self); 17] = [
        (1, Self::PersonAdded),
        (2, Self::PersonModified),
        (3, Self::PersonDeleted),
        (4, Self::PersonMerged),
        (5, Self::ImageReceived),
        (6, Self::ImageDeleted),
        (7, Self::FamilyAdded),
        (8, Self::FamilyModified),
        (9, Self::FamilyDeleted),
        (10, Self::FamilyInverted),
        (11, Self::FamilyMerged),
        (12, Self::ChangedChildrenNames),
        (13, Self::ParentsAdded),
        (14, Self::NotesModified),
        (15, Self::PlaceModified),
        (16, Self::SourceModified),
        (17, Self::OccupationModified),
    ];

    /// The kind of a `modification_type` number.
    pub fn from_number(number: i64) -> Self {
        Self::KNOWN
            .iter()
            .find(|(known, _)| *known == number)
            .map_or(Self::Other(number), |(_, kind)| *kind)
    }

    /// Whether it is a family's change, listed under one of its spouses.
    #[must_use]
    pub fn is_family(self) -> bool {
        matches!(
            self,
            Self::FamilyAdded
                | Self::FamilyModified
                | Self::FamilyDeleted
                | Self::FamilyInverted
                | Self::FamilyMerged
                | Self::ChangedChildrenNames
                | Self::ParentsAdded
        )
    }
}

impl<'de> Deserialize<'de> for EditKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        i64::deserialize(deserializer).map(Self::from_number)
    }
}

/// The person an entry of either history names, by key; the other fields
/// of the JSON (names, years, places, spouses) are not read.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct HistoryPerson {
    /// The folded surname.
    pub n: String,
    /// The folded first name.
    pub p: String,
    /// The occurrence, a number or a numeral, absent for zero.
    #[serde(default, deserialize_with = "occurrence")]
    pub oc: u32,
    /// Whether the person is still in the base; absent in the media
    /// history, where it reads as present.
    #[serde(default = "present")]
    pub exists: bool,
}

impl HistoryPerson {
    /// The person's key, folded again as every key is.
    pub fn key(&self) -> RemoteKey {
        RemoteKey::folded(&self.n, &self.p, self.oc)
    }
}

fn present() -> bool {
    true
}

fn occurrence<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Occurrence {
        Number(i64),
        Text(String),
    }
    Ok(match Option::<Occurrence>::deserialize(deserializer)? {
        Some(Occurrence::Number(number)) => u32::try_from(number).unwrap_or(0),
        Some(Occurrence::Text(text)) => text.trim().parse().unwrap_or(0),
        None => 0,
    })
}

/// An entry of the edit history.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct EditEntry {
    /// What changed.
    pub modification_type: EditKind,
    /// The account that made the change.
    #[serde(default)]
    pub editor: String,
    /// When, in UTC, from the date with its offset Geneanet writes.
    #[serde(deserialize_with = "utc")]
    pub date: NaiveDateTime,
    /// The person the change is listed under; a family's change is listed
    /// under one of its spouses.
    #[serde(default)]
    pub person: Option<HistoryPerson>,
}

impl Dated for EditEntry {
    fn at(&self) -> NaiveDateTime {
        self.date
    }
}

fn utc<'de, D: Deserializer<'de>>(deserializer: D) -> Result<NaiveDateTime, D::Error> {
    let text = String::deserialize(deserializer)?;
    DateTime::parse_from_rfc3339(text.trim())
        .map(|date| date.naive_utc())
        .map_err(serde::de::Error::custom)
}

/// A media history entry's `modification_type`: the values observed, and
/// any other kept as it came.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum MediaKind {
    AddMediaPortrait,
    AddRegistre,
    DeleteRegistre,
    AddReleveAncestry,
    AddMonument,
    /// A value not observed yet.
    Other(String),
}

impl<'de> Deserialize<'de> for MediaKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(match text.as_str() {
            "ADD_MEDIA_PORTRAIT" => Self::AddMediaPortrait,
            "ADD_REGISTRE" => Self::AddRegistre,
            "DELETE_REGISTRE" => Self::DeleteRegistre,
            "ADD_RELEVE_ANCESTRY" => Self::AddReleveAncestry,
            "ADD_MONUMENT" => Self::AddMonument,
            _ => Self::Other(text),
        })
    }
}

/// An entry of the media history.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MediaEntry {
    /// What changed.
    pub modification_type: MediaKind,
    /// The account that made the change.
    #[serde(default)]
    pub editor: String,
    /// When, in Geneanet's local time as written.
    #[serde(deserialize_with = "local")]
    pub date: NaiveDateTime,
    /// The person whose media changed.
    #[serde(default)]
    pub person: Option<HistoryPerson>,
}

impl Dated for MediaEntry {
    fn at(&self) -> NaiveDateTime {
        self.date
    }
}

fn local<'de, D: Deserializer<'de>>(deserializer: D) -> Result<NaiveDateTime, D::Error> {
    let text = String::deserialize(deserializer)?;
    NaiveDateTime::parse_from_str(text.trim(), "%Y-%m-%d %H:%M:%S")
        .map_err(serde::de::Error::custom)
}

/// The records the new edit history entries name, each key once, in the
/// order of its newest entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditChanges {
    /// Persons to read with `API_EDIT_PERSON`: added, modified, merged into,
    /// or whose image, occupation, notes, place or source changed. A key
    /// without an index yet is first found with `API_GRAPH_TREE_V2`.
    pub persons: Vec<RemoteKey>,
    /// Persons under whom a family changed: their families are read with
    /// `API_EDIT_FAMILY` (the person's `families` give the indexes).
    pub families: Vec<RemoteKey>,
    /// Known persons the history deleted: not read, their absence is the
    /// change.
    pub deleted: Vec<RemoteKey>,
    /// Persons the history lists as merged (`person merged`), also in
    /// `persons`: the merge is proposed in OxidGene (§8.1).
    pub merged: Vec<RemoteKey>,
    /// Known keys that no longer exist without a deletion: one half of a
    /// rename (§6.3), whose other half is in `unknown`.
    pub vanished: Vec<RemoteKey>,
    /// Keys that exist and no identity names yet, also in `persons`:
    /// persons created on Geneanet, or the new keys of renamed ones.
    pub unknown: Vec<RemoteKey>,
    /// The kinds of shared strings changed (§6.2, last paragraph), which
    /// name no record.
    pub strings: StringChanges,
}

/// Which shared strings the history says changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StringChanges {
    /// `notes modified`.
    pub notes: bool,
    /// `place modified`.
    pub places: bool,
    /// `source modified`.
    pub sources: bool,
}

impl StringChanges {
    /// Whether any changed.
    pub fn any(self) -> bool {
        self.notes || self.places || self.sources
    }
}

/// Groups new edit history entries into the records to read. `known` says
/// whether a key is one an identity of the tree holds.
pub fn group_edits(entries: &[EditEntry], known: impl Fn(&RemoteKey) -> bool) -> EditChanges {
    let mut changes = EditChanges::default();
    for entry in entries {
        match entry.modification_type {
            EditKind::NotesModified => changes.strings.notes = true,
            EditKind::PlaceModified => changes.strings.places = true,
            EditKind::SourceModified => changes.strings.sources = true,
            _ => {}
        }
        let Some(person) = &entry.person else {
            continue;
        };
        let key = person.key();
        let deleted = || {
            entries.iter().any(|other| {
                other.modification_type == EditKind::PersonDeleted
                    && other.person.as_ref().is_some_and(|p| p.key() == key)
            })
        };
        if !person.exists {
            if known(&key) {
                let list = if deleted() {
                    &mut changes.deleted
                } else {
                    &mut changes.vanished
                };
                push_once(list, &key);
            }
            continue;
        }
        if !known(&key) {
            push_once(&mut changes.unknown, &key);
        }
        if entry.modification_type == EditKind::PersonMerged {
            push_once(&mut changes.merged, &key);
        }
        let list = if entry.modification_type.is_family() {
            &mut changes.families
        } else {
            &mut changes.persons
        };
        push_once(list, &key);
    }
    changes
}

/// The persons whose media the new media history entries say changed, each
/// once, in the order of their newest entry.
pub fn group_media(entries: &[MediaEntry]) -> Vec<RemoteKey> {
    let mut persons = Vec::new();
    for person in entries.iter().filter_map(|entry| entry.person.as_ref()) {
        push_once(&mut persons, &person.key());
    }
    persons
}

fn push_once(list: &mut Vec<RemoteKey>, key: &RemoteKey) {
    if !list.contains(key) {
        list.push(key.clone());
    }
}

/// What the name of a GeneWeb export says, as Geneanet names it:
/// `<base>_<YYYY-MM-DD>.gw`, the base and the day of the export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportName {
    /// The GeneWeb base name.
    pub base: String,
    /// The day Geneanet wrote the export.
    pub day: NaiveDate,
}

/// The base and the day a GeneWeb export's file name gives, when it is
/// Geneanet's: `<base>_<YYYY-MM-DD>.gw`, the extension in any case, and the
/// ` (1)` a browser adds to a second download of one name tolerated.
pub fn export_name(file_name: &str) -> Option<ExportName> {
    let stem = file_name
        .len()
        .checked_sub(3)
        .filter(|&at| file_name.is_char_boundary(at))
        .filter(|&at| file_name[at..].eq_ignore_ascii_case(".gw"))
        .map(|at| &file_name[..at])?;
    let stem = match stem.strip_suffix(')').and_then(|s| s.rsplit_once(" (")) {
        Some((name, copy)) if !copy.is_empty() && copy.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => stem,
    };
    let (base, day) = stem.rsplit_once('_')?;
    let day = NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    let valid = !base.is_empty()
        && base
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    valid.then(|| ExportName {
        base: base.to_owned(),
        day,
    })
}

/// The cursors of both histories from which a walk reads every entry since
/// the start of `day`, the day of an export (docs/geneanet-sync.md §5): the
/// edit history's, in UTC, two hours before the day's midnight, which is
/// the midnight of Geneanet's local time, summer or winter; the media
/// history's, in that local time, at midnight. An entry the export already
/// holds is read again for nothing: it agrees with the base.
pub fn since_day(day: NaiveDate) -> (Cursor, Cursor) {
    let midnight = day.and_time(NaiveTime::MIN);
    let editing = Cursor {
        at: midnight - TimeDelta::hours(2),
        count: 0,
    };
    let media = Cursor {
        at: midnight,
        count: 0,
    };
    (editing, media)
}

/// The cursor a link stores for one history: the newest entry it read,
/// unless the export it was given is older, whose day's cursor (`since`)
/// then makes the first sync read what changed since the export. `None`
/// when the history was empty and the export gives no day: every later
/// entry is new.
pub fn link_cursor(newest: Option<Cursor>, since: Option<Cursor>) -> Option<Cursor> {
    match (newest, since) {
        (Some(newest), Some(since)) if since.at < newest.at => Some(since),
        (Some(newest), _) => Some(newest),
        (None, since) => since,
    }
}
