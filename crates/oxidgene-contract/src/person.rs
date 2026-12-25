//! Persons and their names (docs/api.md, Persons, Person Names).

use oxidgene_core::enums::{NameType, Privacy, Sex};
use oxidgene_core::types::{
    Citation, Event, FamilyChild, FamilySpouse, Media, Note, Person, PersonName, Place,
    PortraitRef, Source, Vignette,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::gallery::GalleryBundle;
use crate::media::MediaWithLink;

use crate::patch::Patch;

/// A person to create.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "CreatePersonInput")
)]
pub struct NewPerson {
    pub sex: Sex,
}

/// The fields a person update changes; `None` keeps a field.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdatePersonInput")
)]
pub struct PersonPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sex: Option<Sex>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub privacy: Option<Privacy>,
}

/// A name to give a person.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "PersonNameInput")
)]
pub struct NewPersonName {
    pub name_type: NameType,
    pub given_names: Option<String>,
    /// The surname root, particle excluded.
    ///
    /// Stored verbatim: the server does not detect a particle hiding in it.
    /// Callers holding a full surname split it with
    /// `oxidgene_core::types::split_surname_particle` first, as the UI does.
    pub surname: Option<String>,
    /// The surname particle, GEDCOM `SPFX` ("de la", "van der").
    #[serde(default)]
    pub surname_prefix: Option<String>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    pub nickname: Option<String>,
    pub is_primary: bool,
    #[serde(default)]
    #[cfg_attr(feature = "graphql", graphql(default))]
    pub sort_order: i32,
}

/// The fields a name update changes: `None` keeps a field, and `Some(None)`
/// clears an optional one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::InputObject),
    graphql(name = "UpdatePersonNameInput")
)]
pub struct PersonNamePatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_type: Option<NameType>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub given_names: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub surname: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub surname_prefix: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub prefix: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub suffix: Patch<String>,
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    pub nickname: Patch<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_primary: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_order: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "PersonDetailBundleFields")
)]
pub struct PersonDetailBundle {
    pub sosa_number: Option<u64>,
    #[cfg_attr(feature = "graphql", graphql(skip))]
    pub persons: Vec<Person>,
    pub names: Vec<PersonName>,
    #[cfg_attr(feature = "graphql", graphql(skip))]
    pub events: Vec<Event>,
    pub places: Vec<Place>,
    pub spouses: Vec<FamilySpouse>,
    pub children: Vec<FamilyChild>,
    pub citations: Vec<Citation>,
    #[cfg_attr(feature = "graphql", graphql(skip))]
    pub sources: Vec<Source>,
    /// The repositories holding each of `sources`, under their call numbers,
    /// and the addresses of the media linked to them: what recognizing an
    /// archive citation reads beside the source (docs/archives.md §5.1).
    pub source_holdings: Vec<SourceHolding>,
    pub source_links: Vec<SourceLink>,
    pub profile_media: Vec<ProfileMediaTile>,
    pub profile_vignettes: Vec<Vignette>,
    pub event_media: Vec<EventMediaTile>,
    /// The regions cut from a page as evidence for one of `events`: the
    /// profile shows an event such a region instead of the whole medium it
    /// is cut from.
    pub event_vignettes: Vec<EventVignette>,
    /// The notes about `events`, oldest first.
    pub event_notes: Vec<Note>,
    pub gallery: GalleryBundle,
    /// Where the person's own portrait is drawn from, so the page resolves
    /// it with its gallery's pictures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portrait: Option<PortraitRef>,
    /// Those of `persons` who are the tree's SOSA root or one of its
    /// ancestors, for the marks of the family narrative.
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "sosa_ancestor_ids",
                into = "Vec<oxidgene_core::id::Id>",
                with = "oxidgene_core::graphql::ids",
                owned = true
            )
        )
    )]
    pub sosa_ancestor_ids: Vec<Uuid>,
}

/// That a source is held at a repository, under one call number.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlSourceHolding")
)]
pub struct SourceHolding {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "source_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub source_id: Uuid,
    /// The repository's name.
    pub name: String,
    pub call_number: Option<String>,
    /// The repository's website.
    pub website: Option<String>,
}

/// The web address of a medium linked to a source, held as a link.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlSourceLink")
)]
pub struct SourceLink {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "source_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub source_id: Uuid,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlProfileMediaTile")
)]
pub struct ProfileMediaTile {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "link_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub link_id: Uuid,
    pub sort_order: i32,
    /// The conjugal family this media reaches the profile through, or `None`
    /// when it is attached to the person directly. A media attached both ways
    /// counts as the person's own.
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "family_id",
                into = "Option<oxidgene_core::id::Id>",
                with = "oxidgene_core::graphql::option_id",
                owned = true
            )
        )
    )]
    pub family_id: Option<Uuid>,
    #[serde(flatten)]
    pub media: Media,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlEventMediaTile")
)]
pub struct EventMediaTile {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "event_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub event_id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "link_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub link_id: Uuid,
    pub sort_order: i32,
    #[serde(flatten)]
    pub media: Media,
}

/// A region standing as evidence for an event, with the document its page
/// belongs to: an event linked to that document, or to the page itself, is
/// illustrated by the region.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlEventVignette")
)]
pub struct EventVignette {
    #[serde(flatten)]
    pub vignette: Vignette,
    /// The document grouping the region's page; `None` for a page of its
    /// own.
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "document_id",
                into = "Option<oxidgene_core::id::Id>",
                with = "oxidgene_core::graphql::option_id",
                owned = true
            )
        )
    )]
    pub document_id: Option<Uuid>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlRelationLabels")
)]
pub struct RelationLabels {
    pub names: Vec<PersonName>,
    pub spouses: Vec<FamilySpouse>,
}

/// A person with the server-computed SOSA number: `GET /trees/{tree_id}/persons/{person_id}`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersonDetail {
    #[serde(flatten)]
    pub person: Person,
    pub sosa_number: Option<u64>,
}

impl std::ops::Deref for PersonDetail {
    type Target = Person;

    /// The person's own fields read through the detail.
    fn deref(&self) -> &Person {
        &self.person
    }
}

impl ProfileMediaTile {
    /// The tile as a gallery shows it, without the couple it reached the
    /// profile through.
    #[must_use]
    pub fn to_tile(&self) -> MediaWithLink {
        MediaWithLink {
            link_id: self.link_id,
            sort_order: self.sort_order,
            media: self.media.clone(),
        }
    }
}
