//! The data a chart draws, assembled from a pedigree projection: persons, names, families, events, places.

use super::*;

/// Data needed to render the pedigree chart, pre-computed from API data.
#[derive(Clone, Debug)]
pub struct PedigreeData {
    pub persons: HashMap<Uuid, Person>,
    pub names: HashMap<Uuid, Vec<PersonName>>,
    pub spouses_by_family: HashMap<Uuid, Vec<FamilySpouse>>,
    pub children_by_family: HashMap<Uuid, Vec<FamilyChild>>,
    pub families_as_child: HashMap<Uuid, Vec<Uuid>>,
    pub families_as_spouse: HashMap<Uuid, Vec<Uuid>>,
    pub events_by_person: HashMap<Uuid, Vec<DomainEvent>>,
    pub events_by_family: HashMap<Uuid, Vec<DomainEvent>>,
    pub places: HashMap<Uuid, Place>,
    /// The person this tree identifies as the current user.
    pub self_person_id: Option<Uuid>,
    /// How many generations each way the data was fetched for, when it came
    /// from a pedigree. The chart never lays out deeper than this: a deeper
    /// view is waiting on a fetch, and has nothing more to draw until then.
    pub ancestor_depth_loaded: Option<usize>,
    pub descendant_depth_loaded: Option<usize>,
}

/// A [`PedigreeData`] shared between the page that assembled it, the handlers
/// that read it and the chart that draws it, compared by identity (see
/// [`Shared`]).
pub type SharedPedigree = Shared<PedigreeData>;

/// The SOSA root's ancestors, shared by identity: the set runs to thousands
/// of persons on a large tree, and the chart compares it on every render to
/// decide whether its layout is still current.
pub type AncestorSet = Shared<HashSet<Uuid>>;

/// Turn a projection event back into the domain shape the chart and the events
/// panel already speak.
///
/// Every date column travels: the value, the second value an `Or`/`Between`
/// needs, the calendar, the qualifier and the sort date. That is the whole
/// point — the panel renders through `format_event_date`, which can only write
/// « entre 11 nov. 1691 et 20 août 1693 » if all of them arrive.
fn profile_event_to_domain(
    pe: &ProfileEvent,
    tree_id: Uuid,
    person_id: Option<Uuid>,
    family_id: Option<Uuid>,
    now: chrono::DateTime<chrono::Utc>,
) -> DomainEvent {
    DomainEvent {
        classification: None,
        related_family_id: None,
        id: pe.event_id,
        tree_id,
        event_type: pe.event_type,
        date_value: pe.date_value.clone(),
        date_sort: pe.date_sort,
        date_qualifier: pe.date_qualifier,
        date_value2: pe.date_value2.clone(),
        calendar: pe.calendar,
        cause: None,
        age: None,
        agency: None,
        spouse_ages: Vec::new(),
        place_id: pe.place_id,
        person_id,
        family_id,
        // The projection denormalizes the place *name* beside its id. The chart
        // resolves ids through its own `places` map, which holds only the
        // places the pedigree pulled in, so the name is kept here as the
        // fallback the panel reads when the id resolves to nothing.
        description: pe.description.clone().or_else(|| pe.place_name.clone()),
        tags: pe.tags.clone(),
        created_at: now,
        updated_at: now,
    }
}

