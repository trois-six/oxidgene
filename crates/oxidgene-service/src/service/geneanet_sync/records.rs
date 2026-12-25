//! A tree's records as the synchronisation reads them: loaded whole, from
//! the database or from a `.gw` read in memory, and gathered person by
//! person and family by family into what `oxidgene_geneanet::sync::local`
//! projects onto the canonical form (docs/geneanet-sync.md §7).
//!
//! The same gathering serves both sides of a link: the export's records,
//! imported in memory as a `.gw` import would write them, and the tree's.
//! A tree imported from the export therefore projects onto the very records
//! the export does.

use std::collections::{HashMap, HashSet};

use oxidgene_core::enums::{ChildType, Sex, SpouseRole};
use oxidgene_core::error::OxidGeneError;
use oxidgene_core::types::{
    Citation, Event, EventWitness, Family, FamilyChild, FamilySpouse, Note, Person, PersonName,
    Place, Source,
};
use oxidgene_db::html::sanitize_note_html;
use oxidgene_db::repo::{
    CitationRepo, EventRepo, EventWitnessRepo, FamilyChildRepo, FamilyRepo, FamilySpouseRepo,
    NoteRepo, PersonNameRepo, PersonRepo, PlaceRepo, SourceRepo,
};
use oxidgene_db::sea_orm::ConnectionTrait;
use oxidgene_geneanet::sync::canonical::{self, GwEventName, GwFamily, GwPerson, GwRef};
use oxidgene_geneanet::sync::local::{
    LocalCitation, LocalEvent, LocalFamily, LocalPerson, LocalRelatedParent, LocalWitness,
};
use oxidgene_geneanet::sync::proto::write;
use oxidgene_geneanet::sync::proto::write::{PeventName, RelationParentType};
use oxidgene_geneanet::sync::remote;
use uuid::Uuid;

/// Every record of a tree the canonical form reads.
#[derive(Debug, Default)]
pub(crate) struct TreeRecords {
    pub persons: Vec<Person>,
    pub names: Vec<PersonName>,
    pub families: Vec<Family>,
    pub spouses: Vec<FamilySpouse>,
    pub children: Vec<FamilyChild>,
    pub events: Vec<Event>,
    pub witnesses: Vec<EventWitness>,
    pub places: Vec<Place>,
    pub sources: Vec<Source>,
    pub citations: Vec<Citation>,
    pub notes: Vec<Note>,
}

impl TreeRecords {
    /// The records an import of a `.gw` read in memory would write: the
    /// notes as an import stores them, sanitized, so that they compare with
    /// the tree's (docs/geneanet-sync.md §7.5).
    pub(crate) fn from_import(mut result: oxidgene_gedcom::ImportResult) -> Self {
        for note in &mut result.notes {
            note.text = sanitize_note_html(&note.text);
        }
        Self {
            persons: result.persons,
            names: result.person_names,
            families: result.families,
            spouses: result.family_spouses,
            children: result.family_children,
            events: result.events,
            witnesses: result.event_witnesses,
            places: result.places,
            sources: result.sources,
            citations: result.citations,
            notes: result.notes,
        }
    }

    /// The records of tree `tree_id`, read whole.
    pub(crate) async fn load(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<Self, OxidGeneError> {
        let persons = PersonRepo::list_all(db, tree_id).await?;
        let person_ids: Vec<Uuid> = persons.iter().map(|person| person.id).collect();
        let families = FamilyRepo::list_all(db, tree_id).await?;
        let family_ids: Vec<Uuid> = families.iter().map(|family| family.id).collect();
        Ok(Self {
            names: PersonNameRepo::list_by_persons_in_tree(db, tree_id, &person_ids).await?,
            spouses: FamilySpouseRepo::list_by_families_in_tree(db, tree_id, &family_ids).await?,
            children: FamilyChildRepo::list_by_families(db, &family_ids).await?,
            events: EventRepo::list_all(db, tree_id).await?,
            witnesses: EventWitnessRepo::list_by_tree(db, tree_id).await?,
            places: PlaceRepo::list_all_untagged(db, tree_id).await?,
            sources: SourceRepo::list_all(db, tree_id).await?,
            citations: CitationRepo::list_all(db, tree_id).await?,
            notes: NoteRepo::list_all_untagged(db, tree_id).await?,
            persons,
            families,
        })
    }
}

/// What a note or a citation hangs off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Owner {
    Person(Uuid),
    Family(Uuid),
    Event(Uuid),
}

