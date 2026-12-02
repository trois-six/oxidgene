//! What an export's scopes and privacy options leave out, decided once over
//! the links of the whole tree, then applied to each page of rows the
//! export reads ([`Cut`]).
//!
//! The scope's cut (`export_scope`) and the privacy options
//! (`export_privacy`) follow links across the whole tree: a person's
//! families, the sources their citations cite, the media of the records
//! kept, the relatives whose dates bound a person's. They run over a
//! [`Skeleton`] of the tree: each row reduced to its id, the ids it points
//! at, and the few fields the rules read (a privacy, an event's type and
//! date span, a note's confidentiality), some 40 to 140 bytes a row where
//! the rows themselves are several hundred. What survives is kept as a
//! filter of ids by table ([`Filter`]): the survivors or those left out,
//! whichever are fewer. The skeleton is taken from the rows the export
//! reads, once, only when a scope or a person-level privacy option
//! applies; dropped once the cut is decided.

use std::collections::HashSet;

use oxidgene_core::enums::{EventType, HiddenDisplay, Privacy};
use oxidgene_core::privacy::{EventFacts, YearSpan};
use oxidgene_core::types::{
    Citation, Event, GedcomKept, KeptEntityKind, Media, MediaLink, Note, Person, Tree, Vignette,
};
use uuid::Uuid;

use super::{ExportPrivacy, TreeRecords, export_privacy, export_scope};

/// A person of the skeleton.
#[derive(Debug, Clone)]
pub(super) struct LightPerson {
    pub(super) id: Uuid,
    pub(super) privacy: Privacy,
    pub(super) portrait_media_id: Option<Uuid>,
    pub(super) portrait_vignette_id: Option<Uuid>,
    /// Its tags left out: a placeholder's.
    pub(super) tags_cleared: bool,
    /// Its portrait left out: a placeholder's, or a medium left out.
    pub(super) portrait_cleared: bool,
}

/// A family of the skeleton.
#[derive(Debug, Clone)]
pub(super) struct LightFamily {
    pub(super) id: Uuid,
    pub(super) privacy: Privacy,
    pub(super) tags_cleared: bool,
}

/// A spouse or child link of the skeleton.
#[derive(Debug, Clone, Copy)]
pub(super) struct LightLink {
    pub(super) id: Uuid,
    pub(super) family_id: Uuid,
    pub(super) person_id: Uuid,
}

/// An event of the skeleton.
#[derive(Debug, Clone, Copy)]
pub(super) struct LightEvent {
    pub(super) id: Uuid,
    pub(super) person_id: Option<Uuid>,
    pub(super) family_id: Option<Uuid>,
    pub(super) place_id: Option<Uuid>,
    pub(super) event_type: EventType,
    pub(super) span: Option<YearSpan>,
}

impl LightEvent {
    /// What the contemporary rule reads of the event.
    pub(super) fn facts(&self) -> EventFacts {
        EventFacts {
            person_id: self.person_id,
            family_id: self.family_id,
            event_type: self.event_type,
            span: self.span,
        }
    }
}

/// A witness of the skeleton.
#[derive(Debug, Clone, Copy)]
pub(super) struct LightWitness {
    pub(super) id: Uuid,
    pub(super) event_id: Uuid,
    pub(super) person_id: Uuid,
}

/// A record of the skeleton the rules read nothing of but its id: a place,
/// a source, a repository.
#[derive(Debug, Clone, Copy)]
pub(super) struct LightRecord {
    pub(super) id: Uuid,
}

/// A citation of the skeleton.
#[derive(Debug, Clone, Copy)]
pub(super) struct LightCitation {
    pub(super) id: Uuid,
    pub(super) source_id: Uuid,
    pub(super) person_id: Option<Uuid>,
    pub(super) family_id: Option<Uuid>,
    pub(super) event_id: Option<Uuid>,
}

/// A link of a source to a repository, in the skeleton.
#[derive(Debug, Clone, Copy)]
pub(super) struct LightSourceRepository {
    pub(super) id: Uuid,
    pub(super) source_id: Uuid,
    pub(super) repository_id: Uuid,
}

/// A medium of the skeleton.
#[derive(Debug, Clone, Copy)]
pub(super) struct LightMedia {
    pub(super) id: Uuid,
    pub(super) parent_media_id: Option<Uuid>,
    pub(super) place_id: Option<Uuid>,
    pub(super) privacy: Privacy,
}

