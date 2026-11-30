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
//! whichever are fewer. The skeleton is read only when a scope or a
//! person-level privacy option applies; dropped once the cut is decided.

use std::collections::HashSet;

use oxidgene_core::OxidGeneError;
use oxidgene_core::enums::{EventType, HiddenDisplay, Privacy};
use oxidgene_core::privacy::{EventFacts, YearSpan};
use oxidgene_core::types::{GedcomKept, KeptEntityKind, Person, Tree};
use oxidgene_db::repo::{ExportAnchor, ExportRepo};
use sea_orm::DatabaseConnection;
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
    /// The skeleton of tree `tree_id`, read `page` rows at a time.
    async fn read(
        db: &DatabaseConnection,
        tree_id: Uuid,
        page: u64,
    ) -> Result<Self, OxidGeneError> {
        let mut skeleton = Self::default();
        skeleton.read_lineage(db, tree_id, page).await?;
        skeleton.read_events(db, tree_id, page).await?;
        skeleton.read_documentation(db, tree_id, page).await?;
        skeleton.read_media(db, tree_id, page).await?;
        let mut after = None;
        loop {
            let rows = ExportRepo::kept_page(db, tree_id, after, page).await?;
            let Some(last) = rows.last() else { break };
            after = Some(last.id);
            skeleton
                .gedcom_kept
                .extend(rows.iter().map(|row| LightKept {
                    id: row.id,
                    entity_kind: row.entity_kind,
                    entity_id: row.entity_id,
                }));
        }
        Ok(skeleton)
    }

    /// The persons with their child links, the families and the spouse
    /// links.
    async fn read_lineage(
        &mut self,
        db: &DatabaseConnection,
        tree_id: Uuid,
        page: u64,
    ) -> Result<(), OxidGeneError> {
        let mut after = None;
        loop {
            let rows = ExportRepo::persons_page(db, tree_id, after, page).await?;
            let Some(last) = rows.last() else { break };
            after = Some(last.id);
            let ids: Vec<Uuid> = rows.iter().map(|p| p.id).collect();
            for link in ExportRepo::family_children(db, false, &ids).await? {
                self.family_children.push(LightLink {
                    id: link.id,
                    family_id: link.family_id,
                    person_id: link.person_id,
                });
            }
            self.persons.extend(rows.iter().map(|p| LightPerson {
                id: p.id,
                privacy: p.privacy,
                portrait_media_id: p.portrait_media_id,
                portrait_vignette_id: p.portrait_vignette_id,
                tags_cleared: false,
                portrait_cleared: false,
            }));
        }
        let mut after = None;
        loop {
            let rows = ExportRepo::families_page(db, tree_id, after, page).await?;
            let Some(last) = rows.last() else { break };
            after = Some(last.id);
            self.families.extend(rows.iter().map(|f| LightFamily {
                id: f.id,
                privacy: f.privacy,
                tags_cleared: false,
            }));
        }
        let mut after = None;
        loop {
            let rows = ExportRepo::family_spouses_page(db, tree_id, after, page).await?;
            let Some(last) = rows.last() else { break };
            after = Some(last.id);
            self.family_spouses.extend(rows.iter().map(|l| LightLink {
                id: l.id,
                family_id: l.family_id,
                person_id: l.person_id,
            }));
        }
        // Read by person, the child links come in no order of their ids.
        self.family_children.sort_by_key(|link| link.id);
        Ok(())
    }

    /// The events with their witnesses, and the places.
    async fn read_events(
        &mut self,
        db: &DatabaseConnection,
        tree_id: Uuid,
        page: u64,
    ) -> Result<(), OxidGeneError> {
        let mut after = None;
        loop {
            let rows = ExportRepo::events_page(db, tree_id, after, page).await?;
            let Some(last) = rows.last() else { break };
            after = Some(last.id);
            let ids: Vec<Uuid> = rows.iter().map(|e| e.id).collect();
            for witness in ExportRepo::witnesses(db, true, &ids).await? {
                self.event_witnesses.push(LightWitness {
                    id: witness.id,
                    event_id: witness.event_id,
                    person_id: witness.person_id,
                });
            }
            self.events.extend(rows.iter().map(|e| LightEvent {
                id: e.id,
                person_id: e.person_id,
                family_id: e.family_id,
                place_id: e.place_id,
                event_type: e.event_type,
                span: YearSpan::of_event(e),
            }));
        }
        self.event_witnesses.sort_by_key(|witness| witness.id);
        let mut after = None;
        loop {
            let ids = ExportRepo::place_ids(db, tree_id, after, page).await?;
            let Some(last) = ids.last() else { break };
            after = Some(*last);
            self.places
                .extend(ids.into_iter().map(|id| LightRecord { id }));
        }
        Ok(())
    }

    /// The sources with their repository links, the repositories, the
    /// citations and the notes.
    async fn read_documentation(
        &mut self,
        db: &DatabaseConnection,
        tree_id: Uuid,
        page: u64,
    ) -> Result<(), OxidGeneError> {
        let mut after = None;
        loop {
            let ids = ExportRepo::source_ids(db, tree_id, after, page).await?;
            let Some(last) = ids.last() else { break };
            after = Some(*last);
            for link in ExportRepo::source_repositories(db, &ids).await? {
                self.source_repositories.push(LightSourceRepository {
                    id: link.id,
                    source_id: link.source_id,
                    repository_id: link.repository_id,
                });
            }
            self.sources
                .extend(ids.into_iter().map(|id| LightRecord { id }));
        }
        self.source_repositories.sort_by_key(|link| link.id);
        let mut after = None;
        loop {
            let ids = ExportRepo::repository_ids(db, tree_id, after, page).await?;
            let Some(last) = ids.last() else { break };
            after = Some(*last);
            self.repositories
                .extend(ids.into_iter().map(|id| LightRecord { id }));
        }
        let mut after = None;
        loop {
            let rows = ExportRepo::citations_page(db, tree_id, after, page).await?;
            let Some(last) = rows.last() else { break };
            after = Some(last.id);
            self.citations.extend(rows.iter().map(|c| LightCitation {
                id: c.id,
                source_id: c.source_id,
                person_id: c.person_id,
                family_id: c.family_id,
                event_id: c.event_id,
            }));
        }
        let mut after = None;
        loop {
            let rows = ExportRepo::notes_page(db, tree_id, after, page).await?;
            let Some(last) = rows.last() else { break };
            after = Some(last.id);
            self.notes.extend(rows.iter().map(|n| LightNote {
                id: n.id,
                person_id: n.person_id,
                family_id: n.family_id,
                event_id: n.event_id,
                source_id: n.source_id,
                media_id: n.media_id,
                repository_id: n.repository_id,
                shared_group: n.shared_group,
                confidential: n.confidential,
            }));
        }
        Ok(())
    }

    /// The media with their links and crops.
    async fn read_media(
        &mut self,
        db: &DatabaseConnection,
        tree_id: Uuid,
        page: u64,
    ) -> Result<(), OxidGeneError> {
        let mut after = None;
        loop {
            let rows = ExportRepo::media_page(db, tree_id, after, page).await?;
            let Some(last) = rows.last() else { break };
            after = Some(last.id);
            let ids: Vec<Uuid> = rows.iter().map(|m| m.id).collect();
            for link in ExportRepo::media_links(db, ExportAnchor::Media, &ids).await? {
                self.media_links.push(LightMediaLink {
                    id: link.id,
                    media_id: link.media_id,
                    person_id: link.person_id,
                    family_id: link.family_id,
                    event_id: link.event_id,
                    source_id: link.source_id,
                });
            }
            for crop in ExportRepo::vignettes(db, ExportAnchor::Media, &ids).await? {
                self.vignettes.push(LightVignette {
                    id: crop.id,
                    media_id: crop.media_id,
                    person_id: crop.person_id,
                    event_id: crop.event_id,
                });
            }
            self.media.extend(rows.iter().map(|m| LightMedia {
                id: m.id,
                parent_media_id: m.parent_media_id,
                place_id: m.place_id,
                privacy: m.privacy,
            }));
        }
        self.media_links.sort_by_key(|link| link.id);
        self.vignettes.sort_by_key(|crop| crop.id);
        Ok(())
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
    /// persons excluded from sharing `excluded`. The tree's links are read
    /// `page` rows at a time when anything but the confidential notes is
    /// left out.
    pub(super) async fn plan(
        db: &DatabaseConnection,
        tree: &Tree,
        scopes: &[Vec<Uuid>],
        privacy: ExportPrivacy,
        excluded: &HashSet<Uuid>,
        page: u64,
    ) -> Result<Self, OxidGeneError> {
        let confidential = privacy.leave_out_confidential;
        let persons_cut =
            !scopes.is_empty() || privacy.leave_out_private || privacy.leave_out_excluded;
        if !persons_cut {
            return Ok(Self {
                confidential,
                rows: None,
            });
        }
        let mut skeleton = Skeleton::read(db, tree.id, page).await?;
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
        Ok(Self {
            confidential,
            rows: Some(Box::new(rows)),
        })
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
