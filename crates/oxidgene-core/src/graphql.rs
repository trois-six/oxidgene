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
