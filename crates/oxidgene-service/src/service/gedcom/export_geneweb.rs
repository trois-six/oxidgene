//! A tree written as a GeneWeb `.gw` file (docs/ui-settings.md, Export;
//! docs/geneanet-sync.md §9.2): read whole, as the export's choices, scope
//! and privacy cut it, each person under their GeneWeb key.
//!
//! A person keeps the key an import recorded for them
//! (`geneanet_identity.remote_key`, written by a Geneanet import and by a
//! `.gw` file import, docs/geneanet-sync.md §4) while their primary name
//! still folds to it, so that a GeneWeb base or Geneanet finds them again
//! under it — Geneanet keys the links of its media by it. Every other person
//! takes their primary name with the lowest occurrence number no other
//! person of the file holds under Geneanet's folding of keys, coarser than
//! GeneWeb's own, so that neither merges two persons.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use oxidgene_core::OxidGeneError;
use oxidgene_core::types::{
    Citation, Event, EventWitness, Family, FamilyChild, FamilySpouse, Note, Person, PersonName,
};
use oxidgene_db::repo::{GeneanetRecord, GeneanetRepo};
use oxidgene_gedcom::export::ExportRecords;
use oxidgene_gedcom::geneweb::{GenewebExport, GwKey, export_geneweb, geneweb_name};
use oxidgene_geneanet::key::RemoteKey;
use sea_orm::ConnectionTrait;
use uuid::Uuid;

use super::export_plan::ExportPlan;
use super::export_write::Exported;

/// The GeneWeb key each person of tree `tree_id` was imported under.
pub(super) async fn recorded_keys(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
) -> Result<HashMap<Uuid, RemoteKey>, OxidGeneError> {
    Ok(GeneanetRepo::identities_in_tree(db, tree_id)
        .await?
        .into_iter()
        .filter_map(|identity| {
            let GeneanetRecord::Person(person) = identity.record else {
                return None;
            };
            let key = RemoteKey::parse(identity.remote_key.as_deref()?)?;
            Some((person, key))
        })
        .collect())
}

/// The key each person of `records` is written under: the one `recorded`
/// gives them while their primary name folds to it, else their primary name
/// with the lowest occurrence free.
pub(super) fn keys(
    records: &ExportRecords<'_>,
    recorded: &HashMap<Uuid, RemoteKey>,
) -> HashMap<Uuid, GwKey> {
    let mut primaries: HashMap<Uuid, &PersonName> = HashMap::new();
    for name in records.person_names {
        let better = primaries.get(&name.person_id).is_none_or(|kept| {
            (!name.is_primary, name.sort_order) < (!kept.is_primary, kept.sort_order)
        });
        if better {
            primaries.insert(name.person_id, name);
        }
    }
    let mut persons: Vec<Uuid> = records.persons.iter().map(|p| p.id).collect();
    persons.sort_unstable();
    let names: HashMap<Uuid, (String, String)> = persons
        .iter()
        .map(|id| (*id, geneweb_name(primaries.get(id).copied())))
        .collect();

    let mut taken: HashSet<RemoteKey> = HashSet::new();
    let mut out: HashMap<Uuid, GwKey> = HashMap::new();
    // The recorded keys first, so that a new person never takes one.
    for id in &persons {
        let (surname, first_name) = &names[id];
        let (Some(named), Some(kept)) =
            (RemoteKey::named(surname, first_name, 0), recorded.get(id))
        else {
            continue;
        };
        if kept.n == named.n && kept.p == named.p && taken.insert(kept.clone()) {
            out.insert(
                *id,
                GwKey {
                    surname: surname.clone(),
                    first_name: first_name.clone(),
                    occ: kept.oc,
                },
            );
        }
    }
    for id in &persons {
        if out.contains_key(id) {
            continue;
        }
        let (surname, first_name) = &names[id];
        let mut occ = 0;
        // A person GeneWeb does not name (`?`) has no key to share.
        while RemoteKey::named(surname, first_name, occ).is_some_and(|key| !taken.insert(key)) {
            occ += 1;
        }
        out.insert(
            *id,
            GwKey {
                surname: surname.clone(),
                first_name: first_name.clone(),
                occ,
            },
        );
    }
    out
}

