//! Kept GEDCOM, both ways: what an import keeps beside the records it reads
//! ([`keep`]), and what an export puts back beneath the records it writes
//! ([`put_back`]). The comparison and the merge are [`crate::kept`]'s; this
//! module decides what the identifiers mean on each side. See `docs/api.md`,
//! "Kept GEDCOM".

use std::collections::{HashMap, HashSet};

use chrono::Utc;
use oxidged::GedcomVersion;
use oxidged::model::Dataset;
use oxidged::tree::{Structure, Xref};
use oxidgene_core::types::{GedcomKept, KeptEntityKind};
use uuid::Uuid;

#[cfg(test)]
use crate::ImportResult;
use crate::ImportedSubmitter;
use crate::export::{
    self, ExportChoices, ExportContext, ExportOptions, ExportTarget, SubmitterSettings,
};
use crate::kept::{self, KeptNode};

/// The entity an original xref names: its kind and id.
#[cfg(test)]
type Ids = HashMap<String, (KeptEntityKind, Uuid)>;

/// The entity an original xref names, if any: its kind and id.
pub(crate) type Resolve<'a> = dyn Fn(&str) -> Option<(KeptEntityKind, Uuid)> + 'a;

/// The export a file of `version` is compared with, from the submitter it
/// names: its own version, every record written, as a `.ged`.
pub(crate) fn comparison_options(
    version: GedcomVersion,
    submitter: &ImportedSubmitter,
) -> Result<ExportOptions<'_>, String> {
    let destination_id = if version.is_v7() {
        "generic-70"
    } else {
        export::DEFAULT_DESTINATION
    };
    let destination = export::destination(destination_id)
        .ok_or_else(|| "no export profile for the version".to_owned())?;
    Ok(ExportOptions {
        choices: ExportChoices {
            destination,
            include_notes_and_sources: true,
            include_media: true,
        },
        target: ExportTarget::Gedcom,
        self_person_id: None,
        submitter: SubmitterSettings {
            name: submitter.name.as_deref(),
            email: submitter.email.as_deref(),
            address: submitter.address.as_deref(),
        },
    })
}

/// What is kept of `original`, records of a file of `version`, against
/// `rows` exported with `options`: the rows of those records, and what they
/// point at. `ids` names the entity each original xref stands for.
///
/// # Errors
///
/// The export's error, as text.
pub(crate) fn keep(
    original: &[Structure],
    rows: &export::ExportRecords<'_>,
    options: &ExportOptions<'_>,
    version: GedcomVersion,
    ids: &Resolve<'_>,
    tree_id: Uuid,
) -> Result<Vec<GedcomKept>, String> {
    let exported = export::export_gedcom(rows, options).map_err(|error| error.to_string())?;
    let exported_structures = Dataset::parse(exported.gedcom).to_structures_for(version);
    let exported_ids: HashMap<String, Uuid> = exported
        .xrefs
        .into_iter()
        .map(|(xref, id)| {
            let id = if id.is_nil() { tree_id } else { id };
            (xref, id)
        })
        .collect();
    Ok(compare(
        original,
        &exported_structures,
        ids,
        &exported_ids,
        tree_id,
    ))
}

/// Computes what the import keeps, into `result.kept`, from the whole file
/// and the whole result: what the streamed import computes a batch of
/// records at a time, which its tests compare with this.
///
/// `data` is the dataset the import read, after its restoration of kept media,
/// and `result` the finished import. The file is exported again for its own
/// version, and each of its records compared with the export's. A failure of
/// the export is a warning: the import keeps nothing then.
#[cfg(test)]
pub(crate) fn compute(data: &Dataset, result: &mut ImportResult) {
    let version = data.version();
    let submitter = result.submitter.clone().unwrap_or_default();
    let original = data.to_structures_for(version);
    let tree_id = result.tree_id;
    let ids = original_ids(&original, result, tree_id);
    let kept = comparison_options(version, &submitter).and_then(|options| {
        keep(
            &original,
            &result.records(),
            &options,
            version,
            &|xref| ids.get(xref).copied(),
            tree_id,
        )
    });
    match kept {
        Ok(rows) => result.kept = rows,
        Err(error) => result
            .warnings
            .push(format!("Kept GEDCOM was not computed: {error}")),
    }
}

