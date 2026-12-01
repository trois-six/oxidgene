//! Event writes and witnesses: the same steps whether REST or GraphQL asked.
//!
//! Each write checks that every record it names belongs to the tree, derives
//! the event's sort date, rewrites the projections of the persons it shows
//! on, and records the change, in one transaction. A witness is addressed
//! through its event and must belong to it.

use oxidgene_core::OxidGeneError;
use oxidgene_core::access::ViewerContext;
use oxidgene_core::history::AuditEntity;
use oxidgene_core::types::{Connection, Event, EventWitness, RecordKind, SpouseAge};
use oxidgene_core::{Calendar, DateQualifier, EventType};
use oxidgene_db::repo::{
    EventDetails, EventDetailsPatch, EventFilter, EventRepo, EventSpouseAgeRepo, EventWitnessRepo,
    PaginationParams,
};
use oxidgene_db::sea_orm::DatabaseConnection;
use serde::Deserialize;
use uuid::Uuid;

use crate::authz::records::Records;
use crate::profile::{ProfileService, invalidation};
use crate::service::event_date;
use crate::service::history::Change;
use crate::service::scope::{TreeResource, begin_tree_write, commit_tx, require_tree_resource};
use oxidgene_contract::patch::double_option;

/// An event to create: what happened, when, where, and to whom — a person or
/// a family.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct NewEvent {
    pub event_type: EventType,
    pub date_value: Option<String>,
    #[serde(default)]
    pub date_qualifier: DateQualifier,
    #[serde(default)]
    pub date_value2: Option<String>,
    #[serde(default)]
    pub calendar: Calendar,
    #[serde(default)]
    pub cause: Option<String>,
    /// The age the record gives, for an individual event: a GEDCOM age
    /// (`34y`, `< 1y 6m`, `CHILD`), stored in canonical form.
    #[serde(default)]
    pub age: Option<String>,
    /// The authority responsible for the event's record.
    #[serde(default)]
    pub agency: Option<String>,
    /// What an attribute's value is, when the record says it apart from the
    /// value (its `TYPE`); blank for none.
    #[serde(default)]
    pub classification: Option<String>,
    /// For an individual event, a family it names without belonging to it
    /// (an adoptive family, the family a child is sealed to).
    #[serde(default)]
    pub related_family_id: Option<Uuid>,
    /// For a family event, the age its record gives for each spouse named.
    #[serde(default)]
    pub spouse_ages: Vec<SpouseAge>,
    pub place_id: Option<Uuid>,
    pub person_id: Option<Uuid>,
    pub family_id: Option<Uuid>,
    pub description: Option<String>,
}

/// The fields an event update changes: `None` keeps a field, and `Some(None)`
/// clears an optional one. The owner of an event never changes.
#[derive(Debug, Default, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct EventPatch {
    pub event_type: Option<EventType>,
    #[serde(default, deserialize_with = "double_option")]
    pub date_value: Option<Option<String>>,
    pub date_qualifier: Option<DateQualifier>,
    #[serde(default, deserialize_with = "double_option")]
    pub date_value2: Option<Option<String>>,
    pub calendar: Option<Calendar>,
    #[serde(default, deserialize_with = "double_option")]
    pub cause: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub age: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub agency: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub classification: Option<Option<String>>,
    /// The family an individual event names without belonging to it.
    #[serde(default, deserialize_with = "double_option")]
    pub related_family_id: Option<Option<Uuid>>,
    /// Replaces a family event's spouse ages when given; an empty list
    /// clears them.
    #[serde(default)]
    pub spouse_ages: Option<Vec<SpouseAge>>,
    #[serde(default, deserialize_with = "double_option")]
    pub place_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "double_option")]
    pub description: Option<Option<String>>,
}

/// A witness to add to an event.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
pub struct NewWitness {
    pub person_id: Uuid,
    pub relation: Option<String>,
    #[serde(default)]
    pub sort_order: i32,
}

/// The events of `tree_id` the viewer of `records` sees, narrowed by
/// `filter`, a page at a time. A person or family filter naming a record of
/// another tree is not found.
pub async fn list_events(
    db: &DatabaseConnection,
    records: &Records,
    tree_id: Uuid,
    filter: &EventFilter,
    params: &PaginationParams,
) -> Result<Connection<Event>, OxidGeneError> {
    for (resource, id) in [
        (TreeResource::Person, filter.person_id),
        (TreeResource::Family, filter.family_id),
    ] {
        if let Some(id) = id {
            require_tree_resource(db, tree_id, resource, id).await?;
        }
    }
    let leave_out = records.leave_out(RecordKind::Event);
    Ok(records.page(EventRepo::list_visible(db, tree_id, filter, params, leave_out).await?))
}