fn owner(person: Option<Uuid>, family: Option<Uuid>, event: Option<Uuid>) -> Option<Owner> {
    match (person, family, event) {
        (_, _, Some(event)) => Some(Owner::Event(event)),
        (Some(person), _, None) => Some(Owner::Person(person)),
        (None, Some(family), None) => Some(Owner::Family(family)),
        _ => None,
    }
}

/// `items` by the key `key` gives each, those without one left out.
fn group<T, K: std::hash::Hash + Eq>(
    items: &[T],
    key: impl Fn(&T) -> Option<K>,
) -> HashMap<K, Vec<&T>> {
    let mut out: HashMap<K, Vec<&T>> = HashMap::new();
    for item in items {
        if let Some(key) = key(item) {
            out.entry(key).or_default().push(item);
        }
    }
    out
}

/// The families standing for related parents, as a `.gw` import makes
/// GeneWeb's `rparents`: every child adopted or fostered, and no event of
/// their own. They are not families of the canonical form.
fn related_families(
    families: &[Family],
    children: &HashMap<Uuid, Vec<&FamilyChild>>,
    events: &HashMap<Uuid, Vec<&Event>>,
) -> HashSet<Uuid> {
    families
        .iter()
        .map(|family| family.id)
        .filter(|id| {
            children.get(id).is_some_and(|kids| {
                kids.iter()
                    .all(|c| matches!(c.child_type, ChildType::Adopted | ChildType::Foster))
            }) && !events.contains_key(id)
        })
        .collect()
}

/// [`TreeRecords`] indexed by what links them.
pub(crate) struct Index<'a> {
    records: &'a TreeRecords,
    person: HashMap<Uuid, &'a Person>,
    family: HashMap<Uuid, &'a Family>,
    names: HashMap<Uuid, Vec<&'a PersonName>>,
    person_events: HashMap<Uuid, Vec<&'a Event>>,
    family_events: HashMap<Uuid, Vec<&'a Event>>,
    witnesses: HashMap<Uuid, Vec<&'a EventWitness>>,
    notes: HashMap<Owner, Vec<&'a Note>>,
    citations: HashMap<Owner, Vec<&'a Citation>>,
    place: HashMap<Uuid, &'a str>,
    source: HashMap<Uuid, &'a str>,
    spouses: HashMap<Uuid, Vec<&'a FamilySpouse>>,
    children: HashMap<Uuid, Vec<&'a FamilyChild>>,
    unions: HashMap<Uuid, Vec<Uuid>>,
    parentage: HashMap<Uuid, Vec<&'a FamilyChild>>,
    related: HashSet<Uuid>,
}

impl<'a> Index<'a> {
    pub(crate) fn new(records: &'a TreeRecords) -> Self {
        let mut names = group(&records.names, |name| Some(name.person_id));
        for list in names.values_mut() {
            list.sort_by_key(|name| (name.sort_order, name.id));
        }
        let mut witnesses = group(&records.witnesses, |witness| Some(witness.event_id));
        for list in witnesses.values_mut() {
            list.sort_by_key(|witness| (witness.sort_order, witness.id));
        }
        let mut spouses = group(&records.spouses, |spouse| Some(spouse.family_id));
        for list in spouses.values_mut() {
            list.sort_by_key(|spouse| (spouse.sort_order, spouse.id));
        }
        let mut children = group(&records.children, |child| Some(child.family_id));
        for list in children.values_mut() {
            list.sort_by_key(|child| (child.sort_order, child.id));
        }
        let family_events = group(&records.events, |event| event.family_id);
        let related = related_families(&records.families, &children, &family_events);
        Self {
            records,
            person: records.persons.iter().map(|p| (p.id, p)).collect(),
            family: records.families.iter().map(|f| (f.id, f)).collect(),
            names,
            person_events: group(&records.events, |event| {
                event.person_id.filter(|_| event.family_id.is_none())
            }),
            family_events,
            witnesses,
            notes: group(&records.notes, |note| {
                owner(note.person_id, note.family_id, note.event_id)
            }),
            citations: group(&records.citations, |citation| {
                owner(citation.person_id, citation.family_id, citation.event_id)
            }),
            place: records
                .places
                .iter()
                .map(|p| (p.id, p.name.as_str()))
                .collect(),
            source: records
                .sources
                .iter()
                .map(|s| (s.id, s.title.as_str()))
                .collect(),
            spouses,
            unions: group(&records.spouses, |spouse| Some(spouse.person_id))
                .into_iter()
                .map(|(person, list)| (person, list.iter().map(|s| s.family_id).collect()))
                .collect(),
            parentage: group(&records.children, |child| Some(child.person_id)),
            children,
            related,
        }
    }

