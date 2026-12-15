//! Writing a record of the canonical form into the tree
//! (docs/geneanet-sync.md §7): the state both sides agreed on, made the
//! tree's.
//!
//! A record is written by the difference between what the tree says of it
//! and the agreed state, field by field, through the mappings the import of
//! a `.gw` uses (`oxidgene_geneanet::sync::vocabulary`), so that the record
//! written projects back onto the agreed state. What only OxidGene says —
//! an event's cause, age and agency, a citation's quality, tags, media
//! links — stays where the record keeps it: an event is matched to the
//! agreed event of its type and rank and updated, never rewritten.
//!
//! Every write goes through the repositories on the caller's transaction;
//! the caller records the change and refreshes the projections of
//! [`Writer::touched`] in the same transaction.

use std::collections::{BTreeSet, HashMap, HashSet};

use oxidgene_core::collections::sorted_unique;
use oxidgene_core::enums::{
    ChildType, DateQualifier, EventType, NameType, Privacy, Sex as LocalSex, SpouseRole,
};
use oxidgene_core::error::OxidGeneError;
use oxidgene_core::history::RecordType;
use oxidgene_db::repo::{
    CitationRepo, EventDetails, EventDetailsPatch, EventRepo, EventWitnessRepo, FamilyChildRepo,
    FamilyRepo, FamilySpouseRepo, NoteFilter, NoteRepo, PersonNamePieces, PersonNamePiecesPatch,
    PersonNameRepo, PersonRepo, PlaceRepo, SourceRepo,
};
use oxidgene_db::sea_orm::ConnectionTrait;
use oxidgene_geneanet::sync::canonical::{
    GwDate, GwEvent, GwFamily, GwName, GwPerson, GwRef, GwRelatedParent, GwTitle, GwWitness,
};
use oxidgene_geneanet::sync::local::{self, LocalEvent, LocalPerson};
use oxidgene_geneanet::sync::proto::write::{RelationParentType, Sex};
use oxidgene_geneanet::sync::vocabulary::{self, DateColumns};
use uuid::Uuid;

use super::records::Index;
use crate::service::event_date;
use crate::service::history::PendingChange;

/// The persons a record names, by the reference the canonical form gives
/// them: their key, or `@<uuid>` for a person of the tree no identity
/// names.
#[derive(Debug, Clone, Default)]
pub(crate) struct Refs {
    by_key: HashMap<String, Uuid>,
    by_person: HashMap<Uuid, String>,
}

impl Refs {
    /// Records that `person` is the person of `key`.
    pub(crate) fn insert(&mut self, key: &str, person: Uuid) {
        self.by_key.entry(key.to_owned()).or_insert(person);
        self.by_person
            .entry(person)
            .or_insert_with(|| key.to_owned());
    }

    /// Records that `person` now holds `key`, in place of any other.
    pub(crate) fn rekey(&mut self, key: &str, person: Uuid) {
        if let Some(old) = self.by_person.insert(person, key.to_owned()) {
            self.by_key.remove(&old);
        }
        self.by_key.insert(key.to_owned(), person);
    }

    /// The reference a record gives `person`.
    pub(crate) fn of(&self, person: Uuid) -> GwRef {
        self.by_person
            .get(&person)
            .map_or_else(|| GwRef(format!("@{person}")), |key| GwRef(key.clone()))
    }

    /// The person of a reference, when the tree has them.
    pub(crate) fn person(&self, reference: &GwRef) -> Option<Uuid> {
        match reference.0.strip_prefix('@') {
            Some(id) => id.parse().ok(),
            None => self.by_key.get(&reference.0).copied(),
        }
    }

    /// The key `person` holds.
    pub(crate) fn key(&self, person: Uuid) -> Option<&str> {
        self.by_person.get(&person).map(String::as_str)
    }
}

/// What a write of the canonical form did, and to whom.
pub(crate) struct Writer<'a, C> {
    db: &'a C,
    tree_id: Uuid,
    pub(crate) refs: Refs,
    places: HashMap<String, Uuid>,
    sources: HashMap<String, Uuid>,
    /// The sources cited and the places named by an event before the
    /// writes, those [`Self::drop_unused`] deletes when the writes left
    /// nothing using them.
    cited_before: HashSet<Uuid>,
    placed_before: HashSet<Uuid>,
    /// The persons whose rows the writes changed, whose projections and
    /// relatives' the caller refreshes.
    pub(crate) touched: BTreeSet<Uuid>,
    /// What could not be written, one line each.
    pub(crate) warnings: Vec<String>,
}

impl<'a, C: ConnectionTrait> Writer<'a, C> {
    /// The tree it writes into.
    pub(crate) const fn tree_id(&self) -> Uuid {
        self.tree_id
    }

    pub(crate) fn new(db: &'a C, tree_id: Uuid, refs: Refs, index: &Index<'_>) -> Self {
        let records = index.records();
        Self {
            db,
            tree_id,
            refs,
            places: records
                .places
                .iter()
                .map(|place| (place.name.clone(), place.id))
                .collect(),
            sources: records
                .sources
                .iter()
                .map(|source| (source.title.clone(), source.id))
                .collect(),
            cited_before: records.citations.iter().map(|c| c.source_id).collect(),
            placed_before: records.events.iter().filter_map(|e| e.place_id).collect(),
            touched: BTreeSet::new(),
            warnings: Vec::new(),
        }
    }

