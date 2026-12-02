//! Change history: the per-tree audit log and the versioned record snapshots.
//!
//! Every write to a tree leaves one [`AuditEntry`]. A write that changes a
//! versioned record — a person, a place, a source, or the tree's own settings —
//! also stores the state it replaced, so the record's successive states can be
//! compared field by field and an earlier one restored. The live record is
//! its current state: the history never stores a copy of it. A
//! [`RecordVersion`] is one of those states as the API presents it, the live
//! one included.
//!
//! Media are deliberately not versioned: their writes are audited, but a
//! photograph's bytes and its crops are not kept twice.
//!
//! A snapshot names the records it points at by ID only, so renaming a place
//! or a relative does not version everyone who refers to them. The display
//! labels of those IDs, as they read when the version was taken, travel beside
//! the snapshot in [`RecordVersion::labels`].

use std::str::FromStr;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::access::{Author, AuthorKind};
use crate::enums::{
    Calendar, ChildType, Confidence, DateQualifier, EventType, NameType, Privacy, Sex,
    SourceMediaType, SpouseRole, TreeDefaultPrivacy,
};
use crate::types::RecordKind;

/// The most trees one request may ask the recent persons of: a page of the
/// tree list. A client with more trees splits its request.
pub const MAX_RECENT_PERSON_TREES: usize = 100;

/// Declares a string-backed history enum: snake_case on the wire and in the
/// database, with `as_str` and `FromStr` agreeing with serde.
macro_rules! string_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident { $($(#[$vmeta:meta])* $variant:ident => $text:literal,)+ }
    ) => {
        $(#[$meta])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[serde(rename_all = "snake_case")]
        pub enum $name {
            $($(#[$vmeta])* $variant,)+
        }

        impl $name {
            /// Every variant, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// The stored and serialized form.
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text,)+
                }
            }
        }

        impl FromStr for $name {
            type Err = String;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                match value {
                    $($text => Ok(Self::$variant),)+
                    other => Err(format!(concat!("unknown ", stringify!($name), ": {}"), other)),
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

string_enum! {
    /// Which part of a tree a write touched. The audit log filters on it.
    #[cfg_attr(
        feature = "graphql",
        derive(async_graphql::Enum),
        graphql(name = "GqlAuditCategory")
    )]
    pub enum AuditCategory {
        /// Genealogical data: persons, families, events, places, sources.
        Data => "data",
        /// The tree's own settings.
        Settings => "settings",
        /// Media, their pages, crops, and links.
        Media => "media",
        /// A file or a Geneanet tree read into the tree.
        Import => "import",
        /// The tree written out to a file.
        Export => "export",
        /// A restored version.
        History => "history",
        /// Who may see and do what with the tree: memberships and their owner,
        /// invitations, share links, visibility, the exclusions from sharing (web build only, docs/authorization.md
        /// §9.1). Stores no version.
        Access => "access",
    }
}

string_enum! {
    /// What a write did.
    #[cfg_attr(
        feature = "graphql",
        derive(async_graphql::Enum),
        graphql(name = "GqlAuditAction")
    )]
    pub enum AuditAction {
        Create => "create",
        Update => "update",
        Delete => "delete",
        /// Two persons merged into one.
        Merge => "merge",
        Import => "import",
        Export => "export",
        /// A record put back as an earlier version had it.
        Revert => "revert",
    }
}

string_enum! {
    /// The kind of row a write changed.
    #[cfg_attr(
        feature = "graphql",
        derive(async_graphql::Enum),
        graphql(name = "GqlAuditEntity")
    )]
    pub enum AuditEntity {
        Tree => "tree",
        Person => "person",
        PersonName => "person_name",
        /// Two same-named persons confirmed to be different people.
        PersonDistinct => "person_distinct",
        Family => "family",
        FamilySpouse => "family_spouse",
        FamilyChild => "family_child",
        Event => "event",
        EventWitness => "event_witness",
        Place => "place",
        Source => "source",
        /// A source's link to a repository holding it.
        SourceRepository => "source_repository",
        Repository => "repository",
        Citation => "citation",
        Note => "note",
        /// A surname's particle re-cut across every person bearing it.
        FamilyName => "family_name",
        /// An occupation renamed across every event labelled with it.
        Occupation => "occupation",
        Media => "media",
        /// A tag of the tree's vocabulary: created, renamed, recoloured,
        /// merged or deleted.
        Tag => "tag",
        /// One tag put on, or taken off, one record.
        RecordTag => "record_tag",
        MediaPage => "media_page",
        MediaLink => "media_link",
        Vignette => "vignette",
        Portrait => "portrait",
        /// An exclusion from sharing (docs/privacy.md §6).
        PrivacyExclusion => "privacy_exclusion",
        /// A user's role on the tree: granted, changed, ended, or the
        /// ownership handed over.
        Membership => "membership",
        /// An invitation by email: sent, sent again, revoked, declined.
        TreeInvitation => "tree_invitation",
        /// A share link: created, changed, revoked.
        ShareLink => "share_link",
        /// Who the tree is visible to, and its visitor scope.
        Visibility => "visibility",
    }
}

