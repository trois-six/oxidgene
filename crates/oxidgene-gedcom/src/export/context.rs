//! What an export knows of the whole tree while it builds one page of it:
//! the number each record it writes is written under, the shared note
//! records, the persons written as placeholders, and the documents its
//! pages reassemble into ([`ExportContext`]).
//!
//! An export reads the tree a page of rows at a time (`docs/architecture.md`
//! §6.2); a record of one page points at records of others. The context is
//! what makes the pointers resolve without the rows of the others: built
//! first, from the ids of the records written, it holds 20 bytes for each of
//! them ([`Numbering`]), the text of each shared note record once, and a few
//! bytes for each document and each placeholder.

use std::collections::{HashMap, HashSet};

use oxidgene_core::types::{Media, Note, TagRef};
use uuid::Uuid;

use super::{
    ExportChoices, ExportOptions, ExportRecords, ExportTarget, is_web_address,
    is_written_as_pointer, union_tags,
};

/// The number of each record of one type an export writes: its rank among
/// them, from 1, in the order they were given, which is the order they are
/// written in. 20 bytes a record: its id, and its place in the order of the
/// ids, which a lookup searches.
#[derive(Debug, Default)]
pub struct Numbering {
    ids: Vec<Uuid>,
    /// The positions in `ids`, in the order of the ids they hold.
    by_id: Vec<u32>,
}

impl Numbering {
    /// The records numbered in the order of `ids`.
    fn of(ids: Vec<Uuid>) -> Self {
        let count = u32::try_from(ids.len()).expect("fewer than four billion records");
        let mut by_id: Vec<u32> = (0..count).collect();
        by_id.sort_by_key(|&at| ids[at as usize]);
        Self { ids, by_id }
    }

    /// The number of record `id`, when the export writes it.
    #[must_use]
    pub fn number(&self, id: Uuid) -> Option<usize> {
        self.by_id
            .binary_search_by_key(&id, |&at| self.ids[at as usize])
            .ok()
            .map(|found| self.by_id[found] as usize + 1)
    }

    /// The id of the record numbered `number`.
    fn id(&self, number: usize) -> Option<Uuid> {
        self.ids.get(number.checked_sub(1)?).copied()
    }

    /// Every record numbered, in the order of their numbers.
    #[must_use]
    pub fn ids(&self) -> &[Uuid] {
        &self.ids
    }
}

/// A shared note record an export writes: the group of notes it stands for,
/// the text they say, and the tags of every one of them, once each.
#[derive(Debug)]
pub(super) struct SharedNote {
    pub(super) group: Uuid,
    pub(super) text: String,
    pub(super) tags: Vec<TagRef>,
}

/// A document the pages an export writes belong to: the token that groups
/// them on the way back in, and how many there are.
#[derive(Debug, Clone, Copy)]
pub(super) struct Document {
    pub(super) token: usize,
    pub(super) pages: i32,
}

/// What an export knows of the whole tree while it builds a page of it: see
/// the module's documentation. Built by an [`ExportContextBuilder`], or
/// whole from the records of a tree held in memory ([`ExportContext::of`]).
#[derive(Debug, Default)]
pub struct ExportContext {
    pub(super) persons: Numbering,
    pub(super) families: Numbering,
    pub(super) sources: Numbering,
    pub(super) repositories: Numbering,
    /// The pages: a document is no record (see `pages_of`).
    pub(super) media: Numbering,
    /// In the order they are numbered: by group, then by text.
    pub(super) shared_notes: Vec<SharedNote>,
    pub(super) withheld: HashSet<Uuid>,
    pub(super) documents: HashMap<Uuid, Document>,
    /// Whether the export writes any medium, a document included.
    pub(super) any_media: bool,
    /// The pages a GEDZIP keeps as OxidGene extension records: those it
    /// neither packs nor reaches at a web address, in their order.
    pub(super) kept_media: Vec<Uuid>,
}

impl ExportContext {
    /// The context of an export of `records`, held whole, written with
    /// `options`; and the warnings it gives (see
    /// [`ExportContextBuilder::finish`]).
    #[must_use]
    pub fn of(records: &ExportRecords<'_>, options: &ExportOptions<'_>) -> (Self, Vec<String>) {
        let mut builder = ExportContextBuilder::new(options.choices);
        builder.persons(records.persons.iter().map(|p| p.id));
        builder.families(records.families.iter().map(|f| f.id));
        builder.sources(records.sources.iter().map(|s| s.id));
        builder.repositories(records.repositories.iter().map(|r| r.id));
        builder.media(records.media, options.target);
        builder.notes(records.notes);
        builder.withheld(records.withheld_persons.iter().copied());
        builder.finish()
    }