    /// Creates a person with nothing but their sex, whom
    /// [`Self::write_person`] then fills: every person a sync creates exists
    /// before any record names them.
    pub(crate) async fn create_person(&mut self, record: &GwPerson) -> Result<Uuid, OxidGeneError> {
        let id = Uuid::now_v7();
        PersonRepo::create(self.db, id, self.tree_id, local_sex(record.sex)).await?;
        self.touched.insert(id);
        Ok(id)
    }

    /// Makes person `id` say what `agreed` says; `index` holds what the
    /// tree said before the sync wrote anything (nothing, for a person just
    /// created).
    pub(crate) async fn write_person(
        &mut self,
        id: Uuid,
        index: &Index<'_>,
        agreed: &GwPerson,
    ) -> Result<(), OxidGeneError> {
        let refs = self.refs.clone();
        let current = index
            .local_person(id, &|person| refs.of(person))
            .unwrap_or_else(|| LocalPerson {
                sex: LocalSex::Unknown,
                privacy: Privacy::Default,
                names: Vec::new(),
                events: Vec::new(),
                notes: Vec::new(),
                citations: Vec::new(),
                related_parents: Vec::new(),
            });
        let projected = local::person(&current);
        if &projected == agreed {
            return Ok(());
        }
        self.touched.insert(id);
        self.write_person_row(id, &current, agreed).await?;
        let primary = self
            .write_primary_name(id, &current, &projected, agreed)
            .await?;
        if projected.other_names != agreed.other_names {
            self.write_other_names(id, &current, primary, &projected, agreed)
                .await?;
        }
        if projected.qualifiers != agreed.qualifiers {
            self.write_qualifiers(id, &current, primary, &projected, agreed)
                .await?;
        }
        self.write_person_events(id, &current, &projected, agreed)
            .await?;
        self.write_person_texts(id, index, &projected, agreed)
            .await?;
        self.write_related_parents(id, index, &projected, agreed)
            .await
    }

    /// The person's occupation, titles, events and godparents.
    async fn write_person_events(
        &mut self,
        id: Uuid,
        current: &LocalPerson,
        projected: &GwPerson,
        agreed: &GwPerson,
    ) -> Result<(), OxidGeneError> {
        let traced = local::person_events(current);
        self.write_occupation(id, current, traced.occupation.as_ref(), agreed)
            .await?;
        self.write_titles(id, current, &traced.titles, &agreed.titles)
            .await?;
        let events = self
            .write_events(
                Owner::Person(id),
                &current.events,
                &traced.events,
                &agreed.events,
            )
            .await?;
        if agreed.dead && !projected.dead && !agreed.events.iter().any(tells_death) {
            self.create_event(Owner::Person(id), &empty_event(EventType::Death))
                .await?;
        }
        self.write_godparents(id, current, &events, projected, agreed)
            .await
    }

    /// The person's sex and privacy.
    async fn write_person_row(
        &mut self,
        id: Uuid,
        current: &LocalPerson,
        agreed: &GwPerson,
    ) -> Result<(), OxidGeneError> {
        let sex = local_sex(agreed.sex);
        let privacy = match (agreed.private, current.privacy) {
            (true, _) => Privacy::Private,
            (false, Privacy::Private) => Privacy::Default,
            (false, other) => other,
        };
        if sex != current.sex || privacy != current.privacy {
            PersonRepo::update(self.db, id, Some(sex), Some(privacy)).await?;
        }
        Ok(())
    }

    /// The person's own notes and citations.
    async fn write_person_texts(
        &mut self,
        id: Uuid,
        index: &Index<'_>,
        projected: &GwPerson,
        agreed: &GwPerson,
    ) -> Result<(), OxidGeneError> {
        if projected.notes != agreed.notes {
            let notes = index.person_notes(id).iter().map(|n| n.id).collect();
            self.write_notes(Owner::Person(id), notes, agreed.notes.as_deref())
                .await?;
        }
        if projected.sources != agreed.sources {
            let citations = index.person_citations(id).iter().map(|c| c.id).collect();
            self.write_citations(Owner::Person(id), citations, agreed.sources.as_deref())
                .await?;
        }
        Ok(())
    }

    /// The primary name's surname and given names; returns the primary
    /// name, created when the person had none.
    async fn write_primary_name(
        &mut self,
        id: Uuid,
        current: &LocalPerson,
        projected: &GwPerson,
        agreed: &GwPerson,
    ) -> Result<Option<Uuid>, OxidGeneError> {
        let primary = oxidgene_core::types::PersonName::primary(&current.names).map(|n| n.id);
        if projected.surname == agreed.surname && projected.first_name == agreed.first_name {
            return Ok(primary);
        }
        let (given, surname) = (non_empty(&agreed.first_name), non_empty(&agreed.surname));
        if let Some(name) = primary {
            let patch = PersonNamePiecesPatch {
                given_names: Some(given),
                surname: Some(surname),
                surname_prefix: Some(None),
                ..PersonNamePiecesPatch::default()
            };
            PersonNameRepo::update(self.db, name, None, patch, None, None).await?;
            return Ok(Some(name));
        }
        let pieces = PersonNamePieces {
            given_names: given,
            surname,
            ..PersonNamePieces::default()
        };
        let created = PersonNameRepo::create(
            self.db,
            Uuid::now_v7(),
            id,
            NameType::Birth,
            pieces,
            true,
            0,
        )
        .await?;
        Ok(Some(created.id))
    }

