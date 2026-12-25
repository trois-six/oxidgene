//! The sections of a person's profile, shared by the person page and the
//! couple page.
//!
//! `build_profile` turns one person's detail bundle into everything the
//! sections draw, once per load; the `*_section` functions render one card
//! each from it. The person page stacks every section of one profile. The
//! couple page lays the same sections of two profiles side by side, leaves the
//! union they share out of both columns, and draws it once across the two.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use chrono::NaiveDate;
use dioxus::prelude::*;
use oxidgene_core::Sex;
use oxidgene_core::enums::{Calendar, DateQualifier, EventType, SpouseRole};
use oxidgene_core::projection::Pedigree;
use oxidgene_core::types::{
    Event as DomainEvent, Note, Person, PersonName, PortraitRef, QualifiedYear, RecordKind, TagRef,
    Tree, Vignette,
};
use uuid::Uuid;

use crate::api::{
    ApiClient, ApiError, CroppedSource, DrawnGallery, GalleryBundle, MediaWithLink,
    PersonDetailBundle, ResolvedPictures,
};
use oxidgene_archives::{CitationEvidence, HeldAt};

use crate::archive_viewer::{ArchiveOffer, ArchiveSourceLink};
use crate::components::cropped_image::CroppedImage;
use crate::components::date_input::{DateKind, DatePhrase, event_date_phrase, format_event_date};
use crate::components::document_form::DocumentForm;
use crate::components::empty_state::EmptyState;
use crate::components::media_gallery::{MediaEventLinkOption, MediaGallery, MediaOwner};
use crate::components::pedigree_chart::{Portraits, SharedPedigree};
use crate::components::reference_tooltip::{GivenNamesHover, OccupationsHover};
use crate::components::resource_view::{ResourceView, SkeletonShape, retry_of};
use crate::components::tags::{MenuTarget, RecordMenu, RecordMenuButton, TagBadges};
use crate::components::tree_cache::{fetch_tree_cached, use_tree_cache};
use crate::i18n::{I18n, use_i18n};
use crate::placeholder::{Placeholder, Placeholders as _};
use crate::router::{Route, push_tree_route};
use crate::shared::Shared;
use crate::ui_observability::{UiLoadTrace, use_traced_resource};
use crate::utils::{event_type_label_key, note_html_for_display, opt_str, resolve_name};
use crate::writes::use_write_generations;

// ── Derived model ────────────────────────────────────────────────────────

/// Indicates the origin of an event relative to the displayed person.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum EventOrigin {
    /// Event directly attached to this person (birth, death, occupation…).
    Individual,
    /// Event from a conjugal family (marriage, divorce…).
    ConjugalFamily,
    /// Event from a child (birth, death, baptism, burial of a child).
    ChildFamily,
    /// Event from the parental family (parent death, sibling birth…).
    ParentalFamily,
}

/// An event enriched with origin metadata for display purposes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EnrichedEvent {
    pub event: DomainEvent,
    pub origin: EventOrigin,
    /// Optional context label (e.g. spouse name, sibling name).
    pub context: Option<String>,
    /// The person's own union the event belongs to: that family's own events
    /// and its children's. The couple page draws these once, for both spouses.
    pub union_id: Option<Uuid>,
}

/// One of a person's own unions: partner(s), their role in it,
/// marriage/divorce info, and the children born into it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UnionGroup {
    pub family_id: Uuid,
    /// The union's earliest dated event, which orders the unions.
    pub sort_date: Option<NaiveDate>,
    pub partner_ids: Vec<Uuid>,
    pub role: SpouseRole,
    pub marriage_date: Option<DatePhrase>,
    pub marriage_place: Option<String>,
    pub divorce_date: Option<DatePhrase>,
    pub child_ids: Vec<Uuid>,
}

/// A group of half-siblings sharing one parent with this person, born from
/// that parent's union with someone other than this person's other parent.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SiblingGroup {
    pub common_parent_id: Uuid,
    pub other_parent_id: Option<Uuid>,
    pub child_ids: Vec<Uuid>,
}

/// The family narrative: parents, own unions, full siblings, half-siblings.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct FamilyNarrative {
    pub parent_ids: Vec<Uuid>,
    pub unions: Vec<UnionGroup>,
    pub full_sibling_ids: Vec<Uuid>,
    pub half_sibling_groups: Vec<SiblingGroup>,
}

/// One clause of the birth/death vitals sentence — kept structured (rather
/// than a flat formatted string) so the date/age can be rendered in bold.
pub(crate) enum VitalClause {
    Event {
        event_type: EventType,
        date: DatePhrase,
        place: Option<String>,
    },
    Age(AgeSpan),
    Occupation(Vec<String>),
}

/// The header's name, split so only the given name itself becomes hoverable
/// while the rendered text stays identical to `display_name`.
#[derive(Default)]
pub(crate) struct HeaderName {
    pub display_name: String,
    pub prefix: Option<String>,
    pub given: Option<String>,
    pub rest: String,
    /// Alternate names shown under the header name, e.g. "(Given Surname)".
    pub alt_names: Vec<String>,
}

/// Everything the profile sections of one person draw, derived once per load.
pub(crate) struct Profile {
    pub person_id: Uuid,
    pub person: Option<Person>,
    pub sosa_number: Option<u64>,
    pub name: HeaderName,
    pub vitals: Vec<VitalClause>,
    pub family: FamilyNarrative,
    /// Chronological: individual, conjugal, child and parental events.
    pub events: Vec<EnrichedEvent>,
    /// Every name in the bundle, keyed by person: a placeholder's is its
    /// label (see [`crate::placeholder`]).
    pub names: HashMap<Uuid, Vec<PersonName>>,
    /// The persons of the bundle and of its ancestry shown as placeholders.
    pub placeholders: HashMap<Uuid, Placeholder>,
    pub places: HashMap<Uuid, String>,
    pub sexes: HashMap<Uuid, Sex>,
    /// "birth-death" suffixes, matching the pedigree cards.
    pub lifespans: HashMap<Uuid, String>,
    /// One rendered citation per source, keyed by event.
    pub citations_by_event: HashMap<Uuid, Vec<EventCitation>>,
    /// The documents proving each event, keyed by the event they document.
    pub evidence_by_event: HashMap<Uuid, EventEvidence>,
    pub bundle: Arc<PersonDetailBundle>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EventCitation {
    pub citation_id: Uuid,
    pub text: String,
    pub archive: Option<ArchiveOffer>,
    pub tags: Vec<TagRef>,
}

impl Profile {
    pub fn name_of(&self, person_id: Uuid, i18n: &I18n) -> String {
        resolve_name(person_id, &self.names, i18n)
    }

    /// Whether `person_id`'s own page may be opened from this one.
    pub fn navigable(&self, person_id: Uuid) -> bool {
        self.placeholders.navigable(person_id)
    }

    pub fn place_name(&self, place_id: Uuid) -> String {
        self.places.get(&place_id).cloned().unwrap_or_default()
    }

    /// The media the person's own gallery shows: attached to them directly,
    /// or, when `with_unions` is set, to one of their couples too.
    pub fn profile_tiles(&self, with_unions: bool) -> Vec<MediaWithLink> {
        self.bundle
            .profile_media
            .iter()
            .filter(|item| with_unions || item.family_id.is_none())
            .map(|item| item.to_tile())
            .collect()
    }

    pub fn union_family_ids(&self) -> Vec<Uuid> {
        self.family.unions.iter().map(|u| u.family_id).collect()
    }

    /// The person's couples: their unions with a known partner, earliest
    /// first. A union recorded without a partner is not a couple.
    pub fn couples(&self) -> impl Iterator<Item = &UnionGroup> {
        self.family
            .unions
            .iter()
            .filter(|union| !union.partner_ids.is_empty())
    }

    /// The couple the couple view opens on for this person, if they have one.
    pub fn default_couple_id(&self) -> Option<Uuid> {
        self.couples().next().map(|union| union.family_id)
    }
}

/// A union's earliest dated event — its marriage, usually.
pub(crate) fn union_sort_date<'a>(
    events: impl IntoIterator<Item = &'a DomainEvent>,
) -> Option<NaiveDate> {
    events.into_iter().filter_map(|event| event.date_sort).min()
}

/// Orders unions by their earliest dated event. Undated unions follow, in
/// the order they were recorded.
pub(crate) fn sort_unions_chronologically<T>(
    unions: &mut [T],
    sort_date: impl Fn(&T) -> Option<NaiveDate>,
) {
    unions.sort_by_key(|union| {
        let date = sort_date(union);
        (date.is_none(), date)
    });
}

/// Which spouse of a couple the couple view draws on the left and which on
/// the right: the husband always on the left, the wife on the right. A
/// partner is placed by sex, and two spouses the rule cannot tell apart keep
/// their recorded order. A lone spouse keeps their side, the other one empty.
pub(crate) fn couple_sides(
    spouses: &[oxidgene_core::types::FamilySpouse],
    sex_of: impl Fn(Uuid) -> Sex,
) -> (Option<Uuid>, Option<Uuid>) {
    let side = |spouse: &oxidgene_core::types::FamilySpouse| match spouse.role {
        SpouseRole::Husband => 0,
        SpouseRole::Wife => 2,
        SpouseRole::Partner => match sex_of(spouse.person_id) {
            Sex::Male => 0,
            Sex::Unknown => 1,
            Sex::Female => 2,
        },
    };
    let mut ordered: Vec<_> = spouses.iter().collect();
    ordered.sort_by_key(|spouse| (side(spouse), spouse.sort_order));
    match ordered.as_slice() {
        [] => (None, None),
        [only] if side(only) == 2 => (None, Some(only.person_id)),
        [only] => (Some(only.person_id), None),
        [left, right, ..] => (Some(left.person_id), Some(right.person_id)),
    }
}

/// A [`Profile`] shared by pointer between a page and the sections it renders.
#[derive(Clone)]
pub(crate) struct SharedProfile(Arc<Profile>);

impl SharedProfile {
    pub fn new(profile: Profile) -> Self {
        Self(Arc::new(profile))
    }
}

impl PartialEq for SharedProfile {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::ops::Deref for SharedProfile {
    type Target = Profile;