string_enum! {
    /// The kind of record a write is about, for linking an audit entry to it.
    #[cfg_attr(
        feature = "graphql",
        derive(async_graphql::Enum),
        graphql(name = "GqlAuditSubject")
    )]
    pub enum AuditSubject {
        Tree => "tree",
        Person => "person",
        Family => "family",
        Place => "place",
        Source => "source",
        Repository => "repository",
        Media => "media",
    }
}

string_enum! {
    /// The kinds of record whose successive states are kept.
    #[cfg_attr(
        feature = "graphql",
        derive(async_graphql::Enum),
        graphql(name = "GqlRecordType")
    )]
    pub enum RecordType {
        /// A person with everything shown on their profile: names, events,
        /// notes, citations, parents, and unions.
        Person => "person",
        Place => "place",
        /// A source with its notes and the repositories holding it.
        Source => "source",
        /// A repository with its notes.
        Repository => "repository",
        /// The tree's settings.
        Tree => "tree",
    }
}

impl AuditCategory {
    /// The category a write falls under when nothing more specific applies.
    ///
    /// A [`AuditEntity::RecordTag`] write defaults to `data`: the entity does
    /// not name the record it is on. A tag put on or taken off a medium is
    /// `media`, and its writer must set that with [`Self::of_record_tag`].
    pub fn of(action: AuditAction, entity: AuditEntity) -> Self {
        match action {
            AuditAction::Import => return Self::Import,
            AuditAction::Export => return Self::Export,
            AuditAction::Revert => return Self::History,
            _ => {}
        }
        match entity {
            AuditEntity::Tree => Self::Settings,
            AuditEntity::PrivacyExclusion => Self::Access,
            AuditEntity::Membership
            | AuditEntity::TreeInvitation
            | AuditEntity::ShareLink
            | AuditEntity::Visibility => Self::Access,
            AuditEntity::Tag | AuditEntity::RecordTag => Self::Data,
            AuditEntity::Media
            | AuditEntity::MediaPage
            | AuditEntity::MediaLink
            | AuditEntity::Vignette
            | AuditEntity::Portrait => Self::Media,
            _ => Self::Data,
        }
    }

    /// The category of a tag put on, or taken off, a record of `kind`: a
    /// medium's tags are `media`, as its links are, and every other kind's
    /// are `data` (docs/data-model.md, Audit log).
    pub fn of_record_tag(kind: RecordKind) -> Self {
        match kind {
            RecordKind::Media => Self::Media,
            _ => Self::Data,
        }
    }
}

/// Facts about a write beyond what it changed, each optional.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlAuditDetails")
)]
pub struct AuditDetails {
    /// File format of an import or export (`gedcom`, `gedzip`, `geneweb`,
    /// `geneanet`, `duplicate`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// Name of the file imported, or of the other tree of a duplication.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    /// Number of persons an import brought or an export wrote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    /// Type of the event a write concerned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<EventType>,
    /// Version a revert restored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<i32>,
    /// Display name of the other person of a merge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_label: Option<String>,
    /// The name a family-name rename gave; the entry's label keeps the old
    /// one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_label: Option<String>,
    /// The scope an export was limited to, as its target JSON text (absent
    /// for the whole tree).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// The privacy options an export applied; absent for none. Written
    /// comma-separated (`leave_out_private,leave_out_excluded`).
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        with = "export_privacy_list"
    )]
    pub privacy: Vec<ExportPrivacyOption>,
    /// The links a restore could not bring back, the record at their other
    /// end gone; absent for none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<SkippedLink>,
}