    /// The other names, compared as a set.
    async fn write_other_names(
        &mut self,
        id: Uuid,
        current: &LocalPerson,
        primary: Option<Uuid>,
        projected: &GwPerson,
        agreed: &GwPerson,
    ) -> Result<(), OxidGeneError> {
        for name in &current.names {
            if Some(name.id) == primary || name.name_type == NameType::Byname {
                continue;
            }
            let as_gw = GwName {
                given: name.given_names.as_deref().unwrap_or("").trim().to_owned(),
                surname: name.full_surname().unwrap_or_default().trim().to_owned(),
            };
            if !agreed.other_names.contains(&as_gw) {
                PersonNameRepo::delete(self.db, name.id).await?;
            }
        }
        let added = agreed
            .other_names
            .iter()
            .filter(|name| !projected.other_names.contains(name));
        for (order, name) in added.enumerate() {
            let pieces = PersonNamePieces {
                given_names: non_empty(&name.given),
                surname: non_empty(&name.surname),
                ..PersonNamePieces::default()
            };
            let order = i32::try_from(order + 1).unwrap_or(i32::MAX);
            PersonNameRepo::create(
                self.db,
                Uuid::now_v7(),
                id,
                NameType::AlsoKnownAs,
                pieces,
                false,
                order,
            )
            .await?;
        }
        Ok(())
    }

    /// The nicknames, compared as a set: one removed is cleared from its
    /// name (a byname of nothing else goes), one added goes on the primary
    /// name when it has none, else on a new byname.
    async fn write_qualifiers(
        &mut self,
        id: Uuid,
        current: &LocalPerson,
        primary: Option<Uuid>,
        projected: &GwPerson,
        agreed: &GwPerson,
    ) -> Result<(), OxidGeneError> {
        let mut primary_free = true;
        for name in &current.names {
            let Some(nickname) = name.nickname.as_deref().map(str::trim) else {
                continue;
            };
            let kept = agreed.qualifiers.iter().any(|q| q == nickname);
            let is_primary = Some(name.id) == primary;
            primary_free &= !(is_primary && kept);
            if kept {
                continue;
            }
            if name.name_type == NameType::Byname && !is_primary {
                PersonNameRepo::delete(self.db, name.id).await?;
            } else {
                self.set_nickname(name.id, None).await?;
            }
        }
        let added = agreed
            .qualifiers
            .iter()
            .filter(|q| !projected.qualifiers.contains(q));
        for qualifier in added {
            match primary.filter(|_| primary_free) {
                Some(name) => {
                    self.set_nickname(name, Some(qualifier.clone())).await?;
                    primary_free = false;
                }
                None => {
                    let pieces = PersonNamePieces {
                        nickname: Some(qualifier.clone()),
                        ..PersonNamePieces::default()
                    };
                    PersonNameRepo::create(
                        self.db,
                        Uuid::now_v7(),
                        id,
                        NameType::Byname,
                        pieces,
                        false,
                        i32::MAX,
                    )
                    .await?;
                }
            }
        }
        Ok(())
    }

    async fn set_nickname(
        &mut self,
        name: Uuid,
        nickname: Option<String>,
    ) -> Result<(), OxidGeneError> {
        let patch = PersonNamePiecesPatch {
            nickname: Some(nickname),
            ..PersonNamePiecesPatch::default()
        };
        PersonNameRepo::update(self.db, name, None, patch, None, None).await?;
        Ok(())
    }

    /// Writes GeneWeb's occupation string as the person's occupation facts,
    /// one per profession as an import splits it: those there are take the
    /// professions in order, the missing are created, the extra deleted.
    async fn write_occupation(
        &mut self,
        id: Uuid,
        current: &LocalPerson,
        occupation: Option<&(Vec<usize>, String)>,
        agreed: &GwPerson,
    ) -> Result<(), OxidGeneError> {
        let now = occupation.map(|(_, text)| text.as_str());
        if now == agreed.occupation.as_deref() {
            return Ok(());
        }
        let facts: Vec<Uuid> = occupation
            .map(|(positions, _)| {
                positions
                    .iter()
                    .map(|at| current.events[*at].event.id)
                    .collect()
            })
            .unwrap_or_default();
        let professions = agreed
            .occupation
            .as_deref()
            .map(oxidgene_core::occupation::split)
            .unwrap_or_default();
        for (at, profession) in professions.iter().enumerate() {
            let fact = match facts.get(at) {
                Some(fact) => *fact,
                None => {
                    let mut event = empty_event(EventType::Occupation);
                    event.name = vocabulary::event_name(EventType::Occupation, None, false);
                    self.create_event(Owner::Person(id), &event).await?
                }
            };
            EventRepo::update(
                self.db,
                fact,
                None,
                None,
                None,
                None,
                Some(Some(profession.clone())),
                None,
                None,
                None,
                EventDetailsPatch::default(),
            )
            .await?;
        }
        for fact in facts.iter().skip(professions.len()) {
            EventRepo::delete(self.db, *fact).await?;
        }
        Ok(())
    }

