//! Joins a media manifest onto the persons of a `.gw` export.
//!
//! The two sides meet on the GeneWeb key (see [`crate::key`]). A person in the
//! `.gw` file is identified by position: `GwDatabase::persons[i]` becomes
//! `GedcomData::individuals[i]` with xref `@I{i+1}@`, which the conversion
//! guarantees by construction.

use std::collections::HashMap;

use geneweb::database::GwDatabase;

use crate::key::geneanet_key;
use crate::model::{GeneanetEvent, Manifest, ManifestDeposit, ManifestView};

/// Maps a folded GeneWeb key to the persons that carry it.
pub struct PersonIndex {
    by_key: HashMap<String, Vec<usize>>,
    person_count: usize,
}

impl PersonIndex {
    /// Indexes every person in a `.gw` database by their Geneanet-style key.
    pub fn from_database(database: &GwDatabase) -> Self {
        let mut by_key: HashMap<String, Vec<usize>> = HashMap::new();

        for (index, person) in database.persons.iter().enumerate() {
            let key = geneanet_key(&person.surname, &person.first_name, person.occ);
            by_key.entry(key).or_default().push(index);
        }

        Self {
            by_key,
            person_count: database.persons.len(),
        }
    }

    /// Indexes persons known by their key alone, `keys[i]` naming person
    /// `i`: what a synchronisation joins a collection onto, the tree's
    /// identities standing in for the `.gw` (docs/geneanet-sync.md §10.2).
    /// The keys are folded as [`geneanet_key`] folds them.
    pub fn from_keys(keys: &[String]) -> Self {
        let mut by_key: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, key) in keys.iter().enumerate() {
            by_key.entry(key.clone()).or_default().push(index);
        }
        Self {
            by_key,
            person_count: keys.len(),
        }
    }

    pub fn person_count(&self) -> usize {
        self.person_count
    }

    fn lookup(&self, key: &str) -> &[usize] {
        self.by_key.get(key).map_or(&[], Vec::as_slice)
    }
}

/// One media file to attach to one person.
#[derive(Debug, Clone, PartialEq)]
pub struct Attachment {
    /// Index into `GedcomData::individuals`.
    pub person: usize,
    pub deposit_id: i64,
    pub view_id: i64,
    /// The Geneanet reference the attachment comes from, by its id.
    pub reference_id: Option<i64>,
    /// Page number within a multi-page deposit, if any.
    pub page: Option<i64>,
    pub title: Option<String>,
    /// File extension taken from the rendition URLs, e.g. `jpg`.
    pub extension: String,
    /// Where this person is on the picture, if the owner boxed them.
    pub face: Option<crate::model::FacePosition>,
    /// The event this reference documents, when Geneanet supplied one.
    pub event: Option<GeneanetEvent>,
}

/// A reference that could not be attached, and why.
#[derive(Debug, Clone, PartialEq)]
pub struct Unjoined {
    pub geneweb_ref: Option<String>,
    pub name: String,
    /// The two halves of that name, kept apart so a person can be created
    /// from them — Geneanet's "hors de l'arbre" identifications name somebody
    /// real, they are simply not in the GeneWeb tree.
    pub lastname: Option<String>,
    pub firstname: Option<String>,
    /// Where they are on the picture, if boxed.
    pub face: Option<crate::model::FacePosition>,
    pub deposit_id: i64,
    pub view_id: i64,
    /// The Geneanet reference, by its id.
    pub reference_id: Option<i64>,
    pub reason: UnjoinedReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnjoinedReason {
    /// The reference carried no GeneWeb key at all — a person outside the tree.
    NoKey,
    /// The key is well-formed but matches nobody in the `.gw` file.
    NoSuchPerson,
    /// The key matches more than one person, so attaching would be a guess.
    Ambiguous,
}

impl Unjoined {
    /// The `(lastname, firstname)` of the person an identification outside
    /// the tree stands for, when it can stand for one.
    ///
    /// Only a reference Geneanet carries no key for is one of those, and it
    /// needs both halves of a name: a person cannot be created from half of
    /// one, and neither half alone says who they are.
    pub fn outside_tree_name(&self) -> Option<(&str, &str)> {
        if self.reason != UnjoinedReason::NoKey {
            return None;
        }
        Some((self.lastname.as_deref()?, self.firstname.as_deref()?))
    }
}

impl UnjoinedReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoKey => "identified on Geneanet as outside the tree",
            Self::NoSuchPerson => "no person with this key in the .gw file",
            Self::Ambiguous => "several persons share this key",
        }
    }
}