/// The entities of the original file: the imported entities by their xref,
/// the submitter `HEAD.SUBM` names, and a fresh id for every other record, as
/// pointers to those records must resolve.
#[cfg(test)]
fn original_ids(original: &[Structure], result: &ImportResult, tree_id: Uuid) -> Ids {
    let mut ids: Ids = HashMap::new();
    let maps = [
        (&result.person_by_xref, KeptEntityKind::Person),
        (&result.family_by_xref, KeptEntityKind::Family),
        (&result.source_by_xref, KeptEntityKind::Source),
        (&result.repository_by_xref, KeptEntityKind::Repository),
        (&result.media_by_xref, KeptEntityKind::Media),
        (&result.note_by_xref, KeptEntityKind::Note),
    ];
    for (map, kind) in maps {
        for (xref, id) in map {
            ids.insert(xref.clone(), (kind, *id));
        }
    }
    if let Some(xref) = header_submitter(original) {
        ids.insert(xref, (KeptEntityKind::Submitter, tree_id));
    }
    for record in original.iter().filter(|r| is_compared(r)) {
        if let Some(xref) = record.xref.as_ref() {
            ids.entry(xref.as_str().to_owned())
                .or_insert((KeptEntityKind::Record, Uuid::now_v7()));
        }
    }
    ids
}

/// The xref of the submitter the header points at.
#[cfg(test)]
fn header_submitter(original: &[Structure]) -> Option<String> {
    let header = original.iter().find(|s| s.tag.as_str() == "HEAD")?;
    let submitter = header
        .substructures
        .iter()
        .find(|s| s.tag.as_str() == "SUBM")?;
    submitter.pointer().map(|x| x.as_str().to_owned())
}

/// Whether a structure is a record the comparison covers: any record other
/// than the header and the trailer, with an xref or without one.
pub(crate) fn is_compared(record: &Structure) -> bool {
    // An OxidGene place record is read whole on import, its tags included, so
    // it is never kept beside the export that writes it again.
    !matches!(
        record.tag.as_str(),
        "HEAD" | "TRLR" | crate::export::PLACE_TAG
    )
}

/// The kept rows of each original record against its exported counterpart.
fn compare(
    original: &[Structure],
    exported: &[Structure],
    ids: &Resolve<'_>,
    exported_ids: &HashMap<String, Uuid>,
    tree_id: Uuid,
) -> Vec<GedcomKept> {
    let resolve_original = |xref: &str| ids(xref).map(|(_, id)| id);
    let resolve_exported = |xref: &str| exported_ids.get(xref).copied();
    let mut exported_by_id: HashMap<Uuid, &Structure> = HashMap::new();
    for record in exported {
        let Some(id) = record
            .xref
            .as_ref()
            .and_then(|x| resolve_exported(x.as_str()))
        else {
            continue;
        };
        exported_by_id.entry(id).or_insert(record);
    }
    let witnessed = witnesses_by_family(exported, &resolve_exported);
    let mut rows = Vec::new();
    for record in original.iter().filter(|r| is_compared(r)) {
        // A record without an xref has no entity and no pointer names it: it
        // is kept whole under a fresh id, and written without an xref.
        let (kind, id) = match record.xref.as_ref().and_then(|x| ids(x.as_str())) {
            Some(entity) => entity,
            None => (KeptEntityKind::Record, Uuid::now_v7()),
        };
        let partner = match kind {
            KeptEntityKind::Record => None,
            _ => exported_by_id.get(&id),
        };
        let (kind, nodes) = match partner {
            Some(partner) => (
                kind,
                kept::diff_witnessed(
                    record,
                    partner,
                    &resolve_original,
                    &resolve_exported,
                    record.tag.as_str(),
                    witnessed.get(&id).unwrap_or(&HashSet::new()),
                ),
            ),
            // A record the export writes nothing for (a shared note nobody
            // points at, a record OxidGene has no entity for) is kept whole.
            // Its row keeps the record's entity id, so pointers to it resolve,
            // and its own tag, which is what the choices of an export act on.
            None => (
                KeptEntityKind::Record,
                kept::keep_whole(record, &resolve_original)
                    .map(|mut node| {
                        node.xref = record.xref.is_some();
                        node
                    })
                    .into_iter()
                    .collect(),
            ),
        };
        // The submitter's row is kept even empty: a pointer to the tree's
        // submitter, kept anywhere in the file, finds the submitter through it.
        if nodes.is_empty() && kind != KeptEntityKind::Submitter {
            continue;
        }
        rows.push(GedcomKept {
            id: Uuid::now_v7(),
            tree_id,
            entity_kind: kind,
            entity_id: id,
            nodes: kept::to_json(&nodes),
            created_at: Utc::now(),
        });
    }
    rows
}