    fn deref(&self) -> &Profile {
        &self.0
    }
}

/// A family's marriage date/place and divorce date, earliest first.
fn union_marriage_divorce(
    events: Option<&Vec<&DomainEvent>>,
    places: &HashMap<Uuid, String>,
    i18n: &I18n,
) -> (Option<DatePhrase>, Option<String>, Option<DatePhrase>) {
    let mut marriage_date = None;
    let mut marriage_place = None;
    let mut divorce_date = None;
    if let Some(events) = events {
        let mut sorted: Vec<&DomainEvent> = events.to_vec();
        sorted.sort_by_key(|e| e.date_sort);
        for e in sorted {
            match e.event_type {
                EventType::Marriage if marriage_date.is_none() => {
                    marriage_date = Some(event_date_phrase(i18n, e)).filter(|d| !d.is_empty());
                    marriage_place = e
                        .place_id
                        .map(|id| places.get(&id).cloned().unwrap_or_default());
                }
                EventType::Divorce if divorce_date.is_none() => {
                    divorce_date = Some(event_date_phrase(i18n, e)).filter(|d| !d.is_empty());
                }
                _ => {}
            }
        }
    }
    (marriage_date, marriage_place, divorce_date)
}

/// A date as a sentence carries it: « le 7 mars 1799 », « en an VII »,
/// « vers 1799 ».
fn date_in_sentence(i18n: &I18n, date: &DatePhrase) -> String {
    match date.kind {
        DateKind::Day => i18n.t_args("person.family.on_date", &[("date", &date.text)]),
        DateKind::Period => i18n.t_args("date.in", &[("date", &date.text)]),
        DateKind::Qualified => date.text.clone(),
    }
}

/// The vitals key matching both the displayed event and the person's sex.
fn vitals_event_key(event_type: EventType, has_date: bool, sex: Sex) -> String {
    let event = match event_type {
        EventType::Birth => "born",
        EventType::Baptism => "baptized",
        EventType::Death => "died",
        EventType::Burial => "buried",
        _ => unreachable!("only birth/death vital events have a header label"),
    };
    let date = if has_date { "prefix" } else { "no_date" };
    let base = format!("person.vitals.{event}_{date}");

    match sex {
        Sex::Male => format!("{base}_male"),
        Sex::Female => format!("{base}_female"),
        Sex::Unknown => base,
    }
}

/// Derive everything the sections of `person_id`'s profile draw.
///
/// `pedigree` supplies the parents when the bundle knows of none, which is
/// how a parent reached only through the ancestry projection still shows.
pub(crate) fn build_profile(
    bundle: Arc<PersonDetailBundle>,
    person_id: Uuid,
    pedigree: Option<&Pedigree>,
    i18n: &I18n,
) -> Profile {
    let detail = &*bundle;

    let mut names: HashMap<Uuid, Vec<PersonName>> = HashMap::new();
    for pn in &detail.names {
        names.entry(pn.person_id).or_default().push(pn.clone());
    }
    // The persons shown as placeholders, from the bundle and from the
    // ancestry the parents may come from; each is named by its label.
    let placeholders: HashMap<Uuid, Placeholder> = detail
        .persons
        .iter()
        .filter_map(|person| Some((person.id, person.placeholder?)))
        .chain(pedigree.into_iter().flat_map(|pedigree| {
            pedigree
                .persons
                .values()
                .filter_map(|node| Some((node.person_id, node.placeholder?)))
        }))
        .collect();
    crate::placeholder::label_names(&mut names, placeholders.clone(), i18n);
    let places: HashMap<Uuid, String> = detail
        .places
        .iter()
        .map(|place| (place.id, place.name.clone()))
        .collect();
    let resolve = |pid: Uuid| resolve_name(pid, &names, i18n);
    let index = EventIndex::new(&detail.events);

    // Tree-wide sex + lifespan lookups, used to decorate every person
    // mentioned in the family narrative (sex glyph + "birth-death" suffix,
    // matching the format shown on the pedigree cards).
    let sexes: HashMap<Uuid, Sex> = detail.persons.iter().map(|p| (p.id, p.sex)).collect();
    let lifespans = lifespans(detail, &sexes, i18n.dates());

    let families = OwnFamilies {
        person_id,
        as_spouse: detail
            .spouses
            .iter()
            .filter(|s| s.person_id == person_id)
            .map(|s| s.family_id)
            .collect(),
        as_child: detail
            .children
            .iter()
            .filter(|c| c.person_id == person_id)
            .map(|c| c.family_id)
            .collect(),
    };

    // ── Family narrative ──
    let unions = unions(detail, &families, &index, &places, i18n);
    let (parent_ids, full_sibling_ids) = parents_and_full_siblings(detail, &families, pedigree);
    let half_sibling_groups = half_sibling_groups(detail, &parent_ids, &families.as_child);

    let events = enriched_events(detail, &families, &index, &resolve);
    let citations_by_event = citations_by_event(detail);
    let evidence_by_event = evidence_by_event(detail);

    let person = detail.persons.iter().find(|p| p.id == person_id).cloned();
    let own_names = names.get(&person_id).cloned().unwrap_or_default();
    let own_events: Vec<&DomainEvent> =
        index.by_person.get(&person_id).cloned().unwrap_or_default();
    let name = header_name(&own_names, i18n);
    let vitals = vital_clauses(&own_events, &places, i18n);

    Profile {
        person_id,
        person,
        sosa_number: detail.sosa_number,
        name,
        vitals,
        family: FamilyNarrative {
            parent_ids,
            unions,
            full_sibling_ids,
            half_sibling_groups,
        },
        events,
        names,
        placeholders,
        places,
        sexes,
        lifespans,
        citations_by_event,
        evidence_by_event,
        bundle,
    }
}

/// A bundle's live events, indexed by the person and by the family they
/// belong to.
struct EventIndex<'a> {
    by_person: HashMap<Uuid, Vec<&'a DomainEvent>>,
    by_family: HashMap<Uuid, Vec<&'a DomainEvent>>,
}

impl<'a> EventIndex<'a> {
    fn new(events: &'a [DomainEvent]) -> Self {
        let mut index = Self {
            by_person: HashMap::new(),
            by_family: HashMap::new(),
        };
        for e in events {
            if let Some(epid) = e.person_id {
                index.by_person.entry(epid).or_default().push(e);
            }
            if let Some(fid) = e.family_id {
                index.by_family.entry(fid).or_default().push(e);
            }
        }
        index
    }

    /// The events of one person.
    fn of_person(&self, person_id: Uuid) -> impl Iterator<Item = &'a DomainEvent> + '_ {
        self.by_person
            .get(&person_id)
            .into_iter()
            .flatten()
            .copied()
    }

    /// The events of one family.
    fn of_family(&self, family_id: Uuid) -> impl Iterator<Item = &'a DomainEvent> + '_ {
        self.by_family
            .get(&family_id)
            .into_iter()
            .flatten()
            .copied()
    }
}

/// The families the profiled person belongs to, as a spouse and as a child.
struct OwnFamilies {
    person_id: Uuid,
    as_spouse: Vec<Uuid>,
    as_child: Vec<Uuid>,
}

/// The "birth-death" suffix of every person in `sexes` who has one: the
/// birth year, or the baptism's when no birth is dated, and the death year,
/// or the burial's — the years a pedigree card draws and the anomaly rules
/// compare (`PersonProfile::birth_or_baptism`).
fn lifespans(
    detail: &PersonDetailBundle,
    sexes: &HashMap<Uuid, Sex>,
    dates: crate::i18n::DateStyle,
) -> HashMap<Uuid, String> {
    // Years carry their qualifier so the narrative hedges the same way the
    // pedigree cards do — "ca 1849" in both places. Each end keeps the first
    // dated event of its kinds, in order of preference.
    let mut years: HashMap<(Uuid, EventType), QualifiedYear> = HashMap::new();
    for e in &detail.events {
        let (Some(pid), Some(year)) = (e.person_id, e.qualified_year()) else {
            continue;
        };
        if matches!(
            e.event_type,
            EventType::Birth | EventType::Baptism | EventType::Death | EventType::Burial
        ) {
            years.entry((pid, e.event_type)).or_insert(year);
        }
    }
    let first = |pid: Uuid, kinds: [EventType; 2]| {
        kinds
            .into_iter()
            .find_map(|kind| years.get(&(pid, kind)).copied())
    };
    sexes
        .keys()
        .filter_map(|pid| {
            let lifespan = crate::components::pedigree_chart::format_lifespan(
                dates,
                first(*pid, [EventType::Birth, EventType::Baptism]),
                first(*pid, [EventType::Death, EventType::Burial]),
            );
            (!lifespan.is_empty()).then_some((*pid, lifespan))
        })
        .collect()
}

/// The person's own unions, in chronological order.
fn unions(
    detail: &PersonDetailBundle,
    families: &OwnFamilies,
    index: &EventIndex<'_>,
    places: &HashMap<Uuid, String>,
    i18n: &I18n,
) -> Vec<UnionGroup> {
    let person_id = families.person_id;
    let mut unions: Vec<UnionGroup> = families
        .as_spouse
        .iter()
        .map(|fid| {
            let role = detail
                .spouses
                .iter()
                .find(|s| s.family_id == *fid && s.person_id == person_id)
                .map(|s| s.role)
                .unwrap_or(SpouseRole::Partner);
            let partner_ids = detail
                .spouses
                .iter()
                .filter(|s| s.family_id == *fid && s.person_id != person_id)
                .map(|s| s.person_id)
                .collect();
            let child_ids = detail
                .children
                .iter()
                .filter(|c| c.family_id == *fid)
                .map(|c| c.person_id)
                .collect();
            let (marriage_date, marriage_place, divorce_date) =
                union_marriage_divorce(index.by_family.get(fid), places, i18n);
            UnionGroup {
                family_id: *fid,
                sort_date: union_sort_date(index.of_family(*fid)),
                partner_ids,
                role,
                marriage_date,
                marriage_place,
                divorce_date,
                child_ids,
            }
        })
        .collect();
    sort_unions_chronologically(&mut unions, |union| union.sort_date);
    unions
}

/// The person's parents and full siblings.
///
/// `pedigree` supplies the parents when the bundle knows of none.
fn parents_and_full_siblings(
    detail: &PersonDetailBundle,
    families: &OwnFamilies,
    pedigree: Option<&Pedigree>,
) -> (Vec<Uuid>, Vec<Uuid>) {
    let mut parent_ids: Vec<Uuid> = Vec::new();
    let mut full_sibling_ids: Vec<Uuid> = Vec::new();
    for fid in &families.as_child {
        for s in detail.spouses.iter().filter(|s| s.family_id == *fid) {
            parent_ids.push(s.person_id);
        }
        for c in detail.children.iter() {
            if c.family_id == *fid && c.person_id != families.person_id {
                full_sibling_ids.push(c.person_id);
            }
        }
    }
    if parent_ids.is_empty()
        && let Some(pedigree) = pedigree
    {
        parent_ids = pedigree_parent_ids(pedigree, families.person_id);
    }
    (parent_ids, full_sibling_ids)
}

/// The parents the pedigree links `person_id` to, father first.
fn pedigree_parent_ids(pedigree: &Pedigree, person_id: Uuid) -> Vec<Uuid> {
    let mut parent_ids = pedigree
        .edges
        .iter()
        .filter(|edge| edge.child_id == person_id)
        .map(|edge| edge.parent_id)
        .collect::<Vec<_>>();
    parent_ids.sort_by_key(|parent_id| {
        pedigree
            .persons
            .get(parent_id)
            .map(|person| match person.sex {
                Sex::Male => 0,
                Sex::Female => 1,
                Sex::Unknown => 2,
            })
            .unwrap_or(2)
    });
    parent_ids.dedup();
    parent_ids
}