/// The outcome of joining a manifest onto a `.gw` file.
#[derive(Debug, Default)]
pub struct Join {
    pub attachments: Vec<Attachment>,
    pub unjoined: Vec<Unjoined>,
    /// Views carrying at least one reference we could attach.
    pub joined_view_count: usize,
    /// Views the manifest holds no reference for at all.
    pub unlinked_view_count: usize,
}

impl Join {
    /// Distinct persons that end up with at least one medium.
    pub fn person_count(&self) -> usize {
        self.attachments
            .iter()
            .map(|a| a.person)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    }

    /// Distinct views that end up attached to somebody.
    pub fn view_count(&self) -> usize {
        self.attachments
            .iter()
            .map(|a| (a.deposit_id, a.view_id))
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    }

    /// Deposits that name somebody the import will link them to.
    ///
    /// That is a person of the tree, or somebody identified outside it: a
    /// photograph whose only identifications are "hors de l'arbre" is still a
    /// photograph of somebody, and leaving it out would create that person
    /// with nothing to show for it.
    pub fn imported_deposit_ids(&self) -> std::collections::BTreeSet<i64> {
        self.attachments
            .iter()
            .map(|attachment| attachment.deposit_id)
            .chain(
                self.unjoined
                    .iter()
                    .filter(|unjoined| unjoined.outside_tree_name().is_some())
                    .map(|unjoined| unjoined.deposit_id),
            )
            .collect()
    }
}

/// Attaches every joinable manifest reference to a person.
///
/// Views with no reference are skipped rather than reported one by one: on a
/// real tree they are the majority, and they are not failures — they are
/// documents the owner never linked to anybody.
pub fn join(manifest: &Manifest, index: &PersonIndex) -> Join {
    let mut result = Join::default();

    for deposit in &manifest.deposits {
        for view in &deposit.views {
            if view.references.is_empty() {
                result.unlinked_view_count += 1;
                continue;
            }

            let before = result.attachments.len();

            for reference in &view.references {
                let name = display_name(
                    reference.lastname.as_deref(),
                    reference.firstname.as_deref(),
                );

                let Some(key) = reference.geneweb_ref.as_deref() else {
                    // Geneanet marks these "hors de l'arbre" in its own media
                    // manager: the owner identified somebody on the medium and
                    // said they are *not* the person in the tree. A reference
                    // with no key is that statement, and it is deliberate.
                    //
                    // Falling back to matching the name it carries was tried
                    // and reverted. It looked free — on the reference account
                    // two of 35 such names land on exactly one person in the
                    // export — but landing on someone is the whole problem:
                    // those are same-named people the owner has already said
                    // this is not. Recovering two media by overruling that is
                    // a bad trade, and silently so.
                    result.unjoined.push(Unjoined {
                        geneweb_ref: None,
                        name,
                        lastname: reference.lastname.clone(),
                        firstname: reference.firstname.clone(),
                        face: reference.face.clone(),
                        deposit_id: deposit.id,
                        view_id: view.id,
                        reference_id: reference.id,
                        reason: UnjoinedReason::NoKey,
                    });
                    continue;
                };

                let candidates = index.lookup(key);
                let reason = match candidates {
                    [] => UnjoinedReason::NoSuchPerson,
                    [person] => {
                        result.attachments.push(Attachment {
                            person: *person,
                            deposit_id: deposit.id,
                            view_id: view.id,
                            reference_id: reference.id,
                            page: view.page,
                            title: deposit.title.clone(),
                            extension: extension(deposit, view),
                            face: reference.face.clone(),
                            event: reference.event.clone(),
                        });
                        continue;
                    }
                    _ => UnjoinedReason::Ambiguous,
                };

                result.unjoined.push(Unjoined {
                    geneweb_ref: Some(key.to_string()),
                    name,
                    lastname: reference.lastname.clone(),
                    firstname: reference.firstname.clone(),
                    face: reference.face.clone(),
                    deposit_id: deposit.id,
                    view_id: view.id,
                    reference_id: reference.id,
                    reason,
                });
            }

            if result.attachments.len() > before {
                result.joined_view_count += 1;
            }
        }
    }

    result
}