/// A family member's birth or death as the events panel lists it, in the
/// domain shape the panel speaks.
///
/// A member's event carries no id, which the panel only uses to list each
/// event once: one is derived from the member's own, distinct for their birth
/// (`slot` 1) and their death (`slot` 2).
fn member_event_to_domain(
    event: &PedigreeMemberEvent,
    slot: u128,
    tree_id: Uuid,
    person_id: Uuid,
    now: chrono::DateTime<chrono::Utc>,
) -> DomainEvent {
    DomainEvent {
        classification: None,
        related_family_id: None,
        id: Uuid::from_u128(person_id.as_u128() ^ slot),
        tree_id,
        event_type: event.event_type,
        date_value: event.date_value.clone(),
        date_sort: event.date_sort,
        date_qualifier: event.date_qualifier,
        date_value2: event.date_value2.clone(),
        calendar: event.calendar,
        cause: None,
        age: None,
        agency: None,
        spouse_ages: Vec::new(),
        place_id: None,
        person_id: Some(person_id),
        family_id: None,
        // The line the panel writes under the event, as for a node's.
        description: event.place.clone(),
        tags: event.tags.clone(),
        created_at: now,
        updated_at: now,
    }
}

/// What a pedigree projection says about one person: enough to draw a card
/// and list their birth and death.
struct PersonSummary<'a> {
    pub(super) person_id: Uuid,
    pub(super) sex: Sex,
    pub(super) given_names: &'a Option<String>,
    pub(super) surname: &'a Option<String>,
    /// Their birth and death, already in the domain shape.
    pub(super) events: Vec<DomainEvent>,
    pub(super) tags: Vec<TagRef>,
    /// Why they are a placeholder, if they are.
    pub(super) placeholder: Option<crate::placeholder::Placeholder>,
}

/// The synthetic domain records built from [`PersonSummary`]s: a person, one
/// birth name, and their birth and death events.
struct SummarisedPeople {
    pub(super) tree_id: Uuid,
    pub(super) now: chrono::DateTime<chrono::Utc>,
    pub(super) persons: HashMap<Uuid, Person>,
    pub(super) names: HashMap<Uuid, Vec<PersonName>>,
    pub(super) events_by_person: HashMap<Uuid, Vec<DomainEvent>>,
}

impl SummarisedPeople {
    pub(super) fn new(tree_id: Uuid, now: chrono::DateTime<chrono::Utc>) -> Self {
        Self {
            tree_id,
            now,
            persons: HashMap::new(),
            names: HashMap::new(),
            events_by_person: HashMap::new(),
        }
    }

    /// Record one person, replacing any earlier record of them.
    pub(super) fn add(&mut self, summary: PersonSummary<'_>) {
        let (tree_id, now, person_id) = (self.tree_id, self.now, summary.person_id);
        self.persons.insert(
            person_id,
            Person {
                placeholder: summary.placeholder,
                id: person_id,
                tree_id,
                sex: summary.sex,
                privacy: Privacy::default(),
                portrait_media_id: None,
                portrait_vignette_id: None,
                tags: summary.tags.clone(),
                created_at: now,
                updated_at: now,
            },
        );
        let name = PersonName {
            id: Uuid::nil(),
            person_id,
            name_type: oxidgene_core::NameType::Birth,
            given_names: summary.given_names.clone(),
            surname: summary.surname.clone(),
            surname_prefix: None,
            prefix: None,
            suffix: None,
            nickname: None,
            is_primary: true,
            sort_order: 0,
            created_at: now,
            updated_at: now,
        };
        self.names.insert(person_id, vec![name]);

        if !summary.events.is_empty() {
            self.events_by_person.insert(person_id, summary.events);
        }
    }
}

/// Who belongs to which family, as spouse or as child, in both directions.
struct FamilyLinks {
    pub(super) spouses_by_family: HashMap<Uuid, Vec<FamilySpouse>>,
    pub(super) children_by_family: HashMap<Uuid, Vec<FamilyChild>>,
    pub(super) families_as_child: HashMap<Uuid, Vec<Uuid>>,
    pub(super) families_as_spouse: HashMap<Uuid, Vec<Uuid>>,
}

