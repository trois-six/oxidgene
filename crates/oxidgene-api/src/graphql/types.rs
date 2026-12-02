//! GraphQL object types for OxidGene.
//!
//! Each domain type is wrapped in a GraphQL object with resolvers for
//! nested relationships (e.g., Person -> names, events, families).

use crate::media::MediaStore;
use crate::profile::ProfileService;
use crate::service::archive::ArchivePortals;
use crate::service::purge::PurgeQueue;
use async_graphql::{ComplexObject, Context, Enum, ID, QueryPathSegment, Result, SimpleObject};
use chrono::{DateTime, Utc};
use oxidgene_archives::{ArchiveTarget, ArchiveView, Renumbering};
use oxidgene_contract::dictionary::{SourceDictionaryDrill, SourceDictionaryEntry};
use oxidgene_contract::family::CoupleDetailBundle;
use oxidgene_contract::person::PersonDetailBundle;
use oxidgene_contract::source::ArchiveParts;
use oxidgene_contract::tag::TaggedRecord;
use oxidgene_core::enums::{ChildType, SpouseRole};
use oxidgene_core::types::{PersonName, RecordKind};
use sea_orm::DatabaseConnection;
use std::sync::Arc;
use uuid::Uuid;

use super::loaders::{
    self, EventCitations, EventNotes, EventWitnesses, FamilyById, FamilyChildren, FamilyEvents,
    FamilySpouses, LinkedMedia, PersonById, PersonCitations, PersonEvents, PersonFamilies,
    PersonNames, PersonNotes, PlaceById, RepositoryById, RepositorySources, SourceById,
    SourceCitations, SourceRepositories, TreeFamilyCount, TreePersonCount,
};
use super::scope::{records, uuid};

use oxidgene_db::repo::{MediaLinkTarget, PortraitRow};

// ── GraphQL Enums ────────────────────────────────────────────────────

// ── Helper ───────────────────────────────────────────────────────────

/// The writer: what a mutation writes through.
pub(crate) fn db_from_ctx<'a>(ctx: &'a Context<'_>) -> &'a DatabaseConnection {
    ctx.data_unchecked::<DatabaseConnection>()
}

/// The connections queries read through: the read pool of a file-backed
/// SQLite database, the writer elsewhere (see `oxidgene_db::repo::Connections`).
pub(crate) struct Reader(pub(crate) DatabaseConnection);

/// What a query, or a field read from a returned object, reads through.
pub(crate) fn reader_from_ctx<'a>(ctx: &'a Context<'_>) -> &'a DatabaseConnection {
    &ctx.data_unchecked::<Reader>().0
}

pub(crate) fn profiles_from_ctx<'a>(ctx: &'a Context<'_>) -> &'a Arc<ProfileService> {
    ctx.data_unchecked::<Arc<ProfileService>>()
}

pub(crate) fn purge_from_ctx<'a>(ctx: &'a Context<'_>) -> &'a PurgeQueue {
    ctx.data_unchecked::<PurgeQueue>()
}

pub(crate) fn media_from_ctx<'a>(ctx: &'a Context<'_>) -> &'a Arc<dyn MediaStore> {
    ctx.data_unchecked::<Arc<dyn MediaStore>>()
}

pub(crate) fn work_dir_from_ctx<'a>(ctx: &'a Context<'_>) -> &'a crate::workdir::WorkDir {
    ctx.data_unchecked::<crate::workdir::WorkDir>()
}

/// How much the backend takes in.
pub(crate) fn limits_from_ctx(ctx: &Context<'_>) -> crate::limits::IntakeLimits {
    *ctx.data_unchecked::<crate::limits::IntakeLimits>()
}

// ── PageInfo ─────────────────────────────────────────────────────────

// ── Tree ─────────────────────────────────────────────────────────────

/// A genealogical tree.
#[derive(Debug, Clone, SimpleObject)]
#[graphql(complex)]
pub struct GqlTree {
    #[graphql(flatten)]
    pub tree: oxidgene_core::types::Tree,
    /// The import running into the tree, when the tree list already knows it:
    /// the list reads every tree's at once rather than one query per tree.
    #[graphql(skip)]
    pub import_job: Option<Option<crate::service::tree::ActiveImport>>,
    /// What the viewer may do with the tree, when the read already knows it.
    #[graphql(skip)]
    pub access: Option<oxidgene_core::access::ViewerAccess>,
}

impl GqlTree {
    /// The import queued or running into the tree, if any.
    async fn active_import(
        &self,
        ctx: &Context<'_>,
    ) -> Result<Option<crate::service::tree::ActiveImport>> {
        match self.import_job {
            Some(known) => Ok(known),
            None => {
                Ok(crate::service::tree::active_import(reader_from_ctx(ctx), self.tree.id).await?)
            }
        }
    }
}

#[ComplexObject]
impl GqlTree {
    /// Whether an import is queued or running into the tree. Read from the
    /// job queue, not stored on the tree: it turns false once the job ends.
    async fn import_in_progress(&self, ctx: &Context<'_>) -> Result<bool> {
        Ok(self.active_import(ctx).await?.is_some())
    }

    /// The import job running into the tree, while one is.
    async fn import_job_id(&self, ctx: &Context<'_>) -> Result<Option<ID>> {
        Ok(self
            .active_import(ctx)
            .await?
            .map(|import| ID(import.job_id.to_string())))
    }

    /// Whether the tree's import was asked to stop and is undoing what it
    /// wrote. Read from the job queue, like `importInProgress`.
    async fn import_cancelling(&self, ctx: &Context<'_>) -> Result<bool> {
        Ok(self
            .active_import(ctx)
            .await?
            .is_some_and(|import| import.cancelling))
    }

    /// What the viewer may do with the tree.
    async fn viewer_access(
        &self,
        ctx: &Context<'_>,
    ) -> Result<oxidgene_core::access::ViewerAccess> {
        let access = match &self.access {
            Some(access) => access.clone(),
            None => crate::authz::tree_access(
                reader_from_ctx(ctx),
                super::scope::viewer_from_ctx(ctx),
                self.tree.id,
            )
            .await?
            .viewer_access(),
        };
        Ok(access)
    }