/// Half-siblings: the children of each parent's *other* unions.
fn half_sibling_groups(
    detail: &PersonDetailBundle,
    parent_ids: &[Uuid],
    child_family_ids: &[Uuid],
) -> Vec<SiblingGroup> {
    let mut groups: Vec<SiblingGroup> = Vec::new();
    for parent_id in parent_ids.iter().filter(|_| !child_family_ids.is_empty()) {
        let other_family_ids: Vec<Uuid> = detail
            .spouses
            .iter()
            .filter(|s| s.person_id == *parent_id && !child_family_ids.contains(&s.family_id))
            .map(|s| s.family_id)
            .collect();
        for fid in &other_family_ids {
            let other_parent_id = detail
                .spouses
                .iter()
                .find(|s| s.family_id == *fid && s.person_id != *parent_id)
                .map(|s| s.person_id);
            let child_ids: Vec<Uuid> = detail
                .children
                .iter()
                .filter(|c| c.family_id == *fid)
                .map(|c| c.person_id)
                .collect();
            if !child_ids.is_empty() {
                groups.push(SiblingGroup {
                    common_parent_id: *parent_id,
                    other_parent_id,
                    child_ids,
                });
            }
        }
    }
    groups
}

/// Whether an event marks a life's start or end: birth, death, baptism or
/// burial.
fn is_life_event(e: &DomainEvent) -> bool {
    matches!(
        e.event_type,
        EventType::Birth | EventType::Death | EventType::Baptism | EventType::Burial
    )
}

/// Events gathered for the profile, each listed once, in the order found.
#[derive(Default)]
struct EventList {
    events: Vec<EnrichedEvent>,
    seen_ids: HashSet<Uuid>,
}

impl EventList {
    /// List `event` unless an earlier source already did.
    fn add(
        &mut self,
        event: &DomainEvent,
        origin: EventOrigin,
        context: Option<&str>,
        union_id: Option<Uuid>,
    ) {
        if self.seen_ids.insert(event.id) {
            self.events.push(EnrichedEvent {
                event: event.clone(),
                origin,
                context: context.map(str::to_owned),
                union_id,
            });
        }
    }
}

/// The enriched event list, in chronological order.
///
/// Combines three sources:
///   1. Individual events (birth, death, occupation…)
///   2. Conjugal family events (marriage, divorce…) and the children's
///   3. Parental family events (parent death, sibling birth…)
fn enriched_events(
    detail: &PersonDetailBundle,
    families: &OwnFamilies,
    index: &EventIndex<'_>,
    resolve: &dyn Fn(Uuid) -> String,
) -> Vec<EnrichedEvent> {
    let mut list = EventList::default();
    for e in index.of_person(families.person_id) {
        list.add(e, EventOrigin::Individual, None, None);
    }
    for fid in &families.as_spouse {
        add_conjugal_events(&mut list, detail, families.person_id, *fid, index, resolve);
    }
    for fid in &families.as_child {
        add_parental_events(&mut list, detail, families.person_id, *fid, index, resolve);
    }
    let mut events = list.events;
    events.sort_by_key(|a| a.event.date_sort);
    events
}

/// The events of one of the person's own unions, then its children's life
/// events.
fn add_conjugal_events(
    list: &mut EventList,
    detail: &PersonDetailBundle,
    person_id: Uuid,
    fid: Uuid,
    index: &EventIndex<'_>,
    resolve: &dyn Fn(Uuid) -> String,
) {
    let partner_name = detail
        .spouses
        .iter()
        .find(|s| s.family_id == fid && s.person_id != person_id)
        .map(|s| resolve(s.person_id));
    for e in index.of_family(fid) {
        list.add(
            e,
            EventOrigin::ConjugalFamily,
            partner_name.as_deref(),
            Some(fid),
        );
    }
    for c in detail.children.iter().filter(|c| c.family_id == fid) {
        let child_name = resolve(c.person_id);
        for e in index.of_person(c.person_id).filter(|e| is_life_event(e)) {
            list.add(e, EventOrigin::ChildFamily, Some(&child_name), Some(fid));
        }
    }
}

/// The events of the family the person was born into, its parents' deaths
/// and burials, and their siblings' life events.
fn add_parental_events(
    list: &mut EventList,
    detail: &PersonDetailBundle,
    person_id: Uuid,
    fid: Uuid,
    index: &EventIndex<'_>,
    resolve: &dyn Fn(Uuid) -> String,
) {
    for e in index.of_family(fid) {
        list.add(e, EventOrigin::ParentalFamily, None, None);
    }
    // Major individual events of parents (death, burial).
    for s in detail.spouses.iter().filter(|s| s.family_id == fid) {
        let parent_name = resolve(s.person_id);
        for e in index
            .of_person(s.person_id)
            .filter(|e| matches!(e.event_type, EventType::Death | EventType::Burial))
        {
            list.add(e, EventOrigin::ParentalFamily, Some(&parent_name), None);
        }
    }
    // Major individual events of siblings (birth, death, baptism, burial).
    for c in detail
        .children
        .iter()
        .filter(|c| c.family_id == fid && c.person_id != person_id)
    {
        let sib_name = resolve(c.person_id);
        for e in index.of_person(c.person_id).filter(|e| is_life_event(e)) {
            list.add(e, EventOrigin::ParentalFamily, Some(&sib_name), None);
        }
    }
}

/// "Source title — page", one entry per citation, keyed by event, with what
/// the citation offers in its archive: recognized from the source, the
/// citation, the repositories holding the source, the source's linked media
/// and the cited event with its place (docs/archives.md §5.1).
fn citations_by_event(detail: &PersonDetailBundle) -> HashMap<Uuid, Vec<EventCitation>> {
    let mut citations_by_event: HashMap<Uuid, Vec<EventCitation>> = HashMap::new();
    let source_by_id: HashMap<Uuid, &oxidgene_core::types::Source> =
        detail.sources.iter().map(|s| (s.id, s)).collect();
    for citation in &detail.citations {
        let (Some(eid), Some(source)) = (citation.event_id, source_by_id.get(&citation.source_id))
        else {
            continue;
        };
        let text = match &citation.page {
            Some(page) if !page.is_empty() => format!("{} \u{2014} {page}", source.title),
            _ => source.title.clone(),
        };
        citations_by_event
            .entry(eid)
            .or_default()
            .push(EventCitation {
                citation_id: citation.id,
                text,
                archive: ArchiveOffer::of(
                    source.id,
                    Some(citation.id),
                    citation_evidence(detail, source, citation, eid),
                ),
                tags: citation.tags.clone(),
            });
    }
    citations_by_event
}

/// Everything the bundle records about a citation of `source` attached to
/// event `event_id`, with the names of the persons it is about: the event's
/// principal, or a family event's partners (docs/archives.md §5.1).
fn citation_evidence(
    detail: &PersonDetailBundle,
    source: &oxidgene_core::types::Source,
    citation: &oxidgene_core::types::Citation,
    event_id: Uuid,
) -> CitationEvidence {
    let repositories = detail
        .source_holdings
        .iter()
        .filter(|holding| holding.source_id == source.id)
        .map(|holding| HeldAt {
            name: holding.name.clone(),
            call_number: holding.call_number.clone(),
            website: holding.website.clone(),
        })
        .collect();
    let urls = detail
        .source_links
        .iter()
        .filter(|link| link.source_id == source.id)
        .map(|link| link.url.clone())
        .collect();
    let mut evidence = CitationEvidence::new(source, Some(citation))
        .with_repositories(repositories)
        .with_urls(urls);
    let event = detail.events.iter().find(|event| event.id == event_id);
    if let Some(event) = event {
        let place = event
            .place_id
            .and_then(|id| detail.places.iter().find(|place| place.id == id))
            .map(|place| place.name.as_str());
        evidence = evidence.with_event(event, place);
    }
    if let Some(person_id) = citation.cited_person_id(event) {
        evidence = evidence.with_person(
            detail
                .names
                .iter()
                .filter(|name| name.person_id == person_id),
        );
    }
    if let Some(family_id) = citation.cited_family_id(event) {
        evidence = evidence.with_couple(
            detail
                .spouses
                .iter()
                .filter(|spouse| spouse.family_id == family_id),
            &detail.names,
        );
    }
    evidence
}

/// What an event shows as its evidence: the regions cut for it, and the
/// linked media none of those regions is cut from.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct EventEvidence {
    pub tiles: Vec<MediaWithLink>,
    pub vignettes: Vec<Vignette>,
}

impl EventEvidence {
    fn is_empty(&self) -> bool {
        self.tiles.is_empty() && self.vignettes.is_empty()
    }
}

/// The evidence of each event, keyed by the event it documents. A region
/// cut for the event stands in for the medium it is cut from — the page, or
/// the document holding that page — so that a register page recording five
/// acts shows the one act; opening the region still opens the page.
fn evidence_by_event(detail: &PersonDetailBundle) -> HashMap<Uuid, EventEvidence> {
    let mut evidence_by_event: HashMap<Uuid, EventEvidence> = HashMap::new();
    let mut covered: HashSet<(Uuid, Uuid)> = HashSet::new();
    for item in &detail.event_vignettes {
        let Some(event_id) = item.vignette.event_id else {
            continue;
        };
        covered.insert((event_id, item.vignette.media_id));
        if let Some(document_id) = item.document_id {
            covered.insert((event_id, document_id));
        }
        evidence_by_event
            .entry(event_id)
            .or_default()
            .vignettes
            .push(item.vignette.clone());
    }
    for item in &detail.event_media {
        if covered.contains(&(item.event_id, item.media.id)) {
            continue;
        }
        evidence_by_event
            .entry(item.event_id)
            .or_default()
            .tiles
            .push(MediaWithLink {
                link_id: item.link_id,
                sort_order: item.sort_order,
                media: item.media.clone(),
            });
    }
    evidence_by_event
}