/// The `.gw` file of export `plan`, read whole, `recorded` each person's
/// imported key, without the persons `left_out`.
pub(super) fn write(
    plan: &ExportPlan,
    recorded: &HashMap<Uuid, RemoteKey>,
    left_out: &HashSet<Uuid>,
) -> GenewebExport {
    let Some((rows, _)) = &plan.whole else {
        return GenewebExport::default();
    };
    let records = rows.export_records().chosen(plan.choices);
    let kept = Kept::of(&records, left_out);
    let records = kept.as_ref().map_or(records, |kept| kept.records(&records));
    let keys = keys(&records, recorded);
    let mut exported = export_geneweb(&records, &keys);
    let mut warnings = plan.warnings.clone();
    warnings.append(&mut exported.warnings);
    exported.warnings = warnings;
    exported
}

/// The records of an export without some persons: theirs gone with them —
/// names, events, testimonies, notes, citations and places in families —,
/// and a family left with no one gone too.
struct Kept {
    persons: Vec<Person>,
    person_names: Vec<PersonName>,
    families: Vec<Family>,
    family_spouses: Vec<FamilySpouse>,
    family_children: Vec<FamilyChild>,
    events: Vec<Event>,
    event_witnesses: Vec<EventWitness>,
    citations: Vec<Citation>,
    notes: Vec<Note>,
}

impl Kept {
    /// `records` without the persons `left_out`; `None` when none is.
    fn of(records: &ExportRecords<'_>, left_out: &HashSet<Uuid>) -> Option<Self> {
        if !records.persons.iter().any(|p| left_out.contains(&p.id)) {
            return None;
        }
        let out = |id: Option<Uuid>| id.is_some_and(|id| left_out.contains(&id));
        let family_spouses: Vec<FamilySpouse> = records
            .family_spouses
            .iter()
            .filter(|row| !left_out.contains(&row.person_id))
            .cloned()
            .collect();
        let family_children: Vec<FamilyChild> = records
            .family_children
            .iter()
            .filter(|row| !left_out.contains(&row.person_id))
            .cloned()
            .collect();
        let peopled: HashSet<Uuid> = family_spouses
            .iter()
            .map(|row| row.family_id)
            .chain(family_children.iter().map(|row| row.family_id))
            .collect();
        let gone_family = |id: Option<Uuid>| id.is_some_and(|id| !peopled.contains(&id));
        let events: Vec<Event> = records
            .events
            .iter()
            .filter(|e| !out(e.person_id) && !gone_family(e.family_id))
            .cloned()
            .collect();
        let event_ids: HashSet<Uuid> = events.iter().map(|e| e.id).collect();
        let gone_event = |id: Option<Uuid>| id.is_some_and(|id| !event_ids.contains(&id));
        Some(Self {
            persons: records
                .persons
                .iter()
                .filter(|p| !left_out.contains(&p.id))
                .cloned()
                .collect(),
            person_names: records
                .person_names
                .iter()
                .filter(|n| !left_out.contains(&n.person_id))
                .cloned()
                .collect(),
            families: records
                .families
                .iter()
                .filter(|f| peopled.contains(&f.id))
                .cloned()
                .collect(),
            event_witnesses: records
                .event_witnesses
                .iter()
                .filter(|w| !left_out.contains(&w.person_id) && event_ids.contains(&w.event_id))
                .cloned()
                .collect(),
            citations: records
                .citations
                .iter()
                .filter(|c| {
                    !out(c.person_id) && !gone_family(c.family_id) && !gone_event(c.event_id)
                })
                .cloned()
                .collect(),
            notes: records
                .notes
                .iter()
                .filter(|n| {
                    !out(n.person_id) && !gone_family(n.family_id) && !gone_event(n.event_id)
                })
                .cloned()
                .collect(),
            family_spouses,
            family_children,
            events,
        })
    }