    /// Count of persons in this tree the viewer sees: a hidden person
    /// counts for nobody but the owner, as in the `persons` list.
    async fn person_count(&self, ctx: &Context<'_>) -> Result<i64> {
        let tree_id = self.tree.id;
        let redaction = crate::authz::redaction::redaction(
            reader_from_ctx(ctx),
            profiles_from_ctx(ctx),
            super::scope::viewer_from_ctx(ctx),
            tree_id,
        )
        .await?;
        if !redaction.is_unrestricted() {
            let unseen = oxidgene_db::repo::Unseen::new(tree_id, redaction.rules());
            let count =
                oxidgene_db::repo::PersonRepo::count_seen(reader_from_ctx(ctx), tree_id, unseen)
                    .await?;
            return Ok(i64::try_from(count).unwrap_or(i64::MAX));
        }
        let count = loaders::one(ctx, TreePersonCount(tree_id)).await?;
        Ok(count.unwrap_or(0))
    }

    /// Count of families in this tree.
    async fn family_count(&self, ctx: &Context<'_>) -> Result<i64> {
        let count = loaders::one(ctx, TreeFamilyCount(self.tree.id)).await?;
        Ok(count.unwrap_or(0))
    }
}

impl From<oxidgene_core::types::Tree> for GqlTree {
    fn from(tree: oxidgene_core::types::Tree) -> Self {
        Self {
            tree,
            import_job: None,
            access: None,
        }
    }
}

impl From<crate::service::tree::TreeListItem> for GqlTree {
    fn from(item: crate::service::tree::TreeListItem) -> Self {
        Self {
            import_job: Some(
                item.import_job_id
                    .map(|job_id| crate::service::tree::ActiveImport {
                        job_id,
                        cancelling: item.import_cancelling,
                    }),
            ),
            access: Some(item.viewer_access),
            ..item.tree.into()
        }
    }
}

// ── Tree Connection ──────────────────────────────────────────────────

connection!(
    GqlTreeEdge,
    GqlTreeConnection,
    GqlTree,
    crate::service::tree::TreeListItem
);

// ── Person ───────────────────────────────────────────────────────────

/// A person in a genealogical tree: the record's fields, and the
/// records it leads to.
#[derive(Debug, Clone, SimpleObject)]
#[graphql(complex)]
pub struct GqlPerson {
    #[graphql(flatten)]
    pub person: oxidgene_core::types::Person,
}

impl From<oxidgene_core::types::Person> for GqlPerson {
    fn from(person: oxidgene_core::types::Person) -> Self {
        Self { person }
    }
}

impl GqlPerson {
    /// The person's names, none for a placeholder (docs/privacy.md §5).
    async fn seen_names(&self, ctx: &Context<'_>) -> Result<Vec<oxidgene_core::types::PersonName>> {
        let id = self.person.id;
        if !records(ctx, self.person.tree_id)
            .await?
            .redaction()
            .shows(id)
        {
            return Ok(Vec::new());
        }
        loaders::list(ctx, PersonNames(id)).await
    }
}

#[ComplexObject]
impl GqlPerson {
    /// All names for this person.
    async fn names(&self, ctx: &Context<'_>) -> Result<Vec<PersonName>> {
        self.seen_names(ctx).await
    }

    /// Primary name of this person.
    async fn primary_name(&self, ctx: &Context<'_>) -> Result<Option<PersonName>> {
        let names = self.seen_names(ctx).await?;
        Ok(names.into_iter().find(|n| n.is_primary))
    }

    /// Events associated with this person.
    async fn events(&self, ctx: &Context<'_>) -> Result<Vec<GqlEvent>> {
        let mut events = loaders::list(ctx, PersonEvents(self.person.id)).await?;
        events.sort_by_key(|event| event.id);
        let events = records(ctx, self.person.tree_id).await?.retain(events);
        Ok(events.into_iter().map(GqlEvent::from).collect())
    }

    /// Families this person belongs to (as spouse).
    async fn families(&self, ctx: &Context<'_>) -> Result<Vec<GqlFamily>> {
        let families = loaders::list(ctx, PersonFamilies(self.person.id)).await?;
        Ok(families.into_iter().map(GqlFamily::from).collect())
    }

    /// Citations referencing this person directly.
    async fn citations(&self, ctx: &Context<'_>) -> Result<Vec<oxidgene_core::types::Citation>> {
        let key = PersonCitations(self.person.tree_id, self.person.id);
        let citations = loaders::list(ctx, key).await?;
        let citations = records(ctx, self.person.tree_id).await?.retain(citations);
        Ok(citations)
    }

    /// Media linked to this person, in gallery order.
    async fn media(&self, ctx: &Context<'_>) -> Result<Vec<oxidgene_core::types::Media>> {
        linked_media(
            ctx,
            self.person.tree_id,
            MediaLinkTarget::Person,
            self.person.id,
        )
        .await
    }

    /// Notes attached to this person.
    async fn notes(&self, ctx: &Context<'_>) -> Result<Vec<oxidgene_core::types::Note>> {
        let key = PersonNotes(self.person.tree_id, self.person.id);
        let notes = loaders::list(ctx, key).await?;
        let notes = records(ctx, self.person.tree_id).await?.retain(notes);
        Ok(notes)
    }
}

// ── Person Connection ────────────────────────────────────────────────

connection!(
    GqlPersonEdge,
    GqlPersonConnection,
    GqlPerson,
    oxidgene_core::types::Person
);

// ── PersonWithDepth ──────────────────────────────────────────────────

/// A person with ancestry depth info.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlPersonWithDepth {
    pub person: GqlPerson,
    pub depth: i32,
}

// ── PersonName ───────────────────────────────────────────────────────

// ── Family ───────────────────────────────────────────────────────────