/// The witnesses each family holds in the export, by the family's entity id:
/// the individuals whose record carries an `ASSO` or `_ASSO` to the family.
/// GEDCOM 5.5.1 writes a family event's witness beneath the witness's own
/// record, not beneath the family, so the family's record alone does not show
/// them.
fn witnesses_by_family(
    exported: &[Structure],
    resolve_exported: &dyn Fn(&str) -> Option<Uuid>,
) -> HashMap<Uuid, HashSet<Uuid>> {
    let mut witnesses: HashMap<Uuid, HashSet<Uuid>> = HashMap::new();
    for record in exported.iter().filter(|r| r.tag.as_str() == "INDI") {
        let Some(person) = record
            .xref
            .as_ref()
            .and_then(|x| resolve_exported(x.as_str()))
        else {
            continue;
        };
        for child in &record.substructures {
            if !matches!(child.tag.as_str(), "ASSO" | "_ASSO") {
                continue;
            }
            if let Some(family) = child.pointer().and_then(|p| resolve_exported(p.as_str())) {
                witnesses.entry(family).or_default().insert(person);
            }
        }
    }
    witnesses
}

/// A kept row an export writes, its nodes parsed.
struct Chosen {
    kind: KeptEntityKind,
    id: Uuid,
    nodes: Vec<KeptNode>,
}

/// The kept rows of an export, looked at once, in their order, before its
/// records are written ([`KeptGedcom::scan`]): whether there are any, the
/// tree's submitter, the records kept whole, and how many kept structures
/// name a record the export does not write.
///
/// The rows of the records an export writes are put back beneath them a
/// page at a time; the records kept whole are written
/// after the records of their type.
#[derive(Debug, Default)]
pub struct KeptGedcom {
    any: bool,
    /// The entity of the first submitter row: what the export's submitter
    /// stands for.
    submitter: Option<Uuid>,
    /// The rows of the records kept whole that the export writes, in their
    /// order.
    records: Vec<GedcomKept>,
    /// The kept structures whose record the export does not write.
    left_out: usize,
}

impl KeptGedcom {
    /// Look at `rows`, the next of the tree's kept rows, in their order,
    /// for an export with `choices` of the records `ctx` numbers. A row that
    /// cannot be read is a warning.
    pub fn scan(
        &mut self,
        rows: &[GedcomKept],
        ctx: &ExportContext,
        choices: ExportChoices,
        warnings: &mut Vec<String>,
    ) {
        for row in rows {
            self.any = true;
            if row.entity_kind == KeptEntityKind::Submitter && self.submitter.is_none() {
                self.submitter = Some(row.entity_id);
            }
            for chosen in choose(std::slice::from_ref(row), choices, warnings) {
                if chosen.kind == KeptEntityKind::Record {
                    self.records.push(row.clone());
                } else if !self.writes(&chosen, ctx) {
                    self.left_out += chosen.nodes.len();
                }
            }
        }
    }

    /// Whether the export writes the record `row` is kept beneath.
    fn writes(&self, row: &Chosen, ctx: &ExportContext) -> bool {
        Some(row.id) == self.submitter || ctx.xref_of(row.id).is_some()
    }