    /// The persons the export writes.
    #[must_use]
    pub fn persons(&self) -> &Numbering {
        &self.persons
    }

    /// The families the export writes.
    #[must_use]
    pub fn families(&self) -> &Numbering {
        &self.families
    }

    /// The sources the export writes.
    #[must_use]
    pub fn sources(&self) -> &Numbering {
        &self.sources
    }

    /// The repositories the export writes.
    #[must_use]
    pub fn repositories(&self) -> &Numbering {
        &self.repositories
    }

    /// The pages the export writes as multimedia records.
    #[must_use]
    pub fn media(&self) -> &Numbering {
        &self.media
    }

    /// The groups of the shared note records, in their order (a group whose
    /// notes say different things has one record per text).
    pub fn shared_note_groups(&self) -> impl Iterator<Item = Uuid> + '_ {
        self.shared_notes.iter().map(|note| note.group)
    }

    /// How many shared note records the export writes.
    #[must_use]
    pub fn shared_note_count(&self) -> usize {
        self.shared_notes.len()
    }

    /// Whether a GEDZIP keeps media as OxidGene extension records, which
    /// only the whole dataset is rewritten for (see `keep_as_extensions`).
    #[must_use]
    pub fn keeps_media_as_extensions(&self) -> bool {
        !self.kept_media.is_empty()
    }

    /// The number of the shared note record of `group` saying `text`.
    pub(super) fn shared_note(&self, group: Uuid, text: &str) -> Option<usize> {
        self.shared_notes
            .binary_search_by(|note| (note.group, note.text.as_str()).cmp(&(group, text)))
            .ok()
            .map(|at| at + 1)
    }

    /// The xref of record `id`, when the export writes it: a shared note
    /// record's group stands for the first of its records in the order of
    /// their xrefs' text.
    pub(crate) fn xref_of(&self, id: Uuid) -> Option<String> {
        for (prefix, numbering) in self.numberings() {
            if let Some(number) = numbering.number(id) {
                return Some(format!("@{prefix}{number}@"));
            }
        }
        self.shared_notes
            .iter()
            .enumerate()
            .filter(|(_, note)| note.group == id)
            .map(|(at, _)| format!("@N{}@", at + 1))
            .min()
    }

    /// The id of the record the export writes as `xref`, a shared note
    /// record's group.
    pub(crate) fn id_of(&self, xref: &str) -> Option<Uuid> {
        let inner = xref.strip_prefix('@')?.strip_suffix('@')?;
        let digits = inner.find(|c: char| c.is_ascii_digit())?;
        let (prefix, number) = inner.split_at(digits);
        let number: usize = number.parse().ok()?;
        if format!("@{prefix}{number}@") != xref {
            return None;
        }
        if prefix == "N" {
            return self
                .shared_notes
                .get(number.checked_sub(1)?)
                .map(|note| note.group);
        }
        self.numberings()
            .into_iter()
            .find(|(p, _)| *p == prefix)
            .and_then(|(_, numbering)| numbering.id(number))
    }

    /// The xref of every record the export writes, mapped to the entity it
    /// was written for: a shared note record to its group, the submitter to
    /// the nil UUID.
    pub(super) fn exported_xrefs(&self) -> HashMap<String, Uuid> {
        let mut xrefs = HashMap::new();
        for (prefix, numbering) in self.numberings() {
            for (at, id) in numbering.ids.iter().enumerate() {
                xrefs.insert(format!("@{prefix}{}@", at + 1), *id);
            }
        }
        for (at, note) in self.shared_notes.iter().enumerate() {
            xrefs.insert(format!("@N{}@", at + 1), note.group);
        }
        xrefs.insert(super::SUBMITTER_XREF.to_owned(), Uuid::nil());
        xrefs
    }

    /// The xrefs of the media a GEDZIP keeps as extension records.
    pub(super) fn kept_media_xrefs(&self) -> HashSet<String> {
        self.kept_media
            .iter()
            .filter_map(|id| self.media.number(*id))
            .map(|number| format!("@M{number}@"))
            .collect()
    }

    fn numberings(&self) -> [(&'static str, &Numbering); 5] {
        [
            ("I", &self.persons),
            ("F", &self.families),
            ("S", &self.sources),
            ("R", &self.repositories),
            ("M", &self.media),
        ]
    }
}

/// Builds an [`ExportContext`] from the records an export writes, given a
/// page at a time in the order they are written: the persons, the families,
/// the sources, the repositories, the media and the notes, each in its own
/// order, and the placeholders. What `choices` leave out is ignored.
#[derive(Debug)]
pub struct ExportContextBuilder {
    choices: ExportChoices,
    persons: Vec<Uuid>,
    families: Vec<Uuid>,
    sources: Vec<Uuid>,
    repositories: Vec<Uuid>,
    pages: Vec<Uuid>,
    /// The tags of the notes each shared note record stands for, as given.
    shared: HashMap<(Uuid, String), Vec<TagRef>>,
    withheld: HashSet<Uuid>,
    documents: HashMap<Uuid, Document>,
    any_media: bool,
    kept_media: Vec<Uuid>,
    /// The documents with tags, in their order, and those with a first page.
    tagged_documents: Vec<Uuid>,
    first_pages: HashSet<Uuid>,
}