/// Event `id` of `tree_id`, unless the viewer of `records` may not see it.
pub async fn get_event(
    db: &DatabaseConnection,
    records: &Records,
    tree_id: Uuid,
    id: Uuid,
) -> Result<Event, OxidGeneError> {
    require_tree_resource(db, tree_id, TreeResource::Event, id).await?;
    records.require(EventRepo::get(db, id).await?)
}

/// Create an event in `tree_id`.
pub async fn create_event(
    viewer: &ViewerContext,
    db: &DatabaseConnection,
    profiles: &ProfileService,
    tree_id: Uuid,
    mut new: NewEvent,
) -> Result<Event, OxidGeneError> {
    let (details, spouse_ages) = new_details(&mut new)?;
    // Derived here, never taken from the request — see `service::event_date`.
    let date_sort = event_date::derive(new.calendar, new.date_value.as_deref());
    let txn = begin_tree_write(db, tree_id).await?;
    for (resource, id) in [
        (TreeResource::Place, new.place_id),
        (TreeResource::Person, new.person_id),
        (TreeResource::Family, new.family_id),
        (TreeResource::Family, details.related_family_id),
    ] {
        if let Some(id) = id {
            require_tree_resource(&txn, tree_id, resource, id).await?;
        }
    }
    let id = Uuid::now_v7();
    // The event does not exist yet: its owner is named directly.
    let pending = Change::create(viewer, tree_id, AuditEntity::Event, id)
        .owner(new.person_id, None, new.family_id, None)
        .event(id)
        .prepare(&txn)
        .await?;
    let event = EventRepo::create(
        &txn,
        id,
        tree_id,
        new.event_type,
        new.date_value,
        date_sort,
        new.place_id,
        new.person_id,
        new.family_id,
        new.description,
        new.date_qualifier,
        new.date_value2,
        new.calendar,
        details,
    )
    .await?;
    let event = write_spouse_ages(
        &txn,
        event,
        (!spouse_ages.is_empty()).then_some(spouse_ages),
    )
    .await?;
    // A person's event or a family's.
    let affected =
        invalidation::affected_persons_for_event(&txn, new.person_id, new.family_id).await?;
    profiles
        .invalidate_for_mutation(&txn, tree_id, &affected)
        .await?;
    pending.record(&txn).await?;
    commit_tx(txn).await?;
    Ok(event)
}

/// Update event `id` of `tree_id`. A place of another tree is not found.
pub async fn update_event(
    viewer: &ViewerContext,
    db: &DatabaseConnection,
    profiles: &ProfileService,
    tree_id: Uuid,
    id: Uuid,
    mut patch: EventPatch,
) -> Result<Event, OxidGeneError> {
    let txn = begin_tree_write(db, tree_id).await?;
    require_tree_resource(&txn, tree_id, TreeResource::Event, id).await?;
    require_patched_records(&txn, tree_id, &patch).await?;
    // Derived from the patched state, reading whichever half the patch leaves
    // alone off the stored event — see `service::event_date`.
    let stored = EventRepo::get(&txn, id).await?;
    let individual = stored.person_id.is_some() && stored.family_id.is_none();
    let (details, spouse_ages) = patch_details(&mut patch, stored.family_id.is_some(), individual)?;
    let pending = Change::update(viewer, tree_id, AuditEntity::Event, id)
        .event(id)
        .prepare(&txn)
        .await?;
    let date_sort = Some(event_date::derive_patch(
        stored.calendar,
        stored.date_value.as_deref(),
        patch.calendar,
        patch.date_value.as_ref().map(Option::as_deref),
    ));
    let event = EventRepo::update(
        &txn,
        id,
        patch.event_type,
        patch.date_value,
        date_sort,
        patch.place_id,
        patch.description,
        patch.date_qualifier,
        patch.date_value2,
        patch.calendar,
        details,
    )
    .await?;
    let event = write_spouse_ages(&txn, event, spouse_ages).await?;
    let affected =
        invalidation::affected_persons_for_event(&txn, event.person_id, event.family_id).await?;
    profiles
        .invalidate_for_mutation(&txn, tree_id, &affected)
        .await?;
    pending.record(&txn).await?;
    commit_tx(txn).await?;
    Ok(event)
}