/// A media link of the skeleton.
#[derive(Debug, Clone, Copy)]
pub(super) struct LightMediaLink {
    pub(super) id: Uuid,
    pub(super) media_id: Uuid,
    pub(super) person_id: Option<Uuid>,
    pub(super) family_id: Option<Uuid>,
    pub(super) event_id: Option<Uuid>,
    pub(super) source_id: Option<Uuid>,
}

/// A crop of the skeleton.
#[derive(Debug, Clone, Copy)]
pub(super) struct LightVignette {
    pub(super) id: Uuid,
    pub(super) media_id: Uuid,
    pub(super) person_id: Option<Uuid>,
    pub(super) event_id: Option<Uuid>,
}

/// A note of the skeleton.
#[derive(Debug, Clone, Copy)]
pub(super) struct LightNote {
    pub(super) id: Uuid,
    pub(super) person_id: Option<Uuid>,
    pub(super) family_id: Option<Uuid>,
    pub(super) event_id: Option<Uuid>,
    pub(super) source_id: Option<Uuid>,
    pub(super) media_id: Option<Uuid>,
    pub(super) repository_id: Option<Uuid>,
    pub(super) shared_group: Option<Uuid>,
    pub(super) confidential: bool,
}

/// A kept GEDCOM row of the skeleton.
#[derive(Debug, Clone, Copy)]
pub(super) struct LightKept {
    pub(super) id: Uuid,
    pub(super) entity_kind: KeptEntityKind,
    pub(super) entity_id: Uuid,
}

impl LightPerson {
    pub(super) fn of(p: &Person) -> Self {
        Self {
            id: p.id,
            privacy: p.privacy,
            portrait_media_id: p.portrait_media_id,
            portrait_vignette_id: p.portrait_vignette_id,
            tags_cleared: false,
            portrait_cleared: false,
        }
    }
}

impl LightEvent {
    pub(super) fn of(e: &Event) -> Self {
        Self {
            id: e.id,
            person_id: e.person_id,
            family_id: e.family_id,
            place_id: e.place_id,
            event_type: e.event_type,
            span: YearSpan::of_event(e),
        }
    }
}

impl LightCitation {
    pub(super) fn of(c: &Citation) -> Self {
        Self {
            id: c.id,
            source_id: c.source_id,
            person_id: c.person_id,
            family_id: c.family_id,
            event_id: c.event_id,
        }
    }
}

impl LightMedia {
    pub(super) fn of(m: &Media) -> Self {
        Self {
            id: m.id,
            parent_media_id: m.parent_media_id,
            place_id: m.place_id,
            privacy: m.privacy,
        }
    }
}

impl LightMediaLink {
    pub(super) fn of(l: &MediaLink) -> Self {
        Self {
            id: l.id,
            media_id: l.media_id,
            person_id: l.person_id,
            family_id: l.family_id,
            event_id: l.event_id,
            source_id: l.source_id,
        }
    }
}

impl LightVignette {
    pub(super) fn of(v: &Vignette) -> Self {
        Self {
            id: v.id,
            media_id: v.media_id,
            person_id: v.person_id,
            event_id: v.event_id,
        }
    }
}

impl LightNote {
    pub(super) fn of(n: &Note) -> Self {
        Self {
            id: n.id,
            person_id: n.person_id,
            family_id: n.family_id,
            event_id: n.event_id,
            source_id: n.source_id,
            media_id: n.media_id,
            repository_id: n.repository_id,
            shared_group: n.shared_group,
            confidential: n.confidential,
        }
    }
}

impl LightKept {
    pub(super) fn of(row: &GedcomKept) -> Self {
        Self {
            id: row.id,
            entity_kind: row.entity_kind,
            entity_id: row.entity_id,
        }
    }
}