/// A privacy option an export applied, as its audit entry names it
/// (docs/privacy.md §8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlExportPrivacyOption")
)]
pub enum ExportPrivacyOption {
    /// *Apply visitors' privacy rules*.
    ApplyVisitorRules,
    /// The private and contemporary persons left out.
    LeaveOutPrivate,
    /// The persons excluded from sharing left out.
    LeaveOutExcluded,
    /// The confidential notes left out.
    LeaveOutConfidential,
    /// Limited to the exporter's access scope.
    AccessScope,
}

impl ExportPrivacyOption {
    /// Every option, in the order an entry names them.
    pub const ALL: [Self; 5] = [
        Self::ApplyVisitorRules,
        Self::LeaveOutPrivate,
        Self::LeaveOutExcluded,
        Self::LeaveOutConfidential,
        Self::AccessScope,
    ];

    /// The stored name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ApplyVisitorRules => "apply_visitor_rules",
            Self::LeaveOutPrivate => "leave_out_private",
            Self::LeaveOutExcluded => "leave_out_excluded",
            Self::LeaveOutConfidential => "leave_out_confidential",
            Self::AccessScope => "access_scope",
        }
    }

    /// The option a stored name names.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|option| option.as_str() == name)
    }
}

/// The options of [`AuditDetails::privacy`] as one comma-separated string,
/// the shape audit entries have always been stored and served in.
mod export_privacy_list {
    use serde::{Deserialize, Deserializer, Serializer};

    use super::ExportPrivacyOption;

    pub fn serialize<S: Serializer>(
        options: &[ExportPrivacyOption],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let names: Vec<&str> = options.iter().map(|option| option.as_str()).collect();
        serializer.serialize_str(&names.join(","))
    }

    /// A name no option has — written by another version — is skipped.
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<ExportPrivacyOption>, D::Error> {
        let names = Option::<String>::deserialize(deserializer)?.unwrap_or_default();
        Ok(names
            .split(',')
            .filter_map(ExportPrivacyOption::parse)
            .collect())
    }
}

impl AuditDetails {
    /// True when no detail is set.
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

/// One write to a tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlAuditEntry")
)]
pub struct AuditEntry {
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "id", into = "crate::id::Id", owned = true))
    )]
    pub id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "tree_id", into = "crate::id::Id", owned = true))
    )]
    pub tree_id: Uuid,
    pub occurred_at: DateTime<Utc>,
    pub category: AuditCategory,
    pub action: AuditAction,
    pub entity: AuditEntity,
    /// The row written, when the write had a single one.
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "entity_id",
                into = "Option<crate::id::Id>",
                with = "crate::graphql::option_id",
                owned = true
            )
        )
    )]
    pub entity_id: Option<Uuid>,
    /// The record the write is about, for linking to it.
    pub subject: Option<AuditSubject>,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "subject_id",
                into = "Option<crate::id::Id>",
                with = "crate::graphql::option_id",
                owned = true
            )
        )
    )]
    pub subject_id: Option<Uuid>,
    /// The subject's display name when the write happened: it outlives a
    /// later rename or deletion.
    pub label: Option<String>,
    #[serde(default)]
    pub details: AuditDetails,
    /// Number of record states the write replaced, and so stored.
    #[serde(default)]
    pub version_count: i64,
    /// Who made the write, and through which client.
    #[serde(default)]
    pub author: AuditAuthor,
}

/// The author of a write (docs/authorization.md §9.1).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlAuditAuthor")
)]
pub struct AuditAuthor {
    /// `user`, `api_client`, or `local`: the desktop's user, or the web
    /// build's without authentication.
    pub kind: AuthorKind,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "user_id",
                into = "Option<crate::id::Id>",
                with = "crate::graphql::option_id",
                owned = true
            )
        )
    )]
    pub user_id: Option<Uuid>,
    /// The user's name as the log is read: `None` for an erased user, shown
    /// as a former member.
    #[serde(default)]
    pub display_name: Option<String>,
    /// The OAuth client the write came through.
    pub client_id: Option<String>,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "api_client_id",
                into = "Option<crate::id::Id>",
                with = "crate::graphql::option_id",
                owned = true
            )
        )
    )]
    pub api_client_id: Option<Uuid>,
}