/// A family unit.
#[derive(Debug, Clone, SimpleObject)]
#[graphql(complex)]
pub struct GqlFamily {
    #[graphql(flatten)]
    pub family: oxidgene_core::types::Family,
}

impl From<oxidgene_core::types::Family> for GqlFamily {
    fn from(family: oxidgene_core::types::Family) -> Self {
        Self { family }
    }
}

#[ComplexObject]
impl GqlFamily {
    /// Spouses in this family.
    async fn spouses(&self, ctx: &Context<'_>) -> Result<Vec<GqlFamilySpouseDetail>> {
        let spouses = loaders::list(ctx, FamilySpouses(self.family.id)).await?;
        let records = records(ctx, self.family.tree_id).await?;
        let spouses: Vec<_> = spouses
            .into_iter()
            .filter(|s| records.redaction().appears(s.person_id))
            .collect();
        let mut persons =
            loaders::many(ctx, spouses.iter().map(|s| PersonById(s.person_id))).await?;
        Ok(spouses
            .into_iter()
            .filter_map(|s| {
                Some(GqlFamilySpouseDetail {
                    id: ID(s.id.to_string()),
                    person: persons.remove(&PersonById(s.person_id))?.into(),
                    role: s.role,
                    sort_order: s.sort_order,
                })
            })
            .collect())
    }

    /// Children in this family.
    async fn children(&self, ctx: &Context<'_>) -> Result<Vec<GqlFamilyChildDetail>> {
        let children = loaders::list(ctx, FamilyChildren(self.family.id)).await?;
        let records = records(ctx, self.family.tree_id).await?;
        let children: Vec<_> = children
            .into_iter()
            .filter(|c| records.redaction().appears(c.person_id))
            .collect();
        let mut persons =
            loaders::many(ctx, children.iter().map(|c| PersonById(c.person_id))).await?;
        Ok(children
            .into_iter()
            .filter_map(|c| {
                Some(GqlFamilyChildDetail {
                    id: ID(c.id.to_string()),
                    person: persons.remove(&PersonById(c.person_id))?.into(),
                    child_type: c.child_type,
                    sort_order: c.sort_order,
                })
            })
            .collect())
    }

    /// Events associated with this family.
    async fn events(&self, ctx: &Context<'_>) -> Result<Vec<GqlEvent>> {
        let mut events = loaders::list(ctx, FamilyEvents(self.family.id)).await?;
        events.sort_by_key(|event| event.id);
        let events = records(ctx, self.family.tree_id).await?.retain(events);
        Ok(events.into_iter().map(GqlEvent::from).collect())
    }
}

/// The media of tree `tree_id` linked to entity `id`, in gallery order,
/// each once, less those the viewer may not see.
async fn linked_media(
    ctx: &Context<'_>,
    tree_id: Uuid,
    target: MediaLinkTarget,
    id: Uuid,
) -> Result<Vec<oxidgene_core::types::Media>> {
    let media = loaders::list(ctx, LinkedMedia(target, id)).await?;
    let media = records(ctx, tree_id).await?.retain(media);
    Ok(media)
}

// ── Family Connection ────────────────────────────────────────────────

connection!(
    GqlFamilyEdge,
    GqlFamilyConnection,
    GqlFamily,
    oxidgene_core::types::Family
);

// ── FamilySpouseDetail ───────────────────────────────────────────────

/// A spouse with resolved person data.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlFamilySpouseDetail {
    pub id: ID,
    pub person: GqlPerson,
    pub role: SpouseRole,
    pub sort_order: i32,
}

// ── FamilyChildDetail ────────────────────────────────────────────────

/// A child with resolved person data.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlFamilyChildDetail {
    pub id: ID,
    pub person: GqlPerson,
    pub child_type: ChildType,
    pub sort_order: i32,
}

// ── Event ────────────────────────────────────────────────────────────

/// A genealogical event: the record's fields, and the records it leads
/// to.
#[derive(Debug, Clone, SimpleObject)]
#[graphql(complex)]
pub struct GqlEvent {
    #[graphql(flatten)]
    pub event: oxidgene_core::types::Event,
}

impl From<oxidgene_core::types::Event> for GqlEvent {
    fn from(event: oxidgene_core::types::Event) -> Self {
        Self { event }
    }
}

#[ComplexObject]
impl GqlEvent {
    /// Resolved place for this event.
    async fn place(&self, ctx: &Context<'_>) -> Result<Option<oxidgene_core::types::Place>> {
        let Some(pid) = self.event.place_id else {
            return Ok(None);
        };
        let place = loaders::one(ctx, PlaceById(pid)).await?;
        let records = records(ctx, self.event.tree_id).await?;
        Ok(place.and_then(|p| records.show(p)))
    }

    /// Resolved person for this event.
    async fn person(&self, ctx: &Context<'_>) -> Result<Option<GqlPerson>> {
        let Some(pid) = self.event.person_id else {
            return Ok(None);
        };
        let person = loaders::one(ctx, PersonById(pid)).await?;
        Ok(person.map(GqlPerson::from))
    }

    /// Resolved family for this event.
    async fn family(&self, ctx: &Context<'_>) -> Result<Option<GqlFamily>> {
        let Some(fid) = self.event.family_id else {
            return Ok(None);
        };
        let family = loaders::one(ctx, FamilyById(fid)).await?;
        let records = records(ctx, self.event.tree_id).await?;
        Ok(family.map(|f| GqlFamily::from(records.family(f))))
    }

    /// Citations for this event.
    async fn citations(&self, ctx: &Context<'_>) -> Result<Vec<oxidgene_core::types::Citation>> {
        let key = EventCitations(self.event.tree_id, self.event.id);
        let citations = loaders::list(ctx, key).await?;
        let citations = records(ctx, self.event.tree_id).await?.retain(citations);
        Ok(citations)
    }

    /// Media linked to this event, in gallery order.
    async fn media(&self, ctx: &Context<'_>) -> Result<Vec<oxidgene_core::types::Media>> {
        linked_media(
            ctx,
            self.event.tree_id,
            MediaLinkTarget::Event,
            self.event.id,
        )
        .await
    }

