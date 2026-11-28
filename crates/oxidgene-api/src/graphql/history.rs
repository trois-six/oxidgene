//! GraphQL types of the audit log and the record versions, mirroring the
//! REST payloads of `rest::history` field for field.

use async_graphql::{Enum, ID, SimpleObject};
use chrono::{DateTime, NaiveDate, Utc};
use oxidgene_core::access::AuthorKind;
use oxidgene_core::history::{
    AuditAction, AuditAuthor, AuditCategory, AuditDetails, AuditEntity, AuditEntry, AuditSubject,
    ChildLinkSnapshot, CitationSnapshot, EventSnapshot, NameSnapshot, NoteSnapshot, PersonSnapshot,
    PlaceSnapshot, RecordLabel, RecordSnapshot, RecordType, RecordVersion, RepositorySnapshot,
    SkippedLink, SkippedLinkKind, SourceRepositorySnapshot, SourceSnapshot, SpouseAgeSnapshot,
    SpouseLinkSnapshot, TreeSnapshot, UnionSnapshot, VersionChange, WitnessSnapshot,
};

use super::types::{
    GqlCalendar, GqlChildType, GqlConfidence, GqlDateQualifier, GqlEventType, GqlNameType,
    GqlPrivacy, GqlSex, GqlSourceMediaType, GqlSpouseRole, GqlTreeDefaultPrivacy,
};

/// Declares a GraphQL enum mirroring a history enum, with conversions both
/// ways.
macro_rules! mirror_enum {
    ($(#[$meta:meta])* $gql:ident => $core:ident { $($variant:ident),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
        pub enum $gql {
            $($variant,)+
        }

        impl From<$core> for $gql {
            fn from(value: $core) -> Self {
                match value {
                    $($core::$variant => Self::$variant,)+
                }
            }
        }

        impl From<$gql> for $core {
            fn from(value: $gql) -> Self {
                match value {
                    $($gql::$variant => Self::$variant,)+
                }
            }
        }
    };
}

mirror_enum!(
    /// Which part of a tree a write touched.
    GqlAuditCategory => AuditCategory { Data, Settings, Media, Import, Export, History, Access }
);
mirror_enum!(
    /// What a write did.
    GqlAuditAction => AuditAction { Create, Update, Delete, Merge, Import, Export, Revert }
);
mirror_enum!(
    /// The kind of row a write changed.
    GqlAuditEntity => AuditEntity {
        Tree, Person, PersonName, PersonDistinct, Family, FamilySpouse, FamilyChild, Event,
        EventWitness, Place, Source, SourceRepository, Repository, Citation, Note, FamilyName,
        Occupation,
        Media, MediaPage, MediaLink, Vignette, Portrait, Tag, RecordTag, PrivacyExclusion,
        Membership, TreeInvitation, ShareLink, Visibility,
    }
);
mirror_enum!(
    /// The kind of record a write is about.
    GqlAuditSubject => AuditSubject { Tree, Person, Family, Place, Source, Repository, Media }
);
mirror_enum!(
    /// The kinds of record whose versions are kept.
    GqlRecordType => RecordType { Person, Place, Source, Repository, Tree }
);

mirror_enum!(
    /// What a restore could not link back, the record at its other end gone.
    GqlSkippedLinkKind => SkippedLinkKind { Tag, Media, Identification, DistinctPerson }
);

fn id(uuid: uuid::Uuid) -> ID {
    ID(uuid.to_string())
}

/// One link a restore skipped.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlSkippedLink {
    pub kind: GqlSkippedLinkKind,
    /// The tag, the medium, the box or the person at its other end.
    pub id: ID,
}

impl From<SkippedLink> for GqlSkippedLink {
    fn from(link: SkippedLink) -> Self {
        Self {
            kind: link.kind.into(),
            id: id(link.id),
        }
    }
}

