//! The patch convention every update shares: `None` keeps a field,
//! `Some(None)` clears it, `Some(Some(v))` sets it (docs/api.md, Update
//! semantics).
//!
//! A `…Patch` field that can be cleared reads with [`double_option`] and is
//! left out when it is `None`, so that the client sending it and the server
//! reading it agree on the three cases:
//!
//! ```ignore
//! #[serde(
//!     default,
//!     deserialize_with = "double_option",
//!     skip_serializing_if = "Option::is_none"
//! )]
//! pub surname: Option<Option<String>>,
//! ```

use serde::Deserialize;

/// Deserializer for update fields that must tell "absent" from `null`.
///
/// serde maps a JSON `null` to `None` for *any* `Option`, so a plain
/// `Option<Option<T>>` collapses `{"x": null}` and `{}` to the same `None` —
/// which reads as "leave unchanged", so no nullable field could ever be
/// cleared. Paired with `#[serde(default)]` this restores the distinction:
/// absent stays `None`, `null` becomes `Some(None)`. GraphQL inputs express
/// the same three cases with `MaybeUndefined`.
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

    use super::double_option;

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    struct Patch {
        #[serde(
            default,
            deserialize_with = "double_option",
            skip_serializing_if = "Option::is_none"
        )]
        field: Option<Option<String>>,
    }

    #[test]
    fn absent_null_and_a_value_are_three_cases_both_ways() {
        for (json, patch) in [
            ("{}", Patch { field: None }),
            (r#"{"field":null}"#, Patch { field: Some(None) }),
            (
                r#"{"field":"x"}"#,
                Patch {
                    field: Some(Some("x".into())),
                },
            ),
        ] {
            assert_eq!(serde_json::from_str::<Patch>(json).unwrap(), patch);
            assert_eq!(serde_json::to_string(&patch).unwrap(), json);
        }
    }
}