fn header_name(own_names: &[PersonName], i18n: &I18n) -> HeaderName {
    let primary = PersonName::primary(own_names);
    let Some(primary) = primary else {
        return HeaderName {
            display_name: i18n.t("common.unnamed"),
            ..HeaderName::default()
        };
    };
    let display_name = match primary.display_name() {
        dn if dn.is_empty() => i18n.t("common.unnamed"),
        dn => dn,
    };
    // Particle included, so the header still matches `display_name` part
    // for part.
    let rest = [primary.full_surname().as_deref(), primary.suffix.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");

    // Excludes whichever name was picked as display_name above, and
    // de-duplicates identical given/surname combinations. Keyed on the full
    // surname: "Cruz" and "de la Cruz" are different alternates and must not
    // dedup against each other.
    let mut seen: HashSet<(String, String)> = HashSet::new();
    seen.insert((
        primary.given_names.clone().unwrap_or_default(),
        primary.full_surname().unwrap_or_default(),
    ));
    let alt_names = own_names
        .iter()
        .filter(|n| n.id != primary.id)
        .filter_map(|n| {
            let key = (
                n.given_names.clone().unwrap_or_default(),
                n.full_surname().unwrap_or_default(),
            );
            if !seen.insert(key) {
                return None;
            }
            let dn = n.display_name();
            if dn.is_empty() { None } else { Some(dn) }
        })
        .collect();

    HeaderName {
        display_name,
        prefix: primary.prefix.clone(),
        given: primary.given_names.clone().filter(|s| !s.is_empty()),
        rest,
        alt_names,
    }
}

/// Birth/death vitals clauses shown under the header name, e.g.
/// "Born on **10 December 1700** in Paris — **43 years old**."
fn vital_clauses(
    own_events: &[&DomainEvent],
    places: &HashMap<Uuid, String>,
    i18n: &I18n,
) -> Vec<VitalClause> {
    let place_name = |id: Uuid| places.get(&id).cloned().unwrap_or_default();
    // Prefer the birth, but skip a dateless stub in favour of a dated
    // baptism — the register entry is very often the sacrament, and the
    // header should say "vers 1620" rather than a bare "Né le". Same
    // resolution as the pedigree card and its side panel.
    let dated_or_first = |preferred: EventType, fallback: EventType| {
        let of_type = |t: EventType| own_events.iter().copied().find(move |e| e.event_type == t);
        let dated = |e: &&DomainEvent| e.date_value.is_some() || e.date_sort.is_some();
        of_type(preferred)
            .filter(dated)
            .or_else(|| of_type(fallback).filter(dated))
            .or_else(|| of_type(preferred))
            .or_else(|| of_type(fallback))
    };
    let birth = dated_or_first(EventType::Birth, EventType::Baptism);
    let death = dated_or_first(EventType::Death, EventType::Burial);

    let mut clauses = Vec::new();
    if let Some(b) = birth {
        let (date, place) = (event_date_phrase(i18n, b), b.place_id.map(place_name));
        // A birth event carrying neither a date nor a place says nothing;
        // rendering it produced the dangling "Né(e) le ".
        if !date.is_empty() || place.is_some() {
            clauses.push(VitalClause::Event {
                event_type: b.event_type,
                date,
                place,
            });
        }
    }
    if let Some(d) = death {
        clauses.push(VitalClause::Event {
            event_type: d.event_type,
            date: event_date_phrase(i18n, d),
            place: d.place_id.map(place_name),
        });
    }
    if let Some(birth_date) = birth.and_then(|e| e.date_sort) {
        // Only fall back to "today" when the person has no death event at
        // all (still alive). If a death event exists but its date is
        // unrecorded, the age at death is unknown — don't guess it as the
        // current date, which would wildly inflate the age shown.
        let end_date = match death {
            Some(d) => d.date_sort,
            None => Some(chrono::Local::now().date_naive()),
        };
        if let Some(end_date) = end_date {
            clauses.push(VitalClause::Age(age_span(birth_date, end_date)));
        }
    }

    // Occupation(s), shown on its own line below the birth/death vitals. A
    // person can have several OCCU events (career changes); list them all
    // rather than picking just one.
    let occupations: Vec<String> = own_events
        .iter()
        .filter(|e| e.event_type == EventType::Occupation)
        .filter_map(|e| e.description.clone())
        .filter(|title| !title.is_empty())
        .collect();
    if !occupations.is_empty() {
        clauses.push(VitalClause::Occupation(occupations));
    }

    clauses
}

/// The events a person's media may be linked to from their gallery: their
/// own and those of their conjugal families, never the derived parental and
/// child events shown only for narrative context in the timeline.
pub(crate) fn media_event_links<'a>(
    events: impl IntoIterator<Item = &'a EnrichedEvent>,
    i18n: &I18n,
) -> Vec<MediaEventLinkOption> {
    events
        .into_iter()
        .filter(|entry| {
            matches!(
                entry.origin,
                EventOrigin::Individual | EventOrigin::ConjugalFamily
            )
        })
        .map(|entry| {
            let event = &entry.event;
            let date = if event.calendar == Calendar::Gregorian
                && event.date_qualifier == DateQualifier::Exact
            {
                event
                    .date_value
                    .as_deref()
                    .and_then(|value| NaiveDate::parse_from_str(value, "%Y-%m-%d").ok())
                    .map(|value| value.format("%d/%m/%Y").to_string())
            } else {
                None
            }
            .or_else(|| opt_str(&format_event_date(i18n, event)));
            MediaEventLinkOption {
                event_id: event.id,
                label: i18n.t(event_type_label_key(event.event_type)),
                date,
                date_sort: event.date_sort,
            }
        })
        .collect()
}

// ── Age ──────────────────────────────────────────────────────────────────

/// Whole years between two dates, matching the usual "age" definition
/// (doesn't count the current year until the birthday has passed).
fn age_in_years(birth: NaiveDate, end: NaiveDate) -> i32 {
    use chrono::Datelike;
    let mut age = end.year() - birth.year();
    if (end.month(), end.day()) < (birth.month(), birth.day()) {
        age -= 1;
    }
    age.max(0)
}

/// Whole months between two dates (doesn't count the current month until the
/// day-of-month has passed) — used by `age_span` to pick a display unit.
fn months_between(birth: NaiveDate, end: NaiveDate) -> i32 {
    use chrono::Datelike;
    let mut months = (end.year() - birth.year()) * 12 + end.month() as i32 - birth.month() as i32;
    if end.day() < birth.day() {
        months -= 1;
    }
    months.max(0)
}

/// A person's age at `end`, expressed in the coarsest unit that keeps it
/// meaningful: days for infants under one month old, months for children
/// under one year old, years otherwise.
pub(crate) enum AgeSpan {
    Days(i32),
    Months(i32),
    Years(i32),
}

fn age_span(birth: NaiveDate, end: NaiveDate) -> AgeSpan {
    let months = months_between(birth, end);
    if months < 1 {
        AgeSpan::Days((end - birth).num_days().max(0) as i32)
    } else if months < 12 {
        AgeSpan::Months(months)
    } else {
        AgeSpan::Years(age_in_years(birth, end))
    }
}

// ── Shared page resources ────────────────────────────────────────────────

/// The tree, for the breadcrumb and the identity badges (cache-backed),
/// read again after each write to it.
pub(crate) fn use_tree_resource(
    load_trace: UiLoadTrace,
    api: ApiClient,
    tree_id: Signal<Option<Uuid>>,
) -> Resource<Result<Tree, ApiError>> {
    let tree_cache = use_tree_cache();
    let writes = use_write_generations();
    use_traced_resource(load_trace, "tree", move || {
        let api = api.clone();
        let tid = tree_id();
        let _written = writes.tree_of(tid);
        async move {
            let Some(tid) = tid else {
                return Err(ApiError::invalid_tree_id());
            };
            fetch_tree_cached(&api, &tree_cache, tid).await
        }
    })
}

/// What a profile page has to draw besides its text: its galleries'
/// addresses and its people's portraits.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct PagePictures {
    pub galleries: Vec<GalleryBundle>,
    pub portraits: Vec<(Uuid, PortraitRef)>,
}

/// A profile page's pictures, resolved to their addresses once its bundle has
/// answered — the text is drawn first, without waiting for them.
pub(crate) fn use_page_pictures(
    load_trace: UiLoadTrace,
    api: ApiClient,
    tree_id: Signal<Option<Uuid>>,
    wanted: Memo<Option<PagePictures>>,
) -> Resource<ResolvedPictures> {
    use_traced_resource(load_trace, "pictures", move || {
        let api = api.clone();
        let tid = tree_id();
        let wanted = wanted();
        async move {
            let (Some(tid), Some(wanted)) = (tid, wanted) else {
                return ResolvedPictures::default();
            };
            let galleries: Vec<&GalleryBundle> = wanted.galleries.iter().collect();
            api.resolve_pictures(tid, &galleries, &wanted.portraits)
        }
    })
}

/// The portraits a page resolved, as the charts take them.
pub(crate) fn page_portraits(pictures: &Resource<ResolvedPictures>) -> Option<Portraits> {
    pictures
        .read()
        .as_ref()
        .map(|pictures| Shared::new(pictures.portraits.clone()))
}

/// The gallery a page resolved, or an empty one while it is on its way.
pub(crate) fn page_gallery(pictures: &Resource<ResolvedPictures>) -> Arc<DrawnGallery> {
    pictures
        .read()
        .as_ref()
        .map(|pictures| Arc::clone(&pictures.gallery))
        .unwrap_or_default()
}

/// The Ancestors section's small static pedigree window (self + parents +
/// grandparents).
pub(crate) fn use_ancestor_pedigree(
    load_trace: UiLoadTrace,
    api: ApiClient,
    tree_id: Signal<Option<Uuid>>,
    person_id: ReadSignal<Option<Uuid>>,
) -> Resource<Result<Option<Pedigree>, ApiError>> {
    let writes = use_write_generations();
    use_traced_resource(load_trace, "ancestor_pedigree", move || {
        let api = api.clone();
        let tid = tree_id();
        let _written = writes.tree_of(tid);
        let pid = person_id();
        async move {
            let (Some(tid), Some(pid)) = (tid, pid) else {
                return Err(ApiError::invalid_ids());
            };
            api.get_pedigree(tid, pid, 2, 0).await.map(Some)
        }
    })
}

/// The Ancestors section's pedigree fragment, assembled once per change
/// rather than on every render of the page.
pub(crate) fn use_mini_pedigree(
    pedigree: Resource<Result<Option<Pedigree>, ApiError>>,
) -> Memo<Option<(Uuid, SharedPedigree)>> {
    let i18n = crate::i18n::use_i18n();
    use_memo(move || {
        let cached = pedigree.read();
        let Some(Ok(Some(cached))) = &*cached else {
            return None;
        };
        let data = crate::ui_observability::measure_ui("pedigree_data", || {
            crate::components::pedigree_chart::PedigreeData::from_pedigree(cached, &i18n)
        });
        Some((cached.root_person_id, SharedPedigree::new(data)))
    })
}

// ── Sections ─────────────────────────────────────────────────────────────

/// The desktop reloads on its own; the web build offers a manual refresh.
pub(crate) const SHOW_MANUAL_REFRESH: bool = cfg!(target_arch = "wasm32");

/// The header's manual reload button, shown when [`SHOW_MANUAL_REFRESH`].
pub(crate) fn refresh_button(i18n: &I18n, mut on_refresh: impl FnMut() + 'static) -> Element {
    rsx! {
        button {
            class: "btn btn-outline pd-header-action-btn",
            title: i18n.t("person.refresh"),
            aria_label: i18n.t("person.refresh"),
            onclick: move |_| on_refresh(),
            svg {
                class: "pd-header-action-icon",
                width: "16", height: "16", fill: "none", "viewBox": "0 0 24 24",
                stroke: "currentColor", "strokeWidth": "2",
                path { d: "M20 11a8 8 0 1 0-2.34 5.66" }
                path { d: "M20 4v7h-7" }
            }
        }
    }
}