impl ExportContextBuilder {
    #[must_use]
    pub fn new(choices: ExportChoices) -> Self {
        Self {
            choices,
            persons: Vec::new(),
            families: Vec::new(),
            sources: Vec::new(),
            repositories: Vec::new(),
            pages: Vec::new(),
            shared: HashMap::new(),
            withheld: HashSet::new(),
            documents: HashMap::new(),
            any_media: false,
            kept_media: Vec::new(),
            tagged_documents: Vec::new(),
            first_pages: HashSet::new(),
        }
    }

    /// The next persons written.
    pub fn persons(&mut self, ids: impl IntoIterator<Item = Uuid>) {
        self.persons.extend(ids);
    }

    /// The next families written.
    pub fn families(&mut self, ids: impl IntoIterator<Item = Uuid>) {
        self.families.extend(ids);
    }

    /// The next sources written, unless the notes and sources are left out.
    pub fn sources(&mut self, ids: impl IntoIterator<Item = Uuid>) {
        if self.choices.include_notes_and_sources {
            self.sources.extend(ids);
        }
    }

    /// The next repositories written, unless the notes and sources are left
    /// out.
    pub fn repositories(&mut self, ids: impl IntoIterator<Item = Uuid>) {
        if self.choices.include_notes_and_sources {
            self.repositories.extend(ids);
        }
    }

    /// The next media written, documents and pages, unless the media are
    /// left out; `target` says which pages a GEDZIP packs.
    pub fn media(&mut self, media: &[Media], target: ExportTarget<'_>) {
        if !self.choices.include_media {
            return;
        }
        for medium in media {
            self.any_media = true;
            let Some(document) = medium.parent_media_id else {
                if !medium.tags.is_empty() {
                    self.tagged_documents.push(medium.id);
                }
                continue;
            };
            self.pages.push(medium.id);
            if medium.page_index == 0 {
                self.first_pages.insert(document);
            }
            // A token per document, stable within this file and meaningless
            // outside it: the pages of one document are grouped by it on the
            // way back in.
            let next = self.documents.len() + 1;
            self.documents
                .entry(document)
                .or_insert(Document {
                    token: next,
                    pages: 0,
                })
                .pages += 1;
            if let ExportTarget::Gedzip { media_paths } = target
                && !media_paths.contains_key(&medium.id)
                && !is_web_address(&medium.file_path)
            {
                self.kept_media.push(medium.id);
            }
        }
    }

    /// The next notes written, unless the notes and sources are left out:
    /// those written as pointers to a shared note record make it.
    pub fn notes(&mut self, notes: &[Note]) {
        if !self.choices.include_notes_and_sources {
            return;
        }
        for note in notes.iter().filter(|note| is_written_as_pointer(note)) {
            if let Some(group) = note.shared_group {
                self.shared
                    .entry((group, note.text.clone()))
                    .or_default()
                    .extend(note.tags.iter().cloned());
            }
        }
    }

    /// Persons written as placeholders for privacy.
    pub fn withheld(&mut self, ids: impl IntoIterator<Item = Uuid>) {
        self.withheld.extend(ids);
    }

    /// The context, and its warnings: the tags of a document no first page
    /// carries are not exported.
    #[must_use]
    pub fn finish(self) -> (ExportContext, Vec<String>) {
        let warnings = self
            .tagged_documents
            .iter()
            .filter(|document| !self.first_pages.contains(document))
            .map(|document| {
                format!(
                    "Media {document} tags are not exported: the document has no page to carry them"
                )
            })
            .collect();
        let mut shared: Vec<((Uuid, String), Vec<TagRef>)> = self.shared.into_iter().collect();
        shared.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
        let shared_notes = shared
            .into_iter()
            .map(|((group, text), tags)| SharedNote {
                group,
                text,
                tags: union_tags(tags.iter()),
            })
            .collect();
        let context = ExportContext {
            persons: Numbering::of(self.persons),
            families: Numbering::of(self.families),
            sources: Numbering::of(self.sources),
            repositories: Numbering::of(self.repositories),
            media: Numbering::of(self.pages),
            shared_notes,
            withheld: self.withheld,
            documents: self.documents,
            any_media: self.any_media,
            kept_media: self.kept_media,
        };
        (context, warnings)
    }
}
