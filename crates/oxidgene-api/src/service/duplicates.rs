//! Same-named persons: recording that two records are different people,
//! merging two records that turn out to be one, and finding the pairs of
//! records that may be one person.
//!
//! The homonyms of one person are a read of the search projection
//! ([`ProfileService::homonyms`]); the potential duplicates of a whole tree
//! are computed here from the person projections. The two answers a user
//! can give about either, shared by REST and GraphQL, live here too.

use oxidgene_core::access::ViewerContext;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::sync::Arc;

use chrono::{Datelike, NaiveDate};
use oxidgene_core::Sex;
use oxidgene_core::collections::sorted_unique;
use oxidgene_core::projection::{PersonProfile, ProfileEvent, SearchEntry};
use oxidgene_core::search::fold_words;
use serde::Serialize;

use oxidgene_core::error::OxidGeneError;
use oxidgene_core::history::{AuditAction, AuditDetails, AuditEntity};
use oxidgene_core::types::{KeptEntityKind, Person, PersonName};
use oxidgene_db::repo::{
    AncestryRepo, EventRepo, EventWitnessRepo, FamilySpouseRepo, GedcomKeptRepo, MediaLinkRepo,
    PersonDistinctRepo, PersonMergeRepo, PersonNamePieces, PersonNamePiecesPatch, PersonNameRepo,
    PersonRepo, display_names,
};
use sea_orm::{ConnectionTrait, DatabaseConnection};
use uuid::Uuid;

use crate::profile::builder::build_search_entry;
use crate::profile::invalidation;
use crate::profile::service::{ProfileService, SEARCH_MAX_LIMIT};
use crate::service::history::Change;
use crate::service::scope::{begin_tree_write, commit_tx};
use crate::service::tree_read::TreeRead;

/// Record that `person_id` is a different person from each of `others`.
///
/// Every person must belong to `tree_id`. Recording a pair twice is a no-op,
/// so answering the same question again changes nothing.
///
/// # Errors
///
/// `NotFound` if any person is missing from the tree; `Validation` if
/// `person_id` is among `others`, or `others` is empty or longer than
/// [`SEARCH_MAX_LIMIT`] — the most homonyms a single answer can concern.
pub async fn mark_distinct(
    viewer: &ViewerContext,
    db: &DatabaseConnection,
    tree_id: Uuid,
    person_id: Uuid,
    others: &[Uuid],
) -> Result<(), OxidGeneError> {
    let txn = begin_tree_write(db, tree_id).await?;
    mark_distinct_in(viewer, &txn, tree_id, person_id, others).await?;
    commit_tx(txn).await
}

async fn mark_distinct_in(
    viewer: &ViewerContext,
    conn: &impl ConnectionTrait,
    tree_id: Uuid,
    person_id: Uuid,
    others: &[Uuid],
) -> Result<(), OxidGeneError> {
    if others.is_empty() || others.len() > SEARCH_MAX_LIMIT {
        return Err(OxidGeneError::Validation(format!(
            "between 1 and {SEARCH_MAX_LIMIT} other persons are required"
        )));
    }
    if others.contains(&person_id) {
        return Err(OxidGeneError::Validation(
            "a person cannot be distinct from themselves".to_string(),
        ));
    }
    PersonRepo::get_in_tree(conn, tree_id, person_id).await?;
    for other in others {
        PersonRepo::get_in_tree(conn, tree_id, *other).await?;
    }
    let pending = Change::new(
        viewer,
        tree_id,
        AuditAction::Create,
        AuditEntity::PersonDistinct,
        None,
    )
    .person(person_id)
    .prepare(conn)
    .await?;
    PersonDistinctRepo::mark(conn, tree_id, person_id, others).await?;
    pending.record(conn).await?;
    Ok(())
}

/// What the user chose while comparing the two records. The default keeps
/// the kept person's name and sex and moves everything the duplicate
/// carried.
#[derive(Debug, Clone, Default)]
pub struct MergeChoices {
    /// Own events of either person left out of the merged record: deleted.
    /// The kept person's birth, say, when the duplicate's is the one chosen.
    pub left_out_events: Vec<Uuid>,
    /// The duplicate's direct media links not taken: removed, the media
    /// staying in the library.
    pub left_out_media_links: Vec<Uuid>,
    /// The merged primary name takes the duplicate's surname, particle
    /// included.
    pub surname_from_duplicate: bool,
    /// The merged primary name takes the duplicate's given names.
    pub given_names_from_duplicate: bool,
    /// The merged record takes the duplicate's sex.
    pub sex_from_duplicate: bool,
}