impl FamilyLinks {
    /// Read the links of a pedigree's families.
    ///
    /// PedigreeFamily carries full family membership (spouses + children),
    /// covering childless couples that produce no PedigreeEdge. The edges
    /// supplement it with each child's type. A spouse's role comes from their
    /// sex in `persons`.
    fn from_pedigree(pedigree: &Pedigree, persons: &HashMap<Uuid, Person>) -> Self {
        // Build child_type lookup from edges.
        let mut child_type_map: HashMap<(Uuid, Uuid), ChildType> = HashMap::new();
        for edge in &pedigree.edges {
            child_type_map.insert((edge.family_id, edge.child_id), edge.edge_type);
        }

        let mut links = Self {
            spouses_by_family: HashMap::new(),
            children_by_family: HashMap::new(),
            families_as_child: HashMap::new(),
            families_as_spouse: HashMap::new(),
        };
        for (family_id, family) in &pedigree.families {
            for (i, &spouse_id) in family.spouse_ids.iter().enumerate() {
                let role = spouse_role(persons.get(&spouse_id).map(|p| p.sex), i);
                links.add_spouse(*family_id, spouse_id, role, i);
            }
            for (i, &child_id) in family.children_ids.iter().enumerate() {
                let child_type = child_type_map
                    .get(&(*family_id, child_id))
                    .copied()
                    .unwrap_or(ChildType::Biological);
                links.add_child(*family_id, child_id, child_type, i);
            }
        }
        sort_and_dedup_values(&mut links.families_as_spouse);
        sort_and_dedup_values(&mut links.families_as_child);
        links
    }

    fn add_spouse(&mut self, family_id: Uuid, person_id: Uuid, role: SpouseRole, index: usize) {
        self.spouses_by_family
            .entry(family_id)
            .or_default()
            .push(FamilySpouse {
                id: Uuid::nil(),
                family_id,
                person_id,
                role,
                sort_order: index as i32,
            });
        self.families_as_spouse
            .entry(person_id)
            .or_default()
            .push(family_id);
    }

    fn add_child(&mut self, family_id: Uuid, person_id: Uuid, child_type: ChildType, index: usize) {
        self.children_by_family
            .entry(family_id)
            .or_default()
            .push(FamilyChild {
                id: Uuid::nil(),
                family_id,
                person_id,
                child_type,
                sort_order: index as i32,
            });
        self.families_as_child
            .entry(person_id)
            .or_default()
            .push(family_id);
    }
}

/// A spouse's role, told by their sex, or else by their place in the couple:
/// the first one husband, any other wife.
fn spouse_role(sex: Option<Sex>, index: usize) -> SpouseRole {
    match sex {
        Some(Sex::Male) => SpouseRole::Husband,
        Some(Sex::Female) => SpouseRole::Wife,
        _ if index == 0 => SpouseRole::Husband,
        _ => SpouseRole::Wife,
    }
}

/// Sort every list of the map and drop its duplicates.
fn sort_and_dedup_values(map: &mut HashMap<Uuid, Vec<Uuid>>) {
    for ids in map.values_mut() {
        ids.sort();
        ids.dedup();
    }
}