    pub(crate) fn records(&self) -> &'a TreeRecords {
        self.records
    }

    pub(crate) fn has_person(&self, id: Uuid) -> bool {
        self.person.contains_key(&id)
    }

    /// Whether `id` is a family of the canonical form.
    pub(crate) fn is_family(&self, id: Uuid) -> bool {
        self.family.contains_key(&id) && !self.related.contains(&id)
    }

    /// The families of the canonical form.
    pub(crate) fn family_ids(&self) -> Vec<Uuid> {
        self.records
            .families
            .iter()
            .map(|family| family.id)
            .filter(|id| !self.related.contains(id))
            .collect()
    }

    pub(crate) fn names_of(&self, person: Uuid) -> Vec<&'a PersonName> {
        self.names.get(&person).cloned().unwrap_or_default()
    }

    /// A person's own events, in the order they were recorded.
    pub(crate) fn events_of(&self, person: Uuid) -> Vec<&'a Event> {
        self.person_events.get(&person).cloned().unwrap_or_default()
    }

    pub(crate) fn family_events_of(&self, family: Uuid) -> Vec<&'a Event> {
        self.family_events.get(&family).cloned().unwrap_or_default()
    }

    pub(crate) fn witnesses_of(&self, event: Uuid) -> Vec<&'a EventWitness> {
        self.witnesses.get(&event).cloned().unwrap_or_default()
    }

    pub(crate) fn person_notes(&self, person: Uuid) -> Vec<&'a Note> {
        self.notes
            .get(&Owner::Person(person))
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn family_notes(&self, family: Uuid) -> Vec<&'a Note> {
        self.notes
            .get(&Owner::Family(family))
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn event_notes(&self, event: Uuid) -> Vec<&'a Note> {
        self.notes
            .get(&Owner::Event(event))
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn person_citations(&self, person: Uuid) -> Vec<&'a Citation> {
        self.citations
            .get(&Owner::Person(person))
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn family_citations(&self, family: Uuid) -> Vec<&'a Citation> {
        self.citations
            .get(&Owner::Family(family))
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn event_citations(&self, event: Uuid) -> Vec<&'a Citation> {
        self.citations
            .get(&Owner::Event(event))
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn place_name(&self, place: Option<Uuid>) -> Option<String> {
        place
            .and_then(|id| self.place.get(&id))
            .map(|n| (*n).to_owned())
    }

    /// The spouses of a family, in order.
    pub(crate) fn spouses_of(&self, family: Uuid) -> Vec<&'a FamilySpouse> {
        self.spouses.get(&family).cloned().unwrap_or_default()
    }

    /// The children of a family, in order.
    pub(crate) fn children_of(&self, family: Uuid) -> Vec<&'a FamilyChild> {
        self.children.get(&family).cloned().unwrap_or_default()
    }

    /// The families of the canonical form a person is a spouse in.
    pub(crate) fn unions_of(&self, person: Uuid) -> Vec<Uuid> {
        self.unions
            .get(&person)
            .map(|list| {
                list.iter()
                    .copied()
                    .filter(|id| !self.related.contains(id))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The related-parent families a person is a child of, with how.
    pub(crate) fn related_families_of(&self, person: Uuid) -> Vec<(Uuid, ChildType)> {
        self.parentage
            .get(&person)
            .map(|list| {
                list.iter()
                    .filter(|child| self.related.contains(&child.family_id))
                    .map(|child| (child.family_id, child.child_type))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// A person's parents, by their families of the canonical form.
    pub(crate) fn parents_of(&self, person: Uuid) -> Vec<Uuid> {
        let mut parents = Vec::new();
        for child in self.parentage.get(&person).map_or(&[][..], Vec::as_slice) {
            if self.related.contains(&child.family_id) {
                continue;
            }
            parents.extend(self.spouses_of(child.family_id).iter().map(|s| s.person_id));
        }
        parents
    }

    /// A person's spouses.
    pub(crate) fn partners_of(&self, person: Uuid) -> Vec<Uuid> {
        let mut partners = Vec::new();
        for family in self.unions_of(person) {
            partners.extend(
                self.spouses_of(family)
                    .iter()
                    .map(|s| s.person_id)
                    .filter(|id| *id != person),
            );
        }
        partners
    }

    /// A person's children.
    pub(crate) fn offspring_of(&self, person: Uuid) -> Vec<Uuid> {
        let mut children = Vec::new();
        for family in self.unions_of(person) {
            children.extend(self.children_of(family).iter().map(|c| c.person_id));
        }
        children
    }

    fn citations(&self, list: Vec<&Citation>) -> Vec<LocalCitation> {
        list.into_iter()
            .map(|citation| LocalCitation {
                title: self
                    .source
                    .get(&citation.source_id)
                    .map(|t| (*t).to_owned())
                    .unwrap_or_default(),
                page: citation.page.clone(),
            })
            .collect()
    }

    fn event(&self, event: &Event, refs: &impl Fn(Uuid) -> GwRef) -> LocalEvent {
        LocalEvent {
            event: event.clone(),
            place: self.place_name(event.place_id),
            notes: texts(self.event_notes(event.id)),
            citations: self.citations(self.event_citations(event.id)),
            witnesses: self
                .witnesses_of(event.id)
                .into_iter()
                .map(|witness| LocalWitness {
                    person: refs(witness.person_id),
                    relation: witness.relation.clone(),
                })
                .collect(),
        }
    }

    /// A person gathered for the canonical form, every other person named
    /// as `refs` names them.
    pub(crate) fn local_person(
        &self,
        id: Uuid,
        refs: &impl Fn(Uuid) -> GwRef,
    ) -> Option<LocalPerson> {
        let person = self.person.get(&id)?;
        let mut related_parents = Vec::new();
        for (family, how) in self.related_families_of(id) {
            for spouse in self.spouses_of(family) {
                let father = match spouse.role {
                    SpouseRole::Husband => true,
                    SpouseRole::Wife => false,
                    SpouseRole::Partner => self
                        .person
                        .get(&spouse.person_id)
                        .is_none_or(|p| p.sex != Sex::Female),
                };
                let kind = match (how, father) {
                    (ChildType::Adopted, true) => RelationParentType::RptAdoptionFather,
                    (ChildType::Adopted, false) => RelationParentType::RptAdoptionMother,
                    (_, true) => RelationParentType::RptFosterParentFather,
                    (_, false) => RelationParentType::RptFosterParentMother,
                };
                related_parents.push(LocalRelatedParent {
                    kind,
                    parent: refs(spouse.person_id),
                });
            }
        }
        Some(LocalPerson {
            sex: person.sex,
            privacy: person.privacy,
            names: self.names_of(id).into_iter().cloned().collect(),
            events: self
                .events_of(id)
                .into_iter()
                .map(|event| self.event(event, refs))
                .collect(),
            notes: texts(self.person_notes(id)),
            citations: self.citations(self.person_citations(id)),
            related_parents,
        })
    }

    /// A family gathered for the canonical form.
    pub(crate) fn local_family(
        &self,
        id: Uuid,
        refs: &impl Fn(Uuid) -> GwRef,
    ) -> Option<LocalFamily> {
        if !self.is_family(id) {
            return None;
        }
        let (father, mother) = self.couple(id);
        Some(LocalFamily {
            father: father.map(refs),
            mother: mother.map(refs),
            children: self
                .children_of(id)
                .into_iter()
                .map(|child| refs(child.person_id))
                .collect(),
            events: self
                .family_events_of(id)
                .into_iter()
                .map(|event| self.event(event, refs))
                .collect(),
            notes: texts(self.family_notes(id)),
            citations: self.citations(self.family_citations(id)),
        })
    }

    /// A family's father and mother as GeneWeb holds them: the husband and
    /// the wife, or the first and second partners.
    pub(crate) fn couple(&self, family: Uuid) -> (Option<Uuid>, Option<Uuid>) {
        let spouses = self.spouses_of(family);
        let role = |role: SpouseRole| spouses.iter().find(|s| s.role == role).map(|s| s.person_id);
        let partners: Vec<Uuid> = spouses
            .iter()
            .filter(|s| s.role == SpouseRole::Partner)
            .map(|s| s.person_id)
            .collect();
        let father = role(SpouseRole::Husband).or_else(|| partners.first().copied());
        let mother = role(SpouseRole::Wife)
            .or_else(|| partners.iter().copied().find(|id| Some(*id) != father));
        (father, mother)
    }

    /// A family's spouses by name and years, « ? » for one missing.
    pub(crate) fn couple_label(&self, family: Uuid) -> String {
        let (father, mother) = self.couple(family);
        let name = |spouse: Option<Uuid>| spouse.map_or_else(|| "?".to_owned(), |s| self.label(s));
        format!("{} & {}", name(father), name(mother))
    }

    /// A person's name and years, as the review and the matching show them.
    pub(crate) fn label(&self, id: Uuid) -> String {
        let names = self.names_of(id);
        let name = PersonName::primary(names.iter().copied());
        let text = name.map_or_else(String::new, |name| {
            [name.given_names.as_deref(), name.full_surname().as_deref()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ")
        });
        let year = |kinds: &[oxidgene_core::enums::EventType]| {
            self.events_of(id)
                .into_iter()
                .filter(|e| kinds.contains(&e.event_type))
                .find_map(|e| e.qualified_year())
                .map(|y| y.to_string())
        };
        use oxidgene_core::enums::EventType;
        years_label(
            &text,
            year(&[EventType::Birth, EventType::Baptism]),
            year(&[EventType::Death, EventType::Burial]),
        )
    }
}

/// A name followed by its years, `(1850–1920)`.
pub(crate) fn years_label(name: &str, birth: Option<String>, death: Option<String>) -> String {
    let name = if name.trim().is_empty() {
        "?"
    } else {
        name.trim()
    };
    match (birth, death) {
        (None, None) => name.to_owned(),
        (birth, death) => format!(
            "{name} ({}–{})",
            birth.unwrap_or_default(),
            death.unwrap_or_default()
        ),
    }
}

fn texts(notes: Vec<&Note>) -> Vec<String> {
    notes.into_iter().map(|note| note.text.clone()).collect()
}

/// The years of a canonical person's birth and death, which the matching
/// compares.
pub(crate) fn life_years(person: &GwPerson) -> (Option<i32>, Option<i32>) {
    let year = |kind: PeventName| {
        person
            .events
            .iter()
            .find(|event| event.name == GwEventName::Person(kind))
            .and_then(|event| event.date.as_ref())
            .and_then(year_of)
    };
    (year(PeventName::EpersBirth), year(PeventName::EpersDeath))
}

fn year_of(date: &oxidgene_geneanet::sync::canonical::GwDate) -> Option<i32> {
    match date {
        oxidgene_geneanet::sync::canonical::GwDate::Dmy { dmy, .. } if dmy.year != 0 => {
            Some(dmy.year)
        }
        _ => None,
    }
}

/// A person Geneanet's saisie API read, in the canonical form, with its
/// notes as OxidGene stores them (docs/geneanet-sync.md §7.5).
pub(crate) fn remote_person(person: &write::Person) -> GwPerson {
    let mut person = remote::person(person);
    canonical::store_person_notes(&mut person, sanitize_note_html);
    person
}

/// [`remote_person`] for a family.
pub(crate) fn remote_family(family: &write::Family) -> GwFamily {
    let mut family = remote::family(family);
    canonical::store_family_notes(&mut family, sanitize_note_html);
    family
}
