//! The patch convention every update shares: a field left out keeps the
//! stored value, `null` clears it, a value sets it (docs/api.md, Update
//! semantics).
//!
//! A `…Patch` field that can be cleared is a [`Patch`], read the same way
//! from REST and MCP JSON and from a GraphQL input, and left out when it
//! keeps, so that the client sending it and the server reading it agree on
//! the three cases:
//!
//! ```ignore
//! #[serde(default, skip_serializing_if = "Patch::is_keep")]
//! pub surname: Patch<String>,
//! ```

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// What an update does to a field that can be cleared.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Patch<T> {
    /// The field was left out: the stored value stays.
    #[default]
    Keep,
    /// The field was `null`: the stored value is cleared.
    Clear,
    /// The field holds the new value.
    Set(T),
}

impl<T> Patch<T> {
    /// A patch writing `value`: setting it, or clearing the field for
    /// `None`. What a form that saves every field it shows sends.
    #[must_use]
    pub fn write(value: Option<T>) -> Self {
        value.map_or(Self::Clear, Self::Set)
    }

    /// Whether the field was left out; the serializer leaves it out again.
    #[must_use]
    pub const fn is_keep(&self) -> bool {
        matches!(self, Self::Keep)
    }

    /// The patch as `None` (keep), `Some(None)` (clear) or `Some(Some(v))`
    /// (set), the shape the repositories take.
    #[must_use]
    pub fn into_option(self) -> Option<Option<T>> {
        match self {
            Self::Keep => None,
            Self::Clear => Some(None),
            Self::Set(value) => Some(Some(value)),
        }
    }

    /// The patch, borrowing the value it sets.
    #[must_use]
    pub const fn as_ref(&self) -> Patch<&T> {
        match self {
            Self::Keep => Patch::Keep,
            Self::Clear => Patch::Clear,
            Self::Set(value) => Patch::Set(value),
        }
    }

    /// The value it sets, if it sets one.
    #[must_use]
    pub fn set(self) -> Option<T> {
        match self {
            Self::Set(value) => Some(value),
            Self::Keep | Self::Clear => None,
        }
    }

    /// The patch with `f` applied to the value it sets.
    #[must_use]
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Patch<U> {
        match self {
            Self::Keep => Patch::Keep,
            Self::Clear => Patch::Clear,
            Self::Set(value) => Patch::Set(f(value)),
        }
    }
}

impl<T> From<Option<Option<T>>> for Patch<T> {
    fn from(value: Option<Option<T>>) -> Self {
        match value {
            None => Self::Keep,
            Some(None) => Self::Clear,
            Some(Some(value)) => Self::Set(value),
        }
    }
}

/// `null` for a clear (and for a keep, which the field's
/// `skip_serializing_if` leaves out before it gets here), the value for a
/// set.
impl<T: Serialize> Serialize for Patch<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Keep | Self::Clear => serializer.serialize_none(),
            Self::Set(value) => serializer.serialize_some(value),
        }
    }
}

/// `null` clears, a value sets; a field left out never reaches the
/// deserializer and keeps, through its `#[serde(default)]`.
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Patch<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Option::<T>::deserialize(deserializer).map(|value| match value {
            None => Self::Clear,
            Some(value) => Self::Set(value),
        })
    }
}

/// The schema of a nullable `T`, as an `Option<T>` field has.
#[cfg(feature = "schema")]
impl<T: schemars::JsonSchema> schemars::JsonSchema for Patch<T> {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> std::borrow::Cow<'static, str> {
        <Option<T>>::schema_name()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        <Option<T>>::schema_id()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        <Option<T>>::json_schema(generator)
    }
}

/// A nullable `T` in the schema, read as `MaybeUndefined` reads one:
/// absent keeps, `null` clears, a value sets.
#[cfg(feature = "graphql")]
impl<T: async_graphql::InputType> async_graphql::InputType for Patch<T> {
    type RawValueType = T::RawValueType;

    fn type_name() -> std::borrow::Cow<'static, str> {
        T::type_name()
    }

    fn qualified_type_name() -> String {
        T::type_name().to_string()
    }

    fn create_type_info(registry: &mut async_graphql::registry::Registry) -> String {
        T::create_type_info(registry);
        T::type_name().to_string()
    }

    fn parse(value: Option<async_graphql::Value>) -> async_graphql::InputValueResult<Self> {
        match value {
            None => Ok(Self::Keep),
            Some(async_graphql::Value::Null) => Ok(Self::Clear),
            Some(value) => T::parse(Some(value))
                .map(Self::Set)
                .map_err(async_graphql::InputValueError::propagate),
        }
    }

    fn to_value(&self) -> async_graphql::Value {
        match self {
            Self::Set(value) => value.to_value(),
            Self::Keep | Self::Clear => async_graphql::Value::Null,
        }
    }

    fn as_raw_value(&self) -> Option<&Self::RawValueType> {
        match self {
            Self::Set(value) => value.as_raw_value(),
            Self::Keep | Self::Clear => None,
        }
    }
}

/// Deserializer for the update fields not yet a [`Patch`], which must tell
/// "absent" from `null` too.
///
/// serde maps a JSON `null` to `None` for *any* `Option`, so a plain
/// `Option<Option<T>>` collapses `{"x": null}` and `{}` to the same `None` —
/// which reads as "leave unchanged", so no nullable field could ever be
/// cleared. Paired with `#[serde(default)]` this restores the distinction:
/// absent stays `None`, `null` becomes `Some(None)`.
///
/// # Errors
///
/// Whatever deserializing a `T` from the value fails with.
pub fn double_option<'de, T, D>(de: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(de).map(Some)
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    use super::Patch;

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    struct Change {
        #[serde(default, skip_serializing_if = "Patch::is_keep")]
        field: Patch<String>,
    }

    #[test]
    fn absent_null_and_a_value_are_three_cases_both_ways() {
        for (json, change) in [
            ("{}", Change { field: Patch::Keep }),
            (
                r#"{"field":null}"#,
                Change {
                    field: Patch::Clear,
                },
            ),
            (
                r#"{"field":"x"}"#,
                Change {
                    field: Patch::Set("x".into()),
                },
            ),
        ] {
            assert_eq!(serde_json::from_str::<Change>(json).unwrap(), change);
            assert_eq!(serde_json::to_string(&change).unwrap(), json);
        }
    }
}