    /// Notes for this event.
    async fn notes(&self, ctx: &Context<'_>) -> Result<Vec<oxidgene_core::types::Note>> {
        let key = EventNotes(self.event.tree_id, self.event.id);
        let notes = loaders::list(ctx, key).await?;
        let notes = records(ctx, self.event.tree_id).await?.retain(notes);
        Ok(notes)
    }

    /// Witnesses (godparents, etc.) linked to this event.
    async fn witnesses(&self, ctx: &Context<'_>) -> Result<Vec<GqlEventWitness>> {
        let witnesses = loaders::list(ctx, EventWitnesses(self.event.id)).await?;
        let records = records(ctx, self.event.tree_id).await?;
        let witnesses = crate::service::event::visible_witnesses(&records, witnesses);
        Ok(witnesses.into_iter().map(GqlEventWitness::from).collect())
    }
}

// ── Event Witness ────────────────────────────────────────────────────

/// A witness (or godparent, etc.) linked to an event — a pointer to another
/// person in the tree, mirroring GEDCOM's `ASSO`/`RELA` association.
#[derive(Debug, Clone, SimpleObject)]
#[graphql(complex)]
pub struct GqlEventWitness {
    #[graphql(flatten)]
    pub witness: oxidgene_core::types::EventWitness,
}

impl From<oxidgene_core::types::EventWitness> for GqlEventWitness {
    fn from(witness: oxidgene_core::types::EventWitness) -> Self {
        Self { witness }
    }
}

#[ComplexObject]
impl GqlEventWitness {
    /// Resolved person for this witness.
    async fn person(&self, ctx: &Context<'_>) -> Result<Option<GqlPerson>> {
        let person = loaders::one(ctx, PersonById(self.witness.person_id)).await?;
        Ok(person.map(GqlPerson::from))
    }
}

// ── Event Connection ─────────────────────────────────────────────────

connection!(
    GqlEventEdge,
    GqlEventConnection,
    GqlEvent,
    oxidgene_core::types::Event
);

// ── Place ────────────────────────────────────────────────────────────

// ── Place Connection ─────────────────────────────────────────────────

connection!(
    GqlPlaceEdge,
    GqlPlaceConnection,
    oxidgene_core::types::Place,
    oxidgene_core::types::Place
);

// ── Source ────────────────────────────────────────────────────────────

/// A bibliographic source.
#[derive(Debug, Clone, SimpleObject)]
#[graphql(complex)]
pub struct GqlSource {
    #[graphql(flatten)]
    pub source: oxidgene_core::types::Source,
}

impl From<oxidgene_core::types::Source> for GqlSource {
    fn from(source: oxidgene_core::types::Source) -> Self {
        Self { source }
    }
}

#[ComplexObject]
impl GqlSource {
    /// Citations from this source.
    async fn citations(&self, ctx: &Context<'_>) -> Result<Vec<oxidgene_core::types::Citation>> {
        let citations = loaders::list(ctx, SourceCitations(self.source.id)).await?;
        let citations = records(ctx, self.source.tree_id).await?.retain(citations);
        Ok(citations)
    }

    /// The repositories holding this source, each under one call number.
    async fn repositories(&self, ctx: &Context<'_>) -> Result<Vec<GqlSourceRepository>> {
        let links = loaders::list(ctx, SourceRepositories(self.source.id)).await?;
        let records = records(ctx, self.source.tree_id).await?;
        Ok(links
            .into_iter()
            .filter(|l| !records.hides(RecordKind::Repository, l.repository_id))
            .map(GqlSourceRepository::from)
            .collect())
    }

    /// Where this source opens on its archive's portal, as cited by
    /// `citationId` when given — a citation of this source, whose page,
    /// text and event complete what the source and its repositories say.
    /// `view` resolves that one view of the cited register instead of the
    /// cited ones: the previous or next view a reader pages to. `parts` holds what the reader completed in the "Find in the
    /// archives" dialog. It may query the portal, so it is answered for a
    /// source read on its own, never for the items of a list; `null` only
    /// with an error.
    async fn archive_target(
        &self,
        ctx: &Context<'_>,
        citation_id: Option<ID>,
        view: Option<u16>,
        parts: Option<ArchiveParts>,
    ) -> Result<Option<GqlArchiveTarget>> {
        if within_list(ctx) {
            return Err(oxidgene_core::OxidGeneError::Validation(
                "archiveTarget resolves one source at a time".to_string(),
            )
            .into());
        }
        let citation_id = citation_id.map(uuid).transpose()?;
        let supplied = parts
            .map(|parts| {
                crate::service::archive::supplied_parts(
                    parts.locality,
                    parts.act.as_deref(),
                    parts.year,
                    parts.view,
                )
            })
            .transpose()?;
        let records = records(ctx, self.source.tree_id).await?;
        let target = crate::service::archive::archive_target(
            reader_from_ctx(ctx),
            ctx.data_unchecked::<Arc<ArchivePortals>>(),
            &records,
            self.source.tree_id,
            self.source.id,
            citation_id,
            view,
            supplied,
        )
        .await?;
        Ok(Some(target.into()))
    }
}

/// Whether the field being resolved belongs to an item of a list.
fn within_list(ctx: &Context<'_>) -> bool {
    std::iter::successors(ctx.path_node.as_ref(), |node| node.parent)
        .any(|node| matches!(node.segment, QueryPathSegment::Index(_)))
}

// ── Archive target ───────────────────────────────────────────────────

/// What an archive target opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum GqlArchiveTargetKind {
    /// The cited views, or the register when the citation names no view.
    View,
    /// Several or no registers matched: the portal's filtered results.
    Results,
}

