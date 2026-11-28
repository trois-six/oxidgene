//! Kept GEDCOM, a batch of records at a time.
//!
//! Kept GEDCOM compares each record of the file with the same entity as the
//! export writes it (`crate::keeping`). Once the rows are written, the file
//! is read once more: each batch of its records is converted again into the
//! rows of those records alone, beside the rows of the records they point
//! at and the links other records give them — the families an individual's
//! `FAMC` and `FAMS` name, a family's witnesses — then exported and
//! compared, so that no step holds more than a batch. What the batch's rows
//! point at outside it is read from what the conversion kept of the
//! records ([`Beyond`]): the sources, repositories, media and places, which
//! are few beside the persons, and the witnesses of the families.

use oxidgene_core::types::{GedcomKept, KeptEntityKind};

use crate::ImportedSubmitter;

use super::*;

/// What a batch's export reads of the records outside it.
#[derive(Default)]
pub(super) struct Beyond {
    pub(super) version: GedcomVersion,
    pub(super) submitter_xref: Option<String>,
    pub(super) submitter: ImportedSubmitter,
    sources: HashMap<Uuid, Source>,
    repositories: HashMap<Uuid, Repository>,
    media: HashMap<Uuid, Media>,
    /// The shared note records a note points at, which an export writes.
    referenced_notes: HashSet<Uuid>,
    /// The `ASSO` to each family, as the persons' reading held them.
    pub(super) family_witnesses: HashMap<Uuid, Vec<FamilyWitness>>,
    /// The witnesses each family's events took from them, with the type of
    /// the event: what an individual's export writes of them.
    witnessed: HashMap<Uuid, Vec<(Uuid, Option<String>, EventType)>>,
}

impl Beyond {
    pub(super) fn new(
        version: GedcomVersion,
        submitter_xref: Option<String>,
        submitter: ImportedSubmitter,
    ) -> Self {
        Self {
            version,
            submitter_xref,
            submitter,
            ..Self::default()
        }
    }

    /// Remember what `batch`, about to be written, holds that another
    /// batch's export may name.
    pub(super) fn wrote(&mut self, batch: &ImportResult) {
        self.sources
            .extend(batch.sources.iter().map(|s| (s.id, s.clone())));
        self.repositories
            .extend(batch.repositories.iter().map(|r| (r.id, r.clone())));
        self.media
            .extend(batch.media.iter().map(|m| (m.id, m.clone())));
        self.referenced_notes
            .extend(batch.notes.iter().filter_map(|n| n.shared_group));
    }

    /// Remember the witnesses `batch` gave its families' events from its
    /// `first` witness on.
    pub(super) fn read_family_witnesses(&mut self, batch: &ImportResult, first: usize) {
        for witness in batch.event_witnesses.iter().skip(first) {
            let Some(event) = batch.events.iter().find(|e| e.id == witness.event_id) else {
                continue;
            };
            let Some(family_id) = event.family_id else {
                continue;
            };
            self.witnessed.entry(family_id).or_default().push((
                witness.person_id,
                witness.relation.clone(),
                event.event_type,
            ));
        }
    }
}

impl Importer {
    /// Compute what the import keeps of the records of `source`, a batch of
    /// records at a time, handing each batch's rows to `sink`; the warnings
    /// to add to the import's.
    ///
    /// # Errors
    ///
    /// [`StreamError::Read`] when the text cannot be read again,
    /// [`StreamError::Stopped`] when the sink stops.
    pub fn keep(
        &mut self,
        source: &mut dyn GedcomSource,
        sink: &mut dyn FnMut(Vec<GedcomKept>) -> Result<(), Stopped>,
    ) -> Result<Vec<String>, StreamError> {
        self.keep_chunked(source, CHUNK_RECORDS, sink)
    }