/// Facts about a write beyond what it changed.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlAuditDetails {
    pub format: Option<String>,
    pub file_name: Option<String>,
    pub count: Option<u64>,
    pub event_type: Option<GqlEventType>,
    pub version: Option<i32>,
    pub other_label: Option<String>,
    pub new_label: Option<String>,
    /// The scope an export was limited to, as its target JSON text; absent
    /// for the whole tree.
    pub scope: Option<String>,
    /// The links a restore could not bring back, the record at their other
    /// end gone.
    pub skipped: Vec<GqlSkippedLink>,
}

impl From<AuditDetails> for GqlAuditDetails {
    fn from(d: AuditDetails) -> Self {
        Self {
            format: d.format,
            file_name: d.file_name,
            count: d.count,
            event_type: d.event_type.map(Into::into),
            version: d.version,
            other_label: d.other_label,
            new_label: d.new_label,
            scope: d.scope,
            skipped: d.skipped.into_iter().map(Into::into).collect(),
        }
    }
}

/// One write to a tree.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlAuditEntry {
    pub id: ID,
    pub tree_id: ID,
    pub occurred_at: DateTime<Utc>,
    pub category: GqlAuditCategory,
    pub action: GqlAuditAction,
    pub entity: GqlAuditEntity,
    pub entity_id: Option<ID>,
    pub subject: Option<GqlAuditSubject>,
    pub subject_id: Option<ID>,
    pub label: Option<String>,
    pub details: GqlAuditDetails,
    pub version_count: i64,
    /// Who made the write, and through which client.
    pub author: GqlAuditAuthor,
}

mirror_enum!(
    /// Who an audit entry names as its author: a user, an API client, or
    /// the local owner of the desktop and of the `none` mode.
    GqlAuthorKind => AuthorKind { User, ApiClient, Local }
);

/// The author of a write (docs/authorization.md §9.1).
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlAuditAuthor {
    pub kind: GqlAuthorKind,
    pub user_id: Option<ID>,
    /// The user's name as the log is read; `null` for an erased user.
    pub display_name: Option<String>,
    /// The OAuth client the write came through.
    pub client_id: Option<String>,
    pub api_client_id: Option<ID>,
}

impl From<AuditAuthor> for GqlAuditAuthor {
    fn from(a: AuditAuthor) -> Self {
        Self {
            kind: a.kind.into(),
            user_id: a.user_id.map(id),
            display_name: a.display_name,
            client_id: a.client_id,
            api_client_id: a.api_client_id.map(id),
        }
    }
}