/// What every section needs beyond the profile it draws.
pub(crate) struct SectionContext<'a> {
    pub i18n: I18n,
    pub tree_id: Uuid,
    pub sosa_ancestors: &'a HashSet<Uuid>,
    /// The menu of the timeline's rows, rendered once by the page.
    pub record_menu: RecordMenu,
    /// The page's pictures, every gallery of it reading the same one; empty
    /// until they arrive, after the text.
    pub gallery: Arc<DrawnGallery>,
}

/// The mark shown before a person's name: ♂, ♀, or `?` when unknown.
fn sex_glyph(sex: Sex) -> &'static str {
    match sex {
        Sex::Male => "\u{2642}",
        Sex::Female => "\u{2640}",
        Sex::Unknown => "?",
    }
}

/// The sex glyph before a person's name, coloured by sex. Shared by the
/// family narrative and the Dictionary's descent lines.
pub(crate) fn sex_mark(sex: Sex) -> Element {
    let class = match sex {
        Sex::Male => "pd-sex-glyph male",
        Sex::Female => "pd-sex-glyph female",
        Sex::Unknown => "pd-sex-glyph",
    };
    rsx! {
        span { class, "{sex_glyph(sex)}" }
    }
}

/// The ring marking the SOSA root and their ancestors before a name.
pub(crate) fn sosa_ring() -> Element {
    rsx! {
        svg { class: "pd-sosa-mark", "viewBox": "0 0 10 10", width: "10", height: "10",
            circle { cx: "5", cy: "5", r: "5", fill: "var(--pn-sosa)" }
            circle { cx: "5", cy: "5", r: "3", fill: "var(--white)" }
            circle { cx: "5", cy: "5", r: "1.8", fill: "var(--pn-sosa)" }
        }
    }
}

/// Renders "[SOSA mark] [sex glyph] Name [years]", linked to the person's own
/// page — used throughout the family narrative.
pub(crate) fn person_chip(ctx: &SectionContext, profile: &Profile, pid: Uuid) -> Element {
    let name = profile.name_of(pid, &ctx.i18n);
    let sex = profile.sexes.get(&pid).copied().unwrap_or(Sex::Unknown);
    let lifespan = profile.lifespans.get(&pid).cloned().unwrap_or_default();
    let is_sosa = ctx.sosa_ancestors.contains(&pid);
    let tree_id = ctx.tree_id.to_string();
    rsx! {
        span { class: "pd-person-chip",
            span { class: "pd-person-identity",
                if is_sosa {
                    {sosa_ring()}
                }
                {sex_mark(sex)}
                // A relative outside the viewer's share is named, not linked.
                if profile.navigable(pid) {
                    Link {
                        to: Route::PersonDetail { tree_id, person_id: pid.to_string() },
                        class: "pd-person-link",
                        "{name}"
                    }
                } else {
                    span { class: "pd-person-link", "{name}" }
                }
            }
            if !lifespan.is_empty() {
                span { class: "pd-person-years", "{lifespan}" }
            }
        }
    }
}

/// The identity card: avatar, names, vitals, identity badges and `actions`.
pub(crate) fn header_section(
    ctx: &SectionContext,
    profile: &Profile,
    photo: Option<CroppedSource>,
    is_self: bool,
    tags: Vec<TagRef>,
    actions: Element,
) -> Element {
    let i18n = ctx.i18n;
    let open_settings = push_tree_route(&ctx.tree_id.to_string(), |tree_id, ()| Route::Settings {
        tree_id,
    });
    let Some(person) = profile.person.as_ref() else {
        return rsx! {};
    };
    let person_sex = person.sex;
    let avatar = photo.unwrap_or_else(|| CroppedSource::silhouette(person_sex));
    let name = &profile.name;
    rsx! {
        div { class: "card page-header",
            div { class: "pd-header-left",
                CroppedImage {
                    class: "pd-avatar",
                    image: avatar,
                    alt: String::new(),
                    fallback: CroppedSource::silhouette(person_sex),
                }
                div { class: "pd-header-main",
                    div { class: "pd-header-top",
                        h1 { {header_title(name)} }
                    }
                    if !name.alt_names.is_empty() {
                        p { class: "pd-alt-names",
                            for n in name.alt_names.iter() {
                                span { key: "{n}", "({n})" }
                            }
                        }
                    }
                    if !profile.vitals.is_empty() {
                        {vitals_line(&profile.vitals, person_sex, &i18n)}
                    }
                }
            }
            div { class: "pd-header-actions",
                div { class: "pd-header-sosa",
                    if let Some(sosa) = profile.sosa_number {
                        span { class: "badge pd-sosa-badge", "SOSA {sosa}" }
                    }
                    if is_self {
                        button {
                            class: "badge pd-self-badge",
                            title: i18n.t("person.self_badge_settings"),
                            onclick: move |_| open_settings.call(()),
                            {i18n.t("person.self_badge")}
                        }
                    }
                }
                TagBadges { tree_id: ctx.tree_id.to_string(), tags, header: true }
                div { class: "pd-header-buttons", {actions} }
            }
        }
    }
}

/// The header's name: the given names with their reference hover between
/// the prefix and the rest, or the display name when no given name is known.
fn header_title(name: &HeaderName) -> Element {
    rsx! {
        if let Some(given) = name.given.clone() {
            if let Some(prefix) = &name.prefix {
                "{prefix} "
            }
            GivenNamesHover { given_names: given }
            if !name.rest.is_empty() {
                " {name.rest}"
            }
        } else {
            "{name.display_name}"
        }
    }
}

/// The header's vitals: a sex mark, then each clause, a death, burial or
/// occupation starting a new line.
fn vitals_line(vitals: &[VitalClause], sex: Sex, i18n: &I18n) -> Element {
    let sex_symbol = sex_glyph(sex);
    rsx! {
        p { class: "pd-vitals",
            span { class: "pd-sex-mark", "{sex_symbol}" }
            for (i, clause) in vitals.iter().enumerate() {
                if i > 0 {
                    match clause {
                        VitalClause::Event {
                            event_type: EventType::Death | EventType::Burial,
                            ..
                        }
                        | VitalClause::Occupation(_) => rsx! { br {} },
                        _ => rsx! { " \u{2014} " },
                    }
                }
                {vital_clause(clause, sex, i18n)}
            }
        }
    }
}

fn vital_clause(clause: &VitalClause, sex: Sex, i18n: &I18n) -> Element {
    match clause {
        VitalClause::Event {
            event_type,
            date,
            place,
        } => {
            let place_clause = place
                .as_ref()
                .map(|p| {
                    format!(
                        " {}",
                        i18n.t_args("person.vitals.in_place", &[("place", p)])
                    )
                })
                .unwrap_or_default();
            // « Né le 8 déc. 1776 », but « Né en 1776 » and « Né vers 1776 »:
            // only a day takes the label that ends in « le ».
            let on_day = date.kind == DateKind::Day;
            let label = i18n.t(&vitals_event_key(
                *event_type,
                on_day && !date.is_empty(),
                sex,
            ));
            let date = match date.kind {
                DateKind::Period => i18n.t_args("date.in", &[("date", &date.text)]),
                _ => date.text.clone(),
            };
            if date.is_empty() {
                rsx! {
                    b { "{label}" }
                    "{place_clause}"
                }
            } else {
                rsx! {
                    "{label} "
                    b { "{date}" }
                    "{place_clause}"
                }
            }
        }
        VitalClause::Age(age) => {
            let (key, n) = match age {
                AgeSpan::Days(n) => ("person.vitals.age_days", *n),
                AgeSpan::Months(n) => ("person.vitals.age_months", *n),
                AgeSpan::Years(n) => ("person.vitals.age", *n),
            };
            let label = i18n
                .t_plural(key, n as usize)
                .replace("{n}", &n.to_string());
            rsx! { b { "{label}" } }
        }
        VitalClause::Occupation(titles) => rsx! {
            OccupationsHover { titles: titles.clone() }
        },
    }
}

/// One note with its tags and its record menu, `text` drawing its body.
///
/// Note bodies carry markup — GEDCOM and GeneWeb both put some in — and are
/// sanitized server-side on write by `oxidgene_db::html::sanitize_note_html`,
/// so nothing executable can reach here. That same pass stores line breaks as
/// `\n`, which only shows as a break once turned back into `<br>`
/// ([`note_html_for_display`]).
fn note_entry(
    i18n: &I18n,
    tree_id: Uuid,
    menu: RecordMenu,
    note: &Note,
    class: &'static str,
    text: Element,
) -> Element {
    let row_id = format!("note-entry-{}", note.id);
    let target = MenuTarget {
        kind: RecordKind::Note,
        record_id: note.id,
        tags: note.tags.clone(),
        row_id: row_id.clone(),
    };
    rsx! {
        div {
            key: "{note.id}",
            id: "{row_id}",
            tabindex: "0",
            oncontextmenu: {
                let target = target.clone();
                move |event: Event<MouseData>| menu.open_at_pointer(&event, target.clone())
            },
            onkeydown: {
                let target = target.clone();
                move |event: Event<KeyboardData>| menu.open_from_keyboard(&event, target.clone())
            },
            onpointerdown: {
                let target = target.clone();
                move |event: Event<PointerData>| menu.press_start(&event, target.clone())
            },
            onpointerup: move |_| menu.press_end(),
            onpointercancel: move |_| menu.press_end(),
            class,
            div { class: "note-body",
                {text}
                TagBadges { tree_id: tree_id.to_string(), tags: note.tags.clone() }
            }
            RecordMenuButton {
                name: i18n.t("history.entity.note"),
                menu,
                target: target.clone(),
            }
        }
    }
}

/// How many characters and lines of an event's note its row shows before the
/// rest is behind « Show more »: about the lines the style leaves visible.
const SHORT_NOTE_CHARS: usize = 300;
const SHORT_NOTE_LINES: usize = 5;

/// Whether an event's note is too long to be drawn whole in its row.
fn is_long_note(html: &str) -> bool {
    let breaks: usize = ["\n", "<br", "</p>", "</li>"]
        .iter()
        .map(|mark| html.matches(mark).count())
        .sum();
    let mut in_tag = false;
    let shown = html
        .chars()
        .filter(|&c| {
            let hidden = in_tag || c == '<';
            in_tag = hidden && c != '>';
            !hidden
        })
        .count();
    breaks > SHORT_NOTE_LINES || shown > SHORT_NOTE_CHARS
}

/// The text of an event's note in the timeline: its first lines, the rest
/// shown and hidden again by a button when it is long.
#[component]
fn EventNoteText(html: String) -> Element {
    let i18n = use_i18n();
    let mut expanded = use_signal(|| false);
    let long = is_long_note(&html);
    let short = long && !expanded();
    let (class, label) = if short {
        ("note-html pd-ev-note-short", "person.note_show_more")
    } else {
        ("note-html", "person.note_show_less")
    };
    rsx! {
        div {
            class,
            dangerous_inner_html: note_html_for_display(&html),
        }
        if long {
            button {
                r#type: "button",
                class: "pd-ev-source-link pd-ev-note-more",
                aria_expanded: !short,
                onclick: move |_| expanded.toggle(),
                {i18n.t(label)}
            }
        }
    }
}