impl From<Author> for AuditAuthor {
    fn from(author: Author) -> Self {
        Self {
            kind: author.kind,
            user_id: author.user_id,
            display_name: None,
            client_id: author.client_id,
            api_client_id: author.api_client_id,
        }
    }
}

/// The display label of a record a snapshot refers to by ID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlRecordLabel")
)]
pub struct RecordLabel {
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "id", into = "crate::id::Id", owned = true))
    )]
    pub id: Uuid,
    pub label: String,
}

/// One state of a versioned record: a past state the history stored, or the
/// live record as its current state.
///
/// Versions are numbered from 1, oldest first; the current one is numbered
/// after the last stored one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlRecordVersion")
)]
pub struct RecordVersion {
    /// The stored state's ID; the record's own ID for the current state,
    /// which is not stored.
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "id", into = "crate::id::Id", owned = true))
    )]
    pub id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "tree_id", into = "crate::id::Id", owned = true))
    )]
    pub tree_id: Uuid,
    pub record_type: RecordType,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "record_id", into = "crate::id::Id", owned = true)
        )
    )]
    pub record_id: Uuid,
    pub version: i32,
    /// This is the live record, not a stored past state.
    pub current: bool,
    /// The record did not exist in this state: it was deleted.
    pub deleted: bool,
    /// The write that produced this state. For a record's first version, the
    /// write that created it, or the import that brought it; `None` when
    /// neither was recorded.
    pub entry: Option<AuditEntry>,
    /// The record's state; `None` when it was deleted.
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "snapshot",
                into = "Option<crate::graphql::RecordSnapshotView>",
                with = "crate::graphql::record_snapshot",
                owned = true
            )
        )
    )]
    pub snapshot: Option<RecordSnapshot>,
    /// Labels of the places, sources, persons, and families the snapshot
    /// names, as they read when the state was stored — as they read now for
    /// the current state.
    #[serde(default)]
    pub labels: Vec<RecordLabel>,
}

impl RecordVersion {
    /// The label recorded for `id`, if any.
    pub fn label(&self, id: Uuid) -> Option<&str> {
        self.labels
            .iter()
            .find(|label| label.id == id)
            .map(|label| label.label.as_str())
    }
}

/// What one write did to a record: the state it replaced, beside the state
/// it produced.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlVersionChange")
)]
pub struct VersionChange {
    /// The state the write produced — the current one when nothing changed
    /// the record since.
    pub version: RecordVersion,
    /// The state the write replaced.
    pub previous: RecordVersion,
}

/// The state of a versioned record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RecordSnapshot {
    Person(PersonSnapshot),
    Place(PlaceSnapshot),
    Source(SourceSnapshot),
    Repository(RepositorySnapshot),
    Tree(TreeSnapshot),
}

impl RecordSnapshot {
    /// The kind of record this is a state of.
    pub fn record_type(&self) -> RecordType {
        match self {
            Self::Person(_) => RecordType::Person,
            Self::Place(_) => RecordType::Place,
            Self::Source(_) => RecordType::Source,
            Self::Repository(_) => RecordType::Repository,
            Self::Tree(_) => RecordType::Tree,
        }
    }
}