/// Merge `duplicate` into `kept`: one individual recorded twice becomes one
/// record, the kept one, and the duplicate is deleted.
///
/// Everything the duplicate carried moves to the kept person — see
/// [`PersonMergeRepo::absorb`] for what is re-pointed and what is dropped as
/// already present. Projections of both people's relatives are rebuilt in the
/// same transaction, and the duplicate's are removed.
///
/// # Errors
///
/// `NotFound` if either person is missing from the tree. `Validation` if they
/// are the same person, spouses of the same union, or one is an ancestor of
/// the other: each of those would leave a person married to, or descended
/// from, themselves; and if `choices` leaves out an event that is neither
/// person's own, or a media link that is not the duplicate's own.
pub async fn merge_persons(
    viewer: &ViewerContext,
    db: &DatabaseConnection,
    profiles: &ProfileService,
    tree_id: Uuid,
    kept: Uuid,
    duplicate: Uuid,
    choices: &MergeChoices,
) -> Result<Person, OxidGeneError> {
    let txn = begin_tree_write(db, tree_id).await?;
    let person = Box::pin(merge_persons_in(
        viewer, &txn, profiles, tree_id, kept, duplicate, choices,
    ))
    .await?;
    commit_tx(txn).await?;
    Ok(person)
}

async fn merge_persons_in(
    viewer: &ViewerContext,
    conn: &impl ConnectionTrait,
    profiles: &ProfileService,
    tree_id: Uuid,
    kept: Uuid,
    duplicate: Uuid,
    choices: &MergeChoices,
) -> Result<Person, OxidGeneError> {
    ensure_mergeable(conn, tree_id, kept, duplicate).await?;

    // Both relative sets are read while the family links still say who the
    // duplicate's relatives are.
    let (kept_affected, duplicate_affected) = tokio::try_join!(
        invalidation::affected_persons(conn, kept),
        invalidation::affected_persons(conn, duplicate),
    )?;

    // Read before the merge re-points them: the duplicate's name, and the
    // events whose witness lists are about to name the kept person instead.
    let duplicate_label = display_names(conn, &[duplicate]).await?.remove(&duplicate);
    let witnessed: Vec<Uuid> = EventWitnessRepo::list_by_person(conn, duplicate)
        .await?
        .into_iter()
        .map(|witness| witness.event_id)
        .collect();

    let affected = sorted_unique(
        kept_affected
            .into_iter()
            .chain(duplicate_affected)
            .filter(|id| *id != duplicate),
    );
    // Everyone the merge re-links, and the owners of the events whose
    // witnesses it re-points, read before it does.
    let mut change = Change::new(
        viewer,
        tree_id,
        AuditAction::Merge,
        AuditEntity::Person,
        kept,
    )
    .person(kept)
    .persons([duplicate])
    .persons(affected.iter().copied())
    .details(AuditDetails {
        other_label: duplicate_label,
        ..AuditDetails::default()
    });
    for event_id in witnessed
        .into_iter()
        .chain(choices.left_out_events.iter().copied())
    {
        change = change.event(event_id);
    }
    let pending = change.prepare(conn).await?;

    write_merge(conn, tree_id, kept, duplicate, choices).await?;
    retire_duplicate(conn, profiles, tree_id, kept, duplicate).await?;
    profiles
        .invalidate_for_mutation(conn, tree_id, &affected)
        .await?;
    pending.record(conn).await?;

    PersonRepo::get(conn, kept).await
}

/// Move onto `kept` what names `duplicate` by id alone, then delete the
/// duplicate, of which nothing is left but itself.
async fn retire_duplicate(
    conn: &impl ConnectionTrait,
    profiles: &ProfileService,
    tree_id: Uuid,
    kept: Uuid,
    duplicate: Uuid,
) -> Result<(), OxidGeneError> {
    // What the duplicate kept from its GEDCOM file follows it onto the kept person.
    GedcomKeptRepo::repoint(conn, KeptEntityKind::Person, duplicate, kept).await?;
    // An exclusion rooted at the duplicate roots at the kept person: a merge
    // keeps a person excluded when either record was (docs/privacy.md §6.5).
    #[cfg(feature = "auth")]
    oxidgene_db::repo::ExclusionRepo::move_root(conn, duplicate, kept).await?;
    // A share whose root is the duplicate is rooted at the kept person
    // (docs/authorization.md §6.5).
    #[cfg(feature = "auth")]
    oxidgene_db::repo::AccessScopeRepo::move_root(conn, tree_id, duplicate, kept).await?;
    PersonRepo::delete(conn, duplicate).await?;
    profiles
        .invalidate_for_person_delete(conn, tree_id, duplicate, &[])
        .await
}

/// The merge's writes: what was left out dropped, the rest moved onto the
/// kept person, the picked sex and name applied. The duplicate is the
/// caller's to delete, once what names it by id alone has followed.
async fn write_merge(
    conn: &impl ConnectionTrait,
    tree_id: Uuid,
    kept: Uuid,
    duplicate: Uuid,
    choices: &MergeChoices,
) -> Result<(), OxidGeneError> {
    // Read before the absorb moves the duplicate's names onto the kept person.
    let duplicate_person = PersonRepo::get(conn, duplicate).await?;
    let duplicate_primary = primary_name(PersonNameRepo::list_by_person(conn, duplicate).await?);

    drop_left_out(conn, tree_id, [kept, duplicate], duplicate, choices).await?;
    PersonMergeRepo::absorb(conn, tree_id, kept, duplicate).await?;
    if choices.sex_from_duplicate {
        PersonRepo::update(conn, kept, Some(duplicate_person.sex), None).await?;
    }
    if let Some(taken) = duplicate_primary {
        choose_primary_name(conn, kept, &taken, choices).await?;
    }
    Ok(())
}