impl PedigreeData {
    /// Build chart data from a [`Pedigree`] returned by the projection API.
    ///
    /// Creates synthetic domain objects (Person, PersonName, Event) from the
    /// denormalized pedigree nodes for layout and rendering. A placeholder's
    /// name is its label in the reader's language (`i18n`), and the person
    /// record keeps its mark (see [`crate::placeholder`]).
    pub fn from_pedigree(pedigree: &Pedigree, i18n: &I18n) -> Self {
        use chrono::Utc;

        let tree_id = pedigree.tree_id;
        let mut people = SummarisedPeople::new(tree_id, Utc::now());

        // ── Persons, names, and the birth/death events the projection
        // carries whole ──
        for node in pedigree.persons.values() {
            let events = [&node.birth, &node.death]
                .into_iter()
                .flatten()
                .map(|pe| {
                    profile_event_to_domain(pe, tree_id, Some(node.person_id), None, people.now)
                })
                .collect();
            people.add(PersonSummary {
                person_id: node.person_id,
                sex: node.sex,
                given_names: &node.given_names,
                // Projection surnames already carry their particle, so there
                // is nothing to re-attach here.
                surname: &node.surname,
                events,
                tags: node.tags.clone(),
                placeholder: node.placeholder,
            });
        }

        // ── Family relationships from PedigreeFamily + PedigreeEdge ──
        //
        // Roles are assigned before the members outside the pedigree window
        // are added below: only the pedigree's own persons tell a spouse's
        // role by sex.
        let links = FamilyLinks::from_pedigree(pedigree, &people.persons);

        // ── Reconstruct family events from the pedigree payload ──
        let mut events_by_family: HashMap<Uuid, Vec<DomainEvent>> = HashMap::new();
        for (family_id, events) in &pedigree.family_events {
            let domain_events: Vec<DomainEvent> = events
                .iter()
                .map(|ce| profile_event_to_domain(ce, tree_id, None, Some(*family_id), people.now))
                .collect();
            events_by_family.insert(*family_id, domain_events);
        }

        // ── Synthetic events + names for family members outside the pedigree window ──
        for member in pedigree
            .families
            .values()
            .flat_map(|family| &family.members)
        {
            // Skip members already in the pedigree persons map.
            if people.persons.contains_key(&member.person_id) {
                continue;
            }
            let events = [(&member.birth, 1), (&member.death, 2)]
                .into_iter()
                .filter_map(|(event, slot)| Some((event.as_ref()?, slot)))
                .map(|(event, slot)| {
                    member_event_to_domain(event, slot, tree_id, member.person_id, people.now)
                })
                .collect();
            people.add(PersonSummary {
                person_id: member.person_id,
                sex: member.sex,
                given_names: &member.given_names,
                surname: &member.surname,
                events,
                tags: Vec::new(),
                placeholder: member.placeholder,
            });
        }
        let marked: Vec<_> = people
            .persons
            .values()
            .filter_map(|person| Some((person.id, person.placeholder?)))
            .collect();
        crate::placeholder::label_names(&mut people.names, marked, i18n);

        Self {
            persons: people.persons,
            names: people.names,
            spouses_by_family: links.spouses_by_family,
            children_by_family: links.children_by_family,
            families_as_child: links.families_as_child,
            families_as_spouse: links.families_as_spouse,
            events_by_person: people.events_by_person,
            events_by_family,
            places: HashMap::new(),
            self_person_id: None,
            ancestor_depth_loaded: Some(pedigree.ancestor_depth_loaded as usize),
            descendant_depth_loaded: Some(pedigree.descendant_depth_loaded as usize),
        }
    }

    /// Compute the set of all ancestors of a given person (excluding the person).
    pub fn ancestor_set(&self, person_id: Uuid) -> std::collections::HashSet<Uuid> {
        let mut result = std::collections::HashSet::new();
        let mut queue = std::collections::VecDeque::new();
        queue.push_back(person_id);
        while let Some(pid) = queue.pop_front() {
            let (father, mother) = self.parents_of(pid);
            if let Some(f) = father
                && result.insert(f)
            {
                queue.push_back(f);
            }
            if let Some(m) = mother
                && result.insert(m)
            {
                queue.push_back(m);
            }
        }
        result
    }

    /// The person's spouses, in the order of their unions, each once.
    pub(crate) fn spouses_of(&self, person_id: Uuid) -> Vec<Uuid> {
        let mut seen = HashSet::new();
        self.families_as_spouse
            .get(&person_id)
            .into_iter()
            .flatten()
            .filter_map(|fid| self.spouses_by_family.get(fid))
            .flatten()
            .map(|spouse| spouse.person_id)
            .filter(|pid| *pid != person_id && seen.insert(*pid))
            .collect()
    }