/// A person as their profile shows them, less their media.
///
/// Every collection is kept in a fixed order so that two snapshots of the same
/// state compare equal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlPersonSnapshot")
)]
pub struct PersonSnapshot {
    pub sex: Sex,
    pub privacy: Privacy,
    #[serde(default)]
    pub names: Vec<NameSnapshot>,
    /// The person's own events.
    #[serde(default)]
    pub events: Vec<EventSnapshot>,
    #[serde(default)]
    pub notes: Vec<NoteSnapshot>,
    #[serde(default)]
    pub citations: Vec<CitationSnapshot>,
    /// The families the person is a child of.
    #[serde(default)]
    pub parents: Vec<ChildLinkSnapshot>,
    /// The families the person is a spouse in, with what they hold.
    #[serde(default)]
    pub unions: Vec<UnionSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlNameSnapshot")
)]
pub struct NameSnapshot {
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "id", into = "crate::id::Id", owned = true))
    )]
    pub id: Uuid,
    pub name_type: NameType,
    pub given_names: Option<String>,
    pub surname: Option<String>,
    pub surname_prefix: Option<String>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    pub nickname: Option<String>,
    pub is_primary: bool,
    pub sort_order: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlEventSnapshot")
)]
pub struct EventSnapshot {
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "id", into = "crate::id::Id", owned = true))
    )]
    pub id: Uuid,
    pub event_type: EventType,
    pub date_value: Option<String>,
    pub date_sort: Option<NaiveDate>,
    pub date_qualifier: DateQualifier,
    pub date_value2: Option<String>,
    pub calendar: Calendar,
    pub cause: Option<String>,
    #[serde(default)]
    pub age: Option<String>,
    #[serde(default)]
    pub agency: Option<String>,
    #[serde(default)]
    pub classification: Option<String>,
    /// The family an individual event names without belonging to it.
    #[serde(default)]
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "related_family_id",
                into = "Option<crate::id::Id>",
                with = "crate::graphql::option_id",
                owned = true
            )
        )
    )]
    pub related_family_id: Option<Uuid>,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "place_id",
                into = "Option<crate::id::Id>",
                with = "crate::graphql::option_id",
                owned = true
            )
        )
    )]
    pub place_id: Option<Uuid>,
    pub description: Option<String>,
    #[serde(default)]
    pub witnesses: Vec<WitnessSnapshot>,
    /// For a family event, the age it gives for each spouse.
    #[serde(default)]
    pub spouse_ages: Vec<SpouseAgeSnapshot>,
    #[serde(default)]
    pub notes: Vec<NoteSnapshot>,
    #[serde(default)]
    pub citations: Vec<CitationSnapshot>,
}

/// The age a family event gives for one spouse, keyed by the spouse's
/// membership of the family; `person_id` names who it was when recorded.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlSpouseAgeSnapshot")
)]
pub struct SpouseAgeSnapshot {
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "id", into = "crate::id::Id", owned = true))
    )]
    pub id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "family_spouse_id", into = "crate::id::Id", owned = true)
        )
    )]
    pub family_spouse_id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "person_id", into = "crate::id::Id", owned = true)
        )
    )]
    pub person_id: Uuid,
    pub age: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlWitnessSnapshot")
)]
pub struct WitnessSnapshot {
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "id", into = "crate::id::Id", owned = true))
    )]
    pub id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "person_id", into = "crate::id::Id", owned = true)
        )
    )]
    pub person_id: Uuid,
    pub relation: Option<String>,
    pub sort_order: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlNoteSnapshot")
)]
pub struct NoteSnapshot {
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "id", into = "crate::id::Id", owned = true))
    )]
    pub id: Uuid,
    pub text: String,
    /// The shared note record the note was read from, if any.
    #[serde(default)]
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "shared_group",
                into = "Option<crate::id::Id>",
                with = "crate::graphql::option_id",
                owned = true
            )
        )
    )]
    pub shared_group: Option<Uuid>,
    /// Withheld from viewers without `read_confidential`.
    #[serde(default)]
    pub confidential: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlCitationSnapshot")
)]
pub struct CitationSnapshot {
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "id", into = "crate::id::Id", owned = true))
    )]
    pub id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "source_id", into = "crate::id::Id", owned = true)
        )
    )]
    pub source_id: Uuid,
    pub page: Option<String>,
    #[serde(default)]
    pub confidence: Option<Confidence>,
    pub text: Option<String>,
}

/// A child's membership of a family.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlChildLinkSnapshot")
)]
pub struct ChildLinkSnapshot {
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "id", into = "crate::id::Id", owned = true))
    )]
    pub id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "family_id", into = "crate::id::Id", owned = true)
        )
    )]
    pub family_id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "person_id", into = "crate::id::Id", owned = true)
        )
    )]
    pub person_id: Uuid,
    pub child_type: ChildType,
    pub sort_order: i32,
}

/// A spouse's membership of a family.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlSpouseLinkSnapshot")
)]
pub struct SpouseLinkSnapshot {
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "id", into = "crate::id::Id", owned = true))
    )]
    pub id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "person_id", into = "crate::id::Id", owned = true)
        )
    )]
    pub person_id: Uuid,
    pub role: SpouseRole,
    pub sort_order: i32,
}

