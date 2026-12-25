//! GraphQL mutation root with all write operations.
//!
//! Every resolver is a thin adapter over a `service` function, its body run
//! from the heap through [`boxed`] so the dispatch over every mutation stays
//! small on the stack.

use async_graphql::{Context, ID, Object, Result};
use base64::Engine as _;
use oxidgene_contract::citation::{CitationPatch, NewCitation};
use oxidgene_contract::dictionary::{FamilyNameChange, OccupationChange, ParticleChange};
use oxidgene_contract::duplicates::MergeChoices;
use oxidgene_contract::event::{EventPatch, NewEvent, NewWitness};
use oxidgene_contract::family::{FamilyPatch, NewChild, NewSpouse};
use oxidgene_contract::job::{ExportJobStatus, ImportJobStatus, JobStarted};
use oxidgene_contract::media::{MediaUpdate, NewMediaLink, NewPage, NewVignette, VignetteUpdate};
use oxidgene_contract::note::{NewNote, NotePatch};
use oxidgene_contract::person::{NewPerson, NewPersonName, PersonNamePatch, PersonPatch};
use oxidgene_contract::place::{NewPlace, PlaceMerge, PlacePatch};
use oxidgene_contract::repository::{
    NewRepository, NewSourceRepository, RepositoryMerge, RepositoryPatch, SourceRepositoryPatch,
};
use oxidgene_contract::source::{NewSource, SourcePatch};
use oxidgene_contract::tag::{BulkTagAction, NewTag, TagPatch, TagTarget};
use oxidgene_contract::tree::ProfileRebuild;
use oxidgene_contract::tree::{NewTree, TreePatch};
use oxidgene_core::history::RecordType;
use oxidgene_core::types::PersonName;
use oxidgene_service::service::history::{self};
use oxidgene_service::service::media::{NewUpload, UploadTarget};
use oxidgene_service::service::{
    citation, duplicates, event, family, family_names, media, media_link, note, occupations,
    person, person_name, place, repository, source, tag, tag_bulk, tree, vignette,
};

use super::inputs::{GeneanetSessionImportInput, UploadMediaFileInput};
use super::scope::{boxed, job_tree, live_tree, opt_uuid, uuid, uuids, viewer_from_ctx};
use super::types::{
    GqlEvent, GqlEventWitness, GqlFamily, GqlPerson, GqlRepository, GqlSource, GqlSourceRepository,
    GqlTree, db_from_ctx, media_from_ctx, profiles_from_ctx, purge_from_ctx, reader_from_ctx,
};
use oxidgene_contract::dictionary::{FamilyNameParticleUpdate, FamilyNameRename, OccupationRename};
use oxidgene_contract::tag::{BulkTagCount, TagView};

/// The tree mutations.
#[derive(Default)]
pub struct TreeMutation;

#[Object]
impl TreeMutation {
    // ── Tree Mutations ───────────────────────────────────────────────

    /// Create a new tree. A blank name is refused.
    async fn create_tree(&self, ctx: &Context<'_>, input: NewTree) -> Result<GqlTree> {
        boxed(async move {
            Ok(
                tree::create_tree(viewer_from_ctx(ctx), db_from_ctx(ctx), input)
                    .await?
                    .into(),
            )
        })
        .await
    }

    /// Duplicate a tree through a lossless GEDCOM round trip.
    ///
    /// The duplication path deliberately never enables export compatibility
    /// options: those are for third-party interchange, not a copy inside
    /// OxidGene. Mirrors `POST /trees/:tree_id/duplicate`.
    async fn duplicate_tree(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        name: String,
    ) -> Result<GqlTree> {
        boxed(async move {
            let source_tree_id = live_tree(ctx, &tree_id).await?;
            let tree = tree::duplicate_tree(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                source_tree_id,
                name,
            )
            .await?;
            Ok(tree.into())
        })
        .await
    }