    /// Whether the tree keeps nothing: the export writes its records as it
    /// builds them.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.any
    }

    /// The entity the tree's submitter rows are kept for.
    #[must_use]
    pub fn submitter(&self) -> Option<Uuid> {
        self.submitter
    }

    /// The kept structures whose record the export does not write.
    pub(crate) fn left_out(&self) -> usize {
        self.left_out
    }

    /// The xrefs kept structures are written with, for an export with
    /// `choices` of the records `ctx` numbers.
    pub(crate) fn xrefs<'c>(
        &self,
        ctx: &'c ExportContext,
        choices: ExportChoices,
    ) -> KeptXrefs<'c> {
        let mut kept_ids = Vec::new();
        let mut kept_numbers = HashMap::new();
        for row in &self.records {
            for chosen in choose(std::slice::from_ref(row), choices, &mut Vec::new()) {
                if chosen.nodes.first().is_some_and(|node| node.xref) {
                    kept_ids.push(chosen.id);
                    kept_numbers.entry(chosen.id).or_insert(kept_ids.len());
                }
            }
        }
        KeptXrefs {
            ctx,
            submitter: self.submitter.unwrap_or_else(Uuid::nil),
            kept_ids,
            kept_numbers,
        }
    }
}

/// The xref of each entity an export writes, both ways: the record's own,
/// the submitter's, and `@K…@` for the records kept whole. Notes are the one
/// kind an entity may have several xrefs for (one shared record per text);
/// the first in the order of their text stands for the group.
pub(crate) struct KeptXrefs<'c> {
    ctx: &'c ExportContext,
    submitter: Uuid,
    /// The records kept whole with an xref, in order: `@K1@` first.
    kept_ids: Vec<Uuid>,
    kept_numbers: HashMap<Uuid, usize>,
}

impl KeptXrefs<'_> {
    fn xref_of(&self, id: Uuid) -> Option<String> {
        self.ctx
            .xref_of(id)
            .or_else(|| (id == self.submitter).then(|| export::SUBMITTER_XREF.to_owned()))
            .or_else(|| self.kept_numbers.get(&id).map(|n| format!("@K{n}@")))
    }

    fn resolve(&self, xref: &str) -> Option<Uuid> {
        if xref == export::SUBMITTER_XREF {
            return Some(self.submitter);
        }
        let kept = xref
            .strip_prefix("@K")
            .and_then(|rest| rest.strip_suffix('@'))
            .and_then(|number| number.parse::<usize>().ok())
            .filter(|number| format!("@K{number}@") == xref);
        match kept {
            Some(number) => self.kept_ids.get(number.checked_sub(1)?).copied(),
            None => self.ctx.id_of(xref),
        }
    }
}

/// The records kept whole that an export with `choices` writes, as
/// structures, and how many kept nodes were left out: a record whose xref
/// or whose content points at an entity the export does not write.
pub(crate) fn kept_records(
    kept: &KeptGedcom,
    choices: ExportChoices,
    xrefs: &KeptXrefs<'_>,
) -> (Vec<Structure>, usize) {
    let xref_of = |id: Uuid| xrefs.xref_of(id);
    let mut records = Vec::new();
    let mut left_out = 0;
    for row in &kept.records {
        for chosen in choose(std::slice::from_ref(row), choices, &mut Vec::new()) {
            let Some(node) = chosen.nodes.first() else {
                continue;
            };
            // A record the file gave no xref is written without one.
            let xref = if node.xref {
                match xref_of(chosen.id) {
                    Some(xref) => Some(xref),
                    None => {
                        left_out += 1;
                        continue;
                    }
                }
            } else {
                None
            };
            match kept::to_structure(node, &xref_of) {
                Some(mut record) => {
                    record.xref = xref.map(Xref::from);
                    records.push(record);
                }
                None => left_out += 1,
            }
        }
    }
    (records, left_out)
}

/// `data`, records of an export, with the kept `rows` of its records put back
/// beneath them and `records` kept whole added at the end, read again from
/// its text so that the writer sees the records as they are written; and how
/// many kept nodes were left out. The rows of the records kept whole, and
/// those of records the export does not write, are the scan's
/// ([`KeptGedcom`]).
pub(crate) fn read_again(
    data: &Dataset,
    rows: &[GedcomKept],
    choices: ExportChoices,
    xrefs: &KeptXrefs<'_>,
    records: Vec<Structure>,
) -> (Dataset, usize) {
    let mut structures = data.to_structures();
    let left_out = put_back(&mut structures, rows, choices, xrefs);
    for record in records {
        insert_before_trailer(&mut structures, record);
    }
    let text: String = structures
        .iter()
        .map(|structure| structure.to_gedcom(0, GedcomVersion::V5_5_1))
        .collect();
    (Dataset::parse(text), left_out)
}

