//! What the GraphQL derives of the records use to show a field as the schema
//! types it (docs/api.md, Contract types): a record keeps its `Uuid` and
//! its `NaiveDate`, and the derive shows them as `ID` and as text through a
//! `derived` field calling one of these.

use chrono::NaiveDate;
use uuid::Uuid;

use crate::id::Id;

/// An optional UUID as the `ID` scalar.
#[must_use]
pub fn option_id(id: Option<Uuid>) -> Option<Id> {
    id.map(Id)
}

/// UUIDs as `ID` scalars.
#[must_use]
pub fn ids(ids: Vec<Uuid>) -> Vec<Id> {
    ids.into_iter().map(Id).collect()
}

/// An optional date as its ISO 8601 text.
#[must_use]
pub fn date_text(date: Option<NaiveDate>) -> Option<String> {
    date.map(|date| date.to_string())
}

/// A record's state as GraphQL shows it: an object with one field per kind
/// of record, the one `recordType` names set, where REST tags the
/// [`RecordSnapshot`](crate::history::RecordSnapshot) union inline.
#[derive(Debug, Clone, async_graphql::SimpleObject)]
#[graphql(name = "GqlRecordSnapshot")]
pub struct RecordSnapshotView {
    pub record_type: crate::history::RecordType,
    pub person: Option<crate::history::PersonSnapshot>,
    pub place: Option<crate::history::PlaceSnapshot>,
    pub source: Option<crate::history::SourceSnapshot>,
    pub repository: Option<crate::history::RepositorySnapshot>,
    pub tree: Option<crate::history::TreeSnapshot>,
}

/// A version's snapshot as GraphQL shows it.
#[must_use]
pub fn record_snapshot(
    snapshot: Option<crate::history::RecordSnapshot>,
) -> Option<RecordSnapshotView> {
    use crate::history::RecordSnapshot;
    let snapshot = snapshot?;
    let mut view = RecordSnapshotView {
        record_type: snapshot.record_type(),
        person: None,
        place: None,
        source: None,
        repository: None,
        tree: None,
    };
    match snapshot {
        RecordSnapshot::Person(person) => view.person = Some(person),
        RecordSnapshot::Place(place) => view.place = Some(place),
        RecordSnapshot::Source(source) => view.source = Some(source),
        RecordSnapshot::Repository(repository) => view.repository = Some(repository),
        RecordSnapshot::Tree(tree) => view.tree = Some(tree),
    }
    Some(view)
}