    /// Update an existing tree. A blank name is refused, and a SOSA root or
    /// own record from another tree is not found.
    async fn update_tree(&self, ctx: &Context<'_>, id: ID, input: TreePatch) -> Result<GqlTree> {
        boxed(async move {
            let id = live_tree(ctx, &id).await?;
            let tree = tree::update_tree(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx).cache(),
                id,
                input,
            )
            .await?;
            Ok(tree.into())
        })
        .await
    }

    /// Add a host to those whose pictures the tree's readers load without
    /// being asked. Mirrors `POST /trees/:tree_id/trusted-media-hosts`.
    async fn trust_media_host(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        host: String,
    ) -> Result<GqlTree> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let tree =
                tree::trust_media_host(viewer_from_ctx(ctx), db_from_ctx(ctx), tree_id, &host)
                    .await?;
            Ok(tree.into())
        })
        .await
    }

    /// Delete a tree.
    ///
    /// Flags it as deleted and returns straight away; the rows it owns and its
    /// projections are removed by the background purge worker. See
    /// [`oxidgene_service::service::purge`].
    async fn delete_tree(&self, ctx: &Context<'_>, id: ID) -> Result<bool> {
        boxed(async move {
            let id = live_tree(ctx, &id).await?;
            tree::delete_tree(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx).cache(),
                purge_from_ctx(ctx),
                id,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    // ── Person Mutations ─────────────────────────────────────────────

    /// Create a new person in a tree.
    async fn create_person(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: NewPerson,
    ) -> Result<GqlPerson> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let person = person::create_person(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                input,
            )
            .await?;
            Ok(person.into())
        })
        .await
    }

    /// Update a person.
    async fn update_person(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        id: ID,
        input: PersonPatch,
    ) -> Result<GqlPerson> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let person = person::update_person(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                uuid(&id)?,
                input,
            )
            .await?;
            Ok(person.into())
        })
        .await
    }

    /// Delete a person, and every row that is theirs alone: names, own
    /// events, notes, citations, media links, tags, family links. The change
    /// history keeps their last state, which a restore brings back.
    async fn delete_person(&self, ctx: &Context<'_>, tree_id: ID, id: ID) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            person::delete_person(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                uuid(&id)?,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    /// Record that a person differs from each of `otherPersonIds`, so those
    /// pairs stop being offered as homonyms.
    async fn mark_persons_distinct(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        person_id: ID,
        other_person_ids: Vec<ID>,
    ) -> Result<bool> {
        boxed(async move {
            let db = db_from_ctx(ctx);
            let tid = live_tree(ctx, &tree_id).await?;
            let pid = uuid(&person_id)?;
            let others = uuids(&other_person_ids)?;
            duplicates::mark_distinct(viewer_from_ctx(ctx), db, tid, pid, &others).await?;
            Ok(true)
        })
        .await
    }

    /// Merge `duplicateId` into `personId`, which is kept; the duplicate is
    /// deleted. `choices` carries what the comparison chose. Returns the
    /// kept person.
    async fn merge_persons(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        person_id: ID,
        duplicate_id: ID,
        #[graphql(default)] choices: MergeChoices,
    ) -> Result<GqlPerson> {
        boxed(async move {
            let db = db_from_ctx(ctx);
            let profiles = profiles_from_ctx(ctx);
            let tid = live_tree(ctx, &tree_id).await?;
            let kept = uuid(&person_id)?;
            let duplicate = uuid(&duplicate_id)?;
            let person = duplicates::merge_persons(
                viewer_from_ctx(ctx),
                db,
                profiles,
                tid,
                kept,
                duplicate,
                &choices,
            )
            .await?;
            Ok(person.into())
        })
        .await
    }

    // ── PersonName Mutations ─────────────────────────────────────────

    /// Add a name to a person.
    async fn add_person_name(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        person_id: ID,
        input: NewPersonName,
    ) -> Result<PersonName> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let name = person_name::create_person_name(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                uuid(&person_id)?,
                input,
            )
            .await?;
            Ok(name)
        })
        .await
    }

    /// Update a name of a person; a name of somebody else is not found.
    async fn update_person_name(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        person_id: ID,
        id: ID,
        input: PersonNamePatch,
    ) -> Result<PersonName> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let name = person_name::update_person_name(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                uuid(&person_id)?,
                uuid(&id)?,
                input,
            )
            .await?;
            Ok(name)
        })
        .await
    }

    /// Delete a name of a person (hard delete); a name of somebody else is
    /// not found.
    async fn delete_person_name(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        person_id: ID,
        id: ID,
    ) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            person_name::delete_person_name(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                uuid(&person_id)?,
                uuid(&id)?,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    // ── Family Mutations ─────────────────────────────────────────────

    /// Create a new family in a tree.
    async fn create_family(&self, ctx: &Context<'_>, tree_id: ID) -> Result<GqlFamily> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(
                family::create_family(viewer_from_ctx(ctx), db_from_ctx(ctx), tree_id)
                    .await?
                    .into(),
            )
        })
        .await
    }

    /// Update a family: its privacy, and `updatedAt` either way.
    async fn update_family(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        id: ID,
        input: FamilyPatch,
    ) -> Result<GqlFamily> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let family = family::update_family(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                tree_id,
                uuid(&id)?,
                input,
            )
            .await?;
            Ok(family.into())
        })
        .await
    }

    /// Delete a family, and every row that is its alone: spouse and child
    /// links, own events, notes, citations, media links, tags. Its members
    /// stay.
    async fn delete_family(&self, ctx: &Context<'_>, tree_id: ID, id: ID) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            family::delete_family(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                uuid(&id)?,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    /// Add a spouse to a family.
    async fn add_spouse(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        family_id: ID,
        input: NewSpouse,
    ) -> Result<oxidgene_core::types::FamilySpouse> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let spouse = family::add_spouse(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                uuid(&family_id)?,
                input,
            )
            .await?;
            Ok(spouse)
        })
        .await
    }

    /// Remove a spouse link from a family (hard delete); a link of another
    /// family is not found.
    async fn remove_spouse(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        family_id: ID,
        id: ID,
    ) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            family::remove_spouse(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                uuid(&family_id)?,
                uuid(&id)?,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    /// Add a child to a family.
    async fn add_child(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        family_id: ID,
        input: NewChild,
    ) -> Result<oxidgene_core::types::FamilyChild> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let child = family::add_child(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                uuid(&family_id)?,
                input,
            )
            .await?;
            Ok(child)
        })
        .await
    }

    /// Remove a child link from a family (hard delete); a link of another
    /// family is not found.
    async fn remove_child(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        family_id: ID,
        id: ID,
    ) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            family::remove_child(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                uuid(&family_id)?,
                uuid(&id)?,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    // ── Event Mutations ──────────────────────────────────────────────

    /// Create a new event.
    async fn create_event(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: NewEvent,
    ) -> Result<GqlEvent> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let event = event::create_event(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                input,
            )
            .await?;
            Ok(event.into())
        })
        .await
    }

    /// Update an event. A place of another tree is not found.
    async fn update_event(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        id: ID,
        input: EventPatch,
    ) -> Result<GqlEvent> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let event = event::update_event(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                uuid(&id)?,
                input,
            )
            .await?;
            Ok(event.into())
        })
        .await
    }

    /// Delete an event, and every row that is its alone: witnesses, spouses'
    /// ages, notes, citations, media links, tags.
    async fn delete_event(&self, ctx: &Context<'_>, tree_id: ID, id: ID) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            event::delete_event(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                uuid(&id)?,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    /// Add a witness to an event.
    async fn add_event_witness(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        event_id: ID,
        input: NewWitness,
    ) -> Result<GqlEventWitness> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let witness = event::add_witness(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                tree_id,
                uuid(&event_id)?,
                input,
            )
            .await?;
            Ok(witness.into())
        })
        .await
    }

    /// Remove a witness from an event (hard delete). With `eventId`, a
    /// witness of another event is not found.
    async fn remove_event_witness(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        id: ID,
        event_id: Option<ID>,
    ) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            event::remove_witness(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                tree_id,
                opt_uuid(event_id)?,
                uuid(&id)?,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    // ── Place Mutations ──────────────────────────────────────────────

    /// Create a new place. A blank name is refused.
    async fn create_place(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: NewPlace,
    ) -> Result<oxidgene_core::types::Place> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(place::create_place(viewer_from_ctx(ctx), db_from_ctx(ctx), tree_id, input).await?)
        })
        .await
    }

    /// Update a place. A blank name is refused.
    async fn update_place(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        id: ID,
        input: PlacePatch,
    ) -> Result<oxidgene_core::types::Place> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let place = place::update_place(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                uuid(&id)?,
                input,
            )
            .await?;
            Ok(place)
        })
        .await
    }

    /// Fold a place into another, mirroring
    /// `POST /trees/{id}/places/{place_id}/merge`: its events and media move
    /// to `input.into`, its tags join, and it is deleted; the kept place
    /// takes the fields given.
    async fn merge_place(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        id: ID,
        input: PlaceMerge,
    ) -> Result<oxidgene_core::types::Place> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let place = place::merge_place(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                uuid(&id)?,
                input,
            )
            .await?;
            Ok(place)
        })
        .await
    }

    /// Delete a place (hard delete).
    async fn delete_place(&self, ctx: &Context<'_>, tree_id: ID, id: ID) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            place::delete_place(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                uuid(&id)?,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    // ── Source Mutations ─────────────────────────────────────────────

    /// Create a new source. A blank title is refused.
    async fn create_source(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: NewSource,
    ) -> Result<GqlSource> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(
                source::create_source(viewer_from_ctx(ctx), db_from_ctx(ctx), tree_id, input)
                    .await?
                    .into(),
            )
        })
        .await
    }

    /// Update a source. A blank title is refused.
    async fn update_source(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        id: ID,
        input: SourcePatch,
    ) -> Result<GqlSource> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let source = source::update_source(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                tree_id,
                uuid(&id)?,
                input,
            )
            .await?;
            Ok(source.into())
        })
        .await
    }

    /// Delete a source, and every row that is its alone: the citations of it,
    /// notes, media links, repository links, tags.
    /// With `onlyIfUnused`, the source is kept if any citation, note, media link or repository
    /// link still points at it; the return value says whether it was deleted.
    async fn delete_source(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        id: ID,
        #[graphql(default = false)] only_if_unused: bool,
    ) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(source::delete_source(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                uuid(&id)?,
                only_if_unused,
            )
            .await?)
        })
        .await
    }

    // ── Repository Mutations ─────────────────────────────────────────

    /// Create a repository. A blank name is refused.
    async fn create_repository(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: NewRepository,
    ) -> Result<GqlRepository> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(repository::create_repository(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                tree_id,
                input,
            )
            .await?
            .into())
        })
        .await
    }

    /// Update a repository. A blank name is refused.
    async fn update_repository(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        id: ID,
        input: RepositoryPatch,
    ) -> Result<GqlRepository> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(repository::update_repository(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                tree_id,
                uuid(&id)?,
                input,
            )
            .await?
            .into())
        })
        .await
    }

    /// Fold a repository into another, mirroring
    /// `POST /trees/{id}/repositories/{repository_id}/merge`: the sources it
    /// holds, its notes and its tags move to `input.into`, and it is deleted;
    /// the kept repository takes the fields given.
    async fn merge_repository(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        id: ID,
        input: RepositoryMerge,
    ) -> Result<GqlRepository> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(repository::merge_repository(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                tree_id,
                uuid(&id)?,
                input,
            )
            .await?
            .into())
        })
        .await
    }

    /// Delete a repository, and every row that is its alone: the links of the
    /// sources held there, notes, tags. With `onlyIfUnused`, a repository
    /// still holding a source or the subject of a note is kept; the
    /// return value says whether it was deleted.
    async fn delete_repository(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        id: ID,
        #[graphql(default = false)] only_if_unused: bool,
    ) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(repository::delete_repository(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                tree_id,
                uuid(&id)?,
                only_if_unused,
            )
            .await?)
        })
        .await
    }

    /// Record that a source is held at a repository, under a call number.
    async fn add_source_repository(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        source_id: ID,
        input: NewSourceRepository,
    ) -> Result<GqlSourceRepository> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let link = repository::add_source_repository(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                tree_id,
                uuid(&source_id)?,
                input,
            )
            .await?;
            Ok(link.into())
        })
        .await
    }

    /// Update a source's link to a repository; a link of another source is
    /// not found.
    async fn update_source_repository(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        source_id: ID,
        id: ID,
        input: SourceRepositoryPatch,
    ) -> Result<GqlSourceRepository> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let link = repository::update_source_repository(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                tree_id,
                uuid(&source_id)?,
                uuid(&id)?,
                input,
            )
            .await?;
            Ok(link.into())
        })
        .await
    }

    /// Remove a source's link to a repository; a link of another source is
    /// not found.
    async fn remove_source_repository(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        source_id: ID,
        id: ID,
    ) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            repository::remove_source_repository(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                tree_id,
                uuid(&source_id)?,
                uuid(&id)?,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    // ── Citation Mutations ───────────────────────────────────────────

    /// Create a new citation.
    async fn create_citation(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: NewCitation,
    ) -> Result<oxidgene_core::types::Citation> {
        boxed(async move {
            let tid = live_tree(ctx, &tree_id).await?;
            let citation = citation::create_citation(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tid,
                input,
            )
            .await?;
            Ok(citation)
        })
        .await
    }

    /// Update a citation.
    async fn update_citation(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        id: ID,
        input: CitationPatch,
    ) -> Result<oxidgene_core::types::Citation> {
        boxed(async move {
            let tid = live_tree(ctx, &tree_id).await?;
            let id = uuid(&id)?;
            let citation = citation::update_citation(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tid,
                id,
                input,
            )
            .await?;
            Ok(citation)
        })
        .await
    }

    /// Delete a citation (hard delete).
    async fn delete_citation(&self, ctx: &Context<'_>, tree_id: ID, id: ID) -> Result<bool> {
        boxed(async move {
            let tid = live_tree(ctx, &tree_id).await?;
            let id = uuid(&id)?;
            citation::delete_citation(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tid,
                id,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    // ── Media Mutations ──────────────────────────────────────────────

    /// Add a page naming a file we do not hold — a URL, or a path a GEDCOM
    /// mentioned — to a document. Mirrors `POST /trees/{treeId}/media`.
    async fn upload_media(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: NewPage,
    ) -> Result<oxidgene_core::types::Media> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let page = media::create_page(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                input,
            )
            .await?;
            Ok(page)
        })
        .await
    }

    /// Upload a file's bytes, base64-encoded.
    ///
    /// Creates a page of `documentId`, or fills in an existing page when
    /// `mediaId` is given. Mirrors `POST /trees/{treeId}/media/upload`; see
    /// [`UploadMediaFileInput`] for why the content is base64 rather than an
    /// `Upload` scalar.
    async fn upload_media_file(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: UploadMediaFileInput,
    ) -> Result<oxidgene_core::types::Media> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let _intake = oxidgene_service::service::intake::slot(viewer_from_ctx(ctx)).await?;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(&input.content_base64)
                .map_err(|_| {
                    oxidgene_core::OxidGeneError::Validation("contentBase64 is not base64".into())
                })?;
            let target = match (opt_uuid(input.media_id)?, opt_uuid(input.document_id)?) {
                (Some(media_id), _) => UploadTarget::Attach { media_id },
                (None, Some(document_id)) => UploadTarget::NewPage { document_id },
                (None, None) => {
                    return Err(oxidgene_core::OxidGeneError::Validation(
                        "documentId is required".into(),
                    )
                    .into());
                }
            };
            // Within the tree's quota, as the REST upload is.
            let within_quota = oxidgene_service::media::quota::QuotaStore::open(
                &**media_from_ctx(ctx),
                reader_from_ctx(ctx),
                tree_id,
                super::types::limits_from_ctx(ctx).tree_media_bytes,
            )
            .await?;
            let (page, _) = media::upload(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                &within_quota,
                tree_id,
                NewUpload {
                    file_name: input.file_name,
                    bytes,
                    title: input.title,
                    description: input.description,
                    target,
                },
            )
            .await?;
            Ok(page)
        })
        .await
    }

    /// Update media metadata.
    async fn update_media(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        id: ID,
        input: MediaUpdate,
    ) -> Result<oxidgene_core::types::Media> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let media = media::update_media(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                uuid(&id)?,
                input,
            )
            .await?;
            Ok(media)
        })
        .await
    }

    /// Permanently delete media and its associated data.
    ///
    /// With `onlyIfUnreferencedElsewhere`, the supplied gallery link is
    /// ignored while checking references; `false` means another reference
    /// retained the media. This is the GraphQL mirror of REST's
    /// `only_if_unreferenced_elsewhere` query parameter.
    async fn delete_media(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        id: ID,
        #[graphql(default = false)] only_if_unreferenced_elsewhere: bool,
        allowed_link_id: Option<ID>,
    ) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let allowed_link_id = match (only_if_unreferenced_elsewhere, opt_uuid(allowed_link_id)?)
            {
                (false, _) => None,
                (true, Some(link_id)) => Some(link_id),
                (true, None) => {
                    return Err(oxidgene_core::OxidGeneError::Validation(
                        "allowedLinkId is required for conditional media deletion".into(),
                    )
                    .into());
                }
            };
            Ok(media::delete_media(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                &**media_from_ctx(ctx),
                tree_id,
                uuid(&id)?,
                allowed_link_id,
            )
            .await?)
        })
        .await
    }

    /// Choose what represents a person: a whole media, a region of one, or
    /// nothing.
    ///
    /// One write on the person. Passing neither id clears the portrait;
    /// passing both is refused, since that is not a state the model holds.
    async fn set_person_portrait(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        person_id: ID,
        media_id: Option<ID>,
        vignette_id: Option<ID>,
    ) -> Result<GqlPerson> {
        boxed(async move {
            let choice = oxidgene_service::service::portrait::PortraitChoice {
                media_id: opt_uuid(media_id)?,
                vignette_id: opt_uuid(vignette_id)?,
            };
            let person = oxidgene_service::service::portrait::set_person_portrait(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                live_tree(ctx, &tree_id).await?,
                uuid(&person_id)?,
                choice,
            )
            .await?;
            Ok(person.into())
        })
        .await
    }

    /// Create an empty multi-page document.
    async fn create_media_document(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        title: Option<String>,
    ) -> Result<oxidgene_core::types::Media> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(
                media::create_document(viewer_from_ctx(ctx), db_from_ctx(ctx), tree_id, title)
                    .await?,
            )
        })
        .await
    }

    /// Set a document's page order. The list must name exactly its pages.
    async fn reorder_media_pages(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        document_id: ID,
        page_ids: Vec<ID>,
    ) -> Result<Vec<oxidgene_core::types::Media>> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let pages = media::reorder_pages(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                uuid(&document_id)?,
                &uuids(&page_ids)?,
            )
            .await?;
            Ok(pages.into_iter().collect())
        })
        .await
    }

    /// Remove a page from its document, permanently.
    ///
    /// The bytes, transcript, links and identifications go with it. Removing
    /// the last page leaves the document standing and empty.
    async fn delete_media_page(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        document_id: ID,
        page_id: ID,
    ) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            media::delete_page(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                &**media_from_ctx(ctx),
                tree_id,
                uuid(&document_id)?,
                uuid(&page_id)?,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    // ── Vignette Mutations ───────────────────────────────────────────

    /// Crop a region out of the media file `mediaId`. Mirrors
    /// `POST /trees/{treeId}/media/{mediaId}/vignettes`.
    async fn create_vignette(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        media_id: ID,
        input: NewVignette,
    ) -> Result<oxidgene_core::types::Vignette> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let media_id = uuid(&media_id)?;
            let vignette = vignette::create_vignette(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                tree_id,
                media_id,
                input,
            )
            .await?;
            Ok(vignette)
        })
        .await
    }

    /// Move or re-attribute a vignette.
    async fn update_vignette(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        id: ID,
        input: VignetteUpdate,
    ) -> Result<oxidgene_core::types::Vignette> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let vignette = vignette::update_vignette(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                &**media_from_ctx(ctx),
                tree_id,
                uuid(&id)?,
                input,
            )
            .await?;
            Ok(vignette)
        })
        .await
    }

    /// Delete a vignette. The media it cropped is untouched.
    async fn delete_vignette(&self, ctx: &Context<'_>, tree_id: ID, id: ID) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            vignette::delete_vignette(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                &**media_from_ctx(ctx),
                tree_id,
                uuid(&id)?,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    /// Create a media link.
    async fn create_media_link(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: NewMediaLink,
    ) -> Result<oxidgene_core::types::MediaLink> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let link = media_link::create_media_link(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                input,
            )
            .await?;
            Ok(link)
        })
        .await
    }

    /// Delete a media link (hard delete).
    async fn delete_media_link(&self, ctx: &Context<'_>, tree_id: ID, id: ID) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            media_link::delete_media_link(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                uuid(&id)?,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    // ── Note Mutations ───────────────────────────────────────────────

    /// Create a new note.
    async fn create_note(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: NewNote,
    ) -> Result<oxidgene_core::types::Note> {
        boxed(async move {
            let tid = live_tree(ctx, &tree_id).await?;
            let note = note::create_note(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tid,
                input,
            )
            .await?;
            Ok(note)
        })
        .await
    }

    /// Update a note.
    async fn update_note(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        id: ID,
        input: NotePatch,
    ) -> Result<oxidgene_core::types::Note> {
        boxed(async move {
            let tid = live_tree(ctx, &tree_id).await?;
            let id = uuid(&id)?;
            let note = note::update_note(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tid,
                id,
                input,
            )
            .await?;
            Ok(note)
        })
        .await
    }

    /// Delete a note, and its tags.
    async fn delete_note(&self, ctx: &Context<'_>, tree_id: ID, id: ID) -> Result<bool> {
        boxed(async move {
            let tid = live_tree(ctx, &tree_id).await?;
            let id = uuid(&id)?;
            note::delete_note(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tid,
                id,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    // ── Tag Mutations ─────────────────────────────────────────────────

    /// Create a tag, or return the existing one its label folds to.
    async fn create_tag(&self, ctx: &Context<'_>, tree_id: ID, input: NewTag) -> Result<TagView> {
        boxed(async move {
            let tid = live_tree(ctx, &tree_id).await?;
            let (usage, _) = tag::create(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                tid,
                &input.label,
                input.color,
            )
            .await?;
            Ok(usage.into())
        })
        .await
    }

    /// Rename and/or recolour a tag. A label folding to another tag's is a
    /// conflict: merge the two instead.
    async fn update_tag(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        id: ID,
        input: TagPatch,
    ) -> Result<TagView> {
        boxed(async move {
            let tid = live_tree(ctx, &tree_id).await?;
            let id = uuid(&id)?;
            let usage = tag::update(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tid,
                id,
                input.label.as_deref(),
                input.color,
            )
            .await?;
            Ok(usage.into())
        })
        .await
    }

    /// Move every link of a tag onto another tag and delete it; returns the
    /// tag it was merged into.
    async fn merge_tag(&self, ctx: &Context<'_>, tree_id: ID, id: ID, into: ID) -> Result<TagView> {
        boxed(async move {
            let tid = live_tree(ctx, &tree_id).await?;
            let id = uuid(&id)?;
            let into = uuid(&into)?;
            let usage = tag::merge(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tid,
                id,
                into,
            )
            .await?;
            Ok(usage.into())
        })
        .await
    }

    /// Delete a tag and every link to it.
    async fn delete_tag(&self, ctx: &Context<'_>, tree_id: ID, id: ID) -> Result<bool> {
        boxed(async move {
            let tid = live_tree(ctx, &tree_id).await?;
            let id = uuid(&id)?;
            tag::delete(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tid,
                id,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    /// Add a tag to, or remove it from, every person of a target, in one
    /// transaction and one audit entry. Returns the number of persons changed.
    async fn bulk_tag(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        tag_id: ID,
        action: BulkTagAction,
        target: TagTarget,
    ) -> Result<BulkTagCount> {
        boxed(async move {
            let tid = live_tree(ctx, &tree_id).await?;
            let tag_id = uuid(&tag_id)?;
            let count = tag_bulk::bulk_tag(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tid,
                tag_id,
                action,
                &target,
            )
            .await?;
            Ok(BulkTagCount { count })
        })
        .await
    }

    /// Put a tag on a record. Idempotent; a page of a document is tagged on
    /// the document.
    async fn tag_record(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        tag_id: ID,
        kind: String,
        record_id: ID,
    ) -> Result<bool> {
        boxed(async move {
            let tid = live_tree(ctx, &tree_id).await?;
            let tag_id = uuid(&tag_id)?;
            let kind = tag::parse_kind(&kind)?;
            let record_id = uuid(&record_id)?;
            tag::tag_record(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tid,
                tag_id,
                kind,
                record_id,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    /// Take a tag off a record. Idempotent.
    async fn untag_record(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        tag_id: ID,
        kind: String,
        record_id: ID,
    ) -> Result<bool> {
        boxed(async move {
            let tid = live_tree(ctx, &tree_id).await?;
            let tag_id = uuid(&tag_id)?;
            let kind = tag::parse_kind(&kind)?;
            let record_id = uuid(&record_id)?;
            tag::untag_record(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tid,
                tag_id,
                kind,
                record_id,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    // ── Import Mutations ──────────────────────────────────────────────

    /// Re-cut every occurrence of one surname at the given particle — the
    /// dictionary's bulk repair for an import that guessed wrong across a
    /// whole family. Triggers a full projection rebuild when anything changed.
    async fn set_family_name_particle(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: ParticleChange,
    ) -> Result<FamilyNameParticleUpdate> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let update = family_names::set_particle(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                input,
            )
            .await?;
            Ok(update)
        })
        .await
    }

    /// Give every person whose primary name carries one surname another one,
    /// merging into that name when it is already listed. Mirrors
    /// `PATCH /trees/{id}/dictionary/family-names/rename`.
    async fn rename_family_name(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: FamilyNameChange,
    ) -> Result<FamilyNameRename> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(family_names::rename(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                input,
            )
            .await?)
        })
        .await
    }

    /// Give every occupation event labelled one occupation another label,
    /// merging into that occupation when it is already listed. Mirrors
    /// `PATCH /trees/{id}/dictionary/occupations/rename`.
    async fn rename_occupation(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: OccupationChange,
    ) -> Result<OccupationRename> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(occupations::rename(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                profiles_from_ctx(ctx),
                tree_id,
                input,
            )
            .await?)
        })
        .await
    }

    /// Queue a durable export, REST's `POST …/export-jobs`: a GEDZIP
    /// (`format: "gedzip"`, the default), a GEDCOM 7.0 `gedcom.ged` and the
    /// media it references, a `.ged` (`format: "gedcom"`) written for
    /// `destination`, whose `exportJobStatus` gives what writing for it lost
    /// (`report`), or a GeneWeb `.gw` (`format: "geneweb"`), each person
    /// under their GeneWeb key, without media. The file is downloaded through the URL exposed by
    /// `exportJobStatus` once the worker completes it, and the export is
    /// recorded in the tree's audit log. A tree already running a job
    /// answers CONFLICT. Pass `includeNotesAndSources: false` to leave the
    /// notes and the sources out, and `includeMedia: false` to pack no media
    /// and write no `OBJE` in a GEDZIP; a `.ged` always writes its media's
    /// references. A GEDZIP is always lossless: the merges of a destination
    /// are a `.ged`'s. `leaveOutPrivate` and `leaveOutExcluded` leave out, as
    /// the tree's display of hidden persons says, the persons its privacy
    /// rules hide and those excluded from sharing, and `applyVisitorRules`
    /// writes the tree as a viewer without `read_private` sees it; an
    /// exporter who is not the owner never writes what their access hides
    /// (docs/privacy.md §8).
    #[expect(
        clippy::too_many_arguments,
        reason = "a GraphQL resolver takes one Rust argument per field argument of the schema"
    )]
    async fn start_export_job(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        #[graphql(
            desc = "`gedzip` (default), a GEDZIP archive, `gedcom`, a `.ged`, or `geneweb`, a GeneWeb `.gw`."
        )]
        format: Option<String>,
        #[graphql(
            desc = "The program a `.ged` is written for: an export destination's id; standard GEDCOM 5.5.1 by default. A GEDZIP takes none."
        )]
        destination: Option<String>,
        include_notes_and_sources: Option<bool>,
        include_media: Option<bool>,
        scope: Option<TagTarget>,
        leave_out_private: Option<bool>,
        leave_out_excluded: Option<bool>,
        #[graphql(
            desc = "Write the tree as a viewer without `read_private` sees it (docs/privacy.md §8)."
        )]
        apply_visitor_rules: Option<bool>,
    ) -> Result<JobStarted> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let job_id = oxidgene_service::service::background_job::start_export_job(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                tree_id,
                oxidgene_service::service::background_job::ExportFormat::parse(format.as_deref())?,
                destination.as_deref(),
                oxidgene_service::service::background_job::ArchiveChoices::from_options(
                    include_notes_and_sources,
                    include_media,
                    crate::rest::dto::export_privacy(
                        leave_out_private,
                        leave_out_excluded,
                        apply_visitor_rules,
                    ),
                ),
                scope.as_ref(),
            )
            .await?;
            Ok(JobStarted { job_id })
        })
        .await
    }

    /// Cancel an import job: a queued one ends at once, a running one stops
    /// at its next batch of rows or medium and rolls back everything it
    /// wrote, people and media alike; its phase reads `cancelling`, then
    /// `cancelled`. A job that has ended is left as it is. Answers where the
    /// job stands then, as `importJobStatus`.
    async fn cancel_import_job(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        job_id: ID,
    ) -> Result<ImportJobStatus> {
        boxed(async move {
            // `job_tree`: the local owner's running job answers from memory,
            // without the database; the service checks the tree when it has
            // to read. Anyone else's request is authorized first.
            let status = oxidgene_service::service::background_job::cancel_import_job(
                db_from_ctx(ctx),
                reader_from_ctx(ctx),
                &**media_from_ctx(ctx),
                job_tree(ctx, &tree_id).await?,
                uuid(&job_id)?,
            )
            .await?;
            Ok(status)
        })
        .await
    }

    /// Cancel a GEDZIP export job: a queued one ends at once, a running one
    /// stops at its next medium and produces no archive. A job that has
    /// ended is left as it is. Answers where the job stands then, as
    /// `exportJobStatus`.
    async fn cancel_export_job(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        job_id: ID,
    ) -> Result<ExportJobStatus> {
        boxed(async move {
            // `job_tree`, as for `cancelImportJob`.
            let status = oxidgene_service::service::background_job::cancel_export_job(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                reader_from_ctx(ctx),
                &**media_from_ctx(ctx),
                job_tree(ctx, &tree_id).await?,
                uuid(&job_id)?,
            )
            .await?;
            Ok(status)
        })
        .await
    }

    // ── Geneanet synchronisation ─────────────────────────────────────

    /// Start linking tree `treeId` to a Geneanet tree, as
    /// `POST /trees/{treeId}/geneanet/sync/link` does.
    async fn start_geneanet_link(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: oxidgene_contract::geneanet_sync::GeneanetLinkStart,
    ) -> Result<oxidgene_contract::geneanet_sync::GeneanetStep> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(oxidgene_service::service::geneanet_sync::start_link(
                &sync_context(ctx),
                tree_id,
                input,
            )
            .await?)
        })
        .await
    }

    /// Record the link of tree `treeId` under way, as
    /// `POST /trees/{treeId}/geneanet/sync/link/confirm` does.
    async fn confirm_geneanet_link(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: oxidgene_contract::geneanet_sync::GeneanetLinkChoices,
    ) -> Result<oxidgene_contract::geneanet_sync::GeneanetStatus> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(oxidgene_service::service::geneanet_sync::confirm_link(
                viewer_from_ctx(ctx),
                &sync_context(ctx),
                tree_id,
                input,
            )
            .await?)
        })
        .await
    }

    /// Unlink tree `treeId`, as `DELETE /trees/{treeId}/geneanet/sync/link`
    /// does. Answers `true`.
    async fn unlink_geneanet(&self, ctx: &Context<'_>, tree_id: ID) -> Result<bool> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            oxidgene_service::service::geneanet_sync::unlink(
                db_from_ctx(ctx),
                super::types::geneanet_sync_from_ctx(ctx),
                tree_id,
            )
            .await?;
            Ok(true)
        })
        .await
    }

    /// Turn tree `treeId`'s record-by-record writes on Geneanet on or off,
    /// as `PUT /trees/{treeId}/geneanet/sync/record-writes` does.
    async fn set_geneanet_record_writes(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        enabled: bool,
    ) -> Result<oxidgene_contract::geneanet_sync::GeneanetStatus> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(oxidgene_service::service::geneanet_sync::set_record_writes(
                db_from_ctx(ctx),
                super::types::geneanet_sync_from_ctx(ctx),
                tree_id,
                enabled,
            )
            .await?)
        })
        .await
    }

    /// Say whether the syncs of tree `treeId` import the persons Geneanet's
    /// media name outside the tree, as
    /// `PUT /trees/{treeId}/geneanet/sync/outside-tree` does.
    async fn set_geneanet_outside_tree(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        enabled: bool,
    ) -> Result<oxidgene_contract::geneanet_sync::GeneanetStatus> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(oxidgene_service::service::geneanet_sync::set_outside_tree(
                db_from_ctx(ctx),
                super::types::geneanet_sync_from_ctx(ctx),
                tree_id,
                enabled,
            )
            .await?)
        })
        .await
    }

    /// Start writing tree `treeId`'s waiting records on Geneanet, as
    /// `POST /trees/{treeId}/geneanet/sync/writes` does.
    async fn start_geneanet_writes(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        base: String,
    ) -> Result<oxidgene_contract::geneanet_sync::GeneanetStep> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(oxidgene_service::service::geneanet_sync::start_writes(
                &sync_context(ctx),
                tree_id,
                &base,
            )
            .await?)
        })
        .await
    }

    /// Start a synchronisation of tree `treeId`, as
    /// `POST /trees/{treeId}/geneanet/sync/start` does.
    async fn start_geneanet_sync(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        base: String,
    ) -> Result<oxidgene_contract::geneanet_sync::GeneanetStep> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(oxidgene_service::service::geneanet_sync::start_sync(
                &sync_context(ctx),
                tree_id,
                &base,
            )
            .await?)
        })
        .await
    }

    /// Hand the answers of the last step of tree `treeId`'s link or
    /// synchronisation, as `POST /trees/{treeId}/geneanet/sync/answers`
    /// does.
    async fn answer_geneanet(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: oxidgene_contract::geneanet_sync::GeneanetAnswers,
    ) -> Result<oxidgene_contract::geneanet_sync::GeneanetStep> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(oxidgene_service::service::geneanet_sync::answer(
                viewer_from_ctx(ctx),
                &sync_context(ctx),
                tree_id,
                input.answers,
            )
            .await?)
        })
        .await
    }

    /// Apply the review of tree `treeId`'s synchronisation, as
    /// `POST /trees/{treeId}/geneanet/sync/apply` does.
    async fn apply_geneanet_sync(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: oxidgene_contract::geneanet_sync::GeneanetApply,
    ) -> Result<oxidgene_contract::geneanet_sync::GeneanetReceipt> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(oxidgene_service::service::geneanet_sync::apply(
                viewer_from_ctx(ctx),
                &sync_context(ctx),
                tree_id,
                input,
            )
            .await?)
        })
        .await
    }

    /// The file that replaces tree `treeId`'s Geneanet tree, as
    /// `POST /trees/{treeId}/geneanet/sync/push` does.
    async fn start_geneanet_push(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: Option<oxidgene_contract::geneanet_sync::GeneanetPushStart>,
    ) -> Result<oxidgene_contract::geneanet_sync::GeneanetPush> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(oxidgene_service::service::geneanet_sync::start_push(
                db_from_ctx(ctx),
                super::types::geneanet_sync_from_ctx(ctx),
                tree_id,
                input.unwrap_or_default(),
            )
            .await?)
        })
        .await
    }

    /// Cancel the pending replacement of tree `treeId`'s Geneanet tree, as
    /// `DELETE /trees/{treeId}/geneanet/sync/push` does.
    async fn cancel_geneanet_push(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
    ) -> Result<oxidgene_contract::geneanet_sync::GeneanetStatus> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            Ok(oxidgene_service::service::geneanet_sync::cancel_push(
                db_from_ctx(ctx),
                super::types::geneanet_sync_from_ctx(ctx),
                tree_id,
            )
            .await?)
        })
        .await
    }

    // ── Geneanet import wizard ───────────────────────────────────────

    /// Queue a Geneanet tree import with the media of a saved session sent
    /// with it, as `POST /trees/{treeId}/geneanet/session-import` does: the
    /// session's media are copied into job storage before the answer, and
    /// no path is exchanged, so it is served everywhere.
    async fn import_geneanet_session(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        input: GeneanetSessionImportInput,
    ) -> Result<JobStarted> {
        boxed(async move {
            let tree_id = live_tree(ctx, &tree_id).await?;
            let decode = |encoded: &str, what: &str| {
                base64::engine::general_purpose::STANDARD
                    .decode(encoded)
                    .map_err(|error| {
                        oxidgene_core::OxidGeneError::Validation(format!(
                            "invalid {what} base64: {error}"
                        ))
                    })
            };
            let gw = decode(&input.gw_base64, ".gw")?;
            let _intake = oxidgene_service::service::intake::slot(viewer_from_ctx(ctx)).await?;
            let work_dir = super::types::work_dir_from_ctx(ctx);
            let mut session = work_dir.anonymous_file()?;
            std::io::copy(
                &mut base64::read::DecoderReader::new(
                    input.session_base64.as_bytes(),
                    &base64::engine::general_purpose::STANDARD,
                ),
                &mut session,
            )
            .map_err(|error| {
                oxidgene_core::OxidGeneError::Validation(format!("invalid session base64: {error}"))
            })?;
            std::io::Seek::rewind(&mut session)?;
            let job_id = oxidgene_service::service::background_job::stage_geneanet_session_import(
                viewer_from_ctx(ctx),
                db_from_ctx(ctx),
                &**media_from_ctx(ctx),
                work_dir,
                tree_id,
                oxidgene_service::service::background_job::GeneanetSessionImport {
                    gw,
                    file_name: input.file_name,
                    session,
                    media_fidelity: input.media_fidelity,
                },
            )
            .await?;
            Ok(JobStarted { job_id })
        })
        .await
    }

    // ── History Mutations ────────────────────────────────────────────

    /// Put a record back as one of its versions had it. The restore is a
    /// write of its own, returned as its audit entry. Mirrors
    /// `POST /trees/{treeId}/history/{recordType}/{recordId}/revert`.
    async fn revert_record(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        record_type: RecordType,
        record_id: ID,
        version: i32,
    ) -> Result<oxidgene_core::history::AuditEntry> {
        boxed(async move {
            let db = db_from_ctx(ctx);
            let profiles = profiles_from_ctx(ctx);
            let tid = live_tree(ctx, &tree_id).await?;
            let rid = uuid(&record_id)?;
            let seen = oxidgene_service::authz::redaction::redaction(
                reader_from_ctx(ctx),
                profiles,
                viewer_from_ctx(ctx),
                tid,
            )
            .await?;
            oxidgene_service::service::history_reads::require_restorable(
                reader_from_ctx(ctx),
                &seen,
                tid,
                record_type,
                rid,
            )
            .await?;
            let entry = history::restore(
                viewer_from_ctx(ctx),
                db,
                profiles,
                tid,
                record_type,
                rid,
                version,
            )
            .await?;
            Ok(entry)
        })
        .await
    }

    // ── Projection Admin Mutations ───────────────────────────────────

    /// Rebuild every projection of a tree (all persons + search index).
    async fn rebuild_tree_profiles(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
    ) -> Result<ProfileRebuild> {
        boxed(async move {
            let profiles = profiles_from_ctx(ctx);
            let tid = live_tree(ctx, &tree_id).await?;
            let count = profiles.rebuild_tree(tid).await?;
            Ok(ProfileRebuild {
                rebuilt: true,
                persons_count: count,
            })
        })
        .await
    }

    /// Rebuild the projection of a single person.
    async fn rebuild_person_profile(
        &self,
        ctx: &Context<'_>,
        tree_id: ID,
        person_id: ID,
    ) -> Result<ProfileRebuild> {
        boxed(async move {
            let profiles = profiles_from_ctx(ctx);
            let tid = live_tree(ctx, &tree_id).await?;
            let pid = uuid(&person_id)?;
            profiles.rebuild_one(tid, pid).await?;
            Ok(ProfileRebuild {
                rebuilt: true,
                persons_count: 1,
            })
        })
        .await
    }

    /// Drop every projection of a tree. For debugging or after bulk operations.
    async fn drop_tree_profiles(&self, ctx: &Context<'_>, tree_id: ID) -> Result<bool> {
        boxed(async move {
            let profiles = profiles_from_ctx(ctx);
            let tid = live_tree(ctx, &tree_id).await?;
            profiles.drop_tree(tid).await?;
            Ok(true)
        })
        .await
    }
}

/// What a Geneanet link's or synchronisation's step needs of the schema.
fn sync_context<'a>(
    ctx: &'a Context<'_>,
) -> oxidgene_service::service::geneanet_sync::SyncContext<'a> {
    oxidgene_service::service::geneanet_sync::SyncContext {
        db: db_from_ctx(ctx),
        profiles: super::types::profiles_from_ctx(ctx),
        media: &**media_from_ctx(ctx),
        work_dir: super::types::work_dir_from_ctx(ctx),
        sessions: super::types::geneanet_sync_from_ctx(ctx),
    }
}