/// A family the person is a spouse in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlUnionSnapshot")
)]
pub struct UnionSnapshot {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "family_id", into = "crate::id::Id", owned = true)
        )
    )]
    pub family_id: Uuid,
    pub privacy: Privacy,
    /// Every spouse of the family, the person included.
    #[serde(default)]
    pub spouses: Vec<SpouseLinkSnapshot>,
    #[serde(default)]
    pub children: Vec<ChildLinkSnapshot>,
    #[serde(default)]
    pub events: Vec<EventSnapshot>,
    #[serde(default)]
    pub notes: Vec<NoteSnapshot>,
    #[serde(default)]
    pub citations: Vec<CitationSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlPlaceSnapshot")
)]
pub struct PlaceSnapshot {
    pub name: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlSourceSnapshot")
)]
pub struct SourceSnapshot {
    pub title: String,
    pub author: Option<String>,
    pub publisher: Option<String>,
    pub abbreviation: Option<String>,
    #[serde(default)]
    pub agency: Option<String>,
    #[serde(default)]
    pub notes: Vec<NoteSnapshot>,
    /// The repositories holding the source, in order.
    #[serde(default)]
    pub repositories: Vec<SourceRepositorySnapshot>,
}

/// A source's link to a repository, which the version's labels name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlSourceRepositorySnapshot")
)]
pub struct SourceRepositorySnapshot {
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "id", into = "crate::id::Id", owned = true))
    )]
    pub id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "repository_id", into = "crate::id::Id", owned = true)
        )
    )]
    pub repository_id: Uuid,
    pub call_number: Option<String>,
    pub media_type: Option<SourceMediaType>,
    pub sort_order: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlRepositorySnapshot")
)]
pub struct RepositorySnapshot {
    pub name: String,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub website: Option<String>,
    #[serde(default)]
    pub notes: Vec<NoteSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlTreeSnapshot")
)]
pub struct TreeSnapshot {
    pub name: String,
    pub description: Option<String>,
    pub default_privacy: TreeDefaultPrivacy,
    /// The privacy settings; a snapshot written before them reads as the
    /// defaults.
    #[serde(flatten)]
    #[cfg_attr(feature = "graphql", graphql(flatten))]
    pub privacy: crate::types::PrivacySettings,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "sosa_root_person_id",
                into = "Option<crate::id::Id>",
                with = "crate::graphql::option_id",
                owned = true
            )
        )
    )]
    pub sosa_root_person_id: Option<Uuid>,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "self_person_id",
                into = "Option<crate::id::Id>",
                with = "crate::graphql::option_id",
                owned = true
            )
        )
    )]
    pub self_person_id: Option<Uuid>,
    #[serde(default)]
    pub submitter_name: Option<String>,
    #[serde(default)]
    pub submitter_email: Option<String>,
    #[serde(default)]
    pub submitter_address: Option<String>,
    #[serde(default)]
    pub anomaly_thresholds: crate::types::AnomalyThresholds,
    #[serde(default)]
    pub trusted_media_hosts: Vec<String>,
}

/// What hangs off a versioned record without being one of its fields — its
/// tags, media links, portrait, identification boxes, distinct-person
/// confirmations and kept GEDCOM, and those of everything its snapshot holds
/// (a person's events, notes, citations and unions, a source's notes) —
/// stored beside each of its states so that a restore brings them back.
///
/// Not part of the snapshot: writing any of these versions nobody, so two
/// states are compared on their snapshots alone, and the history's reads do
/// not return them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Attachments {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<TagAttachment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media_links: Vec<MediaLinkAttachment>,
    /// The picture a person chose as their portrait.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portrait: Option<PortraitAttachment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub identifications: Vec<IdentificationAttachment>,
    /// The persons a person was confirmed to be different from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub distinct_from: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept_gedcom: Vec<KeptGedcomAttachment>,
}

impl Attachments {
    /// Whether there is nothing to keep.
    pub fn is_empty(&self) -> bool {
        self.tags.is_empty()
            && self.media_links.is_empty()
            && self.portrait.is_none()
            && self.identifications.is_empty()
            && self.distinct_from.is_empty()
            && self.kept_gedcom.is_empty()
    }
}

/// A tag on the record, or on a record it holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagAttachment {
    pub tag_id: Uuid,
    pub kind: RecordKind,
    pub record_id: Uuid,
}

/// A medium linked to the record, or to a record it holds: a person, an
/// event, a family or a source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaLinkAttachment {
    pub id: Uuid,
    pub media_id: Uuid,
    pub kind: RecordKind,
    pub record_id: Uuid,
    pub sort_order: i32,
}