/// Where a cited source opens on its archive's portal. The fields of the
/// other kind are `null`.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlArchiveTarget {
    pub kind: GqlArchiveTargetKind,
    /// The page to open.
    pub url: String,
    /// `VIEW`: every cited view, in order.
    pub views: Option<Vec<GqlArchiveView>>,
    /// `VIEW`: the register's image count, when known.
    pub view_count: Option<u16>,
    /// `VIEW`: the register's call number on the portal.
    pub call_number: Option<String>,
    /// `VIEW`: the archive's attribution, for a `display: "iiif"` archive.
    pub attribution: Option<String>,
    /// `VIEW`: present when the register counts another number of images
    /// than the citation, whose views may then not be the cited pages.
    pub renumbering: Option<GqlRenumbering>,
    /// `RESULTS`: how many registers matched; `null` when the address was
    /// built without querying the portal.
    pub matches: Option<usize>,
}

/// How a register's numbering differs from the citation's.
#[derive(Debug, Clone, Copy, SimpleObject)]
pub struct GqlRenumbering {
    /// The register's image count as cited.
    pub cited_count: u16,
    /// How far the views opened are from the cited numbers: the images of
    /// the earlier years the register now holds before the cited ones, `0`
    /// when the cited numbers are kept.
    pub shifted_by: u16,
}

impl From<Renumbering> for GqlRenumbering {
    fn from(renumbering: Renumbering) -> Self {
        Self {
            cited_count: renumbering.cited_count,
            shifted_by: renumbering.shifted_by,
        }
    }
}

/// One cited view of a resolved register.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlArchiveView {
    /// One-based view number in the register: as cited, or as estimated
    /// when the register's numbering differs (`renumbering`).
    pub view: u16,
    /// The portal page opened on this view.
    pub url: String,
    /// The image's persistent address, when the portal publishes one.
    pub ark: Option<String>,
    /// Present only for a `display: "iiif"` archive.
    pub image: Option<GqlArchiveImage>,
}

/// An image OxidGene may show itself, for a `display: "iiif"` archive.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlArchiveImage {
    /// The address the viewer loads.
    pub picture: String,
    /// The smallest address the archive serves.
    pub thumbnail: String,
    pub width: u32,
    pub height: u32,
}

impl From<ArchiveTarget> for GqlArchiveTarget {
    fn from(target: ArchiveTarget) -> Self {
        match target {
            ArchiveTarget::View {
                url,
                views,
                view_count,
                call_number,
                attribution,
                renumbering,
                // A library field the REST target leaves out too.
                licence: _,
            } => Self {
                kind: GqlArchiveTargetKind::View,
                url,
                views: Some(views.into_iter().map(GqlArchiveView::from).collect()),
                view_count,
                call_number,
                attribution,
                renumbering: renumbering.map(GqlRenumbering::from),
                matches: None,
            },
            ArchiveTarget::Results { url, matches, .. } => Self {
                kind: GqlArchiveTargetKind::Results,
                url,
                views: None,
                view_count: None,
                call_number: None,
                attribution: None,
                renumbering: None,
                matches,
            },
        }
    }
}

impl From<ArchiveView> for GqlArchiveView {
    fn from(view: ArchiveView) -> Self {
        Self {
            view: view.view,
            url: view.url,
            ark: view.ark,
            image: view.image.map(|image| GqlArchiveImage {
                picture: image.picture,
                thumbnail: image.thumbnail,
                width: image.width,
                height: image.height,
            }),
        }
    }
}

// ── Repository ───────────────────────────────────────────────────────

/// A place holding sources: an archive, a library, a registry office.
#[derive(Debug, Clone, SimpleObject)]
#[graphql(complex)]
pub struct GqlRepository {
    #[graphql(flatten)]
    pub repository: oxidgene_core::types::Repository,
}

impl From<oxidgene_core::types::Repository> for GqlRepository {
    fn from(repository: oxidgene_core::types::Repository) -> Self {
        Self { repository }
    }
}

#[ComplexObject]
impl GqlRepository {
    /// The live sources this repository holds, one link per call number.
    async fn sources(&self, ctx: &Context<'_>) -> Result<Vec<GqlSourceRepository>> {
        let links = loaders::list(ctx, RepositorySources(self.repository.id)).await?;
        let records = records(ctx, self.repository.tree_id).await?;
        Ok(links
            .into_iter()
            .filter(|l| !records.hides(RecordKind::Source, l.source_id))
            .map(GqlSourceRepository::from)
            .collect())
    }
}

connection!(
    GqlRepositoryEdge,
    GqlRepositoryConnection,
    GqlRepository,
    oxidgene_core::types::Repository
);

/// That a source is held at a repository, under one call number.
#[derive(Debug, Clone, SimpleObject)]
#[graphql(complex)]
pub struct GqlSourceRepository {
    #[graphql(flatten)]
    pub link: oxidgene_core::types::SourceRepository,
}

impl From<oxidgene_core::types::SourceRepository> for GqlSourceRepository {
    fn from(link: oxidgene_core::types::SourceRepository) -> Self {
        Self { link }
    }
}

#[ComplexObject]
impl GqlSourceRepository {
    /// The repository, unless it was deleted.
    async fn repository(&self, ctx: &Context<'_>) -> Result<Option<GqlRepository>> {
        let Some(repository) = loaders::one(ctx, RepositoryById(self.link.repository_id)).await?
        else {
            return Ok(None);
        };
        let records = records(ctx, repository.tree_id).await?;
        Ok(records.show(repository).map(GqlRepository::from))
    }

    /// The source, unless it was deleted.
    async fn source(&self, ctx: &Context<'_>) -> Result<Option<GqlSource>> {
        let Some(source) = loaders::one(ctx, SourceById(self.link.source_id)).await? else {
            return Ok(None);
        };
        let records = records(ctx, source.tree_id).await?;
        Ok(records.show(source).map(GqlSource::from))
    }
}

/// A source of the dictionary with its citation count and the repositories
/// holding it. The source itself is a resolver, so that what it leads to
/// stays reachable.
#[derive(Debug, Clone, SimpleObject)]
#[graphql(complex)]
pub struct GqlSourceDictionaryEntry {
    #[graphql(flatten)]
    pub entry: SourceDictionaryEntry,
}

impl From<SourceDictionaryEntry> for GqlSourceDictionaryEntry {
    fn from(entry: SourceDictionaryEntry) -> Self {
        Self { entry }
    }
}

