//! The identifier a client names a record by (docs/api.md, Contract types).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A record's UUID as the API exchanges it: a string in JSON, the `ID`
/// scalar in GraphQL.
///
/// The one type every surface reads an identifier into, so that a malformed
/// one fails the same way on each: REST and MCP refuse the body, GraphQL the
/// argument, all three with `validation_error`. Serialized as the UUID's
/// hyphenated text, so it is a `Uuid` on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Id(pub Uuid);

impl Id {
    /// The UUID it names.
    #[must_use]
    pub const fn uuid(self) -> Uuid {
        self.0
    }
}

impl From<Uuid> for Id {
    fn from(uuid: Uuid) -> Self {
        Self(uuid)
    }
}

impl From<Id> for Uuid {
    fn from(id: Id) -> Self {
        id.0
    }
}

impl PartialEq<Uuid> for Id {
    fn eq(&self, other: &Uuid) -> bool {
        self.0 == *other
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for Id {
    type Err = uuid::Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Uuid::parse_str(value).map(Self)
    }
}

/// The schema of the UUID itself, inline: a tool's parameter is a
/// `uuid`-formatted string, as before identifiers had a type of their own.
#[cfg(feature = "schema")]
impl schemars::JsonSchema for Id {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> std::borrow::Cow<'static, str> {
        Uuid::schema_name()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        Uuid::schema_id()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        Uuid::json_schema(generator)
    }
}

/// GraphQL reads and writes it as the built-in `ID` scalar, the name it
/// registers under: the SDL shows `ID`, and a value that is no UUID is
/// refused while the arguments are read, which the API reports as a
/// validation error.
#[cfg(feature = "graphql")]
#[async_graphql::Scalar(name = "ID")]
impl async_graphql::ScalarType for Id {
    fn parse(value: async_graphql::Value) -> async_graphql::InputValueResult<Self> {
        match &value {
            async_graphql::Value::String(text) => text
                .parse()
                .map_err(|_| async_graphql::InputValueError::custom("malformed identifier")),
            _ => Err(async_graphql::InputValueError::expected_type(value)),
        }
    }

    fn is_valid(value: &async_graphql::Value) -> bool {
        matches!(value, async_graphql::Value::String(text) if Uuid::parse_str(text).is_ok())
    }

    fn to_value(&self) -> async_graphql::Value {
        async_graphql::Value::String(self.0.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::Id;

    #[test]
    fn an_id_is_its_uuid_on_the_wire() {
        let id = Id(uuid::Uuid::now_v7());
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, format!("\"{}\"", id.0));
        assert_eq!(serde_json::from_str::<Id>(&json).unwrap(), id);
        assert!(serde_json::from_str::<Id>("\"not-an-id\"").is_err());
    }
}