/// The records an update names by id must belong to the tree: its place and
/// its related family, when the patch sets them.
async fn require_patched_records(
    txn: &impl oxidgene_db::sea_orm::ConnectionTrait,
    tree_id: Uuid,
    patch: &EventPatch,
) -> Result<(), OxidGeneError> {
    if let Some(Some(place_id)) = patch.place_id {
        require_tree_resource(txn, tree_id, TreeResource::Place, place_id).await?;
    }
    if let Some(Some(family_id)) = patch.related_family_id {
        require_tree_resource(txn, tree_id, TreeResource::Family, family_id).await?;
    }
    Ok(())
}

/// Delete event `id` of `tree_id`, and every row that is its alone
/// (docs/data-model.md, Deletion).
pub async fn delete_event(
    viewer: &ViewerContext,
    db: &DatabaseConnection,
    profiles: &ProfileService,
    tree_id: Uuid,
    id: Uuid,
) -> Result<(), OxidGeneError> {
    let txn = begin_tree_write(db, tree_id).await?;
    require_tree_resource(&txn, tree_id, TreeResource::Event, id).await?;
    let event = EventRepo::get(&txn, id).await?;
    let pending = Change::delete(viewer, tree_id, AuditEntity::Event, id)
        .event(id)
        .prepare(&txn)
        .await?;
    EventRepo::delete(&txn, id).await?;
    let affected =
        invalidation::affected_persons_for_event(&txn, event.person_id, event.family_id).await?;
    profiles
        .invalidate_for_mutation(&txn, tree_id, &affected)
        .await?;
    pending.record(&txn).await?;
    commit_tx(txn).await
}

/// The details and spouse ages `new` gives, checked and in canonical form,
/// taken out of it. An event belongs to a person or to a family, never to
/// both: every reader takes one owner for granted.
fn new_details(new: &mut NewEvent) -> Result<(EventDetails, Vec<SpouseAge>), OxidGeneError> {
    if new.person_id.is_some() && new.family_id.is_some() {
        return Err(OxidGeneError::Validation(
            "an event belongs to a person or to a family, not both".to_string(),
        ));
    }
    let family_event = new.family_id.is_some();
    let individual = new.person_id.is_some();
    check_related_family(new.related_family_id, individual)?;
    let details = EventDetails {
        cause: new.cause.take(),
        age: canonical_age(new.age.as_deref(), family_event)?,
        agency: blank_to_none(new.agency.take()),
        classification: blank_to_none(new.classification.take()),
        related_family_id: new.related_family_id,
    };
    let ages = canonical_spouse_ages(std::mem::take(&mut new.spouse_ages), family_event)?;
    Ok((details, ages))
}

/// The details and spouse ages `patch` changes, checked and in canonical
/// form, taken out of it.
fn patch_details(
    patch: &mut EventPatch,
    family_event: bool,
    individual: bool,
) -> Result<(EventDetailsPatch, Option<Vec<SpouseAge>>), OxidGeneError> {
    // A clearing patch (`Some(None)`) is always allowed.
    check_related_family(patch.related_family_id.flatten(), individual)?;
    let details = EventDetailsPatch {
        cause: patch.cause.take(),
        age: patch
            .age
            .take()
            .map(|age| canonical_age(age.as_deref(), family_event))
            .transpose()?,
        agency: patch.agency.take().map(blank_to_none),
        classification: patch.classification.take().map(blank_to_none),
        related_family_id: patch.related_family_id.take(),
    };
    let ages = patch
        .spouse_ages
        .take()
        .map(|ages| canonical_spouse_ages(ages, family_event))
        .transpose()?;
    Ok((details, ages))
}

/// A related family is allowed only on an individual event: a family event's
/// family is its own (`family_id`), so a related family must never make it so.
fn check_related_family(
    related_family: Option<Uuid>,
    individual: bool,
) -> Result<(), OxidGeneError> {
    if related_family.is_some() && !individual {
        return Err(OxidGeneError::Validation(
            "related_family_id: only an individual event names a family it does not belong to"
                .to_string(),
        ));
    }
    Ok(())
}

/// `event` once `ages`, when given, replace its spouse ages — a family
/// event's only.
async fn write_spouse_ages(
    txn: &impl oxidgene_db::sea_orm::ConnectionTrait,
    event: Event,
    ages: Option<Vec<SpouseAge>>,
) -> Result<Event, OxidGeneError> {
    match (ages, event.family_id) {
        (Some(ages), Some(family_id)) => {
            EventSpouseAgeRepo::replace(txn, event.id, family_id, &ages).await?;
            EventRepo::get(txn, event.id).await
        }
        _ => Ok(event),
    }
}