/// The links of a whole tree, which the cuts follow: see the module's
/// documentation.
#[derive(Debug, Default)]
pub(super) struct Skeleton {
    pub(super) persons: Vec<LightPerson>,
    pub(super) families: Vec<LightFamily>,
    pub(super) family_spouses: Vec<LightLink>,
    pub(super) family_children: Vec<LightLink>,
    pub(super) events: Vec<LightEvent>,
    pub(super) event_witnesses: Vec<LightWitness>,
    pub(super) places: Vec<LightRecord>,
    pub(super) sources: Vec<LightRecord>,
    pub(super) repositories: Vec<LightRecord>,
    pub(super) source_repositories: Vec<LightSourceRepository>,
    pub(super) citations: Vec<LightCitation>,
    pub(super) media: Vec<LightMedia>,
    pub(super) media_links: Vec<LightMediaLink>,
    pub(super) vignettes: Vec<LightVignette>,
    pub(super) notes: Vec<LightNote>,
    pub(super) gedcom_kept: Vec<LightKept>,
    /// The persons written as placeholders for privacy.
    pub(super) withheld_persons: Vec<Uuid>,
}

/// The ids of each table of a skeleton, as read.
struct Ids([Vec<Uuid>; TABLES]);

/// The tables a cut filters, in the order of [`Skeleton::ids`].
const TABLES: usize = 16;

impl Skeleton {
    /// The skeleton of `rows`, the whole tree, and of its `kept` rows.
    pub(super) fn of(rows: &TreeRecords, kept: &[GedcomKept]) -> Self {
        Self {
            persons: rows.persons.iter().map(LightPerson::of).collect(),
            families: rows
                .families
                .iter()
                .map(|f| LightFamily {
                    id: f.id,
                    privacy: f.privacy,
                    tags_cleared: false,
                })
                .collect(),
            family_spouses: rows
                .family_spouses
                .iter()
                .map(|l| LightLink {
                    id: l.id,
                    family_id: l.family_id,
                    person_id: l.person_id,
                })
                .collect(),
            family_children: rows
                .family_children
                .iter()
                .map(|l| LightLink {
                    id: l.id,
                    family_id: l.family_id,
                    person_id: l.person_id,
                })
                .collect(),
            events: rows.events.iter().map(LightEvent::of).collect(),
            event_witnesses: rows
                .event_witnesses
                .iter()
                .map(|w| LightWitness {
                    id: w.id,
                    event_id: w.event_id,
                    person_id: w.person_id,
                })
                .collect(),
            places: rows
                .places
                .iter()
                .map(|p| LightRecord { id: p.id })
                .collect(),
            sources: rows
                .sources
                .iter()
                .map(|s| LightRecord { id: s.id })
                .collect(),
            repositories: rows
                .repositories
                .iter()
                .map(|r| LightRecord { id: r.id })
                .collect(),
            source_repositories: rows
                .source_repositories
                .iter()
                .map(|l| LightSourceRepository {
                    id: l.id,
                    source_id: l.source_id,
                    repository_id: l.repository_id,
                })
                .collect(),
            citations: rows.citations.iter().map(LightCitation::of).collect(),
            media: rows.media.iter().map(LightMedia::of).collect(),
            media_links: rows.media_links.iter().map(LightMediaLink::of).collect(),
            vignettes: rows.vignettes.iter().map(LightVignette::of).collect(),
            notes: rows.notes.iter().map(LightNote::of).collect(),
            gedcom_kept: kept.iter().map(LightKept::of).collect(),
            withheld_persons: Vec::new(),
        }
    }

    /// The ids of each table, in the order [`Cut`] keeps their filters.
    fn ids(&self) -> Ids {
        fn of<T>(rows: &[T], id: impl Fn(&T) -> Uuid) -> Vec<Uuid> {
            rows.iter().map(id).collect()
        }
        Ids([
            of(&self.persons, |r| r.id),
            of(&self.families, |r| r.id),
            of(&self.family_spouses, |r| r.id),
            of(&self.family_children, |r| r.id),
            of(&self.events, |r| r.id),
            of(&self.event_witnesses, |r| r.id),
            of(&self.places, |r| r.id),
            of(&self.sources, |r| r.id),
            of(&self.repositories, |r| r.id),
            of(&self.source_repositories, |r| r.id),
            of(&self.citations, |r| r.id),
            of(&self.media, |r| r.id),
            of(&self.media_links, |r| r.id),
            of(&self.vignettes, |r| r.id),
            of(&self.notes, |r| r.id),
            of(&self.gedcom_kept, |r| r.id),
        ])
    }
}