/// A person's chosen portrait: a medium, or one of its boxes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortraitAttachment {
    pub media_id: Option<Uuid>,
    pub vignette_id: Option<Uuid>,
}

/// An identification box attributed to the person, or standing as evidence
/// for one of the events the snapshot holds: what of the box is the
/// record's, the region itself belonging to its page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentificationAttachment {
    pub vignette_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_id: Option<Uuid>,
}

/// The GEDCOM structures an import kept for the record, or for a family
/// its snapshot holds, as `gedcom_kept` stores them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptGedcomAttachment {
    pub id: Uuid,
    pub entity_kind: String,
    pub entity_id: Uuid,
    pub nodes: String,
}

string_enum! {
    /// What a restore could not link back, the record at its other end gone.
    #[cfg_attr(
        feature = "graphql",
        derive(async_graphql::Enum),
        graphql(name = "GqlSkippedLinkKind")
    )]
    pub enum SkippedLinkKind {
        /// A tag deleted since.
        Tag => "tag",
        /// A medium deleted since, or linked to another event since: a
        /// medium documents one event.
        Media => "media",
        /// An identification box deleted since, or attributed to someone,
        /// or to some event, else since.
        Identification => "identification",
        /// A person the restored one was confirmed different from, deleted
        /// since.
        DistinctPerson => "distinct_person",
    }
}

/// One link a restore skipped, and the record at its other end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlSkippedLink")
)]
pub struct SkippedLink {
    pub kind: SkippedLinkKind,
    /// The tag, the medium, the box or the person.
    #[cfg_attr(
        feature = "graphql",
        graphql(skip, derived(name = "id", into = "crate::id::Id", owned = true))
    )]
    pub id: Uuid,
}

/// A snapshot item that keeps its identity across versions.
pub trait Keyed {
    fn key(&self) -> Uuid;
}

macro_rules! keyed_by {
    ($($ty:ty => $field:ident),+ $(,)?) => {
        $(impl Keyed for $ty {
            fn key(&self) -> Uuid {
                self.$field
            }
        })+
    };
}

keyed_by!(
    NameSnapshot => id,
    EventSnapshot => id,
    WitnessSnapshot => id,
    NoteSnapshot => id,
    CitationSnapshot => id,
    ChildLinkSnapshot => id,
    SpouseLinkSnapshot => id,
    UnionSnapshot => family_id,
);