impl From<AuditEntry> for GqlAuditEntry {
    fn from(e: AuditEntry) -> Self {
        Self {
            id: id(e.id),
            tree_id: id(e.tree_id),
            occurred_at: e.occurred_at,
            category: e.category.into(),
            action: e.action.into(),
            entity: e.entity.into(),
            entity_id: e.entity_id.map(id),
            subject: e.subject.map(Into::into),
            subject_id: e.subject_id.map(id),
            label: e.label,
            details: e.details.into(),
            version_count: e.version_count,
            author: e.author.into(),
        }
    }
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlRecordLabel {
    pub id: ID,
    pub label: String,
}

impl From<RecordLabel> for GqlRecordLabel {
    fn from(l: RecordLabel) -> Self {
        Self {
            id: id(l.id),
            label: l.label,
        }
    }
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlNameSnapshot {
    pub id: ID,
    pub name_type: GqlNameType,
    pub given_names: Option<String>,
    pub surname: Option<String>,
    pub surname_prefix: Option<String>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    pub nickname: Option<String>,
    pub is_primary: bool,
    pub sort_order: i32,
}

impl From<NameSnapshot> for GqlNameSnapshot {
    fn from(n: NameSnapshot) -> Self {
        Self {
            id: id(n.id),
            name_type: n.name_type.into(),
            given_names: n.given_names,
            surname: n.surname,
            surname_prefix: n.surname_prefix,
            prefix: n.prefix,
            suffix: n.suffix,
            nickname: n.nickname,
            is_primary: n.is_primary,
            sort_order: n.sort_order,
        }
    }
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlNoteSnapshot {
    pub id: ID,
    pub text: String,
    pub shared_group: Option<ID>,
    pub confidential: bool,
}

impl From<NoteSnapshot> for GqlNoteSnapshot {
    fn from(n: NoteSnapshot) -> Self {
        Self {
            id: id(n.id),
            text: n.text,
            shared_group: n.shared_group.map(id),
            confidential: n.confidential,
        }
    }
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlCitationSnapshot {
    pub id: ID,
    pub source_id: ID,
    pub page: Option<String>,
    pub confidence: Option<GqlConfidence>,
    pub text: Option<String>,
}

impl From<CitationSnapshot> for GqlCitationSnapshot {
    fn from(c: CitationSnapshot) -> Self {
        Self {
            id: id(c.id),
            source_id: id(c.source_id),
            page: c.page,
            confidence: c.confidence.map(Into::into),
            text: c.text,
        }
    }
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlWitnessSnapshot {
    pub id: ID,
    pub person_id: ID,
    pub relation: Option<String>,
    pub sort_order: i32,
}

impl From<WitnessSnapshot> for GqlWitnessSnapshot {
    fn from(w: WitnessSnapshot) -> Self {
        Self {
            id: id(w.id),
            person_id: id(w.person_id),
            relation: w.relation,
            sort_order: w.sort_order,
        }
    }
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlEventSnapshot {
    pub id: ID,
    pub event_type: GqlEventType,
    pub date_value: Option<String>,
    pub date_sort: Option<NaiveDate>,
    pub date_qualifier: GqlDateQualifier,
    pub date_value2: Option<String>,
    pub calendar: GqlCalendar,
    pub cause: Option<String>,
    pub age: Option<String>,
    pub agency: Option<String>,
    pub classification: Option<String>,
    pub related_family_id: Option<ID>,
    pub place_id: Option<ID>,
    pub description: Option<String>,
    pub witnesses: Vec<GqlWitnessSnapshot>,
    pub spouse_ages: Vec<GqlSpouseAgeSnapshot>,
    pub notes: Vec<GqlNoteSnapshot>,
    pub citations: Vec<GqlCitationSnapshot>,
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlSpouseAgeSnapshot {
    pub id: ID,
    pub family_spouse_id: ID,
    pub person_id: ID,
    pub age: String,
}

impl From<SpouseAgeSnapshot> for GqlSpouseAgeSnapshot {
    fn from(a: SpouseAgeSnapshot) -> Self {
        Self {
            id: id(a.id),
            family_spouse_id: id(a.family_spouse_id),
            person_id: id(a.person_id),
            age: a.age,
        }
    }
}

impl From<EventSnapshot> for GqlEventSnapshot {
    fn from(e: EventSnapshot) -> Self {
        Self {
            id: id(e.id),
            event_type: e.event_type.into(),
            date_value: e.date_value,
            date_sort: e.date_sort,
            date_qualifier: e.date_qualifier.into(),
            date_value2: e.date_value2,
            calendar: e.calendar.into(),
            cause: e.cause,
            age: e.age,
            agency: e.agency,
            classification: e.classification,
            related_family_id: e.related_family_id.map(id),
            place_id: e.place_id.map(id),
            description: e.description,
            witnesses: convert(e.witnesses),
            spouse_ages: convert(e.spouse_ages),
            notes: convert(e.notes),
            citations: convert(e.citations),
        }
    }
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlChildLinkSnapshot {
    pub id: ID,
    pub family_id: ID,
    pub person_id: ID,
    pub child_type: GqlChildType,
    pub sort_order: i32,
}

impl From<ChildLinkSnapshot> for GqlChildLinkSnapshot {
    fn from(c: ChildLinkSnapshot) -> Self {
        Self {
            id: id(c.id),
            family_id: id(c.family_id),
            person_id: id(c.person_id),
            child_type: c.child_type.into(),
            sort_order: c.sort_order,
        }
    }
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlSpouseLinkSnapshot {
    pub id: ID,
    pub person_id: ID,
    pub role: GqlSpouseRole,
    pub sort_order: i32,
}

impl From<SpouseLinkSnapshot> for GqlSpouseLinkSnapshot {
    fn from(s: SpouseLinkSnapshot) -> Self {
        Self {
            id: id(s.id),
            person_id: id(s.person_id),
            role: s.role.into(),
            sort_order: s.sort_order,
        }
    }
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlUnionSnapshot {
    pub family_id: ID,
    pub privacy: GqlPrivacy,
    pub spouses: Vec<GqlSpouseLinkSnapshot>,
    pub children: Vec<GqlChildLinkSnapshot>,
    pub events: Vec<GqlEventSnapshot>,
    pub notes: Vec<GqlNoteSnapshot>,
    pub citations: Vec<GqlCitationSnapshot>,
}

impl From<UnionSnapshot> for GqlUnionSnapshot {
    fn from(u: UnionSnapshot) -> Self {
        Self {
            family_id: id(u.family_id),
            privacy: u.privacy.into(),
            spouses: convert(u.spouses),
            children: convert(u.children),
            events: convert(u.events),
            notes: convert(u.notes),
            citations: convert(u.citations),
        }
    }
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlPersonSnapshot {
    pub sex: GqlSex,
    pub privacy: GqlPrivacy,
    pub names: Vec<GqlNameSnapshot>,
    pub events: Vec<GqlEventSnapshot>,
    pub notes: Vec<GqlNoteSnapshot>,
    pub citations: Vec<GqlCitationSnapshot>,
    pub parents: Vec<GqlChildLinkSnapshot>,
    pub unions: Vec<GqlUnionSnapshot>,
}

impl From<PersonSnapshot> for GqlPersonSnapshot {
    fn from(p: PersonSnapshot) -> Self {
        Self {
            sex: p.sex.into(),
            privacy: p.privacy.into(),
            names: convert(p.names),
            events: convert(p.events),
            notes: convert(p.notes),
            citations: convert(p.citations),
            parents: convert(p.parents),
            unions: convert(p.unions),
        }
    }
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlPlaceSnapshot {
    pub name: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

impl From<PlaceSnapshot> for GqlPlaceSnapshot {
    fn from(p: PlaceSnapshot) -> Self {
        Self {
            name: p.name,
            latitude: p.latitude,
            longitude: p.longitude,
        }
    }
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlSourceSnapshot {
    pub title: String,
    pub author: Option<String>,
    pub publisher: Option<String>,
    pub abbreviation: Option<String>,
    pub agency: Option<String>,
    pub notes: Vec<GqlNoteSnapshot>,
    pub repositories: Vec<GqlSourceRepositorySnapshot>,
}

impl From<SourceSnapshot> for GqlSourceSnapshot {
    fn from(s: SourceSnapshot) -> Self {
        Self {
            title: s.title,
            author: s.author,
            publisher: s.publisher,
            abbreviation: s.abbreviation,
            agency: s.agency,
            notes: convert(s.notes),
            repositories: convert(s.repositories),
        }
    }
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlSourceRepositorySnapshot {
    pub id: ID,
    pub repository_id: ID,
    pub call_number: Option<String>,
    pub media_type: Option<GqlSourceMediaType>,
    pub sort_order: i32,
}

impl From<SourceRepositorySnapshot> for GqlSourceRepositorySnapshot {
    fn from(l: SourceRepositorySnapshot) -> Self {
        Self {
            id: id(l.id),
            repository_id: id(l.repository_id),
            call_number: l.call_number,
            media_type: l.media_type.map(Into::into),
            sort_order: l.sort_order,
        }
    }
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlRepositorySnapshot {
    pub name: String,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub website: Option<String>,
    pub notes: Vec<GqlNoteSnapshot>,
}

impl From<RepositorySnapshot> for GqlRepositorySnapshot {
    fn from(r: RepositorySnapshot) -> Self {
        Self {
            name: r.name,
            address: r.address,
            phone: r.phone,
            email: r.email,
            website: r.website,
            notes: convert(r.notes),
        }
    }
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlTreeSnapshot {
    pub name: String,
    pub description: Option<String>,
    pub default_privacy: GqlTreeDefaultPrivacy,
    #[graphql(flatten)]
    pub privacy: super::types::GqlPrivacyFields,
    pub sosa_root_person_id: Option<ID>,
    pub self_person_id: Option<ID>,
    pub submitter_name: Option<String>,
    pub submitter_email: Option<String>,
    pub submitter_address: Option<String>,
    pub anomaly_thresholds: super::types::GqlAnomalyThresholds,
    pub trusted_media_hosts: Vec<String>,
}

impl From<TreeSnapshot> for GqlTreeSnapshot {
    fn from(t: TreeSnapshot) -> Self {
        Self {
            name: t.name,
            description: t.description,
            default_privacy: t.default_privacy.into(),
            privacy: t.privacy.into(),
            sosa_root_person_id: t.sosa_root_person_id.map(id),
            self_person_id: t.self_person_id.map(id),
            submitter_name: t.submitter_name,
            submitter_email: t.submitter_email,
            submitter_address: t.submitter_address,
            anomaly_thresholds: t.anomaly_thresholds.into(),
            trusted_media_hosts: t.trusted_media_hosts,
        }
    }
}

/// A record's state: exactly one field is set, the one `recordType` names.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlRecordSnapshot {
    pub record_type: GqlRecordType,
    pub person: Option<GqlPersonSnapshot>,
    pub place: Option<GqlPlaceSnapshot>,
    pub source: Option<GqlSourceSnapshot>,
    pub repository: Option<GqlRepositorySnapshot>,
    pub tree: Option<GqlTreeSnapshot>,
}

impl From<RecordSnapshot> for GqlRecordSnapshot {
    fn from(s: RecordSnapshot) -> Self {
        let mut snapshot = Self {
            record_type: s.record_type().into(),
            person: None,
            place: None,
            source: None,
            repository: None,
            tree: None,
        };
        match s {
            RecordSnapshot::Person(p) => snapshot.person = Some(p.into()),
            RecordSnapshot::Place(p) => snapshot.place = Some(p.into()),
            RecordSnapshot::Source(p) => snapshot.source = Some(p.into()),
            RecordSnapshot::Repository(p) => snapshot.repository = Some(p.into()),
            RecordSnapshot::Tree(p) => snapshot.tree = Some(p.into()),
        }
        snapshot
    }
}

/// One state of a versioned record: a stored past state, or the live record
/// as its current one.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlRecordVersion {
    pub id: ID,
    pub tree_id: ID,
    pub record_type: GqlRecordType,
    pub record_id: ID,
    pub version: i32,
    pub current: bool,
    pub deleted: bool,
    pub entry: Option<GqlAuditEntry>,
    pub snapshot: Option<GqlRecordSnapshot>,
    pub labels: Vec<GqlRecordLabel>,
}

impl From<RecordVersion> for GqlRecordVersion {
    fn from(v: RecordVersion) -> Self {
        Self {
            id: id(v.id),
            tree_id: id(v.tree_id),
            record_type: v.record_type.into(),
            record_id: id(v.record_id),
            version: v.version,
            current: v.current,
            deleted: v.deleted,
            entry: v.entry.map(Into::into),
            snapshot: v.snapshot.map(Into::into),
            labels: convert(v.labels),
        }
    }
}

/// The state a write replaced, beside the state it produced.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlVersionChange {
    pub version: GqlRecordVersion,
    pub previous: GqlRecordVersion,
}

impl From<VersionChange> for GqlVersionChange {
    fn from(c: VersionChange) -> Self {
        Self {
            version: c.version.into(),
            previous: c.previous.into(),
        }
    }
}

connection!(
    GqlAuditEntryEdge,
    GqlAuditEntryConnection,
    GqlAuditEntry,
    AuditEntry
);
connection!(
    GqlRecordVersionEdge,
    GqlRecordVersionConnection,
    GqlRecordVersion,
    RecordVersion
);
connection!(
    GqlVersionChangeEdge,
    GqlVersionChangeConnection,
    GqlVersionChange,
    VersionChange
);

fn convert<T, U: From<T>>(items: Vec<T>) -> Vec<U> {
    items.into_iter().map(Into::into).collect()
}