    async fn write_titles(
        &mut self,
        id: Uuid,
        current: &LocalPerson,
        titles: &[(usize, GwTitle)],
        agreed: &[GwTitle],
    ) -> Result<(), OxidGeneError> {
        let mut wanted: Vec<&GwTitle> = agreed.iter().collect();
        for (at, title) in titles {
            if let Some(found) = wanted.iter().position(|t| *t == title) {
                wanted.remove(found);
            } else {
                EventRepo::delete(self.db, current.events[*at].event.id).await?;
            }
        }
        for title in wanted {
            let (qualifier, first, second) = match (&title.begin, &title.end) {
                (Some(begin), Some(end)) => (DateQualifier::Between, Some(begin), Some(end)),
                (None, Some(end)) => (DateQualifier::Before, Some(end), None),
                (begin, None) => (DateQualifier::Exact, begin.as_ref(), None),
            };
            let columns = |date: Option<&GwDate>| date.and_then(vocabulary::date_columns);
            let (first, second) = (columns(first), columns(second));
            let calendar = first.as_ref().map(|c| c.calendar).unwrap_or_default();
            let value = first.and_then(|c| c.value);
            EventRepo::create(
                self.db,
                Uuid::now_v7(),
                self.tree_id,
                EventType::NobilityTitle,
                value.clone(),
                event_date::derive(calendar, value.as_deref()),
                None,
                Some(id),
                None,
                non_empty(&title.text),
                if value.is_some() {
                    qualifier
                } else {
                    DateQualifier::Exact
                },
                second.and_then(|c| c.value),
                calendar,
                EventDetails::default(),
            )
            .await?;
        }
        Ok(())
    }

    /// Writes a record's events: each agreed event matched to one of the
    /// record's own of its type, first an equal one, then by rank; the
    /// others deleted or created. Returns the record's events after the
    /// write, by type, in the agreed order.
    async fn write_events(
        &mut self,
        owner: Owner,
        locals: &[LocalEvent],
        traced: &[(usize, GwEvent)],
        agreed: &[GwEvent],
    ) -> Result<Vec<(Uuid, GwEvent)>, OxidGeneError> {
        let mut pairs: Vec<Option<usize>> = vec![None; agreed.len()];
        let mut free: Vec<bool> = vec![true; traced.len()];
        for (slot, wanted) in agreed.iter().enumerate() {
            if let Some(found) = (0..traced.len()).find(|i| free[*i] && traced[*i].1 == *wanted) {
                free[found] = false;
                pairs[slot] = Some(found);
            }
        }
        for (slot, wanted) in agreed.iter().enumerate() {
            if pairs[slot].is_some() {
                continue;
            }
            if let Some(found) =
                (0..traced.len()).find(|i| free[*i] && traced[*i].1.name == wanted.name)
            {
                free[found] = false;
                pairs[slot] = Some(found);
            }
        }
        for (i, (at, _)) in traced.iter().enumerate() {
            if free[i] {
                EventRepo::delete(self.db, locals[*at].event.id).await?;
            }
        }
        let mut written = Vec::with_capacity(agreed.len());
        for (slot, wanted) in agreed.iter().enumerate() {
            let id = match pairs[slot] {
                Some(i) => {
                    let (at, now) = &traced[i];
                    let local = &locals[*at];
                    self.update_event(local, now, wanted).await?;
                    local.event.id
                }
                None => self.create_event(owner, wanted).await?,
            };
            written.push((id, wanted.clone()));
        }
        Ok(written)
    }

    async fn create_event(&mut self, owner: Owner, event: &GwEvent) -> Result<Uuid, OxidGeneError> {
        let (event_type, description) = vocabulary::event_type(&event.name);
        let columns = self.date_columns(event.date.as_ref());
        let place_id = self.place(event.place.as_deref()).await?;
        let (person_id, family_id) = match owner {
            Owner::Person(id) => (Some(id), None),
            Owner::Family(id) => (None, Some(id)),
            Owner::Event(_) => {
                return Err(OxidGeneError::Internal(
                    "an event is a person's or a family's".to_owned(),
                ));
            }
        };
        let id = Uuid::now_v7();
        EventRepo::create(
            self.db,
            id,
            self.tree_id,
            event_type,
            columns.value.clone(),
            event_date::derive(columns.calendar, columns.value.as_deref()),
            place_id,
            person_id,
            family_id,
            description,
            columns.qualifier,
            columns.value2,
            columns.calendar,
            EventDetails::default(),
        )
        .await?;
        if let Some(note) = event.note.as_deref() {
            self.write_notes(Owner::Event(id), Vec::new(), Some(note))
                .await?;
        }
        if let Some(source) = event.source.as_deref() {
            self.write_citations(Owner::Event(id), Vec::new(), Some(source))
                .await?;
        }
        for (order, witness) in event.witnesses.iter().enumerate() {
            self.add_witness(id, witness, order).await?;
        }
        Ok(id)
    }