/// Refuses a merge that would leave a person married to, or descended from,
/// themselves: the same person twice, spouses of one union, or an ancestor
/// and their descendant. Both must be persons of the tree.
async fn ensure_mergeable(
    conn: &impl ConnectionTrait,
    tree_id: Uuid,
    kept: Uuid,
    duplicate: Uuid,
) -> Result<(), OxidGeneError> {
    if kept == duplicate {
        return Err(OxidGeneError::Validation(
            "a person cannot be merged with themselves".to_string(),
        ));
    }
    PersonRepo::get_in_tree(conn, tree_id, kept).await?;
    PersonRepo::get_in_tree(conn, tree_id, duplicate).await?;

    let (kept_unions, duplicate_unions) = tokio::try_join!(
        FamilySpouseRepo::list_by_person(conn, kept),
        FamilySpouseRepo::list_by_person(conn, duplicate),
    )?;
    let kept_unions: HashSet<Uuid> = kept_unions.iter().map(|link| link.family_id).collect();
    if duplicate_unions
        .iter()
        .any(|link| kept_unions.contains(&link.family_id))
    {
        return Err(OxidGeneError::Validation(
            "spouses of the same union cannot be merged".to_string(),
        ));
    }

    let (ancestors, descendants) = tokio::try_join!(
        AncestryRepo::ancestors(conn, duplicate, None),
        AncestryRepo::descendants(conn, duplicate, None),
    )?;
    if ancestors
        .iter()
        .chain(descendants.iter())
        .any(|link| link.person_id == kept)
    {
        return Err(OxidGeneError::Validation(
            "a person cannot be merged with their own ancestor or descendant".to_string(),
        ));
    }
    Ok(())
}

/// Removes what a merge leaves out before the rest moves: own events of
/// either person, and the duplicate's direct media links.
/// Anything else is refused, so a merge can never drop someone else's
/// record.
async fn drop_left_out(
    conn: &impl ConnectionTrait,
    tree_id: Uuid,
    pair: [Uuid; 2],
    duplicate: Uuid,
    choices: &MergeChoices,
) -> Result<(), OxidGeneError> {
    for &event_id in &choices.left_out_events {
        let event = EventRepo::get(conn, event_id).await?;
        if event.tree_id != tree_id || !event.person_id.is_some_and(|p| pair.contains(&p)) {
            return Err(OxidGeneError::Validation(
                "only the two persons' own events can be left out".to_string(),
            ));
        }
        EventRepo::delete(conn, event_id).await?;
    }
    for &link_id in &choices.left_out_media_links {
        let link = MediaLinkRepo::get(conn, link_id).await?;
        if link.person_id != Some(duplicate) {
            return Err(OxidGeneError::Validation(
                "only the duplicate's own media links can be left out".to_string(),
            ));
        }
        MediaLinkRepo::delete(conn, link_id).await?;
    }
    Ok(())
}

fn primary_name(names: Vec<PersonName>) -> Option<PersonName> {
    names.into_iter().find(|name| name.is_primary)
}

fn pieces_of(name: &PersonName) -> PersonNamePieces {
    PersonNamePieces {
        given_names: name.given_names.clone(),
        surname: name.surname.clone(),
        surname_prefix: name.surname_prefix.clone(),
        prefix: name.prefix.clone(),
        suffix: name.suffix.clone(),
        nickname: name.nickname.clone(),
    }
}

/// Whether two names read the same, ignoring case as the merge does when it
/// drops a name the kept person already bears.
fn same_pieces(a: &PersonNamePieces, b: &PersonNamePieces) -> bool {
    let same = |x: &Option<String>, y: &Option<String>| {
        x.as_deref().map(str::to_lowercase) == y.as_deref().map(str::to_lowercase)
    };
    same(&a.given_names, &b.given_names)
        && same(&a.surname, &b.surname)
        && same(&a.surname_prefix, &b.surname_prefix)
        && same(&a.prefix, &b.prefix)
        && same(&a.suffix, &b.suffix)
        && same(&a.nickname, &b.nickname)
}

