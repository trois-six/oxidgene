//! How the tree-wide computations — statistics, anomalies, potential
//! duplicates — read a tree (docs/architecture.md §4.1, "Tree-wide reads").
//!
//! Each folds over pages of the projections of the persons its viewer
//! sees, in person order. The set the tree cache keeps — or reads whole and
//! keeps, when it fits the budget — comes as one page sharing the cache's
//! projections, never copied. A tree whose projections the cache would not
//! keep comes a page of rows at a time from one read transaction, each page
//! redacted for the viewer as the whole set is, then handed to the
//! computation and dropped: what the computation keeps of a page is all
//! that outlives it. The computation itself is the same either way.

use std::sync::Arc;

use oxidgene_core::OxidGeneError;
use oxidgene_core::projection::{PersonProfile, ProfileEvent};
use oxidgene_core::redaction::Redaction;
use uuid::Uuid;

use crate::profile::{PagedProjections, ProfileService, TreeProjections};
use crate::service::redacted::{shown_profiles, shown_rows};
use crate::tree_cache::TreeProfiles;

/// A page of a tree's projections, in person order.
pub enum Page {
    /// Projections the tree cache's set shares.
    Shared(Vec<Arc<PersonProfile>>),
    /// Projections read for this page alone.
    Owned(Vec<PersonProfile>),
}

impl Page {
    /// The page's projections, in order.
    #[must_use]
    pub fn profiles(&self) -> Vec<&PersonProfile> {
        match self {
            Self::Shared(persons) => persons.iter().map(|person| &**person).collect(),
            Self::Owned(persons) => persons.iter().collect(),
        }
    }
}

/// The projections a computation keeps of the pages it reads, in their
/// order: the shared ones as they are, an owned page's with what the
/// computation never reads dropped first ([`Self::add`]).
#[derive(Debug, Default)]
pub struct Gathered(Vec<Arc<PersonProfile>>);

impl Gathered {
    /// Keep `page`: shared projections as they are, owned ones passed
    /// through `slim`, which drops what the computation does not read.
    pub fn add(&mut self, page: Page, slim: impl Fn(PersonProfile) -> PersonProfile) {
        match page {
            Page::Shared(persons) => self.0.extend(persons),
            Page::Owned(persons) => self
                .0
                .extend(persons.into_iter().map(|person| Arc::new(slim(person)))),
        }
    }

    /// The projections kept, in the order of the pages.
    #[must_use]
    pub fn into_profiles(self) -> Vec<Arc<PersonProfile>> {
        self.0
    }
}

/// `profiles` as a computation gathers them from a tree read by pages of
/// `rows`: in person order, each passed through `slim`. What the tests
/// compare with the projections held whole.
#[cfg(test)]
pub(crate) fn gathered_in_pages(
    profiles: &[&PersonProfile],
    rows: usize,
    slim: impl Fn(PersonProfile) -> PersonProfile,
) -> Vec<Arc<PersonProfile>> {
    let mut sorted: Vec<PersonProfile> = profiles.iter().map(|p| (*p).clone()).collect();
    sorted.sort_by_key(|profile| profile.person_id);
    let mut gathered = Gathered::default();
    for page in sorted.chunks(rows) {
        gathered.add(Page::Owned(page.to_vec()), &slim);
    }
    gathered.into_profiles()
}

/// `profile` less what none of the tree-wide computations reads: its other
/// names, its portrait, the tags other than `tag` (the one a computation
/// is limited to, if any), the names its links repeat of its relatives,
/// and the tags of its events.
#[must_use]
pub fn without_unread(mut profile: PersonProfile, tag: Option<Uuid>) -> PersonProfile {
    profile.other_names = Vec::new();
    profile.primary_media = None;
    profile.tags.retain(|carried| Some(carried.id) == tag);
    if let Some(link) = &mut profile.family_as_child {
        link.father_display_name = None;
        link.father_surname = None;
        link.father_given_names = None;
        link.mother_display_name = None;
        link.mother_surname = None;
        link.mother_given_names = None;
    }
    for link in &mut profile.families_as_spouse {
        link.spouse_display_name = None;
        link.spouse_surname = None;
        link.spouse_given_names = None;
    }
    for event in events_mut(&mut profile) {
        event.tags = Vec::new();
    }
    profile
}