/// The rows of one table a cut keeps.
#[derive(Debug, Default)]
enum Filter {
    /// Every row.
    #[default]
    All,
    /// These rows alone.
    Keep(HashSet<Uuid>),
    /// Every row but these.
    Drop(HashSet<Uuid>),
}

impl Filter {
    /// The filter keeping `kept` of the rows `read`, as the fewer ids.
    fn of(read: &[Uuid], kept: Vec<Uuid>) -> Self {
        if kept.len() == read.len() {
            return Self::All;
        }
        let kept: HashSet<Uuid> = kept.into_iter().collect();
        if kept.len() <= read.len() - kept.len() {
            return Self::Keep(kept);
        }
        Self::Drop(
            read.iter()
                .copied()
                .filter(|id| !kept.contains(id))
                .collect(),
        )
    }

    fn keeps(&self, id: Uuid) -> bool {
        match self {
            Self::All => true,
            Self::Keep(kept) => kept.contains(&id),
            Self::Drop(dropped) => !dropped.contains(&id),
        }
    }
}

/// What an export leaves out and changes of the rows it reads.
#[derive(Debug, Default)]
pub(crate) struct Cut {
    /// Leave out the confidential notes.
    confidential: bool,
    /// The cut of the scopes and the person-level privacy options, when any
    /// applies.
    rows: Option<Box<RowCut>>,
}

/// The cut of the rows: a filter by table, in the order of
/// [`Skeleton::ids`], and the changes made to the rows kept.
#[derive(Debug, Default)]
struct RowCut {
    filters: [Filter; TABLES],
    /// The persons whose names are written: those a scope keeps and the
    /// tree's "Who am I?"; every person's without a scope.
    named: Option<HashSet<Uuid>>,
    /// The placeholders, whose names are left out, and those of them
    /// excluded from sharing.
    stubs: HashSet<Uuid>,
    excluded: HashSet<Uuid>,
    /// Whether a placeholder carries the initials of its name.
    initials: bool,
    untagged_persons: HashSet<Uuid>,
    cleared_portraits: HashSet<Uuid>,
    untagged_families: HashSet<Uuid>,
    withheld: Vec<Uuid>,
}

/// The tables of [`RowCut::filters`].
#[derive(Debug, Clone, Copy)]
pub(crate) enum Table {
    Person,
    Family,
    FamilySpouse,
    FamilyChild,
    Event,
    EventWitness,
    Place,
    Source,
    Repository,
    SourceRepository,
    Citation,
    Media,
    MediaLink,
    Vignette,
    Note,
    Kept,
}

impl Cut {
    /// The cut of tree `tree` an export makes: of the scopes' persons
    /// `scopes`, one list per scope, and of the `privacy` options, the
    /// persons excluded from sharing `excluded`, over `skeleton`, the links
    /// of the tree, which the caller reads when the cut reads them
    /// ([`Cut::reads_links`]).
    pub(super) fn of(
        tree: &Tree,
        scopes: &[Vec<Uuid>],
        privacy: ExportPrivacy,
        excluded: &HashSet<Uuid>,
        skeleton: Option<Skeleton>,
    ) -> Self {
        let confidential = privacy.leave_out_confidential;
        let Some(mut skeleton) = skeleton.filter(|_| Self::reads_links(scopes, privacy)) else {
            return Self {
                confidential,
                rows: None,
            };
        };
        let read = skeleton.ids();
        for persons in scopes {
            export_scope::cut_to(&mut skeleton, persons);
        }
        let named = (!scopes.is_empty()).then(|| {
            skeleton
                .persons
                .iter()
                .map(|p| p.id)
                .chain(tree.self_person_id)
                .collect()
        });
        let stubs = export_privacy::apply(&mut skeleton, tree, privacy, excluded);
        let kept = skeleton.ids();
        let Ids(read) = read;
        let Ids(kept) = kept;
        let mut filters: [Filter; TABLES] = Default::default();
        for ((filter, read), kept) in filters.iter_mut().zip(&read).zip(kept) {
            *filter = Filter::of(read, kept);
        }
        let rows = RowCut {
            filters,
            named,
            initials: stubs.display == HiddenDisplay::Initials,
            stubs: stubs.persons,
            excluded: stubs.excluded,
            untagged_persons: skeleton
                .persons
                .iter()
                .filter(|p| p.tags_cleared)
                .map(|p| p.id)
                .collect(),
            cleared_portraits: skeleton
                .persons
                .iter()
                .filter(|p| p.portrait_cleared)
                .map(|p| p.id)
                .collect(),
            untagged_families: skeleton
                .families
                .iter()
                .filter(|f| f.tags_cleared)
                .map(|f| f.id)
                .collect(),
            withheld: skeleton.withheld_persons,
        };
        Self {
            confidential,
            rows: Some(Box::new(rows)),
        }
    }