    async fn update_event(
        &mut self,
        local: &LocalEvent,
        now: &GwEvent,
        wanted: &GwEvent,
    ) -> Result<(), OxidGeneError> {
        let id = local.event.id;
        if now.date != wanted.date || now.place != wanted.place {
            self.write_event_columns(id, now, wanted).await?;
        }
        if now.note != wanted.note {
            let notes = local_notes(self.db, self.tree_id, id).await?;
            self.write_notes(Owner::Event(id), notes, wanted.note.as_deref())
                .await?;
        }
        if now.source != wanted.source {
            let citations = local_citations(self.db, self.tree_id, id).await?;
            self.write_citations(Owner::Event(id), citations, wanted.source.as_deref())
                .await?;
        }
        if now.witnesses != wanted.witnesses {
            self.write_witnesses(id, now, wanted).await?;
        }
        Ok(())
    }

    /// An event's date and place.
    async fn write_event_columns(
        &mut self,
        id: Uuid,
        now: &GwEvent,
        wanted: &GwEvent,
    ) -> Result<(), OxidGeneError> {
        let columns = self.date_columns(wanted.date.as_ref());
        let place = self.place(wanted.place.as_deref()).await?;
        // A date the tree cannot hold leaves the stored one as it is.
        let date = (now.date != wanted.date && !vocabulary_refuses(wanted.date.as_ref()))
            .then_some(columns);
        let sort = date
            .as_ref()
            .map(|c| event_date::derive(c.calendar, c.value.as_deref()));
        EventRepo::update(
            self.db,
            id,
            None,
            date.as_ref().map(|c| c.value.clone()),
            sort,
            (now.place != wanted.place).then_some(place),
            None,
            date.as_ref().map(|c| c.qualifier),
            date.as_ref().map(|c| c.value2.clone()),
            date.as_ref().map(|c| c.calendar),
            EventDetailsPatch::default(),
        )
        .await?;
        Ok(())
    }

    /// An event's witnesses but its godparents, compared as a set.
    async fn write_witnesses(
        &mut self,
        id: Uuid,
        now: &GwEvent,
        wanted: &GwEvent,
    ) -> Result<(), OxidGeneError> {
        let stored = EventWitnessRepo::list_by_event(self.db, id).await?;
        for witness in &stored {
            let as_gw = GwWitness {
                kind: vocabulary::witness_type(witness.relation.as_deref()),
                person: self.refs.of(witness.person_id),
            };
            if !is_godparent(witness.relation.as_deref()) && !wanted.witnesses.contains(&as_gw) {
                EventWitnessRepo::delete(self.db, witness.id).await?;
            }
        }
        for (order, witness) in wanted.witnesses.iter().enumerate() {
            if !now.witnesses.contains(witness) {
                self.add_witness(id, witness, order).await?;
            }
        }
        Ok(())
    }

    async fn add_witness(
        &mut self,
        event: Uuid,
        witness: &GwWitness,
        order: usize,
    ) -> Result<(), OxidGeneError> {
        let relation = vocabulary::witness_relation(witness.kind).to_owned();
        self.add_witness_as(event, &witness.person, relation, order)
            .await
    }