    /// The person's children, in the order of their unions and of births,
    /// each once.
    pub(crate) fn children_of(&self, person_id: Uuid) -> Vec<Uuid> {
        let mut seen = HashSet::new();
        self.families_as_spouse
            .get(&person_id)
            .into_iter()
            .flatten()
            .flat_map(|fid| {
                let mut children = self
                    .children_by_family
                    .get(fid)
                    .cloned()
                    .unwrap_or_default();
                children.sort_by_key(|child| child.sort_order);
                children
            })
            .map(|child| child.person_id)
            .filter(|pid| seen.insert(*pid))
            .collect()
    }

    /// The person's father and mother, as far as the tree records them.
    pub(crate) fn parents_of(&self, person_id: Uuid) -> (Option<Uuid>, Option<Uuid>) {
        let Some(family_ids) = self.families_as_child.get(&person_id) else {
            return (None, None);
        };
        let Some(fid) = family_ids.first() else {
            return (None, None);
        };
        let Some(spouses) = self.spouses_by_family.get(fid) else {
            return (None, None);
        };

        let mut father = None;
        let mut mother = None;

        for sp in spouses {
            if let Some(person) = self.persons.get(&sp.person_id) {
                match person.sex {
                    Sex::Male => {
                        if father.is_none() {
                            father = Some(sp.person_id);
                        }
                    }
                    Sex::Female => {
                        if mother.is_none() {
                            mother = Some(sp.person_id);
                        }
                    }
                    Sex::Unknown => {
                        if father.is_none() {
                            father = Some(sp.person_id);
                        } else if mother.is_none() {
                            mother = Some(sp.person_id);
                        }
                    }
                }
            }
        }

        (father, mother)
    }

    pub(super) fn sex_of(&self, person_id: Uuid) -> Sex {
        self.persons
            .get(&person_id)
            .map(|p| p.sex)
            .unwrap_or(Sex::Unknown)
    }

    pub fn name_parts(&self, person_id: Uuid) -> (Option<String>, Option<String>, Option<String>) {
        let Some(names) = self.names.get(&person_id) else {
            return (None, None, None);
        };
        let name = PersonName::primary(names);
        match name {
            // Full surname: card labels are display, so the particle belongs.
            // This is the single choke point every `PersonNode` label flows
            // through, so fixing it here covers the whole canvas.
            Some(n) => (n.given_names.clone(), n.full_surname(), n.nickname.clone()),
            None => (None, None, None),
        }
    }

    /// Resolve a full display name for a person.
    ///
    /// Takes `i18n` because the fallback for a person with no usable name is
    /// itself a translated string.
    pub fn display_name(&self, person_id: Uuid, i18n: &I18n) -> String {
        crate::utils::resolve_name(person_id, &self.names, i18n)
    }

    /// Whether `person_id` may be opened or chosen as the focus: never a
    /// relative outside the viewer's share (see [`crate::placeholder`]).
    pub fn navigable(&self, person_id: Uuid) -> bool {
        self.persons.navigable(person_id)
    }

    /// The persons that may not be opened.
    pub(super) fn sealed(&self) -> HashSet<Uuid> {
        self.persons
            .keys()
            .copied()
            .filter(|id| !self.navigable(*id))
            .collect()
    }

    /// The year to date this person's life *from*, with its precision.
    ///
    /// Prefers a birth, falls back to a baptism, and — like the projection —
    /// skips over a dateless stub rather than letting it mask a dated
    /// sacrament: `qualified_year()` is `None` for an event with no date, so
    /// `find_map` simply carries on to the next candidate.
    pub(crate) fn qualified_birth_year(&self, person_id: Uuid) -> Option<QualifiedYear> {
        self.first_qualified_year(person_id, &[EventType::Birth, EventType::Baptism])
    }

    /// The year to date this person's life *to*. See [`Self::qualified_birth_year`].
    pub(crate) fn qualified_death_year(&self, person_id: Uuid) -> Option<QualifiedYear> {
        self.first_qualified_year(person_id, &[EventType::Death, EventType::Burial])
    }

