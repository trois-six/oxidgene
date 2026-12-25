//! Which entries of Geneanet's edit history are known already
//! (docs/geneanet-sync.md §6.2.2): each person's identity keeps the date up
//! to which their entries were read, so that no sync reads the person again
//! for them. A sync moves it for the persons it read and left nothing of; a
//! pass of writes for those it wrote, whose entries are its own.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDateTime;
use oxidgene_core::error::OxidGeneError;
use oxidgene_db::repo::{GeneanetIdentity, GeneanetRecord, GeneanetRepo};
use oxidgene_db::sea_orm::ConnectionTrait;
use oxidgene_geneanet::key::RemoteKey;
use oxidgene_geneanet::sync::history::EditEntry;
use uuid::Uuid;

/// The date each person's entries are known up to, by key.
pub(super) type ReadUntil = HashMap<RemoteKey, NaiveDateTime>;

/// What the identities of a tree know.
pub(super) fn read_until(identities: &[GeneanetIdentity]) -> ReadUntil {
    identities
        .iter()
        .filter_map(|identity| Some((key_of(identity)?, identity.read_until?)))
        .collect()
}

fn key_of(identity: &GeneanetIdentity) -> Option<RemoteKey> {
    match identity.record {
        GeneanetRecord::Person(_) => identity.remote_key.as_deref().and_then(RemoteKey::parse),
        _ => None,
    }
}

/// Whether `entry` is known: of a person whose entries are known up to its
/// date or later.
pub(super) fn is_known(known: &ReadUntil, entry: &EditEntry) -> bool {
    entry.person.as_ref().is_some_and(|person| {
        known
            .get(&person.key())
            .is_some_and(|until| entry.date <= *until)
    })
}

/// The date of the newest entry of each person of `entries`.
pub(super) fn newest<'e>(entries: impl IntoIterator<Item = &'e EditEntry>) -> ReadUntil {
    let mut newest = ReadUntil::new();
    for entry in entries {
        if let Some(person) = &entry.person {
            let date = newest.entry(person.key()).or_insert(entry.date);
            *date = entry.date.max(*date);
        }
    }
    newest
}

/// Records that the entries of the persons `until` names are known up to
/// its dates.
pub(super) async fn save(
    db: &impl ConnectionTrait,
    tree_id: Uuid,
    until: &ReadUntil,
) -> Result<(), OxidGeneError> {
    if until.is_empty() {
        return Ok(());
    }
    for identity in GeneanetRepo::identities_in_tree(db, tree_id).await? {
        let Some(at) = key_of(&identity).and_then(|key| until.get(&key).copied()) else {
            continue;
        };
        if identity.read_until.is_none_or(|known| known < at) {
            GeneanetRepo::mark_read(db, identity.id, at).await?;
        }
    }
    Ok(())
}

/// What a pass of writes made, as Geneanet's edit history lists it.
#[derive(Debug, Default)]
pub(super) struct Own {
    /// How often each person was written.
    persons: HashMap<RemoteKey, usize>,
    /// The families written, by their spouses: the history lists a family
    /// under one of them.
    families: Vec<Vec<RemoteKey>>,
}

impl Own {
    pub(super) fn person(&mut self, key: RemoteKey) {
        *self.persons.entry(key).or_default() += 1;
    }

    pub(super) fn family(&mut self, spouses: Vec<RemoteKey>) {
        self.families.push(spouses);
    }

    pub(super) fn is_empty(&self) -> bool {
        self.persons.is_empty() && self.families.is_empty()
    }