    async fn add_witness_as(
        &mut self,
        event: Uuid,
        person: &GwRef,
        relation: String,
        order: usize,
    ) -> Result<(), OxidGeneError> {
        let Some(person_id) = self.refs.person(person) else {
            self.warnings.push(format!(
                "a witness not in the tree was left out: {}",
                person.0
            ));
            return Ok(());
        };
        match EventWitnessRepo::create(
            self.db,
            Uuid::now_v7(),
            event,
            person_id,
            Some(relation),
            i32::try_from(order).unwrap_or(i32::MAX),
        )
        .await
        {
            Ok(_) | Err(OxidGeneError::Conflict(_)) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// The birth's godparents, GeneWeb's godparent related parents.
    async fn write_godparents(
        &mut self,
        id: Uuid,
        current: &LocalPerson,
        events: &[(Uuid, GwEvent)],
        projected: &GwPerson,
        agreed: &GwPerson,
    ) -> Result<(), OxidGeneError> {
        let godparents = |person: &GwPerson| -> Vec<GwRelatedParent> {
            person
                .related_parents
                .iter()
                .filter(|p| is_godparent_kind(p.kind))
                .cloned()
                .collect()
        };
        let (now, wanted) = (godparents(projected), godparents(agreed));
        if now == wanted {
            return Ok(());
        }
        let birth = events
            .iter()
            .find(|(_, event)| vocabulary::event_type(&event.name).0 == EventType::Birth)
            .map(|(event_id, _)| *event_id)
            .or_else(|| {
                current
                    .events
                    .iter()
                    .find(|e| e.event.event_type == EventType::Birth)
                    .map(|e| e.event.id)
            });
        let birth = match birth {
            Some(birth) => birth,
            None if wanted.is_empty() => return Ok(()),
            None => {
                self.create_event(Owner::Person(id), &empty_event(EventType::Birth))
                    .await?
            }
        };
        for witness in EventWitnessRepo::list_by_event(self.db, birth).await? {
            if !is_godparent(witness.relation.as_deref()) {
                continue;
            }
            let kept = wanted.iter().any(|p| {
                self.refs.person(&p.parent) == Some(witness.person_id)
                    && godparent_relation(p.kind)
                        .eq_ignore_ascii_case(witness.relation.as_deref().unwrap_or("").trim())
            });
            if !kept {
                EventWitnessRepo::delete(self.db, witness.id).await?;
            }
        }
        for (order, parent) in wanted.iter().enumerate() {
            if !now.contains(parent) {
                let relation = godparent_relation(parent.kind).to_owned();
                self.add_witness_as(birth, &parent.parent, relation, 100 + order)
                    .await?;
            }
        }
        Ok(())
    }

    /// Adoptive and foster parents, the families an import of a `.gw`
    /// makes of them: the person's own links to such families are replaced
    /// when the agreed parents differ.
    async fn write_related_parents(
        &mut self,
        id: Uuid,
        index: &Index<'_>,
        projected: &GwPerson,
        agreed: &GwPerson,
    ) -> Result<(), OxidGeneError> {
        let others = |person: &GwPerson| -> Vec<GwRelatedParent> {
            person
                .related_parents
                .iter()
                .filter(|p| !is_godparent_kind(p.kind))
                .cloned()
                .collect()
        };
        let wanted = others(agreed);
        if others(projected) == wanted {
            return Ok(());
        }
        for (family, _) in index.related_families_of(id) {
            let children = index.children_of(family);
            for child in children.iter().filter(|child| child.person_id == id) {
                FamilyChildRepo::delete(self.db, child.id).await?;
            }
            if children.len() <= 1 {
                FamilyRepo::delete(self.db, family).await?;
            }
        }
        let groups = related_groups(&wanted);
        for (how, parents) in groups {
            let family = self.create_family().await?;
            for (order, parent) in parents.into_iter().enumerate() {
                let role = if is_father_kind(parent.kind) {
                    SpouseRole::Husband
                } else {
                    SpouseRole::Wife
                };
                if let Some(person) = self.resolve(&parent.parent) {
                    self.add_spouse(family, person, role, order).await?;
                }
            }
            FamilyChildRepo::create(self.db, Uuid::now_v7(), family, id, how, 0).await?;
        }
        Ok(())
    }

    async fn add_spouse(
        &mut self,
        family: Uuid,
        person: Uuid,
        role: SpouseRole,
        order: usize,
    ) -> Result<(), OxidGeneError> {
        self.touched.insert(person);
        let order = i32::try_from(order).unwrap_or(0);
        FamilySpouseRepo::create(self.db, Uuid::now_v7(), family, person, role, order).await?;
        Ok(())
    }

    /// Creates an empty family, which [`Self::write_family`] fills.
    pub(crate) async fn create_family(&mut self) -> Result<Uuid, OxidGeneError> {
        let id = Uuid::now_v7();
        FamilyRepo::create(self.db, id, self.tree_id).await?;
        Ok(id)
    }

    /// Makes family `id` say what `agreed` says.
    pub(crate) async fn write_family(
        &mut self,
        id: Uuid,
        index: &Index<'_>,
        agreed: &GwFamily,
    ) -> Result<(), OxidGeneError> {
        let refs = self.refs.clone();
        let current = index.local_family(id, &|person| refs.of(person));
        let projected = current.as_ref().map(local::family);
        if projected.as_ref() == Some(agreed) {
            return Ok(());
        }
        self.write_spouses(id, index, agreed).await?;
        let now_children: Vec<GwRef> = projected
            .as_ref()
            .map(|p| p.children.clone())
            .unwrap_or_default();
        if now_children != agreed.children {
            self.write_children(id, index, agreed).await?;
        }
        let (events, traced) = current.as_ref().map_or_else(
            || (Vec::new(), Vec::new()),
            |family| (family.events.clone(), local::family_events(family)),
        );
        self.write_events(Owner::Family(id), &events, &traced, &agreed.events)
            .await?;
        self.write_family_texts(id, index, projected.as_ref(), agreed)
            .await
    }

    /// A family's spouses: the husband and the wife.
    async fn write_spouses(
        &mut self,
        id: Uuid,
        index: &Index<'_>,
        agreed: &GwFamily,
    ) -> Result<(), OxidGeneError> {
        let (father, mother) = index.couple(id);
        self.touched.extend([father, mother].into_iter().flatten());
        let wanted_father = agreed.father.as_ref().and_then(|r| self.resolve(r));
        let wanted_mother = agreed.mother.as_ref().and_then(|r| self.resolve(r));
        if (father, mother) == (wanted_father, wanted_mother) {
            return Ok(());
        }
        for spouse in index.spouses_of(id) {
            FamilySpouseRepo::delete(self.db, spouse.id).await?;
        }
        let wanted = [
            (wanted_father, SpouseRole::Husband),
            (wanted_mother, SpouseRole::Wife),
        ];
        for (order, (person, role)) in wanted.into_iter().enumerate() {
            if let Some(person) = person {
                self.add_spouse(id, person, role, order).await?;
            }
        }
        Ok(())
    }

    /// A family's children, in the agreed order, each keeping how they
    /// were the family's child.
    async fn write_children(
        &mut self,
        id: Uuid,
        index: &Index<'_>,
        agreed: &GwFamily,
    ) -> Result<(), OxidGeneError> {
        let stored = index.children_of(id);
        let kinds: HashMap<Uuid, ChildType> =
            stored.iter().map(|c| (c.person_id, c.child_type)).collect();
        for child in &stored {
            self.touched.insert(child.person_id);
            FamilyChildRepo::delete(self.db, child.id).await?;
        }
        for (order, child) in agreed.children.iter().enumerate() {
            let Some(person) = self.resolve(child) else {
                continue;
            };
            self.touched.insert(person);
            let how = kinds.get(&person).copied().unwrap_or_default();
            let order = i32::try_from(order).unwrap_or(i32::MAX);
            FamilyChildRepo::create(self.db, Uuid::now_v7(), id, person, how, order).await?;
        }
        Ok(())
    }

    /// A family's own notes and citations.
    async fn write_family_texts(
        &mut self,
        id: Uuid,
        index: &Index<'_>,
        projected: Option<&GwFamily>,
        agreed: &GwFamily,
    ) -> Result<(), OxidGeneError> {
        if projected.and_then(|p| p.notes.as_ref()) != agreed.notes.as_ref() {
            let notes = index.family_notes(id).iter().map(|n| n.id).collect();
            self.write_notes(Owner::Family(id), notes, agreed.notes.as_deref())
                .await?;
        }
        if projected.and_then(|p| p.sources.as_ref()) != agreed.sources.as_ref() {
            let citations = index.family_citations(id).iter().map(|c| c.id).collect();
            self.write_citations(Owner::Family(id), citations, agreed.sources.as_deref())
                .await?;
        }
        Ok(())
    }

    fn resolve(&mut self, reference: &GwRef) -> Option<Uuid> {
        let found = self.refs.person(reference);
        if found.is_none() {
            self.warnings.push(format!(
                "a person not in the tree was left out: {}",
                reference.0
            ));
        }
        found
    }

    /// Replaces a record's notes by `text`: the one note's text changed in
    /// place, else every note deleted and one written (§7.5).
    async fn write_notes(
        &mut self,
        owner: Owner,
        notes: Vec<Uuid>,
        text: Option<&str>,
    ) -> Result<(), OxidGeneError> {
        if let ([one], Some(text)) = (notes.as_slice(), text) {
            NoteRepo::update(self.db, *one, Some(text.to_owned()), None).await?;
            return Ok(());
        }
        for note in notes {
            NoteRepo::delete(self.db, note).await?;
        }
        if let Some(text) = text {
            NoteRepo::create(
                self.db,
                Uuid::now_v7(),
                self.tree_id,
                text.to_owned(),
                false,
                &owner.note_filter(),
            )
            .await?;
        }
        Ok(())
    }

    /// Replaces a record's citations by GeneWeb's source string: one
    /// citation of the source the string titles, created when the tree has
    /// none (§7.4).
    async fn write_citations(
        &mut self,
        owner: Owner,
        citations: Vec<Uuid>,
        text: Option<&str>,
    ) -> Result<(), OxidGeneError> {
        for citation in citations {
            CitationRepo::delete(self.db, citation).await?;
        }
        let Some(text) = text else {
            return Ok(());
        };
        let source = match self.sources.get(text) {
            Some(id) => *id,
            None => {
                let id = Uuid::now_v7();
                SourceRepo::create(
                    self.db,
                    id,
                    self.tree_id,
                    text.to_owned(),
                    None,
                    None,
                    None,
                    None,
                )
                .await?;
                self.sources.insert(text.to_owned(), id);
                id
            }
        };
        let (person, event, family) = owner.citation_target();
        CitationRepo::create(
            self.db,
            Uuid::now_v7(),
            source,
            person,
            event,
            family,
            None,
            None,
            None,
        )
        .await?;
        Ok(())
    }

    /// Deletes the sources and the places the writes left unused: a source
    /// cited before them that nothing uses any more (no citation, note,
    /// media link, repository or tag), a place an event named before them
    /// that no event, medium or tag names any more. GeneWeb holds both as
    /// strings, which a correction or a deletion on Geneanet leaves nowhere
    /// (§7.4). `pending`, the change history's entry of the writes, keeps
    /// their last state.
    pub(crate) async fn drop_unused(
        &mut self,
        pending: PendingChange,
    ) -> Result<PendingChange, OxidGeneError> {
        let used = SourceRepo::used_in_tree(self.db, self.tree_id).await?;
        let sources: Vec<Uuid> = sorted_unique(
            self.cited_before
                .iter()
                .copied()
                .filter(|id| !used.contains(id)),
        );
        let used = PlaceRepo::used_in_tree(self.db, self.tree_id).await?;
        let places: Vec<Uuid> = sorted_unique(
            self.placed_before
                .iter()
                .copied()
                .filter(|id| !used.contains(id)),
        );
        let pending = pending
            .name_deleted(self.db, RecordType::Source, &sources)
            .await?
            .name_deleted(self.db, RecordType::Place, &places)
            .await?;
        for source in &sources {
            SourceRepo::delete(self.db, *source).await?;
        }
        for place in &places {
            PlaceRepo::delete(self.db, *place).await?;
        }
        self.sources.retain(|_, id| !sources.contains(id));
        self.places.retain(|_, id| !places.contains(id));
        Ok(pending)
    }

    /// The place a string names: the tree's of that name, else a new one.
    async fn place(&mut self, name: Option<&str>) -> Result<Option<Uuid>, OxidGeneError> {
        let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) else {
            return Ok(None);
        };
        if let Some(id) = self.places.get(name) {
            return Ok(Some(*id));
        }
        let id = Uuid::now_v7();
        PlaceRepo::create(self.db, id, self.tree_id, name.to_owned(), None, None).await?;
        self.places.insert(name.to_owned(), id);
        Ok(Some(id))
    }

    fn date_columns(&mut self, date: Option<&GwDate>) -> DateColumns {
        match date {
            None => DateColumns::default(),
            Some(date) => vocabulary::date_columns(date).unwrap_or_else(|| {
                self.warnings
                    .push("an Islamic date was not written: OxidGene has no such calendar".into());
                DateColumns::default()
            }),
        }
    }

    /// Deletes person `id`.
    pub(crate) async fn delete_person(&mut self, id: Uuid) -> Result<(), OxidGeneError> {
        PersonRepo::delete(self.db, id).await
    }

    /// Deletes family `id`, and marks its members for a refresh.
    pub(crate) async fn delete_family(
        &mut self,
        id: Uuid,
        index: &Index<'_>,
    ) -> Result<(), OxidGeneError> {
        for spouse in index.spouses_of(id) {
            self.touched.insert(spouse.person_id);
        }
        for child in index.children_of(id) {
            self.touched.insert(child.person_id);
        }
        FamilyRepo::delete(self.db, id).await
    }
}

/// Related parents by the family an import makes of them: the adoptive
/// parents, and the foster parents.
fn related_groups(wanted: &[GwRelatedParent]) -> Vec<(ChildType, Vec<&GwRelatedParent>)> {
    let mut groups: Vec<(ChildType, Vec<&GwRelatedParent>)> = Vec::new();
    for parent in wanted {
        let how = if matches!(
            parent.kind,
            RelationParentType::RptAdoptionFather | RelationParentType::RptAdoptionMother
        ) {
            ChildType::Adopted
        } else {
            ChildType::Foster
        };
        match groups.iter_mut().find(|(kind, _)| *kind == how) {
            Some((_, list)) => list.push(parent),
            None => groups.push((how, vec![parent])),
        }
    }
    groups
}

/// Whether an agreed date is one the tree cannot hold (an Islamic date),
/// which leaves the stored date as it is.
fn vocabulary_refuses(date: Option<&GwDate>) -> bool {
    date.is_some_and(|date| vocabulary::date_columns(date).is_none())
}

async fn local_notes(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    event: Uuid,
) -> Result<Vec<Uuid>, OxidGeneError> {
    Ok(NoteRepo::list_by_events(db, tree_id, &[event])
        .await?
        .into_iter()
        .map(|note| note.id)
        .collect())
}

async fn local_citations(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    event: Uuid,
) -> Result<Vec<Uuid>, OxidGeneError> {
    Ok(CitationRepo::list_for_events(db, tree_id, &[event])
        .await?
        .into_iter()
        .map(|citation| citation.id)
        .collect())
}

/// What an event, a note or a citation the writer creates hangs off; an
/// event is only ever a person's or a family's.
#[derive(Debug, Clone, Copy)]
enum Owner {
    Person(Uuid),
    Family(Uuid),
    Event(Uuid),
}

impl Owner {
    fn note_filter(self) -> NoteFilter {
        match self {
            Self::Person(id) => NoteFilter {
                person_id: Some(id),
                ..NoteFilter::default()
            },
            Self::Family(id) => NoteFilter {
                family_id: Some(id),
                ..NoteFilter::default()
            },
            Self::Event(id) => NoteFilter {
                event_id: Some(id),
                ..NoteFilter::default()
            },
        }
    }