    /// `records` with these in place of what they hold.
    fn records<'a>(&'a self, records: &ExportRecords<'a>) -> ExportRecords<'a> {
        ExportRecords {
            persons: &self.persons,
            person_names: &self.person_names,
            families: &self.families,
            family_spouses: &self.family_spouses,
            family_children: &self.family_children,
            events: &self.events,
            event_witnesses: &self.event_witnesses,
            citations: &self.citations,
            notes: &self.notes,
            ..*records
        }
    }
}

/// Writes the `.gw` file of export `plan` at `path`.
pub(super) fn write_file(
    plan: &ExportPlan,
    recorded: &HashMap<Uuid, RemoteKey>,
    path: &Path,
) -> Result<Exported, OxidGeneError> {
    let exported = write(plan, recorded, &HashSet::new());
    std::fs::write(path, exported.text.as_bytes())?;
    Ok(Exported {
        streamed: false,
        text: None,
        archive: None,
        media_files: Vec::new(),
        warnings: exported.warnings,
        report: None,
    })
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use oxidgene_core::types::Person;
    use oxidgene_core::{NameType, Privacy, Sex};

    use super::*;

    fn person() -> Person {
        Person {
            id: Uuid::now_v7(),
            tree_id: Uuid::nil(),
            sex: Sex::Unknown,
            privacy: Privacy::Default,
            portrait_media_id: None,
            portrait_vignette_id: None,
            placeholder: None,
            tags: Vec::new(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    fn name(person: &Person, given: &str, surname: &str) -> PersonName {
        PersonName {
            id: Uuid::now_v7(),
            person_id: person.id,
            name_type: NameType::Birth,
            given_names: Some(given.into()),
            surname: Some(surname.into()),
            surname_prefix: None,
            prefix: None,
            suffix: None,
            nickname: None,
            is_primary: true,
            sort_order: 0,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    fn records<'a>(persons: &'a [Person], names: &'a [PersonName]) -> ExportRecords<'a> {
        ExportRecords {
            persons,
            person_names: names,
            families: &[],
            family_spouses: &[],
            family_children: &[],
            events: &[],
            event_witnesses: &[],
            places: &[],
            sources: &[],
            repositories: &[],
            source_repositories: &[],
            citations: &[],
            media: &[],
            media_links: &[],
            vignettes: &[],
            notes: &[],
            gedcom_kept: &[],
            withheld_persons: &[],
        }
    }

    #[test]
    fn a_recorded_key_is_kept_and_a_new_homonym_takes_the_lowest_free_occurrence() {
        let (kept, renamed, new_a, new_b) = (person(), person(), person(), person());
        let names = vec![
            name(&kept, "Anna", "Alder"),
            name(&renamed, "Bruno", "Birch"),
            name(&new_a, "Anna", "Alder"),
            name(&new_b, "Anna", "ALDER"),
        ];
        let persons = vec![kept.clone(), renamed.clone(), new_a.clone(), new_b.clone()];
        let recorded = HashMap::from([
            (kept.id, RemoteKey::parse("alder|anna|0").unwrap()),
            // Renamed since the import: the key no longer names them.
            (renamed.id, RemoteKey::parse("cedar|bruno|3").unwrap()),
        ]);
        let keys = keys(&records(&persons, &names), &recorded);
        assert_eq!(keys[&kept.id].occ, 0);
        assert_eq!(keys[&renamed.id].occ, 0);
        assert_eq!(keys[&renamed.id].surname, "Birch");
        let mut homonyms = vec![keys[&new_a.id].occ, keys[&new_b.id].occ];
        homonyms.sort_unstable();
        assert_eq!(homonyms, vec![1, 2]);
    }

    #[test]
    fn a_recorded_occurrence_is_kept_beyond_a_gap() {
        let (kept, new) = (person(), person());
        let names = vec![name(&kept, "Anna", "Alder"), name(&new, "Anna", "Alder")];
        let persons = vec![kept.clone(), new.clone()];
        let recorded = HashMap::from([(kept.id, RemoteKey::parse("alder|anna|4").unwrap())]);
        let keys = keys(&records(&persons, &names), &recorded);
        assert_eq!(keys[&kept.id].occ, 4);
        assert_eq!(keys[&new.id].occ, 0);
    }
}