    pub(super) fn keep_chunked(
        &mut self,
        source: &mut dyn GedcomSource,
        chunk: usize,
        sink: &mut dyn FnMut(Vec<GedcomKept>) -> Result<(), Stopped>,
    ) -> Result<Vec<String>, StreamError> {
        let submitter = self.beyond.submitter.clone();
        let options = match crate::keeping::comparison_options(self.beyond.version, &submitter) {
            Ok(options) => options,
            Err(error) => return Ok(vec![format!("Kept GEDCOM was not computed: {error}")]),
        };
        let mut warnings = Vec::new();
        let mut records: Vec<StreamedRecord> = Vec::new();
        let mut keep_records = |importer: &mut Self, records: Vec<StreamedRecord>| match importer
            .keep_records(records, &options)
        {
            Ok(rows) => sink(rows).map_err(StreamError::from),
            Err(error) => {
                warnings.push(format!("Kept GEDCOM was not computed: {error}"));
                Ok(())
            }
        };
        each_record(source, &mut |record| {
            if matches!(record.record(), RecordRef::Header(_))
                || self.skipped.contains(&record.line())
            {
                return Ok(());
            }
            records.push(record);
            if records.len() >= chunk {
                keep_records(self, std::mem::take(&mut records))?;
            }
            Ok(())
        })?;
        if !records.is_empty() {
            keep_records(self, records)?;
        }
        Ok(warnings)
    }

    /// What is kept of `records`.
    fn keep_records(
        &mut self,
        records: Vec<StreamedRecord>,
        options: &crate::export::ExportOptions<'_>,
    ) -> Result<Vec<GedcomKept>, String> {
        let version = self.beyond.version;
        let data = self.dataset(records);
        let original = data.to_structures_for(version);
        let mut rows = self.converted_again(&data);
        self.add_what_they_name(&data, &mut rows);
        let ids = |xref: &str| self.entity_of(xref);
        crate::keeping::keep(
            &original,
            &rows.records(),
            options,
            version,
            &ids,
            self.ctx.tree_id,
        )
    }

    /// The entity an original xref stands for: an imported record, the
    /// submitter the header names, or another record, which only kept
    /// GEDCOM holds.
    fn entity_of(&self, xref: &str) -> Option<(KeptEntityKind, Uuid)> {
        if self.beyond.submitter_xref.as_deref() == Some(xref) {
            return Some((KeptEntityKind::Submitter, self.ctx.tree_id));
        }
        let ctx = &self.ctx;
        [
            (ctx.indi_map.get(xref), KeptEntityKind::Person),
            (ctx.fam_map.get(xref), KeptEntityKind::Family),
            (ctx.source_map.get(xref), KeptEntityKind::Source),
            (
                self.repositories.by_xref.get(xref),
                KeptEntityKind::Repository,
            ),
            (ctx.page_map.get(xref), KeptEntityKind::Media),
            (ctx.note_map.get(xref), KeptEntityKind::Note),
            (self.others.get(xref), KeptEntityKind::Record),
        ]
        .into_iter()
        .find_map(|(id, kind)| Some((kind, *id?)))
    }

