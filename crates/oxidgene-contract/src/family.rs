//! Families and their members (docs/api.md, Families, Family Members).

use oxidgene_core::enums::{ChildType, Privacy, SpouseRole};
use oxidgene_core::id::Id;
use oxidgene_core::types::{Family, FamilySpouse, Note};
use serde::{Deserialize, Serialize};

use crate::gallery::GalleryBundle;
use crate::person::{PersonDetailBundle, ProfileMediaTile};

/// The fields a family update changes; `None` keeps a field. An update
/// touches `updated_at` whatever it carries.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdateFamilyInput")
)]
pub struct FamilyPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub privacy: Option<Privacy>,
}

/// A spouse to add to a family.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "AddSpouseInput")
)]
pub struct NewSpouse {
    pub person_id: Id,
    pub role: SpouseRole,
    #[serde(default)]
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub sort_order: i32,
}

/// A child to add to a family.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "AddChildInput")
)]
pub struct NewChild {
    pub person_id: Id,
    pub child_type: ChildType,
    #[serde(default)]
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub sort_order: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "CoupleDetailBundleFields")
)]
pub struct CoupleDetailBundle {
    #[cfg_attr(feature = "graphql", graphql(skip))]
    pub family: Family,
    pub spouses: Vec<FamilySpouse>,
    /// One per spouse, in the order of `spouses`.
    #[cfg_attr(feature = "graphql", graphql(skip))]
    pub persons: Vec<PersonDetailBundle>,
    /// The family's notes, then each spouse's, oldest first within each.
    pub notes: Vec<Note>,
    /// The media attached to the family itself.
    pub media: Vec<ProfileMediaTile>,
    /// The addresses of those media's pictures.
    pub gallery: GalleryBundle,
}
