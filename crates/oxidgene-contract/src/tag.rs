//! The tag operations (docs/api.md, Tags).

use std::str::FromStr;

use oxidgene_core::OxidGeneError;
use serde::{Deserialize, Serialize};

/// Whether a bulk tagging puts the tag on its persons or takes it off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlBulkTagAction")
)]
#[serde(rename_all = "lowercase")]
pub enum BulkTagAction {
    Add,
    Remove,
}

/// REST reads the action as text, so that an unknown one is a
/// `validation_error` naming the values it takes.
impl FromStr for BulkTagAction {
    type Err = OxidGeneError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "add" => Ok(Self::Add),
            "remove" => Ok(Self::Remove),
            _ => Err(OxidGeneError::Validation(
                "a bulk action is either add or remove".to_owned(),
            )),
        }
    }
}