/// Every event a projection holds: its own, then those of its unions.
pub fn events_mut(profile: &mut PersonProfile) -> impl Iterator<Item = &mut ProfileEvent> {
    profile
        .birth
        .iter_mut()
        .chain(profile.death.iter_mut())
        .chain(profile.baptism.iter_mut())
        .chain(profile.burial.iter_mut())
        .chain(profile.other_events.iter_mut())
        .chain(
            profile
                .families_as_spouse
                .iter_mut()
                .flat_map(|link| link.events.iter_mut()),
        )
}

/// A tree read by a tree-wide computation, as one viewer sees it.
pub struct TreeRead<'a> {
    source: Source<'a>,
    redaction: Arc<Redaction>,
}

enum Source<'a> {
    /// The persons the viewer sees, of the set the cache keeps.
    Whole(Arc<TreeProfiles>),
    Paged(PagedProjections<'a>),
}

impl<'a> TreeRead<'a> {
    /// Tree `tree_id` as `redaction`'s viewer sees it: whole when the
    /// cache keeps its projections or would, a page at a time otherwise
    /// ([`ProfileService::tree_projections`]).
    ///
    /// A tree read by pages holds a connection of the read pool until it
    /// is dropped: the caller reads anything else before opening it or
    /// after dropping it.
    pub async fn open(
        profiles: &'a ProfileService,
        tree_id: Uuid,
        redaction: &Arc<Redaction>,
    ) -> Result<Self, OxidGeneError> {
        let source = match profiles.tree_projections(tree_id).await? {
            TreeProjections::Whole(set) => Source::Whole(shown_profiles(redaction, set)),
            TreeProjections::Paged(paged) => Source::Paged(paged),
        };
        Ok(Self {
            source,
            redaction: Arc::clone(redaction),
        })
    }

    /// How many persons a computation asks for at once ([`Self::persons`]):
    /// a page's worth when the tree is read by pages, every one otherwise.
    #[must_use]
    pub fn batch_rows(&self) -> usize {
        match &self.source {
            Source::Whole(_) => usize::MAX,
            Source::Paged(paged) => usize::try_from(paged.rows()).unwrap_or(usize::MAX),
        }
    }

    /// Fold `step` over the tree's pages from `state`, each step on the
    /// blocking pool, and return the state it ends in. A tree is folded
    /// over once: a second fold of a tree read by pages finds none left.
    pub async fn fold<S, F>(&mut self, state: S, step: F) -> Result<S, OxidGeneError>
    where
        S: Send + 'static,
        F: Fn(&mut S, Page) + Send + Sync + 'static,
    {
        let step = Arc::new(step);
        let mut state = state;
        match &mut self.source {
            Source::Whole(set) => {
                let page = Page::Shared(set.to_vec());
                let span = tracing::info_span!("tree.page", person.count = set.len());
                crate::service::blocking::run(span, move || {
                    step(&mut state, page);
                    state
                })
                .await
            }
            Source::Paged(paged) => {
                while let Some(rows) = paged.next_rows().await? {
                    let redaction = Arc::clone(&self.redaction);
                    let step = Arc::clone(&step);
                    let span = tracing::info_span!("profile.page", person.count = rows.len());
                    state = crate::service::blocking::run(span, move || {
                        let decoded = rows.decode()?;
                        let page = shown_rows(&redaction, decoded.into_iter().map(|(p, _)| p));
                        step(&mut state, Page::Owned(page));
                        Ok::<_, OxidGeneError>(state)
                    })
                    .await??;
                }
                Ok(state)
            }
        }
    }

    /// The projections of those of `person_ids` the viewer sees, as the
    /// pages hold them.
    pub async fn persons(&self, person_ids: &[Uuid]) -> Result<Page, OxidGeneError> {
        match &self.source {
            Source::Whole(set) => Ok(Page::Shared(
                person_ids
                    .iter()
                    .filter_map(|id| set.shared(id))
                    .cloned()
                    .collect(),
            )),
            Source::Paged(paged) => {
                let found = paged.persons(person_ids).await?;
                Ok(Page::Owned(shown_rows(&self.redaction, found)))
            }
        }
    }
}
