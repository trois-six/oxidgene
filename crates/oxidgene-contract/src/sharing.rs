//! Sharing a tree (docs/api.md, Sharing).

use serde::{Deserialize, Serialize};

/// How an invitation reaches its address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlDelivery")
)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    /// OxidGene mails it.
    Email,
    /// The owner copies the link and sends it themselves.
    Manual,
}