    /// The rows of the records of `data` alone, converted as their batch
    /// was, against the identifiers and the vocabulary the import gave.
    fn converted_again(&mut self, data: &Dataset) -> ImportResult {
        let mut rows = ImportResult {
            tree_id: self.ctx.tree_id,
            tags: self.batch.tags.clone(),
            tag_by_folded: self.batch.tag_by_folded.clone(),
            ..ImportResult::default()
        };
        import_repositories(data, &self.ctx, &self.repositories, &mut rows);
        import_sources(data, &self.ctx, &mut self.repositories, &mut rows);
        import_multimedia(data, &self.ctx, &mut self.places, &mut rows);
        import_oxidgene_media_extensions(data, &self.ctx, &mut rows);

        let st = data.store();
        let tree_id = self.ctx.tree_id;
        let now = self.ctx.now;
        let text_sources = &mut self.text_sources;
        let mut text_source = |text: &str, result: &mut ImportResult| {
            text_source_id(text_sources, tree_id, now, text, result)
        };
        let mut lookups = Lookups {
            place: &mut self.places,
            text_source: &mut text_source,
        };
        for indi in data.individuals() {
            let before = rows.persons.len();
            import_individual(indi, &self.ctx, &mut lookups, &mut rows);
            if rows.persons.len() > before {
                let tags = read_tags(indi.extra(), &mut rows);
                if let Some(person) = rows.persons.last_mut() {
                    person.tags = tags;
                }
            }
        }
        let mut witnesses = WitnessLog::new(&rows);
        for indi in data.individuals() {
            let Some(owner_xref) = indi.xref().map(|id| st.xref(id)) else {
                continue;
            };
            let Some(&owner_person_id) = self.ctx.indi_map.get(owner_xref) else {
                continue;
            };
            for (target, relation) in associations_of(st, indi.associations(), indi.extra()) {
                if let Some(&role_holder_id) = self.ctx.indi_map.get(target) {
                    witness_individual_event(
                        owner_xref,
                        owner_person_id,
                        role_holder_id,
                        Associated { target, relation },
                        &mut witnesses,
                        &mut rows,
                    );
                }
            }
        }
        let mut families = Vec::new();
        for fam in data.families() {
            let before = rows.families.len();
            import_family(fam, &self.ctx, &mut lookups, &mut rows);
            if rows.families.len() > before {
                let lines = tag_lines(fam.extra(), &mut rows.warnings);
                let tags = tags_of_lines(lines, &mut rows);
                if let Some(family) = rows.families.last_mut() {
                    family.tags = tags;
                    families.push(family.id);
                }
            }
        }
        let mut witnesses = WitnessLog::new(&rows);
        for family_id in families {
            for held in self
                .beyond
                .family_witnesses
                .get(&family_id)
                .cloned()
                .unwrap_or_default()
            {
                witness_family_event(
                    &held.owner_xref,
                    held.owner_person_id,
                    family_id,
                    Associated {
                        target: &held.target,
                        relation: held.relation,
                    },
                    &mut witnesses,
                    &mut rows,
                );
            }
        }
        for note in &mut rows.notes {
            if let Some(tags) = note
                .shared_group
                .and_then(|group| self.shared_note_tags.get(&group))
            {
                note.tags = tags.clone();
            }
        }
        one_link_per_document(&mut rows, &self.grouped_documents);
        rows.enforce_invariants_counting(&mut crate::invariants::Changes::default(), &|_| true);
        rows
    }

    /// Add to `rows`, the records of `data` converted again, the rows of
    /// what they point at and the links other records give them, as the
    /// import wrote them.
    fn add_what_they_name(&self, data: &Dataset, rows: &mut ImportResult) {
        self.add_family_links(data, rows);
        self.add_witnessed_events(rows);
        self.add_persons_and_families(rows);
        self.add_documentation(rows);
        self.add_shared_notes(data, rows);
    }

    /// An individual's own `FAMC` and `FAMS`, as the families' reading
    /// linked them.
    fn add_family_links(&self, data: &Dataset, rows: &mut ImportResult) {
        let st = data.store();
        for indi in data.individuals() {
            let Some(&person_id) = indi.xref().and_then(|x| self.ctx.indi_map.get(st.xref(x)))
            else {
                continue;
            };
            let sex = rows
                .persons
                .iter()
                .find(|p| p.id == person_id)
                .map_or(Sex::Unknown, |p| p.sex);
            for link in indi.child_of() {
                let Some(&family_id) = link.family().and_then(|f| self.ctx.fam_map.get(st.xref(f)))
                else {
                    continue;
                };
                let pedigree = link.pedigree().map(|p| convert_pedigree(st, &p.value()));
                match rows
                    .family_children
                    .iter_mut()
                    .find(|c| c.family_id == family_id && c.person_id == person_id)
                {
                    Some(row) => {
                        if let Some(child_type) = pedigree {
                            row.child_type = child_type;
                        }
                    }
                    None => rows.family_children.push(FamilyChild {
                        id: Uuid::now_v7(),
                        family_id,
                        person_id,
                        child_type: pedigree.unwrap_or(ChildType::Biological),
                        sort_order: 0,
                    }),
                }
            }
            for link in indi.spouse_of() {
                let Some(&family_id) = link.family().and_then(|f| self.ctx.fam_map.get(st.xref(f)))
                else {
                    continue;
                };
                if rows
                    .family_spouses
                    .iter()
                    .any(|s| s.family_id == family_id && s.person_id == person_id)
                {
                    continue;
                }
                rows.family_spouses.push(FamilySpouse {
                    id: Uuid::now_v7(),
                    family_id,
                    person_id,
                    role: match sex {
                        Sex::Male => SpouseRole::Husband,
                        Sex::Female => SpouseRole::Wife,
                        _ => SpouseRole::Partner,
                    },
                    sort_order: 0,
                });
            }
        }
    }