    fn citation_target(self) -> (Option<Uuid>, Option<Uuid>, Option<Uuid>) {
        match self {
            Self::Person(id) => (Some(id), None, None),
            Self::Event(id) => (None, Some(id), None),
            Self::Family(id) => (None, None, Some(id)),
        }
    }
}

fn local_sex(sex: Sex) -> LocalSex {
    match sex {
        Sex::Male => LocalSex::Male,
        Sex::Female => LocalSex::Female,
        _ => LocalSex::Unknown,
    }
}

fn non_empty(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn empty_event(kind: EventType) -> GwEvent {
    GwEvent {
        name: vocabulary::event_name(kind, None, false),
        date: None,
        place: None,
        note: None,
        source: None,
        witnesses: Vec::new(),
    }
}

fn tells_death(event: &GwEvent) -> bool {
    matches!(
        vocabulary::event_type(&event.name).0,
        EventType::Death | EventType::Burial | EventType::Cremation
    )
}

fn is_godparent(relation: Option<&str>) -> bool {
    let relation = relation.map(str::trim).unwrap_or("");
    relation.eq_ignore_ascii_case("GODF") || relation.eq_ignore_ascii_case("GODM")
}

fn is_godparent_kind(kind: RelationParentType) -> bool {
    matches!(
        kind,
        RelationParentType::RptGodParentFather | RelationParentType::RptGodParentMother
    )
}

fn godparent_relation(kind: RelationParentType) -> &'static str {
    if kind == RelationParentType::RptGodParentMother {
        "GODM"
    } else {
        "GODF"
    }
}

fn is_father_kind(kind: RelationParentType) -> bool {
    matches!(
        kind,
        RelationParentType::RptAdoptionFather
            | RelationParentType::RptRecognitionFather
            | RelationParentType::RptCandidateParentFather
            | RelationParentType::RptGodParentFather
            | RelationParentType::RptFosterParentFather
    )
}