    fn first_qualified_year(
        &self,
        person_id: Uuid,
        preference: &[EventType],
    ) -> Option<QualifiedYear> {
        let events = self.events_by_person.get(&person_id)?;
        preference.iter().find_map(|wanted| {
            events
                .iter()
                .filter(|e| e.event_type == *wanted)
                .find_map(|e| e.qualified_year())
        })
    }

    fn marriage_date_for_family(&self, family_id: Uuid) -> Option<String> {
        let events = self.events_by_family.get(&family_id)?;
        events
            .iter()
            .find(|e| e.event_type == EventType::Marriage)
            .and_then(DomainEvent::qualified_year)
            .map(|year| year.to_string())
    }

    /// Resolve a place_id to its name.
    pub(super) fn place_name(&self, place_id: Uuid) -> Option<&str> {
        self.places.get(&place_id).map(|p| p.name.as_str())
    }

    /// Get unions for a person: Vec<(family_id, partner_name, marriage_year)>.
    pub fn unions_for_person(&self, person_id: Uuid, i18n: &I18n) -> Vec<(Uuid, String, String)> {
        let Some(family_ids) = self.families_as_spouse.get(&person_id) else {
            return vec![];
        };
        family_ids
            .iter()
            .map(|&fid| {
                let partner_name = self
                    .spouses_by_family
                    .get(&fid)
                    .and_then(|sps| {
                        sps.iter()
                            .find(|s| s.person_id != person_id)
                            .map(|s| s.person_id)
                    })
                    .map(|pid| {
                        let (g, s, _) = self.name_parts(pid);
                        let gs = g.unwrap_or_default();
                        let ss = s.unwrap_or_default();
                        if gs.is_empty() && ss.is_empty() {
                            i18n.t("couple.unknown_spouse")
                        } else {
                            format!("{} {}", gs, ss).trim().to_string()
                        }
                    })
                    .unwrap_or_else(|| i18n.t("couple.unknown_spouse"));
                let marriage_year = self.marriage_date_for_family(fid).unwrap_or_default();
                (fid, partner_name, marriage_year)
            })
            .collect()
    }
}

#[cfg(test)]
mod member_tests {
    use super::*;
    use oxidgene_core::projection::{PedigreeFamily, PedigreeFamilyMember, PedigreeNode};

    fn member_event(event_type: EventType, year: i32) -> PedigreeMemberEvent {
        PedigreeMemberEvent {
            event_type,
            date_value: Some(format!("ABT {year}")),
            date_sort: chrono::NaiveDate::from_ymd_opt(year, 1, 1),
            date_qualifier: oxidgene_core::DateQualifier::About,
            date_value2: None,
            calendar: oxidgene_core::Calendar::Gregorian,
            place: Some("Fictland".into()),
            tags: Vec::new(),
        }
    }