    /// The events of the families outside the batch that its individuals
    /// witnessed, as the families' reading recorded them.
    fn add_witnessed_events(&self, rows: &mut ImportResult) {
        let persons: HashSet<Uuid> = rows.persons.iter().map(|p| p.id).collect();
        let families: HashSet<Uuid> = rows.families.iter().map(|f| f.id).collect();
        for (&family_id, witnesses) in &self.beyond.witnessed {
            if families.contains(&family_id) {
                continue;
            }
            for (person_id, relation, event_type) in witnesses {
                if !persons.contains(person_id) {
                    continue;
                }
                let event_id = Uuid::now_v7();
                rows.events.push(Event {
                    family_id: Some(family_id),
                    ..stub_event(event_id, self.ctx.tree_id, *event_type)
                });
                rows.event_witnesses.push(EventWitness {
                    id: Uuid::now_v7(),
                    event_id,
                    person_id: *person_id,
                    relation: relation.clone(),
                    sort_order: 0,
                });
            }
        }
    }

    /// The persons and families the rows name.
    fn add_persons_and_families(&self, rows: &mut ImportResult) {
        let mut persons: HashSet<Uuid> = rows.persons.iter().map(|p| p.id).collect();
        let mut families: HashSet<Uuid> = rows.families.iter().map(|f| f.id).collect();
        let named_persons: Vec<Uuid> = rows
            .family_children
            .iter()
            .map(|c| c.person_id)
            .chain(rows.family_spouses.iter().map(|s| s.person_id))
            .chain(rows.event_witnesses.iter().map(|w| w.person_id))
            .chain(rows.vignettes.iter().filter_map(|v| v.person_id))
            .collect();
        for person_id in named_persons {
            if persons.insert(person_id) {
                rows.persons.push(stub_person(person_id, self.ctx.tree_id));
            }
        }
        let named_families: Vec<Uuid> = rows
            .family_children
            .iter()
            .map(|c| c.family_id)
            .chain(rows.family_spouses.iter().map(|s| s.family_id))
            .chain(
                rows.events
                    .iter()
                    .filter_map(|e| e.family_id.or(e.related_family_id)),
            )
            .collect();
        for family_id in named_families {
            if families.insert(family_id) {
                rows.families.push(Family {
                    tags: Vec::new(),
                    id: family_id,
                    tree_id: self.ctx.tree_id,
                    privacy: Privacy::default(),
                    created_at: self.ctx.now,
                    updated_at: self.ctx.now,
                });
            }
        }
    }