    /// The persons of whom `entries`, the ones not known before, holds
    /// nothing but what the pass wrote, with the date of their newest. One
    /// more entry than it made says that someone else changed the person or
    /// a family of theirs: the next sync reads them.
    pub(super) fn known(&self, entries: &[&EditEntry]) -> ReadUntil {
        let mut persons: HashMap<RemoteKey, usize> = HashMap::new();
        let mut families: HashMap<RemoteKey, usize> = HashMap::new();
        for entry in entries {
            if let Some(person) = &entry.person {
                let kind = if entry.modification_type.is_family() {
                    &mut families
                } else {
                    &mut persons
                };
                *kind.entry(person.key()).or_default() += 1;
            }
        }
        let mut known = newest(entries.iter().copied());
        let written = |key: &RemoteKey| self.persons.get(key).copied().unwrap_or(0);
        known.retain(|key, _| {
            persons.get(key).copied().unwrap_or(0) <= written(key)
                && (!families.contains_key(key) || self.lists_its_families(key, &families))
        });
        known
    }

    /// Whether the family entries of `key` and of those the pass wrote a
    /// family with are no more than the families it wrote among them.
    fn lists_its_families(&self, key: &RemoteKey, entries: &HashMap<RemoteKey, usize>) -> bool {
        let mut related = HashSet::from([key]);
        let mut before = 0;
        while before < related.len() {
            before = related.len();
            for spouses in &self.families {
                if spouses.iter().any(|spouse| related.contains(spouse)) {
                    related.extend(spouses);
                }
            }
        }
        let written = self
            .families
            .iter()
            .filter(|spouses| spouses.iter().any(|spouse| related.contains(spouse)))
            .count();
        let listed: usize = related.iter().filter_map(|key| entries.get(*key)).sum();
        listed <= written
    }
}

#[cfg(test)]
mod tests {
    use oxidgene_geneanet::sync::history::{EditKind, HistoryPerson};

    use super::*;

    fn key(name: &str) -> RemoteKey {
        RemoteKey::folded("branch a", name, 0)
    }

    fn entry(kind: EditKind, name: &str, second: u32) -> EditEntry {
        let day = chrono::NaiveDate::from_ymd_opt(2026, 1, 2).unwrap();
        EditEntry {
            modification_type: kind,
            editor: String::new(),
            date: day.and_hms_opt(10, 0, second).unwrap(),
            person: Some(HistoryPerson {
                n: "branch a".to_owned(),
                p: name.to_owned(),
                oc: 0,
                exists: true,
            }),
        }
    }

    fn known(own: &Own, entries: &[EditEntry]) -> Vec<String> {
        let entries: Vec<&EditEntry> = entries.iter().collect();
        let mut keys: Vec<String> = own.known(&entries).into_keys().map(|key| key.p).collect();
        keys.sort();
        keys
    }

    #[test]
    fn a_person_changed_more_often_than_written_is_read_again() {
        let mut own = Own::default();
        own.person(key("one"));
        own.person(key("two"));
        let entries = [
            entry(EditKind::PersonModified, "one", 3),
            entry(EditKind::PersonModified, "two", 2),
            entry(EditKind::PersonModified, "two", 1),
            entry(EditKind::PersonModified, "three", 0),
        ];
        assert_eq!(known(&own, &entries), ["one"]);
    }

    #[test]
    fn a_family_s_entry_is_known_under_either_spouse_and_once() {
        let mut own = Own::default();
        own.family(vec![key("one"), key("two")]);
        let first = entry(EditKind::FamilyModified, "one", 1);
        let second = entry(EditKind::FamilyModified, "two", 2);
        assert_eq!(known(&own, std::slice::from_ref(&first)), ["one"]);
        assert_eq!(known(&own, std::slice::from_ref(&second)), ["two"]);
        // Two entries for one family written: one is someone else's.
        assert_eq!(known(&own, &[second, first]), Vec::<String>::new());
    }

    #[test]
    fn an_entry_is_known_up_to_its_person_s_date() {
        let until = newest([&entry(EditKind::PersonModified, "one", 5)]);
        assert!(is_known(&until, &entry(EditKind::PersonModified, "one", 5)));
        assert!(!is_known(
            &until,
            &entry(EditKind::PersonModified, "one", 6)
        ));
        assert!(!is_known(
            &until,
            &entry(EditKind::PersonModified, "two", 1)
        ));
    }
}