/// Gives the merged record the primary name the user composed: the kept
/// primary name with the duplicate's surname, given names, or both. The
/// former primary name stays as a secondary one, so nothing is lost; a name
/// the person already bears is promoted rather than written twice.
async fn choose_primary_name(
    conn: &impl ConnectionTrait,
    kept: Uuid,
    taken: &PersonName,
    choices: &MergeChoices,
) -> Result<(), OxidGeneError> {
    let (surname, given_names) = (
        choices.surname_from_duplicate,
        choices.given_names_from_duplicate,
    );
    if !surname && !given_names {
        return Ok(());
    }
    let names = PersonNameRepo::list_by_person(conn, kept).await?;
    let Some(current) = names.iter().find(|name| name.is_primary) else {
        return Ok(());
    };
    // All of the duplicate's name when both pieces are taken, otherwise the
    // kept name with one piece replaced.
    let (base, name_type) = if surname && given_names {
        (taken, taken.name_type)
    } else {
        (current, current.name_type)
    };
    let mut target = pieces_of(base);
    if surname {
        target.surname = taken.surname.clone();
        target.surname_prefix = taken.surname_prefix.clone();
    }
    if given_names {
        target.given_names = taken.given_names.clone();
    }
    if same_pieces(&target, &pieces_of(current)) && name_type == current.name_type {
        return Ok(());
    }

    let demoted = PersonNamePiecesPatch::default();
    PersonNameRepo::update(conn, current.id, None, demoted, Some(false), None).await?;
    let borne = names
        .iter()
        .find(|name| name.name_type == name_type && same_pieces(&pieces_of(name), &target));
    match borne {
        Some(name) => {
            let unchanged = PersonNamePiecesPatch::default();
            PersonNameRepo::update(conn, name.id, None, unchanged, Some(true), None).await?;
        }
        None => {
            let next = names.iter().map(|name| name.sort_order).max().unwrap_or(0) + 1;
            PersonNameRepo::create(conn, Uuid::now_v7(), kept, name_type, target, true, next)
                .await?;
        }
    }
    Ok(())
}

// ── Potential duplicates ─────────────────────────────────────────────────

/// The fewest points a pair needs to be listed: the same name alone
/// (`SAME_NAME_POINTS`) is not enough, a tree holds many namesakes; a
/// second clue is needed.
pub const MIN_DUPLICATE_SCORE: i64 = 40;
/// The most pairs one answer lists, best first; `count` says how many
/// there are.
pub const MAX_DUPLICATE_PAIRS: usize = 500;
/// Births or deaths further apart than this rule a pair out.
const MAX_YEAR_GAP: i32 = 5;

// Points each shared clue adds to a pair's score, capped at 100
// (`docs/ui-tools.md` §6).

/// The same surname and given names, folded.
const SAME_NAME_POINTS: i64 = 30;
/// Only a similar name: the same sound key.
const SIMILAR_NAME_POINTS: i64 = 15;
/// The same complete birth date.
const SAME_BIRTH_DATE_POINTS: i64 = 30;
/// Otherwise the same birth year.
const SAME_BIRTH_YEAR_POINTS: i64 = 20;
/// Otherwise births at most [`MAX_YEAR_GAP`] years apart.
const CLOSE_BIRTH_POINTS: i64 = 5;
/// The same birthplace, folded.
const SAME_BIRTH_PLACE_POINTS: i64 = 10;
/// The same death year.
const SAME_DEATH_YEAR_POINTS: i64 = 15;
/// Children of the same family.
const SAME_PARENTS_POINTS: i64 = 20;
/// Otherwise a father, or a mother, of the same name: each.
const SAME_PARENT_NAME_POINTS: i64 = 10;
/// A spouse of the same name.
const SAME_SPOUSE_POINTS: i64 = 10;

// A name alone lists no pair: two records need a second clue. The pairs
// with a record that has no birth year are found through the clues they
// share ([`Clue`]) instead of being compared one by one, which is only
// right while that holds.
const _: () = assert!(SAME_NAME_POINTS < MIN_DUPLICATE_SCORE);

/// Two records of a tree that may be one person.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DuplicatePair {
    /// From 0 to 100, how alike the two records are (`docs/ui-tools.md` §6).
    pub score: i64,
    /// What they share, strongest first: `same_name`, `similar_name`,
    /// `same_birth_date`, `same_birth_year`, `close_birth`,
    /// `same_birth_place`, `same_death_year`, `same_parents`, `same_father`,
    /// `same_mother`, `same_spouse`.
    pub reasons: Vec<String>,
    /// Both records as the search rows show them.
    pub first: SearchEntry,
    pub second: SearchEntry,
    /// Their full birth and death dates, which the search rows reduce to a
    /// year: a comparison needs the day.
    pub first_dates: LifeDates,
    pub second_dates: LifeDates,
}

/// A record's birth (or baptism) and death (or burial) dates, as recorded.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct LifeDates {
    pub birth: Option<crate::service::statistics::RecordDate>,
    pub death: Option<crate::service::statistics::RecordDate>,
}

impl LifeDates {
    fn of(profile: &PersonProfile) -> Self {
        let date = |event: Option<&ProfileEvent>| {
            event
                .filter(|e| e.date_value.is_some() || e.date_sort.is_some())
                .map(crate::service::statistics::record_date)
        };
        Self {
            birth: date(profile.birth_or_baptism()),
            death: date(profile.death_or_burial()),
        }
    }
}

/// A tree's potential duplicates.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PotentialDuplicates {
    /// Every pair found, of which `pairs` lists at most
    /// [`MAX_DUPLICATE_PAIRS`].
    pub count: i64,
    pub pairs: Vec<DuplicatePair>,
}