/// What documents an event, under its line: its media, then its notes beside
/// them. The media use the very same gallery, viewer and context menu as the
/// profile's main media section.
fn event_evidence(ctx: &SectionContext, profile: &Profile, event_id: Uuid) -> Element {
    let evidence = profile
        .evidence_by_event
        .get(&event_id)
        .filter(|evidence| !evidence.is_empty())
        .cloned();
    let notes: Vec<&Note> = profile
        .bundle
        .event_notes
        .iter()
        .filter(|note| note.event_id == Some(event_id))
        .collect();
    if evidence.is_none() && notes.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "pd-ev-evidence",
            if let Some(evidence) = evidence {
                div { class: "pd-ev-media",
                    MediaGallery {
                        tree_id: ctx.tree_id,
                        owner: MediaOwner::Event(event_id),
                        read_only: true,
                        compact: true,
                        preloaded_tiles: Some(evidence.tiles),
                        preloaded_vignettes: Some(evidence.vignettes),
                        preloaded_bundle: Some(Arc::clone(&ctx.gallery)),
                    }
                }
            }
            if !notes.is_empty() {
                div { class: "pd-ev-notes",
                    for note in notes {
                        {
                            note_entry(
                                &ctx.i18n,
                                ctx.tree_id,
                                ctx.record_menu,
                                note,
                                "note-entry pd-ev-note",
                                rsx! { EventNoteText { html: note.text.clone() } },
                            )
                        }
                    }
                }
            }
        }
    }
}

/// A notes card, rendered only when there is something to show. Each note
/// takes a tag menu (right click, the context-menu key, a long press) and
/// shows its dots.
pub(crate) fn notes_section(
    i18n: &I18n,
    title_key: &str,
    notes: Option<&Result<Vec<Note>, ApiError>>,
    tree_id: Uuid,
    menu: RecordMenu,
    retry: impl FnMut() + 'static,
) -> Element {
    match notes {
        Some(Ok(notes)) if !notes.is_empty() => rsx! {
            div { class: "card pd-section",
                h2 { class: "section-title section-title-spaced", {i18n.t(title_key)} }
                div {
                    for note in notes.iter() {
                        {
                            note_entry(i18n, tree_id, menu, note, "note-entry", rsx! {
                                div {
                                    class: "note-html",
                                    dangerous_inner_html: note_html_for_display(&note.text),
                                }
                            })
                        }
                    }
                }
            }
        },
        Some(Err(error)) => rsx! {
            div { class: "card pd-section",
                h2 { class: "section-title section-title-spaced", {i18n.t(title_key)} }
                {SECTION.failed(error.message(i18n), retry)}
            }
        },
        _ => rsx! {},
    }
}

/// A read-only media card with a compact `+` to add a document.
///
/// The gallery stays read-only — restructuring what is attached belongs to
/// the edit modals — but a document can be added from here, including before
/// the first one.
#[component]
pub(crate) fn ProfileMediaCard(
    tree_id: Uuid,
    owner: MediaOwner,
    title: String,
    /// Couples whose media this gallery also shows.
    #[props(default)]
    related_family_ids: Vec<Uuid>,
    /// Events a media may be linked to, from the tile's menu and the upload.
    #[props(default)]
    event_links: Vec<MediaEventLinkOption>,
    #[props(default)] preloaded_tiles: Option<Vec<MediaWithLink>>,
    #[props(default)] preloaded_bundle: Option<Arc<DrawnGallery>>,
    #[props(default)] preloaded_portrait: Option<(Option<Uuid>, Option<Uuid>)>,
    #[props(default)] preloaded_vignettes: Option<Vec<Vignette>>,
) -> Element {
    let i18n = crate::i18n::use_i18n();
    let mut document_form_open = use_signal(|| false);
    let adds = crate::permissions::use_can(crate::permissions::Permission::Create);
    let upload_events = event_links
        .iter()
        .map(|link| (link.event_id, link.label.clone()))
        .collect::<Vec<_>>();
    rsx! {
        div { class: "card pd-section",
            div { class: "pd-media-header",
                h2 { class: "section-title", "{title}" }
                if adds {
                    div { class: "media-drop media-upload-icon",
                        button {
                            class: "media-upload-icon-btn",
                            r#type: "button",
                            title: i18n.t("media.new_document"),
                            onclick: move |_| document_form_open.set(true),
                            span { class: "media-upload-icon-glyph", "+" }
                        }
                    }
                }
            }
            MediaGallery {
                tree_id,
                owner,
                related_family_ids,
                profile_event_links: event_links,
                read_only: true,
                preloaded_tiles,
                preloaded_bundle,
                preloaded_portrait,
                preloaded_vignettes,
            }
        }
        if document_form_open() {
            DocumentForm {
                tree_id,
                owner,
                // The profile's own events, so a certificate can be filed as
                // evidence for the event it proves while it is being added
                // rather than in a second pass.
                events: upload_events,
                on_close: move |()| document_form_open.set(false),
            }
        }
    }
}

/// The family narrative: parents, unions and their children, siblings.
///
/// `except_union` leaves one union out — the couple page draws the couple's
/// own union once, across both spouses' columns.
pub(crate) fn family_section(
    ctx: &SectionContext,
    profile: &Profile,
    except_union: Option<Uuid>,
) -> Element {
    let i18n = ctx.i18n;
    let family = &profile.family;
    let person_sex = profile.person.as_ref().map(|person| person.sex);
    let unions: Vec<&UnionGroup> = family
        .unions
        .iter()
        .filter(|u| Some(u.family_id) != except_union)
        .collect();
    let parent_ids = &family.parent_ids;
    let is_empty = parent_ids.is_empty()
        && unions.is_empty()
        && family.full_sibling_ids.is_empty()
        && family.half_sibling_groups.is_empty();

    rsx! {
        div { class: "card pd-family-card pd-section",
            h2 { class: "section-title section-title-spaced", {i18n.t("person.family_connections")} }

            if !parent_ids.is_empty() {
                p { class: "pd-family-prose",
                    {
                        let key = match (parent_ids.len() >= 2, person_sex) {
                            (true, Some(Sex::Male)) => "person.family.son_of_two",
                            (true, Some(Sex::Female)) => "person.family.daughter_of_two",
                            (true, _) => "person.family.child_of_two",
                            (false, Some(Sex::Male)) => "person.family.son_of_one",
                            (false, Some(Sex::Female)) => "person.family.daughter_of_one",
                            (false, _) => "person.family.child_of_one",
                        };
                        let template = i18n.t(key);
                        if parent_ids.len() >= 2 {
                            let (pre, rest) =
                                template.split_once("{p1}").unwrap_or((template.as_str(), ""));
                            let (mid, post) = rest.split_once("{p2}").unwrap_or((rest, ""));
                            rsx! {
                                "{pre}"
                                {person_chip(ctx, profile, parent_ids[0])}
                                "{mid}"
                                {person_chip(ctx, profile, parent_ids[1])}
                                "{post}"
                            }
                        } else {
                            let (pre, post) =
                                template.split_once("{p1}").unwrap_or((template.as_str(), ""));
                            rsx! {
                                "{pre}"
                                {person_chip(ctx, profile, parent_ids[0])}
                                "{post}"
                            }
                        }
                    }
                }
            }

            for union in unions.iter() {
                div { key: "{union.family_id}", class: "pd-union",
                    p { class: "pd-union-line",
                        {union_line(ctx, profile, union, true)}
                    }
                    {children_list(ctx, profile, &union.child_ids)}
                }
            }

            if !family.full_sibling_ids.is_empty() {
                div { class: "pd-fc-section",
                    h3 { class: "pd-fc-label", {i18n.t("person.siblings")} }
                    {children_list(ctx, profile, &family.full_sibling_ids)}
                }
            }

            if !family.half_sibling_groups.is_empty() {
                div { class: "pd-fc-section",
                    h3 { class: "pd-fc-label", {i18n.t("person.half_siblings")} }
                    for (idx, group) in family.half_sibling_groups.iter().enumerate() {
                        div { key: "{idx}", class: "pd-sib-group",
                            p { class: "pd-sib-group-head",
                                {
                                    let side_template = i18n.t("person.family.side_of");
                                    let (side_pre, side_post) = side_template
                                        .split_once("{parent}")
                                        .unwrap_or((side_template.as_str(), ""));
                                    let with_template = i18n.t("person.family.with_person");
                                    let (with_pre, with_post) = with_template
                                        .split_once("{partner}")
                                        .unwrap_or((with_template.as_str(), ""));
                                    let unknown_label = i18n.t("person.family.unknown_person");
                                    rsx! {
                                        "{side_pre}"
                                        {person_chip(ctx, profile, group.common_parent_id)}
                                        "{side_post}, {with_pre}"
                                        if let Some(pid) = group.other_parent_id {
                                            {person_chip(ctx, profile, pid)}
                                        } else {
                                            "{unknown_label}"
                                        }
                                        "{with_post}"
                                    }
                                }
                            }
                            {children_list(ctx, profile, &group.child_ids)}
                        }
                    }
                }
            }

            if is_empty {
                EmptyState {
                    p { {i18n.t("person.no_family_connections")} }
                }
            }
        }
    }
}

/// "Married on <date> in <place>, with <partner>, divorced on <date>, and
/// had:" — the partner clause only when `with_partner` is set.
pub(crate) fn union_line(
    ctx: &SectionContext,
    profile: &Profile,
    union: &UnionGroup,
    with_partner: bool,
) -> Element {
    let i18n = ctx.i18n;
    // Everything up to "with" is plain text; the partner name(s) need real
    // links, so the "with {partner}" template is split around its
    // placeholder instead of substituted.
    let mut prefix = if union.role == SpouseRole::Partner {
        i18n.t("person.family.in_relationship")
    } else {
        i18n.t("person.family.married")
    };
    if let Some(date) = &union.marriage_date {
        prefix.push(' ');
        prefix.push_str(&date_in_sentence(&i18n, date));
    }
    if let Some(place) = &union.marriage_place {
        prefix.push(' ');
        prefix.push_str(&i18n.t_args("person.family.in_place", &[("place", place)]));
    }
    let with_template = i18n.t("person.family.with_person");
    let (with_pre, with_post) = with_template
        .split_once("{partner}")
        .unwrap_or((with_template.as_str(), ""));
    let mut suffix = String::new();
    if with_partner {
        prefix.push_str(", ");
        prefix.push_str(with_pre);
        suffix.push_str(with_post);
    }
    if let Some(ddate) = &union.divorce_date {
        suffix.push_str(", ");
        suffix.push_str(&i18n.t("person.family.divorced"));
        suffix.push(' ');
        suffix.push_str(&date_in_sentence(&i18n, ddate));
    }
    if union.child_ids.is_empty() {
        suffix.push('.');
    } else {
        suffix.push_str(", ");
        suffix.push_str(&i18n.t("person.family.and_had"));
    }
    let and_word = i18n.t("common.and");
    rsx! {
        "{prefix}"
        if with_partner {
            for (i, pid) in union.partner_ids.iter().enumerate() {
                if i > 0 {
                    " {and_word} "
                }
                {person_chip(ctx, profile, *pid)}
            }
        }
        "{suffix}"
    }
}