#[ComplexObject]
impl GqlSourceDictionaryEntry {
    /// The source.
    async fn source(&self) -> GqlSource {
        self.entry.source.clone().into()
    }
}

/// The next level of the source dictionary's drill-down. The sources under
/// the prefix are a resolver, as the dictionary's sources are.
#[derive(Debug, Clone, SimpleObject)]
#[graphql(complex)]
pub struct GqlSourceDictionaryDrill {
    #[graphql(flatten)]
    pub drill: SourceDictionaryDrill,
}

impl From<SourceDictionaryDrill> for GqlSourceDictionaryDrill {
    fn from(drill: SourceDictionaryDrill) -> Self {
        Self { drill }
    }
}

#[ComplexObject]
impl GqlSourceDictionaryDrill {
    /// The sources under `prefix`, when there is no group left to choose.
    async fn sources(&self) -> Option<Vec<GqlSourceDictionaryEntry>> {
        self.drill.sources.clone().map(|entries| {
            entries
                .into_iter()
                .map(GqlSourceDictionaryEntry::from)
                .collect()
        })
    }
}

// ── Source Connection ────────────────────────────────────────────────

connection!(
    GqlSourceEdge,
    GqlSourceConnection,
    GqlSource,
    oxidgene_core::types::Source
);

// ── Citation ─────────────────────────────────────────────────────────

connection!(
    GqlCitationEdge,
    GqlCitationConnection,
    oxidgene_core::types::Citation,
    oxidgene_core::types::Citation
);

// ── Media ────────────────────────────────────────────────────────────

/// A checked media attachment URL; binary content is read over HTTP.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlMediaDownload {
    /// Same-origin attachment URL. Availability is checked when this is resolved;
    /// the HTTP request revalidates it and can still fail if storage changes.
    pub url: String,
}

// ── Vignette ─────────────────────────────────────────────────────────

// ── Media Connection ─────────────────────────────────────────────────

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlMediaEdge {
    pub cursor: String,
    pub node: oxidgene_core::types::Media,
    /// How many records — persons, families, events and sources — the
    /// document is attached to, through itself or one of its pages.
    pub usage_count: i64,
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlMediaConnection {
    pub edges: Vec<GqlMediaEdge>,
    pub page_info: oxidgene_core::types::PageInfo,
    pub total_count: i64,
}

type MediaListConnection =
    oxidgene_core::types::Connection<crate::service::media_library::MediaListItem>;

impl From<MediaListConnection> for GqlMediaConnection {
    fn from(c: MediaListConnection) -> Self {
        Self {
            edges: c
                .edges
                .into_iter()
                .map(|e| GqlMediaEdge {
                    cursor: e.cursor,
                    usage_count: e.node.usage_count,
                    node: e.node.media,
                })
                .collect(),
            page_info: c.page_info,
            total_count: c.total_count,
        }
    }
}

// ── Media library facets ─────────────────────────────────────────────

// ── MediaLink ────────────────────────────────────────────────────────

// ── FamilySpouse (raw) ──────────────────────────────────────────────

// ── FamilyChild (raw) ───────────────────────────────────────────────

// ── Note ─────────────────────────────────────────────────────────────

connection!(
    GqlNoteEdge,
    GqlNoteConnection,
    oxidgene_core::types::Note,
    oxidgene_core::types::Note
);

// ── Import/Export Results ─────────────────────────────────────────────

/// Result of an import operation, whatever the source format.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlImportResult {
    pub persons_count: i32,
    pub families_count: i32,
    pub events_count: i32,
    pub sources_count: i32,
    /// Media records of a single page: photographs, single scans.
    pub images_count: i32,
    /// Media records of any other number of pages.
    pub documents_count: i32,
    /// The pages of those documents.
    pub document_pages_count: i32,
    pub places_count: i32,
    pub notes_count: i32,
    pub warnings: Vec<String>,
}

/// What writing a GEDCOM file for its destination lost: REST's `report`.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlDestinationReport {
    /// The destination's export profile id.
    pub destination: String,
    /// The folds that lost something, in the order made.
    pub losses: Vec<GqlExportLoss>,
    /// The destination's limits the file exceeds.
    pub limits: Vec<GqlExportLimit>,
}

/// A fold of an export that lost something.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlExportLoss {
    /// `merged`, `moved`, `relabelled`, `added`, `as_text`, `omitted`,
    /// `reordered`, `recoded` or `other`.
    pub kind: String,
    /// The cross-reference of the record it was in, if one.
    pub record: Option<String>,
    /// What was changed (English, from oxidged).
    pub detail: String,
}

/// A limit of the destination program an export exceeds.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlExportLimit {
    /// The cross-reference of the record concerned, if one.
    pub record: Option<String>,
    /// The limit and what exceeds it (English, from oxidged).
    pub detail: String,
}

impl From<oxidgene_gedcom::DestinationReport> for GqlDestinationReport {
    fn from(report: oxidgene_gedcom::DestinationReport) -> Self {
        Self {
            destination: report.destination,
            losses: report
                .losses
                .into_iter()
                .map(|loss| GqlExportLoss {
                    kind: loss.kind,
                    record: loss.record,
                    detail: loss.detail,
                })
                .collect(),
            limits: report
                .limits
                .into_iter()
                .map(|limit| GqlExportLimit {
                    record: limit.record,
                    detail: limit.detail,
                })
                .collect(),
        }
    }
}

/// Identifier returned after queuing a background job.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlBackgroundJobStarted {
    pub job_id: ID,
}

/// Pollable state of a durable export, of a `.ged` or a GEDZIP.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlExportJobStatus {
    pub phase: String,
    /// Identifies this state: pass it as `since` to wait for the next.
    pub version: String,
    pub done: i64,
    pub total: i64,
    pub download_url: Option<String>,
    /// When the archive stops being downloadable, set exactly when
    /// `download_url` is.
    pub expires_at: Option<DateTime<Utc>>,
    /// The file's size in bytes, once the export has completed.
    pub size_bytes: Option<i64>,
    pub warnings: Vec<String>,
    /// What writing a `.ged` for its destination lost, once it is written.
    pub report: Option<GqlDestinationReport>,
    pub error: Option<String>,
}