/// Puts the kept `rows` of the records an export writes back beneath
/// `structures`, its records, and returns how many kept nodes were left
/// out: a pointer to an entity the export does not write.
fn put_back(
    structures: &mut [Structure],
    rows: &[GedcomKept],
    choices: ExportChoices,
    xrefs: &KeptXrefs<'_>,
) -> usize {
    let xref_of = |id: Uuid| xrefs.xref_of(id);
    let resolve = |xref: &str| xrefs.resolve(xref);
    let index: HashMap<String, usize> = structures
        .iter()
        .enumerate()
        .filter_map(|(at, s)| Some((s.xref.as_ref()?.as_str().to_owned(), at)))
        .collect();
    let mut left_out = 0;
    for row in choose(rows, choices, &mut Vec::new()) {
        if row.kind == KeptEntityKind::Record {
            continue;
        }
        // A row of a record the export does not write is the scan's.
        let Some(xref) = xref_of(row.id) else {
            continue;
        };
        match index.get(&xref) {
            Some(&at) => {
                left_out += kept::merge(&mut structures[at], &row.nodes, &xref_of, &resolve);
            }
            None => left_out += row.nodes.len(),
        }
    }
    left_out
}

/// The rows an export with `choices` writes, parsed. A row the choices leave
/// out is dropped, and so is a node of a tag they leave out (a note, a source,
/// a repository, a medium's link).
fn choose(rows: &[GedcomKept], choices: ExportChoices, warnings: &mut Vec<String>) -> Vec<Chosen> {
    let dropped = dropped_tags(choices);
    let mut chosen = Vec::new();
    for row in rows {
        if !is_chosen(row.entity_kind, choices) {
            continue;
        }
        let mut nodes = match kept::from_json(&row.nodes) {
            Ok(nodes) => nodes,
            Err(error) => {
                warnings.push(format!(
                    "A kept GEDCOM row could not be read and was left out: {error}"
                ));
                continue;
            }
        };
        // A record kept whole is one node: left out with its own tag.
        if row.entity_kind == KeptEntityKind::Record
            && nodes
                .first()
                .is_none_or(|node| dropped.contains(&node.tag.as_str()))
        {
            continue;
        }
        without_tags(&mut nodes, &dropped);
        if nodes.is_empty() {
            continue;
        }
        chosen.push(Chosen {
            kind: row.entity_kind,
            id: row.entity_id,
            nodes,
        });
    }
    chosen
}

/// Whether a row of `kind` is written under `choices`.
fn is_chosen(kind: KeptEntityKind, choices: ExportChoices) -> bool {
    match kind {
        KeptEntityKind::Note | KeptEntityKind::Source | KeptEntityKind::Repository => {
            choices.include_notes_and_sources
        }
        KeptEntityKind::Media => choices.include_media,
        _ => true,
    }
}

/// The tags an export with `choices` does not write: the notes and sources
/// with their repositories, and the media links.
fn dropped_tags(choices: ExportChoices) -> Vec<&'static str> {
    let mut tags = Vec::new();
    if !choices.include_notes_and_sources {
        tags.extend(["NOTE", "SNOTE", "SOUR", "REPO"]);
    }
    if !choices.include_media {
        tags.push("OBJE");
    }
    tags
}

/// Removes, at any depth, the nodes tagged with one of `tags`.
fn without_tags(nodes: &mut Vec<KeptNode>, tags: &[&str]) {
    nodes.retain(|node| !tags.contains(&node.tag.as_str()));
    for node in nodes.iter_mut() {
        without_tags(&mut node.children, tags);
    }
}

/// Inserts `record` before the trailer, which ends the records.
fn insert_before_trailer(structures: &mut Vec<Structure>, record: Structure) {
    match structures.last() {
        Some(last) if last.tag.as_str() == "TRLR" => {
            let at = structures.len() - 1;
            structures.insert(at, record);
        }
        _ => structures.push(record),
    }
}