    /// Whether the cut of `scopes` and `privacy` reads the links of the
    /// tree ([`Skeleton`]): a scope or a person-level privacy option.
    pub(super) fn reads_links(scopes: &[Vec<Uuid>], privacy: ExportPrivacy) -> bool {
        !scopes.is_empty() || privacy.leave_out_private || privacy.leave_out_excluded
    }

    /// Whether the export keeps row `id` of `table`.
    pub(super) fn keeps(&self, table: Table, id: Uuid) -> bool {
        self.rows
            .as_ref()
            .is_none_or(|rows| rows.filters[table as usize].keeps(id))
    }

    /// Whether the export keeps `note`.
    pub(super) fn keeps_note(&self, note: &oxidgene_core::types::Note) -> bool {
        !(self.confidential && note.confidential) && self.keeps(Table::Note, note.id)
    }

    /// The persons written as placeholders.
    pub(super) fn withheld(&self) -> &[Uuid] {
        self.rows.as_ref().map_or(&[], |rows| &rows.withheld)
    }

    /// Leave out of `kept` the rows the cut leaves out.
    pub(super) fn apply_kept(&self, kept: &mut Vec<GedcomKept>) {
        kept.retain(|row| self.keeps(Table::Kept, row.id));
    }

    /// Cut `rows`, a page an export reads, down to what it writes, and make
    /// the changes the privacy options make: the placeholders' names, tags
    /// and portraits.
    pub(super) fn apply(&self, rows: &mut TreeRecords) {
        if self.confidential {
            rows.notes.retain(|note| !note.confidential);
        }
        let Some(cut) = &self.rows else {
            return;
        };
        let keeps = |table: Table, id: Uuid| cut.filters[table as usize].keeps(id);
        rows.persons.retain(|p| keeps(Table::Person, p.id));
        for person in &mut rows.persons {
            cut.change(person);
        }
        let initials = if cut.initials {
            export_privacy::initials_of_stubs(&rows.person_names, &cut.stubs, &cut.excluded)
        } else {
            Vec::new()
        };
        rows.person_names.retain(|name| {
            cut.named
                .as_ref()
                .is_none_or(|named| named.contains(&name.person_id))
                && !cut.stubs.contains(&name.person_id)
        });
        rows.person_names.extend(initials);
        rows.families.retain(|f| keeps(Table::Family, f.id));
        for family in &mut rows.families {
            if cut.untagged_families.contains(&family.id) {
                family.tags.clear();
            }
        }
        rows.family_spouses
            .retain(|l| keeps(Table::FamilySpouse, l.id));
        rows.family_children
            .retain(|l| keeps(Table::FamilyChild, l.id));
        rows.events.retain(|e| keeps(Table::Event, e.id));
        rows.event_witnesses
            .retain(|w| keeps(Table::EventWitness, w.id));
        rows.places.retain(|p| keeps(Table::Place, p.id));
        rows.sources.retain(|s| keeps(Table::Source, s.id));
        rows.repositories.retain(|r| keeps(Table::Repository, r.id));
        rows.source_repositories
            .retain(|l| keeps(Table::SourceRepository, l.id));
        rows.citations.retain(|c| keeps(Table::Citation, c.id));
        rows.media.retain(|m| keeps(Table::Media, m.id));
        rows.media_links.retain(|l| keeps(Table::MediaLink, l.id));
        rows.vignettes.retain(|v| keeps(Table::Vignette, v.id));
        rows.notes.retain(|n| keeps(Table::Note, n.id));
    }
}

impl RowCut {
    /// What the privacy options change of `person`, kept.
    fn change(&self, person: &mut Person) {
        if self.untagged_persons.contains(&person.id) {
            person.tags.clear();
        }
        if self.cleared_portraits.contains(&person.id) {
            person.portrait_media_id = None;
            person.portrait_vignette_id = None;
        }
    }
}