/// `age` in the canonical form an event stores, `None` when blank. An age
/// that is not a GEDCOM age is refused, and so is any age on a family event:
/// there, each spouse's age is recorded on its own.
fn canonical_age(age: Option<&str>, family_event: bool) -> Result<Option<String>, OxidGeneError> {
    let age = oxidgene_core::types::age::normalize(age.unwrap_or_default())
        .map_err(|e| OxidGeneError::Validation(format!("age: {e}")))?;
    if age.is_some() && family_event {
        return Err(OxidGeneError::Validation(
            "age: a family event records each spouse's age, not its own".to_string(),
        ));
    }
    Ok(age)
}

/// `ages` with each age in canonical form and the blank ones left out. A
/// spouse age is refused on an individual event, and so is one that is not
/// an age.
fn canonical_spouse_ages(
    ages: Vec<SpouseAge>,
    family_event: bool,
) -> Result<Vec<SpouseAge>, OxidGeneError> {
    let mut canonical = Vec::with_capacity(ages.len());
    for SpouseAge { person_id, age } in ages {
        let Some(age) = oxidgene_core::types::age::normalize(&age)
            .map_err(|e| OxidGeneError::Validation(format!("spouse_ages: {e}")))?
        else {
            continue;
        };
        canonical.push(SpouseAge { person_id, age });
    }
    if !canonical.is_empty() && !family_event {
        return Err(OxidGeneError::Validation(
            "spouse_ages: only a family event records its spouses' ages".to_string(),
        ));
    }
    Ok(canonical)
}

/// `text`, unless it is blank.
fn blank_to_none(text: Option<String>) -> Option<String> {
    text.filter(|t| !t.trim().is_empty())
}

/// The witnesses of event `event_id` of `tree_id`, as the viewer of
/// `records` sees them: an absent witness left out, a hidden one under the
/// identifier the viewer may know them by.
pub async fn list_witnesses(
    db: &DatabaseConnection,
    records: &Records,
    tree_id: Uuid,
    event_id: Uuid,
) -> Result<Vec<EventWitness>, OxidGeneError> {
    require_tree_resource(db, tree_id, TreeResource::Event, event_id).await?;
    records.require_id(RecordKind::Event, event_id)?;
    let witnesses = EventWitnessRepo::list_by_event(db, event_id).await?;
    Ok(visible_witnesses(records, witnesses))
}

/// `witnesses` as the viewer of `records` sees them.
pub fn visible_witnesses(records: &Records, witnesses: Vec<EventWitness>) -> Vec<EventWitness> {
    if records.is_unrestricted() {
        return witnesses;
    }
    witnesses
        .into_iter()
        .filter_map(|mut witness| {
            witness.person_id = records.person_id(witness.person_id)?;
            Some(witness)
        })
        .collect()
}

/// Add a witness to event `event_id` of `tree_id`.
pub async fn add_witness(
    viewer: &ViewerContext,
    db: &DatabaseConnection,
    tree_id: Uuid,
    event_id: Uuid,
    new: NewWitness,
) -> Result<EventWitness, OxidGeneError> {
    let id = Uuid::now_v7();
    let txn = begin_tree_write(db, tree_id).await?;
    require_tree_resource(&txn, tree_id, TreeResource::Event, event_id).await?;
    require_tree_resource(&txn, tree_id, TreeResource::Person, new.person_id).await?;
    let pending = Change::create(viewer, tree_id, AuditEntity::EventWitness, id)
        .event(event_id)
        .prepare(&txn)
        .await?;
    let witness = EventWitnessRepo::create(
        &txn,
        id,
        event_id,
        new.person_id,
        new.relation,
        new.sort_order,
    )
    .await?;
    pending.record(&txn).await?;
    commit_tx(txn).await?;
    Ok(witness)
}

/// Remove witness `witness_id` of `tree_id`.
///
/// `event_id`, when given, is the event the caller addresses the witness
/// through; a witness of another event is then not found.
pub async fn remove_witness(
    viewer: &ViewerContext,
    db: &DatabaseConnection,
    tree_id: Uuid,
    event_id: Option<Uuid>,
    witness_id: Uuid,
) -> Result<(), OxidGeneError> {
    let txn = begin_tree_write(db, tree_id).await?;
    require_tree_resource(&txn, tree_id, TreeResource::EventWitness, witness_id).await?;
    let witness = EventWitnessRepo::get(&txn, witness_id).await?;
    if event_id.is_some_and(|event_id| event_id != witness.event_id) {
        return Err(OxidGeneError::NotFound {
            entity: "EventWitness",
            id: witness_id,
        });
    }
    let pending = Change::delete(viewer, tree_id, AuditEntity::EventWitness, witness_id)
        .event(witness.event_id)
        .prepare(&txn)
        .await?;
    EventWitnessRepo::delete(&txn, witness_id).await?;
    pending.record(&txn).await?;
    commit_tx(txn).await
}