/// A completed export of a tree whose archive can still be downloaded.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlDownloadableExport {
    pub job_id: ID,
    /// The file's format: `gedcom` (a `.ged`) or `gedzip`.
    pub format: String,
    pub download_url: String,
    /// When the archive stops being downloadable.
    pub expires_at: DateTime<Utc>,
    /// The archive's size in bytes.
    pub size_bytes: Option<i64>,
    pub include_notes_and_sources: bool,
    pub include_media: bool,
}

impl From<crate::service::background_job::DownloadableExport> for GqlDownloadableExport {
    fn from(export: crate::service::background_job::DownloadableExport) -> Self {
        Self {
            job_id: ID(export.job_id.to_string()),
            format: export.format,
            download_url: export.download_url,
            expires_at: export.expires_at,
            size_bytes: export.size_bytes,
            include_notes_and_sources: export.include_notes_and_sources,
            include_media: export.include_media,
        }
    }
}

impl From<crate::service::gedcom::ImportSummary> for GqlImportResult {
    fn from(summary: crate::service::gedcom::ImportSummary) -> Self {
        Self {
            persons_count: summary.persons_count as i32,
            families_count: summary.families_count as i32,
            events_count: summary.events_count as i32,
            sources_count: summary.sources_count as i32,
            images_count: summary.media.images_count as i32,
            documents_count: summary.media.documents_count as i32,
            document_pages_count: summary.media.document_pages_count as i32,
            places_count: summary.places_count as i32,
            notes_count: summary.notes_count as i32,
            warnings: summary.warnings,
        }
    }
}

impl From<crate::service::background_job::ExportJobStatus> for GqlExportJobStatus {
    fn from(status: crate::service::background_job::ExportJobStatus) -> Self {
        Self {
            phase: status.phase,
            version: status.version,
            done: status.done,
            total: status.total,
            download_url: status.download_url,
            expires_at: status.expires_at,
            size_bytes: status.size_bytes,
            warnings: status.warnings,
            report: status.report.map(Into::into),
            error: status.error,
        }
    }
}

impl From<crate::service::background_job::ImportJobStatus> for GqlImportJobStatus {
    fn from(status: crate::service::background_job::ImportJobStatus) -> Self {
        Self {
            phase: status.phase,
            version: status.version,
            done: status.done,
            total: status.total,
            result: status.result.map(Into::into),
            geneanet_result: status.geneanet_result.map(Into::into),
            error: status.error,
        }
    }
}

/// Pollable state of a durable genealogy file import.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlImportJobStatus {
    pub phase: String,
    /// Identifies this state: pass it as `since` to wait for the next.
    pub version: String,
    pub done: i64,
    pub total: i64,
    pub result: Option<GqlImportResult>,
    pub geneanet_result: Option<GqlGeneanetImportResult>,
    pub error: Option<String>,
}