    /// A member outside the window becomes a person of the chart with their
    /// birth and death, each with an id of its own, and the place line the
    /// events panel writes under them.
    #[test]
    fn a_member_becomes_a_person_with_its_birth_and_death() {
        let (tree_id, family_id) = (Uuid::now_v7(), Uuid::now_v7());
        let (root, sister) = (Uuid::now_v7(), Uuid::now_v7());
        let node = PedigreeNode {
            placeholder: None,
            person_id: root,
            sex: Sex::Male,
            display_name: "Root Ashdown".into(),
            given_names: Some("Root".into()),
            surname: Some("Ashdown".into()),
            birth: None,
            death: None,
            occupation: None,
            primary_media_path: None,
            primary_media_id: None,
            generation: 0,
            sosa_number: Some(1),
            portrait: None,
            sosa_ancestor: false,
            tags: Vec::new(),
        };
        let pedigree = Pedigree {
            tree_id,
            root_person_id: root,
            persons: HashMap::from([(root, node)]),
            edges: Vec::new(),
            family_events: HashMap::new(),
            families: HashMap::from([(
                family_id,
                PedigreeFamily {
                    family_id,
                    spouse_ids: Vec::new(),
                    children_ids: vec![root, sister],
                    members: vec![PedigreeFamilyMember {
                        placeholder: None,
                        person_id: sister,
                        sex: Sex::Female,
                        given_names: Some("Sister".into()),
                        surname: Some("Ashdown".into()),
                        birth: Some(member_event(EventType::Baptism, 1702)),
                        death: Some(member_event(EventType::Burial, 1760)),
                    }],
                },
            )]),
            ancestor_depth_loaded: 1,
            descendant_depth_loaded: 0,
            truncated: false,
            built_at: chrono::Utc::now(),
        };

        let data =
            PedigreeData::from_pedigree(&pedigree, &I18n::new(crate::i18n::Language::english()));

        assert_eq!(data.persons[&sister].sex, Sex::Female);
        assert_eq!(
            data.names[&sister][0].given_names.as_deref(),
            Some("Sister")
        );
        let events = &data.events_by_person[&sister];
        assert_eq!(
            events.iter().map(|e| e.event_type).collect::<Vec<_>>(),
            [EventType::Baptism, EventType::Burial]
        );
        assert_ne!(events[0].id, events[1].id);
        assert!(events.iter().all(|e| e.person_id == Some(sister)));
        assert_eq!(events[0].description.as_deref(), Some("Fictland"));
        assert_eq!(
            events[0].date_qualifier,
            oxidgene_core::DateQualifier::About
        );
        assert_eq!(
            data.qualified_birth_year(sister).map(|year| year.year),
            Some(1702)
        );
    }

    /// A relative outside the share is labelled and sealed; a private person
    /// without initials is labelled and still reached.
    #[test]
    fn placeholders_are_labelled_and_only_those_not_shared_are_sealed() {
        use crate::placeholder::Placeholder;
        let (tree_id, family_id) = (Uuid::now_v7(), Uuid::now_v7());
        let (root, outside, private) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
        let member = |person_id, placeholder| PedigreeFamilyMember {
            placeholder: Some(placeholder),
            person_id,
            sex: Sex::Unknown,
            given_names: None,
            surname: None,
            birth: None,
            death: None,
        };
        let node = PedigreeNode {
            placeholder: None,
            person_id: root,
            sex: Sex::Male,
            display_name: "Root Ashdown".into(),
            given_names: Some("Root".into()),
            surname: Some("Ashdown".into()),
            birth: None,
            death: None,
            occupation: None,
            primary_media_path: None,
            primary_media_id: None,
            generation: 0,
            sosa_number: Some(1),
            portrait: None,
            sosa_ancestor: false,
            tags: Vec::new(),
        };
        let pedigree = Pedigree {
            tree_id,
            root_person_id: root,
            persons: HashMap::from([(root, node)]),
            edges: Vec::new(),
            family_events: HashMap::new(),
            families: HashMap::from([(
                family_id,
                PedigreeFamily {
                    family_id,
                    spouse_ids: vec![outside],
                    children_ids: vec![root, private],
                    members: vec![
                        member(outside, Placeholder::NotShared),
                        member(private, Placeholder::Private),
                    ],
                },
            )]),
            ancestor_depth_loaded: 1,
            descendant_depth_loaded: 0,
            truncated: false,
            built_at: chrono::Utc::now(),
        };
        let i18n = I18n::new(crate::i18n::Language::english());

        let data = PedigreeData::from_pedigree(&pedigree, &i18n);

        assert_eq!(data.display_name(outside, &i18n), "Not shared");
        assert_eq!(data.display_name(private, &i18n), "Private");
        assert_eq!(data.display_name(root, &i18n), "Root Ashdown");
        assert!(!data.navigable(outside));
        assert!(data.navigable(private) && data.navigable(root));
        assert_eq!(data.sealed(), HashSet::from([outside]));
    }
}