    /// The sources, repositories, media and places the rows point at.
    fn add_documentation(&self, rows: &mut ImportResult) {
        let known: HashSet<Uuid> = rows.sources.iter().map(|s| s.id).collect();
        let cited: HashSet<Uuid> = rows.citations.iter().map(|c| c.source_id).collect();
        rows.sources.extend(
            cited
                .difference(&known)
                .filter_map(|id| self.beyond.sources.get(id).cloned()),
        );
        let known: HashSet<Uuid> = rows.repositories.iter().map(|r| r.id).collect();
        let held: HashSet<Uuid> = rows
            .source_repositories
            .iter()
            .map(|l| l.repository_id)
            .collect();
        rows.repositories.extend(
            held.difference(&known)
                .filter_map(|id| self.beyond.repositories.get(id).cloned()),
        );
        self.add_media(rows);
        let known: HashSet<Uuid> = rows.places.iter().map(|p| p.id).collect();
        let named: HashSet<Uuid> = rows
            .events
            .iter()
            .filter_map(|e| e.place_id)
            .chain(rows.media.iter().filter_map(|m| m.place_id))
            .collect();
        rows.places.extend(
            named
                .difference(&known)
                .filter_map(|id| self.places.written(*id).cloned()),
        );
    }

    /// The shared note records of the batch: an export writes one when a
    /// note points at it.
    fn add_shared_notes(&self, data: &Dataset, rows: &mut ImportResult) {
        let st = data.store();
        for note in data.notes() {
            let Some(&group) = note.xref().and_then(|x| self.ctx.note_map.get(st.xref(x))) else {
                continue;
            };
            if !self.beyond.referenced_notes.contains(&group)
                || rows.notes.iter().any(|n| n.shared_group == Some(group))
            {
                continue;
            }
            let holder = Uuid::now_v7();
            rows.persons.push(stub_person(holder, self.ctx.tree_id));
            let mut row = NoteOwner::Person(holder).note(
                self.ctx.tree_id,
                self.ctx.now,
                note.text().to_str().into_owned(),
            );
            row.shared_group = Some(group);
            if let Some(tags) = self.shared_note_tags.get(&group) {
                row.tags = tags.clone();
            }
            rows.notes.push(row);
        }
    }

    /// Add to `rows` the media they name that other records gave: each
    /// document with all its pages.
    fn add_media(&self, rows: &mut ImportResult) {
        let mut known: HashSet<Uuid> = rows.media.iter().map(|m| m.id).collect();
        let named: Vec<Uuid> = rows
            .media_links
            .iter()
            .map(|l| l.media_id)
            .chain(rows.vignettes.iter().map(|v| v.media_id))
            .chain(rows.persons.iter().filter_map(|p| p.portrait_media_id))
            .chain(rows.media.iter().filter_map(|m| m.parent_media_id))
            .collect();
        let documents: HashSet<Uuid> = named
            .into_iter()
            .filter_map(|id| {
                let medium = self.beyond.media.get(&id)?;
                Some(medium.parent_media_id.unwrap_or(medium.id))
            })
            .collect();
        if documents.is_empty() {
            return;
        }
        for medium in self.beyond.media.values() {
            let document = medium.parent_media_id.unwrap_or(medium.id);
            if documents.contains(&document) && known.insert(medium.id) {
                rows.media.push(medium.clone());
            }
        }
    }
}

/// A person a batch's rows name, as an export points at it.
fn stub_person(id: Uuid, tree_id: Uuid) -> Person {
    let now = Utc::now();
    Person {
        placeholder: None,
        tags: Vec::new(),
        id,
        tree_id,
        sex: Sex::Unknown,
        privacy: Privacy::default(),
        portrait_media_id: None,
        portrait_vignette_id: None,
        created_at: now,
        updated_at: now,
    }
}

/// An event of type `event_type`, holding nothing.
fn stub_event(id: Uuid, tree_id: Uuid, event_type: EventType) -> Event {
    let now = Utc::now();
    Event {
        id,
        tree_id,
        event_type,
        date_value: None,
        date_sort: None,
        date_qualifier: Default::default(),
        date_value2: None,
        calendar: Default::default(),
        cause: None,
        age: None,
        agency: None,
        classification: None,
        spouse_ages: Vec::new(),
        place_id: None,
        person_id: None,
        family_id: None,
        related_family_id: None,
        description: None,
        tags: Vec::new(),
        created_at: now,
        updated_at: now,
    }
}