/// A list of person chips, one per line.
pub(crate) fn children_list(ctx: &SectionContext, profile: &Profile, ids: &[Uuid]) -> Element {
    if ids.is_empty() {
        return rsx! {};
    }
    rsx! {
        ul { class: "pd-children",
            for id in ids.iter() {
                li { key: "{id}", {person_chip(ctx, profile, *id)} }
            }
        }
    }
}

/// A timeline card listing `events` with their sources and evidence.
pub(crate) fn timeline_section(
    ctx: &SectionContext,
    profile: &Profile,
    title: String,
    events: &[&EnrichedEvent],
) -> Element {
    let i18n = ctx.i18n;
    let tree_id = ctx.tree_id;
    let menu = ctx.record_menu;
    rsx! {
        div { class: "card pd-section",
            div { class: "section-header",
                h2 { class: "section-title", "{title}" }
            }
            if events.is_empty() {
                EmptyState {
                    p { {i18n.t("person.no_events")} }
                }
            } else {
                ul { class: "pd-timeline",
                    for ee in events.iter() {
                        {
                            let event = &ee.event;
                            let eid = event.id;
                            let event_type_label = i18n.t(event_type_label_key(event.event_type));
                            let desc = event.description.clone().unwrap_or_default();
                            let place_display = event.place_id.map(|id| profile.place_name(id));
                            // This person's own age at a family event.
                            let age = event
                                .age_of(profile.person_id)
                                .and_then(|age| crate::utils::age_label(&i18n, age));
                            let agency = event.agency.clone();

                            let origin_label = match &ee.origin {
                                EventOrigin::Individual => i18n.t("person.origin_individual"),
                                EventOrigin::ConjugalFamily => i18n.t("person.origin_conjugal"),
                                EventOrigin::ChildFamily => i18n.t("person.origin_child"),
                                EventOrigin::ParentalFamily => i18n.t("person.origin_parental"),
                            };
                            let origin_display = match &ee.context {
                                Some(context) => format!("{origin_label} ({context})"),
                                None => origin_label,
                            };
                            let is_direct = matches!(
                                ee.origin,
                                EventOrigin::Individual | EventOrigin::ConjugalFamily
                            );
                            let li_class = if is_direct { "pd-ev-direct" } else { "" };
                            let row_id = format!("pd-event-{eid}");
                            let event_target = MenuTarget {
                                kind: RecordKind::Event,
                                record_id: eid,
                                tags: event.tags.clone(),
                                row_id: row_id.clone(),
                            };
                            let event_sources = profile.citations_by_event.get(&eid);

                            rsx! {
                                li {
                                    key: "{eid}",
                                    id: "{row_id}",
                                    class: "{li_class}",
                                    tabindex: "0",
                                    oncontextmenu: {
                                        let target = event_target.clone();
                                        move |event: Event<MouseData>| menu.open_at_pointer(&event, target.clone())
                                    },
                                    onkeydown: {
                                        let target = event_target.clone();
                                        move |event: Event<KeyboardData>| menu.open_from_keyboard(&event, target.clone())
                                    },
                                    onpointerdown: {
                                        let target = event_target.clone();
                                        move |event: Event<PointerData>| menu.press_start(&event, target.clone())
                                    },
                                    onpointerup: move |_| menu.press_end(),
                                    onpointercancel: move |_| menu.press_end(),
                                    span { class: "pd-ev-date",
                                        {opt_str(&format_event_date(&i18n, event)).unwrap_or_else(|| "--".to_string())}
                                    }
                                    div { class: "pd-ev-body",
                                        div { class: "pd-ev-row",
                                            div {
                                                span { class: "badge", "{event_type_label}" }
                                                if let Some(place) = &place_display {
                                                    " \u{2014} {place}"
                                                }
                                                if !desc.is_empty() {
                                                    span { class: "text-muted", " \u{2014} {desc}" }
                                                }
                                                if let Some(age) = &age {
                                                    span { class: "text-muted", " \u{2014} {age}" }
                                                }
                                            }
                                            TagBadges { tree_id: tree_id.to_string(), tags: event.tags.clone() }
                                            RecordMenuButton {
                                                name: event_type_label.clone(),
                                                menu: menu,
                                                target: event_target.clone(),
                                            }
                                        }
                                        div { class: "pd-ev-origin", "{origin_display}" }
                                        if let Some(agency) = &agency {
                                            div { class: "pd-ev-origin",
                                                {i18n.t_args("person.agency_line", &[("agency", agency)])}
                                            }
                                        }
                                        if let Some(sources) = event_sources {
                                            div { class: "pd-ev-sources",
                                                span { class: "pd-ev-sources-label",
                                                    {i18n.t("person.sources_section")}
                                                    ": "
                                                }
                                                div { class: "pd-ev-source-list",
                                                for (index, source) in sources.iter().enumerate() {
                                                    {
                                                        let citation_row_id = format!("pd-citation-{}", source.citation_id);
                                                        let citation_target = MenuTarget {
                                                            kind: RecordKind::Citation,
                                                            record_id: source.citation_id,
                                                            tags: source.tags.clone(),
                                                            row_id: citation_row_id.clone(),
                                                        };
                                                        rsx! {
                                                            div {
                                                                key: "{index}",
                                                                class: "pd-ev-source-row",
                                                                id: "{citation_row_id}",
                                                                tabindex: "0",
                                                                oncontextmenu: {
                                                                    let target = citation_target.clone();
                                                                    move |event: Event<MouseData>| menu.open_at_pointer(&event, target.clone())
                                                                },
                                                                onkeydown: {
                                                                    let target = citation_target.clone();
                                                                    move |event: Event<KeyboardData>| menu.open_from_keyboard(&event, target.clone())
                                                                },
                                                                onpointerdown: {
                                                                    let target = citation_target.clone();
                                                                    move |event: Event<PointerData>| menu.press_start(&event, target.clone())
                                                                },
                                                                onpointerup: move |_| menu.press_end(),
                                                                onpointercancel: move |_| menu.press_end(),
                                                                span { class: "pd-ev-source-text",
                                                                    if let Some(offer) = &source.archive {
                                                                        ArchiveSourceLink {
                                                                            tree_id,
                                                                            offer: offer.clone(),
                                                                            text: source.text.clone(),
                                                                            event_id: eid,
                                                                            event_label: event_type_label.clone(),
                                                                        }
                                                                    } else {
                                                                        "{source.text}"
                                                                    }
                                                                }
                                                                TagBadges { tree_id: tree_id.to_string(), tags: source.tags.clone() }
                                                                RecordMenuButton {
                                                                    name: i18n.t("history.entity.citation"),
                                                                    menu: menu,
                                                                    target: citation_target.clone(),
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                                }
                                            }
                                        }
                                        {event_evidence(ctx, profile, eid)}
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// How a card of the profile shows its own load.
const SECTION: ResourceView = ResourceView::section(SkeletonShape::Lines);

/// The events card while its profile is loading.
pub(crate) fn timeline_placeholder(i18n: &I18n) -> Element {
    rsx! {
        div { class: "card pd-section",
            div { class: "section-header",
                h2 { class: "section-title", {i18n.t("person.events_section")} }
            }
            {SECTION.labelled("person.loading_events").loading()}
        }
    }
}

/// The error state of a mini pedigree, once its load failed.
pub(crate) fn pedigree_failure(
    i18n: &I18n,
    pedigree: Resource<Result<Option<Pedigree>, ApiError>>,
) -> Option<Element> {
    match &*pedigree.read() {
        Some(Err(error)) => Some(SECTION.failed(error.message(i18n), retry_of(pedigree))),
        _ => None,
    }
}

/// The error state of a mini pedigree the batch `pedigrees` answered
/// without.
pub(crate) fn pedigree_missing<T: 'static>(pedigrees: Resource<T>) -> Element {
    SECTION.failed(String::new(), retry_of(pedigrees))
}

/// The Ancestors card: a small static (no pan/zoom/drag) pedigree fragment.
pub(crate) fn ancestors_section(
    i18n: &I18n,
    failure: Option<Element>,
    mini_pedigree: Option<(Uuid, SharedPedigree)>,
    portraits: Option<Portraits>,
    on_navigate: EventHandler<Uuid>,
) -> Element {
    // The assembled fragment decides what to draw; without one, `failure`
    // tells "still loading" apart from "failed".
    let body = match mini_pedigree {
        Some((root_person_id, data)) => rsx! {
            crate::components::pedigree_chart::MiniPedigree {
                root_person_id,
                data,
                ancestor_levels: 2,
                descendant_levels: 0,
                on_person_navigate: on_navigate,
                portraits,
            }
        },
        None => failure.unwrap_or_else(|| SECTION.labelled("person.loading_ancestry").loading()),
    };
    rsx! {
        div { class: "card pd-section",
            div { class: "section-header",
                h2 { class: "section-title", {i18n.t("person.ancestors")} }
            }
            {body}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{EventMediaTile, EventVignette};
    use crate::i18n::Language;
    use oxidgene_core::types::FamilySpouse;
    use oxidgene_core::types::Media;

    fn spouse(person_id: Uuid, role: SpouseRole, sort_order: i32) -> FamilySpouse {
        FamilySpouse {
            id: Uuid::now_v7(),
            family_id: Uuid::nil(),
            person_id,
            role,
            sort_order,
        }
    }

    #[test]
    fn the_husband_is_always_on_the_left() {
        let (husband, wife) = (Uuid::now_v7(), Uuid::now_v7());
        let spouses = [
            spouse(wife, SpouseRole::Wife, 0),
            spouse(husband, SpouseRole::Husband, 1),
        ];

        assert_eq!(
            couple_sides(&spouses, |_| Sex::Unknown),
            (Some(husband), Some(wife))
        );
    }

    #[test]
    fn partners_are_placed_by_sex_then_recorded_order() {
        let (man, woman) = (Uuid::now_v7(), Uuid::now_v7());
        let sex_of = |id: Uuid| if id == man { Sex::Male } else { Sex::Female };
        let partners = [
            spouse(woman, SpouseRole::Partner, 0),
            spouse(man, SpouseRole::Partner, 1),
        ];
        assert_eq!(couple_sides(&partners, sex_of), (Some(man), Some(woman)));

        let (first, second) = (Uuid::now_v7(), Uuid::now_v7());
        let alike = [
            spouse(second, SpouseRole::Partner, 1),
            spouse(first, SpouseRole::Partner, 0),
        ];
        assert_eq!(
            couple_sides(&alike, |_| Sex::Female),
            (Some(first), Some(second))
        );
    }

    #[test]
    fn a_lone_spouse_keeps_their_side() {
        let wife = Uuid::now_v7();
        assert_eq!(
            couple_sides(&[spouse(wife, SpouseRole::Wife, 0)], |_| Sex::Female),
            (None, Some(wife))
        );
        let husband = Uuid::now_v7();
        assert_eq!(
            couple_sides(&[spouse(husband, SpouseRole::Husband, 0)], |_| Sex::Male),
            (Some(husband), None)
        );
    }

    #[test]
    fn unions_run_from_the_earliest_and_undated_ones_follow_in_order() {
        let date = |y| NaiveDate::from_ymd_opt(y, 1, 1);
        let mut unions = vec![
            ("undated_a", None),
            ("later", date(1880)),
            ("undated_b", None),
            ("earlier", date(1865)),
        ];
        sort_unions_chronologically(&mut unions, |union| union.1);

        let order: Vec<_> = unions.iter().map(|union| union.0).collect();
        assert_eq!(order, ["earlier", "later", "undated_a", "undated_b"]);
    }

    /// A page bundle of fictitious records: a person cited for their own
    /// event and for a marriage, from a catalogued series.
    fn cited_bundle(person: Uuid, birth: Uuid, marriage: Uuid) -> PersonDetailBundle {
        let (source, family, wife) = (
            Uuid::from_u128(10),
            Uuid::from_u128(11),
            Uuid::from_u128(16),
        );
        let at = "2026-01-01T00:00:00Z";
        let event = |id: Uuid, event_type: &str, person: Option<Uuid>, family: Option<Uuid>| {
            serde_json::json!({
                "id": id, "tree_id": Uuid::nil(), "event_type": event_type,
                "date_value": null, "date_sort": null, "date_qualifier": "exact",
                "date_value2": null, "calendar": "gregorian", "cause": null,
                "place_id": null, "person_id": person, "family_id": family,
                "description": null, "created_at": at, "updated_at": at
            })
        };
        let citation = |id: u128, event: Uuid| {
            serde_json::json!({
                "id": Uuid::from_u128(id), "source_id": source, "person_id": null,
                "event_id": event, "family_id": null, "page": null, "confidence": null,
                "text": null, "created_at": at, "updated_at": at
            })
        };
        serde_json::from_value(serde_json::json!({
            "sosa_number": null,
            "persons": [],
            "names": [{
                "id": Uuid::from_u128(12), "person_id": person, "name_type": "birth",
                "given_names": "Jean", "surname": "Nomexemple", "surname_prefix": null,
                "prefix": null, "suffix": null, "nickname": null, "is_primary": true,
                "sort_order": 0, "created_at": at, "updated_at": at
            }, {
                "id": Uuid::from_u128(15), "person_id": wife, "name_type": "birth",
                "given_names": "Marie", "surname": "Femmexemple", "surname_prefix": null,
                "prefix": null, "suffix": null, "nickname": null, "is_primary": true,
                "sort_order": 0, "created_at": at, "updated_at": at
            }],
            "events": [
                event(birth, "military_service", Some(person), None),
                event(marriage, "marriage", None, Some(family)),
            ],
            "places": [],
            "spouses": [
                { "id": Uuid::from_u128(17), "family_id": family, "person_id": wife,
                  "role": "wife", "sort_order": 0 },
                { "id": Uuid::from_u128(18), "family_id": family, "person_id": person,
                  "role": "husband", "sort_order": 1 }
            ],
            "children": [],
            "citations": [citation(13, birth), citation(14, marriage)],
            "sources": [{
                "id": source, "tree_id": Uuid::nil(),
                "title": "AD01 - Exampleville - Registres matricules - 1890", "author": null,
                "publisher": null, "abbreviation": null, "created_at": at,
                "updated_at": at
            }],
            "profile_media": [],
            "profile_vignettes": [],
            "event_media": [],
            "source_holdings": [],
            "source_links": [],
            "event_vignettes": [],
            "event_notes": [],
            "sosa_ancestor_ids": [],
            "gallery": { "media": [], "vignettes": [] }
        }))
        .expect("a page bundle")
    }

    /// A relative's lifespan falls back to the baptism and the burial when
    /// no birth or death is dated, as a pedigree card's does and as the
    /// anomaly rules read it; a dated birth still wins over a baptism.
    #[test]
    fn a_relative_s_lifespan_falls_back_to_baptism_and_burial() {
        let (person, birth, marriage) =
            (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let wife = Uuid::from_u128(16);
        let mut detail = cited_bundle(person, birth, marriage);
        let dated = |id: u128,
                     kind: &str,
                     who: Uuid,
                     value: &str,
                     sort: &str,
                     qualifier: &str,
                     value2: Option<&str>| {
            serde_json::from_value::<DomainEvent>(serde_json::json!({
                "id": Uuid::from_u128(id), "tree_id": Uuid::nil(), "event_type": kind,
                "date_value": value, "date_sort": sort, "date_qualifier": qualifier,
                "date_value2": value2, "calendar": "gregorian", "cause": null,
                "place_id": null, "person_id": who, "family_id": null,
                "description": null, "created_at": "2026-01-01T00:00:00Z",
                "updated_at": "2026-01-01T00:00:00Z"
            }))
            .expect("an event")
        };
        detail.events.extend([
            // Baptized, an undated birth stub, a death known as a range.
            dated(
                40,
                "baptism",
                person,
                "9 FEB 1674",
                "1674-02-09",
                "exact",
                None,
            ),
            dated(
                41,
                "death",
                person,
                "1683",
                "1683-01-01",
                "between",
                Some("1686"),
            ),
            // Born and baptized: the birth wins; buried only.
            dated(
                42,
                "birth",
                wife,
                "22 OCT 1669",
                "1669-10-22",
                "exact",
                None,
            ),
            dated(
                43,
                "baptism",
                wife,
                "23 OCT 1670",
                "1670-10-23",
                "exact",
                None,
            ),
            dated(
                44,
                "burial",
                wife,
                "8 FEB 1728",
                "1728-02-08",
                "exact",
                None,
            ),
        ]);
        let sexes = HashMap::from([(person, Sex::Male), (wife, Sex::Female)]);
        let spans = lifespans(&detail, &sexes, crate::i18n::DateStyle::DEFAULT);
        assert_eq!(spans[&person], "1674-1683..1686");
        assert_eq!(spans[&wife], "1669-1728");
    }

    /// The citation of an individual event carries its principal's name to
    /// the archive link; a family event's carries its partners', the
    /// husband first.
    #[test]
    fn an_event_s_citation_carries_its_principal_s_name_to_the_archive() {
        let (person, birth, marriage) =
            (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let citations = citations_by_event(&cited_bundle(person, birth, marriage));
        let link_of = |event: Uuid| match &citations[&event][0].archive {
            Some(ArchiveOffer::Register(link)) => {
                assert_eq!(link.citation.person, link.evidence.person);
                assert_eq!(link.citation.couple, link.evidence.couple);
                link.clone()
            }
            other => panic!("expected a register, got {other:?}"),
        };
        let person_of = |event: Uuid| link_of(event).citation.person;
        let couple_of = |event: Uuid| {
            link_of(event)
                .citation
                .couple
                .into_iter()
                .map(|partner| partner.surname)
                .collect::<Vec<_>>()
        };
        assert!(couple_of(birth).is_empty());
        assert_eq!(couple_of(marriage), ["Nomexemple", "Femmexemple"]);
        assert_eq!(
            person_of(birth),
            Some(oxidgene_archives::CitedPerson {
                surname: "Nomexemple".to_owned(),
                given_names: Some("Jean".to_owned()),
            })
        );
        assert_eq!(person_of(marriage), None);
    }

    #[test]
    fn fallback_events_keep_their_own_gendered_label() {
        let fr = I18n::new(Language::try_from_code("fr").unwrap());

        assert_eq!(
            fr.t(&vitals_event_key(EventType::Baptism, true, Sex::Male)),
            "Baptisé le"
        );
        assert_eq!(
            fr.t(&vitals_event_key(EventType::Baptism, true, Sex::Female)),
            "Baptisée le"
        );
        assert_eq!(
            fr.t(&vitals_event_key(EventType::Burial, true, Sex::Female)),
            "Inhumée le"
        );
        assert_eq!(
            fr.t(&vitals_event_key(EventType::Burial, false, Sex::Unknown)),
            "Inhumé(e)"
        );
    }

    /// A region cut for an event stands in for the page it is cut from and
    /// for the document holding that page; a medium with no region for that
    /// event, and the event a region is not cut for, keep the whole medium.
    #[test]
    fn an_event_shows_the_region_cut_for_it_instead_of_its_medium() {
        let (person, birth, marriage) =
            (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let (document, page, photo) = (
            Uuid::from_u128(20),
            Uuid::from_u128(21),
            Uuid::from_u128(22),
        );
        let at = "2026-01-01T00:00:00Z";
        let media = |id: Uuid| {
            serde_json::from_value::<Media>(serde_json::json!({
                "id": id, "tree_id": Uuid::nil(), "file_name": "scan.png",
                "mime_type": "image/png", "file_path": "scan.png", "page_count": 1,
                "file_size": 1, "created_at": at, "updated_at": at
            }))
            .expect("a medium")
        };
        let tile = |event_id: Uuid, link: u128, id: Uuid| EventMediaTile {
            event_id,
            link_id: Uuid::from_u128(link),
            sort_order: 0,
            media: media(id),
        };
        let region = serde_json::from_value::<Vignette>(serde_json::json!({
            "id": Uuid::from_u128(30), "media_id": page, "x": 0, "y": 0,
            "width": 10, "height": 10, "person_id": null, "event_id": birth,
            "created_at": at, "updated_at": at
        }))
        .expect("a region");
        let mut bundle = cited_bundle(person, birth, marriage);
        bundle.event_media = vec![
            tile(birth, 40, document),
            tile(birth, 41, photo),
            tile(marriage, 42, document),
        ];
        bundle.event_vignettes = vec![EventVignette {
            vignette: region.clone(),
            document_id: Some(document),
        }];

        let evidence = evidence_by_event(&bundle);

        let birth_evidence = &evidence[&birth];
        assert_eq!(birth_evidence.vignettes, vec![region]);
        let shown: Vec<Uuid> = birth_evidence.tiles.iter().map(|t| t.media.id).collect();
        assert_eq!(shown, vec![photo], "the document gives way to its region");
        let marriage_evidence = &evidence[&marriage];
        assert!(marriage_evidence.vignettes.is_empty());
        assert_eq!(marriage_evidence.tiles[0].media.id, document);
    }

    /// An event's note is drawn whole in its row while it is short, its
    /// markup counting for nothing.
    #[test]
    fn a_long_event_note_is_shortened() {
        assert!(!is_long_note("<p>Baptized at home.</p>\nSigned."));
        assert!(!is_long_note(&"<b></b>".repeat(100)));
        assert!(is_long_note(&"word ".repeat(80)));
        assert!(is_long_note("one\ntwo\nthree\nfour\nfive\nsix\nseven"));
    }
}