/// Pair the items of two versions of a collection by identity, for a
/// side-by-side comparison.
///
/// Items of `after` come in their own order, each beside its counterpart in
/// `before` if it has one; items only `before` had are placed after the last
/// matched item that preceded them, so a removal shows where it used to be.
pub fn align<'a, T: Keyed>(before: &'a [T], after: &'a [T]) -> Vec<(Option<&'a T>, Option<&'a T>)> {
    let mut rows: Vec<(Option<&T>, Option<&T>)> = after
        .iter()
        .map(|item| {
            let previous = before.iter().find(|old| old.key() == item.key());
            (previous, Some(item))
        })
        .collect();
    for (index, old) in before.iter().enumerate() {
        if after.iter().any(|item| item.key() == old.key()) {
            continue;
        }
        // Insert after the row of the nearest earlier item that survived.
        let anchor = before[..index]
            .iter()
            .rev()
            .find_map(|earlier| {
                rows.iter()
                    .position(|(prev, _)| prev.is_some_and(|p| p.key() == earlier.key()))
            })
            .map_or(0, |position| position + 1);
        // Keep several removals in their original order.
        let mut at = anchor;
        while at < rows.len() && rows[at].1.is_none() {
            at += 1;
        }
        rows.insert(at, (Some(old), None));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The options travel as the comma-separated names they were always
    /// stored as, and read back as the options.
    #[test]
    fn export_privacy_options_keep_their_comma_separated_shape() {
        let details = AuditDetails {
            privacy: vec![
                ExportPrivacyOption::LeaveOutPrivate,
                ExportPrivacyOption::AccessScope,
            ],
            ..AuditDetails::default()
        };
        let json = serde_json::to_value(&details).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"privacy": "leave_out_private,access_scope"})
        );
        assert_eq!(
            serde_json::from_value::<AuditDetails>(json).unwrap(),
            details
        );
        // None applied: absent, and absent reads as none.
        assert_eq!(
            serde_json::to_value(AuditDetails::default()).unwrap(),
            serde_json::json!({})
        );
        let read: AuditDetails =
            serde_json::from_value(serde_json::json!({"privacy": "renamed,leave_out_excluded"}))
                .unwrap();
        assert_eq!(read.privacy, [ExportPrivacyOption::LeaveOutExcluded]);
        for option in ExportPrivacyOption::ALL {
            assert_eq!(ExportPrivacyOption::parse(option.as_str()), Some(option));
        }
    }

    fn note(n: u128, text: &str) -> NoteSnapshot {
        NoteSnapshot {
            id: Uuid::from_u128(n),
            text: text.to_string(),
            shared_group: None,
            confidential: false,
        }
    }

    fn keys(rows: &[(Option<&NoteSnapshot>, Option<&NoteSnapshot>)]) -> Vec<(u128, u128)> {
        rows.iter()
            .map(|(before, after)| {
                (
                    before.map_or(0, |n| n.id.as_u128()),
                    after.map_or(0, |n| n.id.as_u128()),
                )
            })
            .collect()
    }

    #[test]
    fn align_pairs_by_identity_and_keeps_removals_in_place() {
        let before = [note(1, "a"), note(2, "b"), note(3, "c")];
        let after = [note(1, "a"), note(3, "c2"), note(4, "d")];
        assert_eq!(
            keys(&align(&before, &after)),
            vec![(1, 1), (2, 0), (3, 3), (0, 4)]
        );
    }

    #[test]
    fn align_places_a_leading_removal_first() {
        let before = [note(1, "a"), note(2, "b")];
        let after = [note(2, "b")];
        assert_eq!(keys(&align(&before, &after)), vec![(1, 0), (2, 2)]);
    }

    #[test]
    fn align_keeps_consecutive_removals_in_order() {
        let before = [note(1, "a"), note(2, "b"), note(3, "c")];
        let after: [NoteSnapshot; 0] = [];
        assert_eq!(keys(&align(&before, &after)), vec![(1, 0), (2, 0), (3, 0)]);
    }

    #[test]
    fn string_enums_round_trip_through_their_stored_form() {
        for entity in AuditEntity::ALL {
            assert_eq!(entity.as_str().parse::<AuditEntity>(), Ok(*entity));
        }
        for action in AuditAction::ALL {
            assert_eq!(action.as_str().parse::<AuditAction>(), Ok(*action));
        }
        assert!("nonsense".parse::<RecordType>().is_err());
    }

    #[test]
    fn categories_follow_the_action_before_the_entity() {
        assert_eq!(
            AuditCategory::of(AuditAction::Update, AuditEntity::Tree),
            AuditCategory::Settings
        );
        assert_eq!(
            AuditCategory::of(AuditAction::Create, AuditEntity::Vignette),
            AuditCategory::Media
        );
        assert_eq!(
            AuditCategory::of(AuditAction::Revert, AuditEntity::Person),
            AuditCategory::History
        );
        assert_eq!(
            AuditCategory::of(AuditAction::Import, AuditEntity::Tree),
            AuditCategory::Import
        );
        assert_eq!(
            AuditCategory::of(AuditAction::Delete, AuditEntity::Event),
            AuditCategory::Data
        );
    }

    #[test]
    fn a_tag_on_a_medium_is_audited_as_media() {
        assert_eq!(
            AuditCategory::of_record_tag(RecordKind::Media),
            AuditCategory::Media
        );
        for kind in RecordKind::ALL
            .into_iter()
            .filter(|kind| *kind != RecordKind::Media)
        {
            assert_eq!(AuditCategory::of_record_tag(kind), AuditCategory::Data);
        }
        // The entity alone does not name the record, so it defaults to data.
        assert_eq!(
            AuditCategory::of(AuditAction::Create, AuditEntity::RecordTag),
            AuditCategory::Data
        );
    }

    #[test]
    fn a_snapshot_serializes_with_its_record_type() {
        let snapshot = RecordSnapshot::Place(PlaceSnapshot {
            name: "Springfield".to_string(),
            latitude: None,
            longitude: None,
        });
        let json = serde_json::to_string(&snapshot).unwrap();
        assert!(json.starts_with(r#"{"type":"place""#));
        let back: RecordSnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(back, snapshot);
        assert_eq!(back.record_type(), RecordType::Place);
    }
}