/// Loads a tree's projections and its distinct-person confirmations, and
/// finds the pairs of records that may be one person: among the persons
/// `redaction` shows in full, as its viewer sees them (docs/privacy.md §7).
///
/// One pass over the tree ([`TreeRead`]) keeps of each person its folded
/// name and, with a full name, the owned record the comparison reads, in
/// its block ([`DuplicateIndex`]); every page is dropped once indexed. The
/// blocks are then compared, and the persons of the best pairs alone read
/// again for their rows. Over the set the tree cache shares, the pass
/// reads it where it is; over a tree it would not keep, the memory held is
/// the index and a page, never the tree.
#[tracing::instrument(name = "duplicates.load", skip_all)]
pub async fn load_potential_duplicates(
    db: &sea_orm::DatabaseConnection,
    profiles: &ProfileService,
    redaction: &Arc<oxidgene_core::redaction::Redaction>,
    tree_id: Uuid,
) -> Result<PotentialDuplicates, OxidGeneError> {
    oxidgene_db::repo::TreeRepo::get(db, tree_id).await?;
    let distinct = PersonDistinctRepo::pairs_in_tree(db, tree_id).await?;
    let mut read = TreeRead::open(profiles, tree_id, redaction).await?;
    let mut index = read
        .fold(DuplicateIndex::default(), |index, page| {
            index.add(page.profiles());
        })
        .await?;
    let span = tracing::info_span!(
        "duplicates.compute",
        person.count = index.persons(),
        index.bytes = index.estimated_bytes(),
        distinct.count = distinct.len(),
    );
    let (count, found) =
        crate::service::blocking::run(span, move || best_pairs(&mut index, &distinct)).await?;
    let page = read.persons(&Found::persons(&found)).await?;
    drop(read);
    Ok(PotentialDuplicates {
        count,
        pairs: pairs(found, &page.profiles()),
    })
}