// ── Geneanet import wizard ──────────────────────────────────────────

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlGeneanetInspection {
    pub person_count: i64,
    pub family_count: i64,
    pub skipped_blocks: i64,
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlGeneanetPreview {
    pub person_count: i64,
    pub photo_count: i64,
    pub persons_with_photo: i64,
    pub attachment_count: i64,
    pub in_archives: i64,
    pub to_match: i64,
    pub to_download: i64,
    pub group_photos: i64,
    pub unlinked_views: i64,
    pub documents: i64,
    pub document_pages: i64,
    pub unlinked_names: i64,
    pub outside_tree: i64,
    pub ambiguous: i64,
    pub unlinked_names_sample: Vec<String>,
    pub outside_tree_names: Vec<String>,
    pub ambiguous_names: Vec<String>,
    pub mismatch: bool,
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlGeneanetNeededMedia {
    pub deposit_id: i64,
    pub view_id: i64,
    pub page: Option<i64>,
    pub url: String,
    pub original: bool,
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlGeneanetDepositSize {
    pub deposit_id: i64,
    pub size: i64,
}

/// What a saved session holds, read without keeping its media, as
/// `POST /trees/{treeId}/geneanet/session/read` answers it.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlGeneanetSessionContents {
    pub collection: String,
    pub deposit_sizes: Vec<GqlGeneanetDepositSize>,
    pub account: Option<String>,
    pub photo_count: i64,
    /// The addresses of the media the file carries, sorted.
    pub media_urls: Vec<String>,
}

#[derive(Debug, Clone, SimpleObject)]
pub struct GqlGeneanetImportResult {
    pub persons_count: i64,
    pub families_count: i64,
    pub events_count: i64,
    pub sources_count: i64,
    pub places_count: i64,
    pub notes_count: i64,
    /// As `ImportResult.imagesCount`.
    pub images_count: i64,
    /// As `ImportResult.documentsCount`.
    pub documents_count: i64,
    /// As `ImportResult.documentPagesCount`.
    pub document_pages_count: i64,
    pub links_count: i64,
    pub portraits_count: i64,
    pub isolated_count: i64,
    /// The people counted by `isolatedCount`, in creation order.
    pub isolated_people: Vec<GqlGeneanetIsolatedPerson>,
    pub vignettes_count: i64,
    pub skipped: Vec<String>,
    pub warnings: Vec<String>,
}

impl From<crate::service::geneanet::GeneanetImportSummary> for GqlGeneanetImportResult {
    fn from(summary: crate::service::geneanet::GeneanetImportSummary) -> Self {
        let receipt = summary.receipt;
        Self {
            persons_count: receipt.persons_count as i64,
            families_count: receipt.families_count as i64,
            events_count: receipt.events_count as i64,
            sources_count: receipt.sources_count as i64,
            places_count: receipt.places_count as i64,
            notes_count: receipt.notes_count as i64,
            images_count: receipt.media.images_count as i64,
            documents_count: receipt.media.documents_count as i64,
            document_pages_count: receipt.media.document_pages_count as i64,
            links_count: summary.links_count as i64,
            portraits_count: summary.portraits_count as i64,
            isolated_count: summary.isolated_count as i64,
            isolated_people: summary
                .isolated_people
                .into_iter()
                .map(Into::into)
                .collect(),
            vignettes_count: summary.vignettes_count as i64,
            skipped: summary.skipped,
            warnings: receipt.warnings,
        }
    }
}

/// A person the Geneanet import created for an identification outside the
/// tree.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlGeneanetIsolatedPerson {
    pub person_id: ID,
    pub surname: String,
    pub given_names: String,
}

impl From<crate::service::geneanet::IsolatedPerson> for GqlGeneanetIsolatedPerson {
    fn from(person: crate::service::geneanet::IsolatedPerson) -> Self {
        Self {
            person_id: ID(person.person_id.to_string()),
            surname: person.surname,
            given_names: person.given_names,
        }
    }
}

impl From<crate::service::geneanet::Preview> for GqlGeneanetPreview {
    fn from(preview: crate::service::geneanet::Preview) -> Self {
        Self {
            person_count: preview.person_count as i64,
            photo_count: preview.photo_count as i64,
            persons_with_photo: preview.persons_with_photo as i64,
            attachment_count: preview.attachment_count as i64,
            in_archives: preview.in_archives as i64,
            to_match: preview.to_match as i64,
            to_download: preview.to_download as i64,
            group_photos: preview.group_photos as i64,
            unlinked_views: preview.unlinked_views as i64,
            documents: preview.documents as i64,
            document_pages: preview.document_pages as i64,
            unlinked_names: preview.unlinked_names as i64,
            outside_tree: preview.outside_tree as i64,
            ambiguous: preview.ambiguous as i64,
            unlinked_names_sample: preview.unlinked_names_sample,
            outside_tree_names: preview.outside_tree_names,
            ambiguous_names: preview.ambiguous_names,
            mismatch: preview.mismatch,
        }
    }
}

impl From<crate::service::geneanet::NeededMedia> for GqlGeneanetNeededMedia {
    fn from(needed: crate::service::geneanet::NeededMedia) -> Self {
        Self {
            deposit_id: needed.deposit_id,
            view_id: needed.view_id,
            page: needed.page,
            url: needed.url,
            original: needed.original,
        }
    }
}

// ── Projection GraphQL types ────────────────────────────────────────────────

connection!(
    GqlPersonProfileEdge,
    GqlPersonProfileConnection,
    oxidgene_core::projection::PersonProfile,
    oxidgene_core::projection::PersonProfile
);

/// The media or vignette selected to represent one person.
#[derive(Debug, Clone, SimpleObject)]
pub struct GqlPortrait {
    pub person_id: ID,
    pub media_id: Option<ID>,
    pub vignette_id: Option<ID>,
    pub file_path: String,
    pub has_thumbnail: bool,
}

impl From<PortraitRow> for GqlPortrait {
    fn from(portrait: PortraitRow) -> Self {
        Self {
            person_id: ID(portrait.person_id.to_string()),
            media_id: portrait.media_id.map(|id| ID(id.to_string())),
            vignette_id: portrait.vignette_id.map(|id| ID(id.to_string())),
            file_path: portrait.file_path,
            has_thumbnail: portrait.has_thumbnail,
        }
    }
}

// ── From impls for projection types ─────────────────────────────────────────

// ── Pedigree GraphQL types ────────────────────────────────────────────

// ── From impls for pedigree types ─────────────────────────────────────

// ── Tags ─────────────────────────────────────────────────────────────

connection!(
    GqlTaggedRecordEdge,
    GqlTaggedRecordConnection,
    TaggedRecord,
    TaggedRecord
);

// ── Page bundles ─────────────────────────────────────────────────────

/// Everything one person page renders. The records it names whose nested
/// fields are resolvers (`persons`, `events`, `sources`) are resolvers here
/// too.
#[derive(Debug, Clone, SimpleObject)]
#[graphql(complex)]
pub struct GqlPersonDetailBundle {
    #[graphql(flatten)]
    pub bundle: PersonDetailBundle,
}

impl From<PersonDetailBundle> for GqlPersonDetailBundle {
    fn from(bundle: PersonDetailBundle) -> Self {
        Self { bundle }
    }
}

#[ComplexObject]
impl GqlPersonDetailBundle {
    /// The person and the relatives the page draws.
    async fn persons(&self) -> Vec<GqlPerson> {
        self.bundle
            .persons
            .iter()
            .cloned()
            .map(GqlPerson::from)
            .collect()
    }

    /// Their events.
    async fn events(&self) -> Vec<GqlEvent> {
        self.bundle
            .events
            .iter()
            .cloned()
            .map(GqlEvent::from)
            .collect()
    }

    /// The sources their citations name.
    async fn sources(&self) -> Vec<GqlSource> {
        self.bundle
            .sources
            .iter()
            .cloned()
            .map(GqlSource::from)
            .collect()
    }
}

/// Everything the couple page draws: the family and its spouses' page
/// bundles are resolvers, as the records they are.
#[derive(Debug, Clone, SimpleObject)]
#[graphql(complex)]
pub struct GqlCoupleDetailBundle {
    #[graphql(flatten)]
    pub bundle: CoupleDetailBundle,
}

impl From<CoupleDetailBundle> for GqlCoupleDetailBundle {
    fn from(bundle: CoupleDetailBundle) -> Self {
        Self { bundle }
    }
}

#[ComplexObject]
impl GqlCoupleDetailBundle {
    /// The family.
    async fn family(&self) -> GqlFamily {
        self.bundle.family.clone().into()
    }

    /// One per spouse, in the order of `spouses`.
    async fn persons(&self) -> Vec<GqlPersonDetailBundle> {
        self.bundle
            .persons
            .iter()
            .cloned()
            .map(GqlPersonDetailBundle::from)
            .collect()
    }
}