fn display_name(lastname: Option<&str>, firstname: Option<&str>) -> String {
    match (lastname, firstname) {
        (Some(last), Some(first)) => format!("{last} {first}"),
        (Some(last), None) => last.to_string(),
        (None, Some(first)) => first.to_string(),
        (None, None) => "(unnamed)".to_string(),
    }
}

/// Derives the file extension from a rendition URL.
///
/// Geneanet names every rendition `<size>.<ext>` with the deposit's own
/// extension, so this needs no network call. Falls back to `jpg`, which is what
/// the overwhelming majority of deposits are.
fn extension(deposit: &ManifestDeposit, view: &ManifestView) -> String {
    let _ = deposit;

    for rendition in ["normal", "medium", "screen", "thumbnail"] {
        if let Some(url) = view.files.get(rendition) {
            let path = url.split('?').next().unwrap_or(url);
            if let Some(ext) = path.rsplit('.').next()
                && ext.len() <= 5
                && !ext.is_empty()
                && ext.chars().all(|c| c.is_ascii_alphanumeric())
            {
                return ext.to_ascii_lowercase();
            }
        }
    }

    "jpg".to_string()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::model::{ManifestReference, ManifestView};

    fn view(id: i64, references: Vec<ManifestReference>) -> ManifestView {
        ManifestView {
            id,
            page: Some(1),
            files: BTreeMap::from([(
                "normal".to_string(),
                format!("/public/img/media/deposits/private/aa/bb/{id}/hash/normal.png?t=1"),
            )]),
            last_transcript: None,
            references,
        }
    }

    fn reference(key: Option<&str>) -> ManifestReference {
        ManifestReference {
            id: Some(7),
            firstname: Some("person_a".to_string()),
            lastname: Some("BRANCH_A".to_string()),
            geneweb_ref: key.map(str::to_string),
            event: None,
            face: None,
        }
    }

    fn manifest(views: Vec<ManifestView>) -> Manifest {
        Manifest {
            source: "test".to_string(),
            deposit_count: 1,
            view_count: views.len(),
            linked_view_count: 0,
            person_count: 0,
            unjoinable_reference_count: 0,
            deposits: vec![ManifestDeposit {
                id: 1,
                original: "https://www.geneanet.org/media/download/?deposits[]=1".to_string(),
                title: Some("a title".to_string()),
                kind: Some("portraits".to_string()),
                private: true,
                date_create: None,
                date: None,
                location: None,
                local_file: None,
                views,
            }],
        }
    }

    /// Builds an index without going through a .gw parse.
    fn index(keys: &[(&str, usize)]) -> PersonIndex {
        let mut by_key: HashMap<String, Vec<usize>> = HashMap::new();
        for (key, person) in keys {
            by_key.entry((*key).to_string()).or_default().push(*person);
        }
        let person_count = by_key.values().map(Vec::len).sum();
        PersonIndex {
            by_key,
            person_count,
        }
    }

    #[test]
    fn an_index_of_keys_numbers_the_persons_by_their_position() {
        let keys = [
            "branch_b|person_b|".to_owned(),
            "branch_a|person_a|".to_owned(),
        ];
        let manifest = manifest(vec![view(10, vec![reference(Some("branch_a|person_a|"))])]);
        let joined = join(&manifest, &PersonIndex::from_keys(&keys));
        assert_eq!(joined.attachments.len(), 1);
        assert_eq!(joined.attachments[0].person, 1);
        assert_eq!(PersonIndex::from_keys(&keys).person_count(), 2);
    }

    #[test]
    fn attaches_a_reference_to_its_person() {
        let manifest = manifest(vec![view(10, vec![reference(Some("branch_a|person_a|"))])]);
        let index = index(&[("branch_a|person_a|", 7)]);

        let join = join(&manifest, &index);

        assert_eq!(join.attachments.len(), 1);
        assert_eq!(join.attachments[0].person, 7);
        assert_eq!(join.attachments[0].deposit_id, 1);
        assert_eq!(join.attachments[0].view_id, 10);
        assert_eq!(join.attachments[0].extension, "png");
        assert!(join.unjoined.is_empty());
        assert_eq!(join.joined_view_count, 1);
    }

    #[test]
    fn a_group_photo_attaches_to_every_person_on_it() {
        // The case a GEDCOM export cannot express at all.
        let manifest = manifest(vec![view(
            10,
            vec![
                reference(Some("branch_a|person_a|")),
                reference(Some("branch_b|person_b|")),
            ],
        )]);
        let index = index(&[("branch_a|person_a|", 1), ("branch_b|person_b|", 2)]);

        let join = join(&manifest, &index);

        assert_eq!(join.attachments.len(), 2);
        assert_eq!(join.person_count(), 2);
        // Still one file, attached twice.
        assert_eq!(join.view_count(), 1);
    }

    #[test]
    fn a_reference_without_a_key_is_reported_not_guessed() {
        let manifest = manifest(vec![view(10, vec![reference(None)])]);

        let join = join(&manifest, &index(&[("branch_a|person_a|", 1)]));

        assert!(join.attachments.is_empty());
        assert_eq!(join.unjoined.len(), 1);
        assert_eq!(join.unjoined[0].reason, UnjoinedReason::NoKey);
    }

    #[test]
    fn a_deposit_named_only_outside_the_tree_is_still_imported() {
        // Nobody of the tree is on it, but somebody is — and that person is
        // created, so the photograph has to come with them.
        let manifest = manifest(vec![view(10, vec![reference(None)])]);

        let join = join(&manifest, &index(&[]));

        assert!(join.attachments.is_empty());
        assert_eq!(join.imported_deposit_ids(), [1].into());
    }

    #[test]
    fn half_a_name_outside_the_tree_imports_nothing() {
        // No person can be created from a surname alone, so there is nobody
        // to link the deposit to.
        let mut unnamed = reference(None);
        unnamed.firstname = None;
        let manifest = manifest(vec![view(10, vec![unnamed])]);

        let join = join(&manifest, &index(&[]));

        assert_eq!(join.unjoined[0].outside_tree_name(), None);
        assert!(join.imported_deposit_ids().is_empty());
    }

    #[test]
    fn an_unmatched_key_does_not_import_its_deposit() {
        // Geneanet linked it to somebody the export does not have: there is
        // no one to hang it on, unlike an identification outside the tree.
        let manifest = manifest(vec![view(10, vec![reference(Some("ghost|person|"))])]);

        let join = join(&manifest, &index(&[]));

        assert_eq!(join.unjoined[0].outside_tree_name(), None);
        assert!(join.imported_deposit_ids().is_empty());
    }

    #[test]
    fn an_unknown_key_is_reported() {
        let manifest = manifest(vec![view(10, vec![reference(Some("ghost|person|"))])]);

        let join = join(&manifest, &index(&[("branch_a|person_a|", 1)]));

        assert_eq!(join.unjoined[0].reason, UnjoinedReason::NoSuchPerson);
    }

    #[test]
    fn an_ambiguous_key_attaches_to_nobody() {
        // Two persons folding to the same key: attaching would be a coin toss,
        // so the medium is reported instead of being put on the wrong person.
        let manifest = manifest(vec![view(10, vec![reference(Some("branch_a|person_a|"))])]);
        let index = index(&[("branch_a|person_a|", 1), ("branch_a|person_a|", 2)]);

        let join = join(&manifest, &index);

        assert!(join.attachments.is_empty());
        assert_eq!(join.unjoined[0].reason, UnjoinedReason::Ambiguous);
    }

    #[test]
    fn views_linked_to_nobody_are_counted_not_reported() {
        let manifest = manifest(vec![view(10, vec![]), view(11, vec![])]);

        let join = join(&manifest, &index(&[]));

        assert_eq!(join.unlinked_view_count, 2);
        assert!(join.unjoined.is_empty());
        assert!(join.attachments.is_empty());
    }

    #[test]
    fn derives_the_extension_from_the_rendition_url() {
        let deposit = &manifest(vec![]).deposits[0];

        let png = view(1, vec![]);
        assert_eq!(extension(deposit, &png), "png");

        let mut no_files = view(2, vec![]);
        no_files.files.clear();
        assert_eq!(extension(deposit, &no_files), "jpg");

        let mut odd = view(3, vec![]);
        odd.files
            .insert("normal".to_string(), "/a/b/normal".to_string());
        assert_eq!(extension(deposit, &odd), "jpg");
    }
}