/// A name folded so that spellings that sound alike meet: lowercase and
/// accents aside, letters only, `y` read as `i` and `ph` as `f`, doubled
/// letters single, and a final `s`, `x`, `z`, `t` or `d` dropped from a word
/// longer than four letters (`Martins` meets `Martin`, `Dupond` `Dupont`).
pub fn sound_key(name: &str) -> String {
    fold_words(name)
        .split(|c: char| !c.is_alphabetic())
        .filter(|word| !word.is_empty())
        .map(|word| {
            let word = word.replace("ph", "f").replace('y', "i");
            let mut folded = String::with_capacity(word.len());
            for c in word.chars() {
                if !folded.ends_with(c) {
                    folded.push(c);
                }
            }
            if folded.chars().count() > 4 && folded.ends_with(['s', 'x', 'z', 't', 'd']) {
                folded.pop();
            }
            folded
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A person's surname and given names, when both are recorded: half a
/// name says too little, as for homonyms.
fn full_name(profile: &PersonProfile) -> Option<(&str, &str)> {
    let name = profile.primary_name.as_ref()?;
    let surname = name.surname.as_deref().unwrap_or("").trim();
    let given = name.given_names.as_deref().unwrap_or("").trim();
    (!surname.is_empty() && !given.is_empty()).then_some((surname, given))
}

/// The block a record is compared within: its surname and first given
/// name, by sound.
fn block_key(surname: &str, given: &str) -> (String, String) {
    let first_given = given.split_whitespace().next().unwrap_or(given);
    (sound_key(surname), sound_key(first_given))
}

/// What a record is compared on: everything the comparison and the score
/// read of a person with a full name, owned, so that the first pass keeps
/// it while the projection it was read from leaves with its page.
#[derive(Debug)]
struct Record {
    person_id: Uuid,
    sex: Sex,
    /// The surname and the given names, folded.
    surname: String,
    given: String,
    /// The year of the birth (or baptism), and its day when the date gives
    /// one ([`full_date`]).
    birth_year: Option<i32>,
    birth_day: Option<NaiveDate>,
    /// The date the death (or burial) sorts by.
    death: Option<NaiveDate>,
    /// The birth place, folded; read once here rather than for each pair.
    birth_place: Option<String>,
    /// The spouses, whose folded names [`DuplicateIndex`] holds.
    spouses: Vec<Uuid>,
    /// The family the person is a child of, and its parents.
    family: Option<Uuid>,
    father: Option<Uuid>,
    mother: Option<Uuid>,
}

impl Record {
    /// `profile`'s record and the block it is compared within, when its
    /// name is full.
    fn new(profile: &PersonProfile) -> Option<((String, String), Self)> {
        let (surname, given) = full_name(profile)?;
        let birth = profile.birth_or_baptism();
        let child = profile.family_as_child.as_ref();
        let record = Self {
            person_id: profile.person_id,
            sex: profile.sex,
            surname: fold_words(surname),
            given: fold_words(given),
            birth_year: birth.and_then(|e| e.date_sort).map(|d| d.year()),
            birth_day: full_date(birth),
            death: profile.death_or_burial().and_then(|e| e.date_sort),
            birth_place: birth
                .and_then(|e| e.place_name.as_deref())
                .map(fold_words)
                .filter(|p| !p.trim().is_empty()),
            spouses: profile
                .families_as_spouse
                .iter()
                .filter_map(|link| link.spouse_id)
                .collect(),
            family: child.map(|link| link.family_id),
            father: child.and_then(|link| link.father_id),
            mother: child.and_then(|link| link.mother_id),
        };
        Some((block_key(surname, given), record))
    }

    fn death_year(&self) -> Option<i32> {
        self.death.map(|d| d.year())
    }

    /// The spouses' folded names, those known and not empty.
    fn spouse_names<'n>(&self, names: &'n HashMap<Uuid, String>) -> Vec<&'n str> {
        self.spouses
            .iter()
            .filter_map(|id| names.get(id))
            .map(String::as_str)
            .filter(|n| !n.is_empty())
            .collect()
    }

    /// The bytes the record holds on the heap.
    fn heap_bytes(&self) -> usize {
        self.surname.capacity()
            + self.given.capacity()
            + self.birth_place.as_ref().map_or(0, String::capacity)
            + self.spouses.capacity() * std::mem::size_of::<Uuid>()
    }
}

/// How alike two records are, with why, or `None` when something rules the
/// pair out: another sex, births or deaths years apart, one dead before the
/// other was born, or a family link between the two.
fn compare(
    a: &Record,
    b: &Record,
    names: &HashMap<Uuid, String>,
) -> Option<(i64, Vec<&'static str>)> {
    if !may_be_one(a, b) {
        return None;
    }
    let mut clues = Clues::default();
    if a.surname == b.surname && a.given == b.given {
        clues.add(SAME_NAME_POINTS, "same_name");
    } else {
        clues.add(SIMILAR_NAME_POINTS, "similar_name");
    }
    clues.births(a, b)?;
    if a.birth_place.is_some() && a.birth_place == b.birth_place {
        clues.add(SAME_BIRTH_PLACE_POINTS, "same_birth_place");
    }
    clues.deaths(a, b)?;
    clues.parents(a, b, names)?;
    let theirs = b.spouse_names(names);
    if a.spouse_names(names).iter().any(|n| theirs.contains(n)) {
        clues.add(SAME_SPOUSE_POINTS, "same_spouse");
    }
    Some((clues.score.min(100), clues.reasons))
}

/// Whether nothing certain tells the two apart: a known sex each, and
/// different; a family link between them; one dead before the other's birth.
fn may_be_one(a: &Record, b: &Record) -> bool {
    let sexes_differ = a.sex != Sex::Unknown && b.sex != Sex::Unknown && a.sex != b.sex;
    // A spouse, a parent or a child of the other is somebody else, and the
    // merge refuses them anyway.
    let related = |x: &Record, other: Uuid| {
        x.spouses.contains(&other) || [x.father, x.mother].contains(&Some(other))
    };
    let dead_before_born = |x: &Record, y: &Record| {
        matches!(
            (x.death_year(), y.birth_year),
            (Some(died), Some(born)) if died < born
        )
    };
    !sexes_differ
        && !related(a, b.person_id)
        && !related(b, a.person_id)
        && !dead_before_born(a, b)
        && !dead_before_born(b, a)
}

/// A birth or death dated to the day, not just to a month or a year.
fn full_date(event: Option<&ProfileEvent>) -> Option<NaiveDate> {
    event
        .filter(|e| {
            e.date_value
                .as_deref()
                .is_some_and(|v| v.split_whitespace().count() >= 3)
        })
        .and_then(|e| e.date_sort)
}

/// What a pair shares, scored.
#[derive(Default)]
struct Clues {
    score: i64,
    reasons: Vec<&'static str>,
}

impl Clues {
    fn add(&mut self, points: i64, reason: &'static str) {
        self.score += points;
        self.reasons.push(reason);
    }

    /// The births' clue; `None` when they are too far apart.
    fn births(&mut self, a: &Record, b: &Record) -> Option<()> {
        let (Some(x), Some(y)) = (a.birth_year, b.birth_year) else {
            return Some(());
        };
        if (x - y).abs() > MAX_YEAR_GAP {
            return None;
        }
        if a.birth_day.is_some() && a.birth_day == b.birth_day {
            self.add(SAME_BIRTH_DATE_POINTS, "same_birth_date");
        } else if x == y {
            self.add(SAME_BIRTH_YEAR_POINTS, "same_birth_year");
        } else {
            self.add(CLOSE_BIRTH_POINTS, "close_birth");
        }
        Some(())
    }

    /// The deaths' clue; `None` when they are too far apart.
    fn deaths(&mut self, a: &Record, b: &Record) -> Option<()> {
        match (a.death_year(), b.death_year()) {
            (Some(x), Some(y)) if (x - y).abs() > MAX_YEAR_GAP => return None,
            (Some(x), Some(y)) if x == y => self.add(SAME_DEATH_YEAR_POINTS, "same_death_year"),
            _ => {}
        }
        Some(())
    }

    /// The parents' clue: the same family, else parents of the same names.
    /// `None` for two children of one family born on known different days,
    /// the second named after the first.
    fn parents(&mut self, a: &Record, b: &Record, names: &HashMap<Uuid, String>) -> Option<()> {
        if a.family.is_some() && a.family == b.family {
            if let (Some(x), Some(y)) = (a.birth_day, b.birth_day)
                && x != y
            {
                return None;
            }
            self.add(SAME_PARENTS_POINTS, "same_parents");
            return Some(());
        }
        let name = |id: Option<Uuid>| id.and_then(|id| names.get(&id)).filter(|n| !n.is_empty());
        for (x, y, reason) in [
            (a.father, b.father, "same_father"),
            (a.mother, b.mother, "same_mother"),
        ] {
            if name(x).is_some() && name(x) == name(y) {
                self.add(SAME_PARENT_NAME_POINTS, reason);
            }
        }
        Some(())
    }
}

/// What two records of a block can share besides their name and a birth
/// year: each is a clue [`compare`] scores, and a pair with a record
/// without a birth year is listed only if it shares one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Clue<'a> {
    BirthPlace(&'a str),
    DeathYear(i32),
    /// The family both are a child of.
    Parents(Uuid),
    Father(&'a str),
    Mother(&'a str),
    Spouse(&'a str),
}

impl Record {
    /// The clues this record could share with another.
    fn clues<'r>(&'r self, names: &'r HashMap<Uuid, String>) -> Vec<Clue<'r>> {
        let name = |id: Option<Uuid>| {
            id.and_then(|id| names.get(&id))
                .map(String::as_str)
                .filter(|n| !n.is_empty())
        };
        self.birth_place
            .as_deref()
            .map(Clue::BirthPlace)
            .into_iter()
            .chain(self.death_year().map(Clue::DeathYear))
            .chain(self.family.map(Clue::Parents))
            .chain(name(self.father).map(Clue::Father))
            .chain(name(self.mother).map(Clue::Mother))
            .chain(self.spouse_names(names).into_iter().map(Clue::Spouse))
            .collect()
    }
}

/// The pairs of a block worth comparing, each once.
///
/// Births more than [`MAX_YEAR_GAP`] years apart rule a pair out, so with
/// the block sorted by birth year, undated last, a dated record meets only
/// the dated records that follow it within the gap. A record without a
/// birth year gets no point for its birth: with anyone, it is listed only
/// for a second clue besides the name — a birthplace, a death year, the
/// parents or a spouse — so it meets the records sharing one of its clues
/// and no other. A common name then costs its neighbours in time and what
/// its undated records share, never the whole block.
fn candidate_pairs<'b>(
    records: &'b mut [Record],
    names: &'b HashMap<Uuid, String>,
) -> impl Iterator<Item = (&'b Record, &'b Record)> {
    records.sort_by_key(|r| (r.birth_year.is_none(), r.birth_year));
    let records: &'b [Record] = records;
    let first_undated = records.partition_point(|r| r.birth_year.is_some());
    let dated = &records[..first_undated];
    let dated_pairs = dated.iter().enumerate().flat_map(move |(i, a)| {
        let last = a.birth_year.map(|year| year + MAX_YEAR_GAP);
        dated[i + 1..]
            .iter()
            .take_while(move |b| b.birth_year <= last)
            .map(move |b| (a, b))
    });

    // Who shares each clue, read only when the block has undated records.
    let mut sharing: HashMap<Clue<'b>, Vec<usize>> = HashMap::new();
    if first_undated < records.len() {
        for (at, record) in records.iter().enumerate() {
            for clue in record.clues(names) {
                sharing.entry(clue).or_default().push(at);
            }
        }
    }
    let undated_pairs = (first_undated..records.len()).flat_map(move |at| {
        let undated = &records[at];
        // A dated record, or an undated one further on: each pair once.
        let mut partners: Vec<usize> = undated
            .clues(names)
            .iter()
            .filter_map(|clue| sharing.get(clue))
            .flatten()
            .copied()
            .filter(|&other| other < first_undated || other > at)
            .collect();
        partners.sort_unstable();
        partners.dedup();
        partners
            .into_iter()
            .map(move |other| (&records[other], undated))
    });
    dated_pairs.chain(undated_pairs)
}

/// What the search keeps of every person a page shows: the folded name the
/// clues of the others compare (a spouse's, a parent's), and for a person
/// with a full name the record compared within its block. Nothing else of
/// a projection outlives its page.
#[derive(Debug, Default)]
pub struct DuplicateIndex {
    names: HashMap<Uuid, String>,
    blocks: HashMap<(String, String), Vec<Record>>,
}

impl DuplicateIndex {
    /// Index `profiles`.
    pub fn add<'p>(&mut self, profiles: impl IntoIterator<Item = &'p PersonProfile>) {
        for profile in profiles {
            let name = profile
                .primary_name
                .as_ref()
                .map(|n| fold_words(&n.display_name))
                .unwrap_or_default();
            self.names.insert(profile.person_id, name);
            if let Some((key, record)) = Record::new(profile) {
                self.blocks.entry(key).or_default().push(record);
            }
        }
    }

    /// How many persons are indexed.
    #[must_use]
    pub fn persons(&self) -> usize {
        self.names.len()
    }

    /// The bytes the index holds, its maps' slots included: what the
    /// search keeps of a tree while it reads it.
    #[must_use]
    pub fn estimated_bytes(&self) -> usize {
        use std::mem::size_of;
        // A slot of a map, and its control byte.
        let names = self.names.capacity() * (size_of::<(Uuid, String)>() + 1)
            + self.names.values().map(String::capacity).sum::<usize>();
        let blocks = self.blocks.capacity() * (size_of::<((String, String), Vec<Record>)>() + 1)
            + self
                .blocks
                .iter()
                .map(|((surname, given), records)| {
                    surname.capacity()
                        + given.capacity()
                        + records.capacity() * size_of::<Record>()
                        + records.iter().map(Record::heap_bytes).sum::<usize>()
                })
                .sum::<usize>();
        names + blocks
    }
}

/// A pair found, ordered best first: by score, then by the two persons.
struct Found {
    score: i64,
    reasons: Vec<&'static str>,
    first: Uuid,
    second: Uuid,
}

impl Found {
    fn rank(&self) -> (std::cmp::Reverse<i64>, Uuid, Uuid) {
        (std::cmp::Reverse(self.score), self.first, self.second)
    }

    /// The persons `found` name, each once.
    fn persons(found: &[Self]) -> Vec<Uuid> {
        sorted_unique(found.iter().flat_map(|pair| [pair.first, pair.second]))
    }
}

impl PartialEq for Found {
    fn eq(&self, other: &Self) -> bool {
        self.rank() == other.rank()
    }
}

impl Eq for Found {}

impl PartialOrd for Found {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Found {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.rank().cmp(&other.rank())
    }
}

/// The pairs of records of `index` that may be one person, compared within
/// their blocks, leaving out the pairs already confirmed to be different
/// people (`distinct`, lower id first): how many there are, and the
/// [`MAX_DUPLICATE_PAIRS`] best, best first, the worst kept leaving as a
/// better one comes. Neither depends on the order of the blocks or of
/// their records.
fn best_pairs(index: &mut DuplicateIndex, distinct: &HashSet<(Uuid, Uuid)>) -> (i64, Vec<Found>) {
    let DuplicateIndex { names, blocks } = index;
    let mut count = 0;
    // The worst pair kept is the heap's greatest: the first to leave.
    let mut kept: BinaryHeap<Found> = BinaryHeap::with_capacity(MAX_DUPLICATE_PAIRS + 1);
    for records in blocks.values_mut().filter(|records| records.len() > 1) {
        for (a, b) in candidate_pairs(records, names) {
            let (a, b) = if a.person_id < b.person_id {
                (a, b)
            } else {
                (b, a)
            };
            if distinct.contains(&(a.person_id, b.person_id)) {
                continue;
            }
            if let Some((score, reasons)) = compare(a, b, names)
                && score >= MIN_DUPLICATE_SCORE
            {
                count += 1;
                kept.push(Found {
                    score,
                    reasons,
                    first: a.person_id,
                    second: b.person_id,
                });
                if kept.len() > MAX_DUPLICATE_PAIRS {
                    kept.pop();
                }
            }
        }
    }
    (count, kept.into_sorted_vec())
}

/// The pairs `found`, best first, with their two records drawn from
/// `profiles`.
fn pairs(found: Vec<Found>, profiles: &[&PersonProfile]) -> Vec<DuplicatePair> {
    let by_id: HashMap<Uuid, &PersonProfile> = profiles
        .iter()
        .map(|profile| (profile.person_id, *profile))
        .collect();
    found
        .into_iter()
        .filter_map(|found| {
            let (first, second) = (by_id.get(&found.first)?, by_id.get(&found.second)?);
            Some(DuplicatePair {
                score: found.score,
                reasons: found.reasons.into_iter().map(str::to_string).collect(),
                first: build_search_entry(first),
                second: build_search_entry(second),
                first_dates: LifeDates::of(first),
                second_dates: LifeDates::of(second),
            })
        })
        .collect()
}

/// The pairs of records that may be one person, best first, leaving out the
/// pairs already confirmed to be different people (`distinct`, lower id
/// first): the search of [`load_potential_duplicates`] over projections
/// held whole.
///
/// Every pair found is counted; only the [`MAX_DUPLICATE_PAIRS`] best are
/// kept.
pub fn potential_duplicates<P: std::borrow::Borrow<PersonProfile>>(
    profiles: &[P],
    distinct: &HashSet<(Uuid, Uuid)>,
) -> PotentialDuplicates {
    let profiles: Vec<&PersonProfile> = profiles.iter().map(std::borrow::Borrow::borrow).collect();
    in_pages(&profiles, distinct, usize::MAX)
}

/// The search of [`load_potential_duplicates`] over `profiles` indexed by
/// pages of `rows`.
fn in_pages(
    profiles: &[&PersonProfile],
    distinct: &HashSet<(Uuid, Uuid)>,
    rows: usize,
) -> PotentialDuplicates {
    let mut index = DuplicateIndex::default();
    for page in profiles.chunks(rows) {
        index.add(page.iter().copied());
    }
    let (count, found) = best_pairs(&mut index, distinct);
    PotentialDuplicates {
        count,
        pairs: pairs(found, profiles),
    }
}

#[cfg(test)]
mod tests;
