//! Linking a tree to the user's Geneanet tree (docs/geneanet-sync.md §5).
//!
//! The export is the whole remote tree, read without a request and
//! imported in memory as a `.gw` import would write it, so that both sides
//! are gathered the same way ([`super::records`]). The window gives the
//! starting cursors and the tree's place format. Each person of the export
//! is matched to a person of the tree by the identity an import recorded,
//! else by their key with the same years and parents, else by their place
//! among the families; the reader settles what stays unmatched, and the
//! link records the identities, the base and the cursors.

use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::NaiveDate;
use oxidgene_contract::geneanet_sync::{
    GeneanetAnswer, GeneanetLinkChoices, GeneanetLinkProposal, GeneanetLinkStart,
    GeneanetRequestKind, GeneanetStep, GeneanetSyncFailure, GeneanetSyncPhase, GeneanetUnmatched,
};
use oxidgene_core::access::ViewerContext;
use oxidgene_core::enums::SpouseRole;
use oxidgene_core::error::OxidGeneError;
use oxidgene_core::history::{AuditAction, AuditEntity};
use oxidgene_core::id::Id;
use oxidgene_core::types::{FamilySpouse, MediaLink};
use oxidgene_db::entities::sea_enums::GeneanetBaseKind;
use oxidgene_db::repo::{
    GeneanetBase, GeneanetIdentity, GeneanetLink, GeneanetRecord, GeneanetRepo, HistoryCursor,
    MediaLinkRepo,
};
use oxidgene_db::sea_orm::ConnectionTrait;
use oxidgene_geneanet::key::RemoteKey;
use oxidgene_geneanet::script::HistoryFeed;
use oxidgene_geneanet::sync::canonical::{self, GwPerson, GwRef};
use oxidgene_geneanet::sync::history::{self, EditEntry, MediaEntry, Page, Scan, Step};
use oxidgene_geneanet::sync::proto::write;
use oxidgene_geneanet::sync::rename::{self, Candidate, Neighbours, Renamed};
use oxidgene_geneanet::sync::{local, request};
use uuid::Uuid;

use super::apply::{Refs, Writer};
use super::records::{Index, TreeRecords, life_years};
use super::{
    Conversation, LANGUAGE, SYNC_CATEGORY, SyncContext, answer_failure, failed, sync_details,
};
use crate::profile::{ProfileService, invalidation};
use crate::service::history::Change;
use crate::service::scope::{begin_tree_write, commit_tx};

/// What one request of a link asked.
enum Ask {
    Page(HistoryFeed),
    Config,
}

/// A link under way.
pub(super) struct LinkSession {
    base: String,
    /// The export, as a `.gw` import of it would write it.
    remote: TreeRecords,
    /// The GeneWeb key of each person of the export who has one.
    keys: HashMap<Uuid, String>,
    editing: Scan<EditEntry>,
    media: Scan<MediaEntry>,
    /// The day of the export, when its name gives it and the link reads
    /// Geneanet's changes since (§5).
    since: Option<NaiveDate>,
    place_format: Option<String>,
    conversation: Conversation<Ask>,
    matching: Option<Matching>,
    /// Whether the tree is linked again after its Geneanet tree was
    /// replaced (docs/geneanet-sync.md §9.2).
    relink: bool,
}

/// What the matching found.
struct Matching {
    /// Export person → tree person.
    pairs: HashMap<Uuid, Uuid>,
    /// The tree's persons Geneanet identifies on its media outside its
    /// tree, kept local at the link.
    outside: HashSet<Uuid>,
    proposal: GeneanetLinkProposal,
}

impl LinkSession {
    pub(super) async fn start(
        tree_id: Uuid,
        start: GeneanetLinkStart,
        relink: bool,
    ) -> Result<(Self, GeneanetStep), OxidGeneError> {
        let bytes = export_bytes(&start.gw_base64)?;
        // The day of the export, which Geneanet's name for it gives: what
        // changed on Geneanet since is read at the first sync. A link after
        // a replacement takes a fresh export, and the replacement's own
        // entries are not changes (§9.2).
        let since = history::export_name(&start.file_name)
            .filter(|name| !relink && name.base == start.base)
            .map(|name| name.day);
        let (remote, keys, _) = read_export(tree_id, bytes, start.file_name.clone()).await?;
        let call = request::Base {
            name: start.base.clone(),
            lang: LANGUAGE.to_owned(),
            sosa_reference: start.sosa_reference,
        };
        let mut session = Self::new(start.base, remote, keys, since, relink);
        for feed in [HistoryFeed::Editing, HistoryFeed::Media] {
            session.ask_page(feed, 0);
        }
        session
            .conversation
            .saisie(Ask::Config, &call.read_config());
        let step = session
            .conversation
            .step(GeneanetSyncPhase::Histories, 0, 0);
        Ok((session, step))
    }

    fn new(
        base: String,
        remote: TreeRecords,
        keys: HashMap<Uuid, String>,
        since: Option<NaiveDate>,
        relink: bool,
    ) -> Self {
        Self {
            base,
            remote,
            keys,
            editing: Scan::new(None, history::PAGE_SIZE),
            media: Scan::new(None, history::PAGE_SIZE),
            since,
            place_format: None,
            conversation: Conversation::default(),
            matching: None,
            relink,
        }
    }

    /// The tree's matching against the export, as it stands on `db`.
    async fn match_tree(
        &self,
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<Matching, OxidGeneError> {
        let tree = TreeRecords::load(db, tree_id).await?;
        let identities = GeneanetRepo::identities_in_tree(db, tree_id).await?;
        let outside = outside_of(db, &tree, &identities).await?;
        Ok(self.match_persons(&tree, &identities, outside))
    }

    fn ask_page(&mut self, feed: HistoryFeed, offset: u32) {
        let url = feed.page_url(&self.base, history::PAGE_SIZE, offset);
        self.conversation
            .ask(Ask::Page(feed), GeneanetRequestKind::History, url, None);
    }

    pub(super) fn proposal(&self) -> Option<GeneanetLinkProposal> {
        self.matching.as_ref().map(|m| m.proposal.clone())
    }

    pub(super) async fn answer(
        &mut self,
        context: &SyncContext<'_>,
        tree_id: Uuid,
        answers: Vec<GeneanetAnswer>,
    ) -> Result<GeneanetStep, OxidGeneError> {
        for answer in answers {
            let Some(ask) = self.conversation.take(answer.id) else {
                continue;
            };
            if let Some(failure) = answer_failure(&answer) {
                return Ok(failed(failure));
            }
            match ask {
                Ask::Page(feed) => {
                    let json = answer.data.as_deref().unwrap_or("");
                    let next = match feed {
                        HistoryFeed::Editing => serde_json::from_str::<Page<EditEntry>>(json)
                            .map(|page| self.editing.feed(page)),
                        HistoryFeed::Media => serde_json::from_str::<Page<MediaEntry>>(json)
                            .map(|page| self.media.feed(page)),
                    };
                    match next {
                        Ok(Step::Next { offset }) => self.ask_page(feed, offset),
                        Ok(Step::Done) => {}
                        Err(_) => return Ok(failed(GeneanetSyncFailure::Refused)),
                    }
                }
                Ask::Config => {
                    let Ok(config) = super::sync::decoded::<write::Config>(&answer) else {
                        return Ok(failed(GeneanetSyncFailure::Refused));
                    };
                    self.place_format = canonical::clean(Some(&config.gwf_place_format));
                }
            }
        }
        if !self.conversation.idle() {
            return Ok(self.conversation.step(GeneanetSyncPhase::Histories, 0, 0));
        }
        self.matching = Some(self.match_tree(context.db, tree_id).await?);
        Ok(self.conversation.step(GeneanetSyncPhase::Ready, 0, 0))
    }

    /// The export's persons in the canonical form, each naming the others
    /// by their key.
    fn remote_refs(&self) -> impl Fn(Uuid) -> GwRef + '_ {
        |person| {
            self.keys
                .get(&person)
                .map_or_else(|| GwRef(format!("@{person}")), |key| GwRef(key.clone()))
        }
    }

    fn match_persons(
        &self,
        tree: &TreeRecords,
        identities: &[GeneanetIdentity],
        outside: HashSet<Uuid>,
    ) -> Matching {
        let remote = Index::new(&self.remote);
        let local = Index::new(tree);
        let remote_refs = self.remote_refs();
        let remote_gw: HashMap<Uuid, GwPerson> = self
            .remote
            .persons
            .iter()
            .filter_map(|p| {
                let person = remote.local_person(p.id, &remote_refs)?;
                Some((p.id, local::person(&person)))
            })
            .collect();
        let local_refs = |person: Uuid| GwRef(format!("@{person}"));
        // A person identified outside the tree is not the namesake the
        // export may hold: the owner said so on Geneanet.
        let local_gw: HashMap<Uuid, GwPerson> = tree
            .persons
            .iter()
            .filter(|p| !outside.contains(&p.id))
            .filter_map(|p| {
                let person = local.local_person(p.id, &local_refs)?;
                Some((p.id, local::person(&person)))
            })
            .collect();

        let mut pairs: HashMap<Uuid, Uuid> = HashMap::new();
        let mut taken: HashSet<Uuid> = HashSet::new();
        // 1. The identity an import recorded.
        let mut by_identity: HashMap<&str, Vec<Uuid>> = HashMap::new();
        for identity in identities {
            if let (GeneanetRecord::Person(person), Some(key)) =
                (identity.record, identity.remote_key.as_deref())
            {
                by_identity.entry(key).or_default().push(person);
            }
        }
        let mut counts = [0u32; 3];
        for person in &self.remote.persons {
            let Some(key) = self.keys.get(&person.id) else {
                continue;
            };
            let free: Vec<Uuid> = by_identity
                .get(key.as_str())
                .map(|list| {
                    list.iter()
                        .copied()
                        .filter(|id| !taken.contains(id) && local_gw.contains_key(id))
                        .collect()
                })
                .unwrap_or_default();
            if let [one] = free.as_slice() {
                pairs.insert(person.id, *one);
                taken.insert(*one);
                counts[0] += 1;
            }
        }
        // 2. The folded key, with the same years and parents.
        let names = |gw: &GwPerson| name_key(&gw.surname, &gw.first_name);
        let mut by_name: HashMap<String, Vec<Uuid>> = HashMap::new();
        for (id, gw) in &local_gw {
            by_name.entry(names(gw)).or_default().push(*id);
        }
        let parents_of = |index: &Index<'_>, gw: &HashMap<Uuid, GwPerson>, person: Uuid| {
            let mut parents: Vec<String> = index
                .parents_of(person)
                .into_iter()
                .filter_map(|parent| gw.get(&parent).map(names))
                .collect();
            parents.sort();
            parents
        };
        let mut remote_ids: Vec<Uuid> = self.remote.persons.iter().map(|p| p.id).collect();
        remote_ids.sort();
        for id in &remote_ids {
            if pairs.contains_key(id) {
                continue;
            }
            let Some(gw) = remote_gw.get(id) else {
                continue;
            };
            let years = life_years(gw);
            let parents = parents_of(&remote, &remote_gw, *id);
            let fitting: Vec<Uuid> = by_name
                .get(&names(gw))
                .map(|list| {
                    list.iter()
                        .copied()
                        .filter(|candidate| !taken.contains(candidate))
                        .filter(|candidate| {
                            local_gw
                                .get(candidate)
                                .is_some_and(|l| life_years(l) == years)
                                && parents_of(&local, &local_gw, *candidate) == parents
                        })
                        .collect()
                })
                .unwrap_or_default();
            if let [one] = fitting.as_slice() {
                pairs.insert(*id, *one);
                taken.insert(*one);
                counts[1] += 1;
            }
        }
        // 3. The place among the families, and the couples of two unknown
        // spouses, as long as either finds more.
        loop {
            let found = self.match_structure(
                &remote, &local, &remote_gw, &local_gw, &mut pairs, &mut taken,
            ) + match_couples(
                &remote, &local, &remote_gw, &local_gw, &mut pairs, &mut taken,
            );
            if found == 0 {
                break;
            }
            counts[2] += found;
        }

        let remote_unmatched = remote_ids
            .iter()
            .filter(|id| !pairs.contains_key(id))
            .map(|id| GeneanetUnmatched {
                key: self.keys.get(id).cloned(),
                person_id: None,
                label: remote.label(*id),
            })
            .collect();
        let mut local_ids: Vec<Uuid> = tree.persons.iter().map(|p| p.id).collect();
        local_ids.sort();
        let local_unmatched = local_ids
            .into_iter()
            .filter(|id| !taken.contains(id) && !outside.contains(id))
            .map(|id| GeneanetUnmatched {
                key: None,
                person_id: Some(Id(id)),
                label: local.label(id),
            })
            .collect();
        Matching {
            pairs,
            proposal: GeneanetLinkProposal {
                outside_tree: u32::try_from(outside.len()).unwrap_or(u32::MAX),
                base: self.base.clone(),
                remote_count: u32::try_from(self.remote.persons.len()).unwrap_or(u32::MAX),
                by_identity: counts[0],
                by_key: counts[1],
                by_structure: counts[2],
                remote_unmatched,
                local_unmatched,
            },
            outside,
        }
    }

    /// One round of the structural matching (§6.3): an export person and a
    /// tree person with the same matched parents, spouses and children, sex
    /// and dates are one, when no other fits.
    fn match_structure(
        &self,
        remote: &Index<'_>,
        local: &Index<'_>,
        remote_gw: &HashMap<Uuid, GwPerson>,
        local_gw: &HashMap<Uuid, GwPerson>,
        pairs: &mut HashMap<Uuid, Uuid>,
        taken: &mut HashSet<Uuid>,
    ) -> u32 {
        let reverse: HashMap<Uuid, Uuid> = pairs.iter().map(|(r, l)| (*l, *r)).collect();
        let remote_ref = |person: Uuid| GwRef(format!("@{person}"));
        let local_ref = |person: Uuid| {
            GwRef(format!(
                "@{}",
                reverse.get(&person).copied().unwrap_or(person)
            ))
        };
        let neighbours =
            |index: &Index<'_>, person: Uuid, name: &dyn Fn(Uuid) -> GwRef| Neighbours {
                parents: index.parents_of(person).into_iter().map(name).collect(),
                spouses: index.partners_of(person).into_iter().map(name).collect(),
                children: index.offspring_of(person).into_iter().map(name).collect(),
            };
        let as_key = |id: Uuid| RemoteKey {
            n: id.to_string(),
            p: String::new(),
            oc: 0,
        };
        let gone: Vec<Candidate<'_>> = remote_gw
            .iter()
            .filter(|(id, _)| !pairs.contains_key(id))
            .map(|(id, person)| Candidate {
                key: as_key(*id),
                index: None,
                person,
                neighbours: neighbours(remote, *id, &remote_ref),
            })
            .collect();
        let new: Vec<Candidate<'_>> = local_gw
            .iter()
            .filter(|(id, _)| !taken.contains(id))
            .map(|(id, person)| Candidate {
                key: as_key(*id),
                index: None,
                person,
                neighbours: neighbours(local, *id, &local_ref),
            })
            .collect();
        let mut found = 0;
        for renamed in rename::match_renames(&gone, &new) {
            if let Renamed::Matched { gone, new } = renamed {
                let (Ok(remote_id), Ok(local_id)) = (gone.n.parse(), new.n.parse()) else {
                    continue;
                };
                if taken.insert(local_id) {
                    pairs.insert(remote_id, local_id);
                    found += 1;
                }
            }
        }
        found
    }

    /// Records the link (§5, step 4): creates in the tree the export's
    /// persons the reader did not match, and the families between persons
    /// of both; records every identity, the base of each pair — the one an
    /// import or an earlier link agreed on, with the export's record beside
    /// it as Geneanet's state to review, or else the export's record —, and
    /// the cursors.
    ///
    /// Linked again after a replacement of the Geneanet tree (§9.2), the
    /// tree first loses the synchronisation's state as an unlink drops it,
    /// and its whole base: the replaced tree agrees on nothing the old base
    /// says, and every pair takes the export's record.
    pub(super) async fn confirm(
        &self,
        viewer: &ViewerContext,
        context: &SyncContext<'_>,
        tree_id: Uuid,
        choices: &GeneanetLinkChoices,
    ) -> Result<(), OxidGeneError> {
        let Some(matching) = &self.matching else {
            return Err(OxidGeneError::Conflict(
                "the matching is not ready yet".to_owned(),
            ));
        };
        let txn = begin_tree_write(context.db, tree_id).await?;
        let replaced = GeneanetRepo::link(&txn, tree_id)
            .await?
            .map(|link| link.replaced_at.is_some());
        if replaced != self.relink.then_some(true) {
            return Err(OxidGeneError::Conflict(
                if self.relink {
                    "the tree's Geneanet tree is no longer being replaced"
                } else {
                    "the tree is already linked to a Geneanet tree"
                }
                .to_owned(),
            ));
        }
        // Another tree linked to the same account while this matching was
        // read: an account's one tree is linked to one tree at a time.
        if GeneanetRepo::link_of_base(&txn, &self.base)
            .await?
            .is_some_and(|other| other.tree_id != tree_id)
        {
            return Err(OxidGeneError::Conflict(
                "the Geneanet tree is already linked to another tree".to_owned(),
            ));
        }
        if self.relink {
            GeneanetRepo::unlink(&txn, tree_id).await?;
            GeneanetRepo::clear_base(&txn, tree_id).await?;
        }
        let tree = TreeRecords::load(&txn, tree_id).await?;
        let pending = self
            .write_link(
                viewer,
                context.profiles,
                &txn,
                tree_id,
                matching,
                choices,
                &tree,
            )
            .await?;
        pending.record(&txn).await?;
        commit_tx(txn).await
    }

    /// [`Self::confirm`]'s writes, on its transaction; the change history's
    /// entry to record.
    #[expect(
        clippy::too_many_arguments,
        reason = "the confirmation's own arguments and what it read for them"
    )]
    async fn write_link(
        &self,
        viewer: &ViewerContext,
        profiles: &ProfileService,
        txn: &impl ConnectionTrait,
        tree_id: Uuid,
        matching: &Matching,
        choices: &GeneanetLinkChoices,
        tree: &TreeRecords,
    ) -> Result<crate::service::history::PendingChange, OxidGeneError> {
        let local = Index::new(tree);
        let remote = Index::new(&self.remote);
        let pairs = self.final_pairs(matching, choices, &local)?;
        let family_pairs = pair_families(&remote, &local, &pairs);
        let named = families_to_name(&remote, &pairs, &family_pairs);
        let mut to_create: Vec<Uuid> = self
            .remote
            .persons
            .iter()
            .map(|p| p.id)
            .filter(|id| !pairs.contains_key(id))
            .collect();
        to_create.sort();
        let pending = Change::new(
            viewer,
            tree_id,
            AuditAction::Import,
            AuditEntity::Tree,
            tree_id,
        )
        .about_tree()
        .category(SYNC_CATEGORY)
        .details(sync_details(to_create.len()))
        .persons(named.iter().copied())
        .prepare(txn)
        .await?;

        let mut refs = Refs::default();
        for (remote_id, local_id) in &pairs {
            if let Some(key) = self.keys.get(remote_id) {
                refs.insert(key, *local_id);
            }
        }
        let mut writer = Writer::new(txn, tree_id, refs, &local);
        let created = self
            .create_persons(&mut writer, &remote, &local, &to_create, &pairs)
            .await?;
        let all_pairs: Vec<(Uuid, Uuid)> =
            pairs.iter().map(|(r, l)| (*r, *l)).chain(created).collect();
        let tree_person: HashMap<Uuid, Uuid> = all_pairs.iter().copied().collect();
        let (families, mut bases) = self
            .write_families(&mut writer, &remote, &local, &family_pairs, &tree_person)
            .await?;
        let local_only: HashSet<Uuid> = choices
            .local_only
            .iter()
            .map(|id| id.uuid())
            .chain(matching.outside.iter().copied())
            .collect();
        self.record_identities(txn, tree_id, tree, &all_pairs, &families, &local_only)
            .await?;
        bases.extend(self.person_bases(tree_id, &remote, &all_pairs, &tree_person));
        let existing = GeneanetRepo::base_of_tree(txn, tree_id).await?;
        let (inserts, rewrites) = keep_agreed_bases(&existing, bases);
        GeneanetRepo::save_base(txn, tree_id, &rewrites).await?;
        GeneanetRepo::insert_base(txn, &inserts).await?;
        self.save_link(txn, tree_id).await?;
        super::held::reconcile(txn, tree_id, None).await?;

        let touched: Vec<Uuid> = writer.touched.iter().copied().collect();
        let affected = invalidation::affected_persons_of_all(txn, &touched).await?;
        let refresh =
            oxidgene_core::collections::sorted_unique(affected.into_iter().chain(touched));
        profiles
            .invalidate_for_mutation(txn, tree_id, &refresh)
            .await?;
        writer.drop_unused(pending).await
    }

    /// The matching's pairs, with the reader's: export person → tree
    /// person.
    fn final_pairs(
        &self,
        matching: &Matching,
        choices: &GeneanetLinkChoices,
        local: &Index<'_>,
    ) -> Result<HashMap<Uuid, Uuid>, OxidGeneError> {
        let by_key: HashMap<&str, Uuid> = self
            .keys
            .iter()
            .map(|(id, key)| (key.as_str(), *id))
            .collect();
        let mut pairs = matching.pairs.clone();
        for manual in &choices.matches {
            let Some(remote_id) = by_key.get(manual.key.as_str()) else {
                continue;
            };
            let person = manual.person_id.uuid();
            if !local.has_person(person) {
                return Err(OxidGeneError::NotFound {
                    entity: "Person",
                    id: person,
                });
            }
            pairs.retain(|_, local_id| *local_id != person);
            pairs.insert(*remote_id, person);
        }
        Ok(pairs)
    }

    /// The export's persons as the link writes them, each named by their
    /// key; one GeneWeb names by no key (`? ?`), by the tree person it is
    /// paired with or created as (`tree_person`), as the tree's own records
    /// name it ([`Refs::of`](super::apply::Refs)).
    fn link_refs<'s>(
        &'s self,
        tree_person: &'s HashMap<Uuid, Uuid>,
    ) -> impl Fn(Uuid) -> GwRef + 's {
        move |person| match self.keys.get(&person) {
            Some(key) => GwRef(key.clone()),
            None => GwRef(format!(
                "@{}",
                tree_person.get(&person).copied().unwrap_or(person)
            )),
        }
    }

    /// An export person in the canonical form, as the link writes it.
    fn gw_of(
        &self,
        remote: &Index<'_>,
        id: Uuid,
        tree_person: &HashMap<Uuid, Uuid>,
    ) -> Option<GwPerson> {
        let refs = self.link_refs(tree_person);
        remote
            .local_person(id, &refs)
            .map(|person| local::person(&person))
    }

    /// Creates the export's persons the reader did not match: each
    /// created first, then written, so that every record names them.
    async fn create_persons<C: ConnectionTrait>(
        &self,
        writer: &mut Writer<'_, C>,
        remote: &Index<'_>,
        local: &Index<'_>,
        to_create: &[Uuid],
        pairs: &HashMap<Uuid, Uuid>,
    ) -> Result<Vec<(Uuid, Uuid)>, OxidGeneError> {
        let mut created = Vec::new();
        for id in to_create {
            let Some(record) = self.gw_of(remote, *id, pairs) else {
                continue;
            };
            let person = writer.create_person(&record).await?;
            created.push((*id, person));
            if let Some(key) = self.keys.get(id) {
                writer.refs.insert(key, person);
            }
        }
        let tree_person: HashMap<Uuid, Uuid> = pairs
            .iter()
            .map(|(r, l)| (*r, *l))
            .chain(created.iter().copied())
            .collect();
        for (remote_id, person) in &created {
            if let Some(record) = self.gw_of(remote, *remote_id, &tree_person) {
                writer.write_person(*person, local, &record).await?;
            }
        }
        Ok(created)
    }

    /// Writes the export's families the tree lacks; returns every family
    /// of the export's tree family, and their base rows.
    async fn write_families<C: ConnectionTrait>(
        &self,
        writer: &mut Writer<'_, C>,
        remote: &Index<'_>,
        local: &Index<'_>,
        family_pairs: &HashMap<Uuid, Uuid>,
        tree_person: &HashMap<Uuid, Uuid>,
    ) -> Result<(Vec<Uuid>, Vec<GeneanetBase>), OxidGeneError> {
        let refs = self.link_refs(tree_person);
        let mut families = Vec::new();
        let mut bases = Vec::new();
        for family in remote.family_ids() {
            let Some(record) = remote
                .local_family(family, &refs)
                .map(|f| local::family(&f))
            else {
                continue;
            };
            let local_id = match family_pairs.get(&family) {
                Some(id) => *id,
                None => {
                    let id = writer.create_family().await?;
                    writer.write_family(id, local, &record).await?;
                    id
                }
            };
            families.push(local_id);
            bases.push(base_row(
                writer.tree_id(),
                GeneanetBaseKind::Family,
                local_id,
                None,
                &record,
            ));
        }
        Ok((families, bases))
    }

    /// The base of every export person paired with a tree person.
    fn person_bases(
        &self,
        tree_id: Uuid,
        remote: &Index<'_>,
        pairs: &[(Uuid, Uuid)],
        tree_person: &HashMap<Uuid, Uuid>,
    ) -> Vec<GeneanetBase> {
        pairs
            .iter()
            .filter_map(|(remote_id, person)| {
                let record = self.gw_of(remote, *remote_id, tree_person)?;
                let key = self.keys.get(remote_id).cloned();
                Some(base_row(
                    tree_id,
                    GeneanetBaseKind::Person,
                    *person,
                    key,
                    &record,
                ))
            })
            .collect()
    }

    /// The identity of every tree person: an export person's key for each
    /// paired, none for the others, kept local or waiting to be created on
    /// Geneanet; and one per family of the export.
    async fn record_identities(
        &self,
        txn: &impl ConnectionTrait,
        tree_id: Uuid,
        tree: &TreeRecords,
        pairs: &[(Uuid, Uuid)],
        families: &[Uuid],
        local_only: &HashSet<Uuid>,
    ) -> Result<(), OxidGeneError> {
        let mut identity_of: HashMap<Uuid, GeneanetIdentity> = HashMap::new();
        for identity in GeneanetRepo::identities_in_tree(txn, tree_id).await? {
            if let GeneanetRecord::Person(person) = identity.record {
                identity_of.entry(person).or_insert(identity);
            }
        }
        let mut wanted: Vec<(Uuid, Option<String>, bool)> = pairs
            .iter()
            .map(|(remote_id, person)| (*person, self.keys.get(remote_id).cloned(), false))
            .collect();
        let linked: HashSet<Uuid> = pairs.iter().map(|(_, person)| *person).collect();
        wanted.extend(
            tree.persons
                .iter()
                .filter(|person| !linked.contains(&person.id))
                .map(|person| (person.id, None, local_only.contains(&person.id))),
        );
        let mut inserts = Vec::new();
        for (person, key, local_only) in wanted {
            match identity_of.remove(&person) {
                Some(identity) => {
                    let identity = GeneanetIdentity {
                        remote_index: identity.remote_index.filter(|_| key.is_some()),
                        remote_key: key,
                        local_only,
                        chosen: false,
                        ..identity
                    };
                    GeneanetRepo::update_identity(txn, &identity).await?;
                }
                None => inserts.push(GeneanetIdentity {
                    remote_key: key,
                    local_only,
                    ..GeneanetIdentity::new(tree_id, GeneanetRecord::Person(person))
                }),
            }
        }
        inserts.extend(
            families
                .iter()
                .map(|family| GeneanetIdentity::new(tree_id, GeneanetRecord::Family(*family))),
        );
        GeneanetRepo::insert_identities(txn, inserts).await
    }

    /// The link itself, its cursors the newest entries the window read, or
    /// the export's day when it is older (§5).
    async fn save_link(
        &self,
        txn: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<(), OxidGeneError> {
        let cursor = |cursor: Option<history::Cursor>| {
            cursor.map(|c| HistoryCursor {
                at: c.at,
                count: i32::try_from(c.count).unwrap_or(i32::MAX),
            })
        };
        // The writes are off again after a link; the user's choice about the
        // persons outside the tree is kept.
        let outside_tree = GeneanetRepo::link(txn, tree_id)
            .await?
            .is_some_and(|link| link.outside_tree);
        let (editing_since, media_since) = self.since.map(history::since_day).unzip();
        GeneanetRepo::save_link(
            txn,
            &GeneanetLink {
                tree_id,
                base: self.base.clone(),
                editing_cursor: cursor(history::link_cursor(
                    self.editing.clone().finish().cursor,
                    editing_since,
                )),
                media_cursor: cursor(history::link_cursor(
                    self.media.clone().finish().cursor,
                    media_since,
                )),
                local_cursor: None,
                synced_at: None,
                record_writes: false,
                place_format: self.place_format.clone(),
                replaced_at: None,
                outside_tree,
            },
        )
        .await
    }
}

/// The most a zipped export may unpack to: many times the largest tree.
const EXPORT_MAX: u64 = 512 * 1024 * 1024;

/// The `.gw` file of an export given in base64, taken out of the ZIP
/// archive Geneanet downloads it in when it is one.
fn export_bytes(encoded: &str) -> Result<Vec<u8>, OxidGeneError> {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded.as_bytes())
        .map_err(|_| OxidGeneError::Validation("the export is not base64".to_owned()))?;
    if bytes.starts_with(b"PK\x03\x04") {
        unzipped(bytes).ok_or_else(|| {
            OxidGeneError::Validation("the archive holds no readable .gw file".to_owned())
        })
    } else {
        Ok(bytes)
    }
}

/// The first `.gw` file of a ZIP archive.
fn unzipped(archive: Vec<u8>) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(archive)).ok()?;
    let named_gw = |archive: &mut zip::ZipArchive<_>, at: usize| {
        let file = archive.by_index(at).ok()?;
        let name = file.name().ok()?;
        let extension = std::path::Path::new(name.as_ref()).extension()?;
        extension.eq_ignore_ascii_case("gw").then_some(at)
    };
    let at = (0..archive.len()).find_map(|at| named_gw(&mut archive, at))?;
    let mut gw = Vec::new();
    let file = archive.by_index(at).ok()?;
    let read = file.take(EXPORT_MAX + 1).read_to_end(&mut gw).ok()?;
    (u64::try_from(read).ok()? <= EXPORT_MAX).then_some(gw)
}

/// How many persons an export given in base64 holds.
pub(super) async fn persons_of(encoded: &str) -> Result<u32, OxidGeneError> {
    count_persons(export_bytes(encoded)?).await
}

/// How many persons the `.gw` file `gw` holds, as a link would read it.
pub(super) async fn count_persons(gw: Vec<u8>) -> Result<u32, OxidGeneError> {
    crate::service::background_job::parse_off_thread("geneweb", move || {
        let (database, _) = oxidgene_geneanet::parse_gw(&gw, "export.gw")
            .map_err(|error| OxidGeneError::Validation(error.to_string()))?;
        Ok(u32::try_from(database.persons.len()).unwrap_or(u32::MAX))
    })
    .await
}

/// The export `bytes`, named `file_name`, as a `.gw` import of it into
/// tree `tree_id` would write it, read off the async workers: its records,
/// the GeneWeb key of each person who has one, and each person by the
/// import's reference (`@I<n>@`).
async fn read_export(
    tree_id: Uuid,
    bytes: Vec<u8>,
    file_name: String,
) -> Result<(TreeRecords, HashMap<Uuid, String>, HashMap<String, Uuid>), OxidGeneError> {
    crate::service::background_job::parse_off_thread("geneweb", move || {
        let (database, _) = oxidgene_geneanet::parse_gw(&bytes, &file_name)
            .map_err(|error| OxidGeneError::Validation(error.to_string()))?;
        let result = oxidgene_gedcom::geneweb::import_geneweb(&bytes, &file_name, tree_id)
            .map_err(OxidGeneError::Gedcom)?;
        let mut keys = HashMap::new();
        for (position, person) in database.persons.iter().enumerate() {
            let key = oxidgene_geneanet::key::identity_key(
                &person.surname,
                &person.first_name,
                person.occ,
            );
            let id = result.person_by_xref.get(&format!("@I{}@", position + 1));
            if let (Some(key), Some(id)) = (key, id) {
                keys.insert(*id, key);
            }
        }
        let by_xref = result.person_by_xref.clone();
        Ok((TreeRecords::from_import(result), keys, by_xref))
    })
    .await
}

/// Links tree `tree_id` to the Geneanet tree it is being imported from
/// (docs/geneanet-sync.md §5, the import's link), on the import's
/// transaction once its records and base are written: when the export's
/// name is Geneanet's, `<base>_<day>.gw`, and neither the tree nor the base
/// is linked yet. Each export person is the tree person the import wrote
/// for it (`imported`, by the import's reference), the persons the import
/// created for media identifications outside the tree are kept local, and
/// the histories' cursors are the export's day, so that the first sync
/// reads what changed on Geneanet since. The window is not open: the first
/// sync checks the base against the account (`wrong_tree`). Whether it
/// linked.
///
/// # Errors
///
/// The export that cannot be read again, or a database read or write that
/// fails.
pub(crate) async fn link_at_import(
    viewer: &ViewerContext,
    profiles: &ProfileService,
    txn: &impl ConnectionTrait,
    tree_id: Uuid,
    gw: Vec<u8>,
    file_name: &str,
    imported: &HashMap<String, Uuid>,
) -> Result<bool, OxidGeneError> {
    let Some(name) = history::export_name(file_name) else {
        return Ok(false);
    };
    if GeneanetRepo::link(txn, tree_id).await?.is_some()
        || GeneanetRepo::link_of_base(txn, &name.base).await?.is_some()
    {
        return Ok(false);
    }
    let (remote, keys, by_xref) = read_export(tree_id, gw, file_name.to_owned()).await?;
    let pairs = by_xref
        .iter()
        .filter_map(|(xref, remote)| imported.get(xref).map(|person| (*remote, *person)))
        .collect();
    let session = LinkSession::new(name.base, remote, keys, Some(name.day), false);
    let tree = TreeRecords::load(txn, tree_id).await?;
    let identities = GeneanetRepo::identities_in_tree(txn, tree_id).await?;
    let matching = Matching {
        pairs,
        outside: outside_of(txn, &tree, &identities).await?,
        proposal: GeneanetLinkProposal::default(),
    };
    let pending = session
        .write_link(
            viewer,
            profiles,
            txn,
            tree_id,
            &matching,
            &GeneanetLinkChoices::default(),
            &tree,
        )
        .await?;
    pending.record(txn).await?;
    Ok(true)
}

/// The tree's persons Geneanet identifies on its media outside its tree,
/// kept local at a link (§5, step 3).
pub(super) async fn outside_of(
    db: &impl ConnectionTrait,
    tree: &TreeRecords,
    identities: &[GeneanetIdentity],
) -> Result<HashSet<Uuid>, OxidGeneError> {
    let candidates = outside_candidates(tree, identities);
    let links = MediaLinkRepo::list_by_persons(db, &candidates).await?;
    Ok(outside_tree(&candidates, identities, &links))
}

/// The tree's persons that may be identified outside the tree on
/// Geneanet: without a GeneWeb key, a family, an event or a testimony —
/// what an import of Geneanet's media creates for a name it identifies
/// outside the tree (docs/geneanet-sync.md §5, step 3).
fn outside_candidates(tree: &TreeRecords, identities: &[GeneanetIdentity]) -> Vec<Uuid> {
    let keyed: HashSet<Uuid> = identities
        .iter()
        .filter_map(|identity| match identity.record {
            GeneanetRecord::Person(person) if identity.remote_key.is_some() => Some(person),
            _ => None,
        })
        .collect();
    let related: HashSet<Uuid> = tree
        .spouses
        .iter()
        .map(|spouse| spouse.person_id)
        .chain(tree.children.iter().map(|child| child.person_id))
        .chain(tree.events.iter().filter_map(|event| event.person_id))
        .chain(tree.witnesses.iter().map(|witness| witness.person_id))
        .collect();
    let mut candidates: Vec<Uuid> = tree
        .persons
        .iter()
        .map(|person| person.id)
        .filter(|id| !keyed.contains(id) && !related.contains(id))
        .collect();
    candidates.sort();
    candidates
}

/// Of `candidates`, the persons Geneanet identifies on its media outside
/// its tree: those with a media link, every one of which stands for a
/// reference of Geneanet's media (`links` are the candidates' links).
fn outside_tree(
    candidates: &[Uuid],
    identities: &[GeneanetIdentity],
    links: &[MediaLink],
) -> HashSet<Uuid> {
    let referenced: HashSet<Uuid> = identities
        .iter()
        .filter_map(|identity| match identity.record {
            GeneanetRecord::MediaLink(link) if identity.reference_id.is_some() => Some(link),
            _ => None,
        })
        .collect();
    let candidates: HashSet<Uuid> = candidates.iter().copied().collect();
    let mut seen: HashMap<Uuid, bool> = HashMap::new();
    for link in links {
        let Some(person) = link.person_id.filter(|person| candidates.contains(person)) else {
            continue;
        };
        *seen.entry(person).or_insert(true) &= referenced.contains(&link.id);
    }
    seen.into_iter()
        .filter_map(|(person, all_referenced)| all_referenced.then_some(person))
        .collect()
}

/// One round of the couple rule (docs/geneanet-sync.md §5, step 3): an
/// export family and a tree family none of whose spouses is matched yet,
/// with the same children, all matched, and as many spouses, are one when
/// no other tree family has those children; their spouses pair by role
/// (husband, partner, wife, each in the family's order), each pair of the
/// same role, sex and life dates. Two unknown spouses (`? ?`) of one
/// family, each the other's only unmatched neighbour, are found so.
fn match_couples(
    remote: &Index<'_>,
    local: &Index<'_>,
    remote_gw: &HashMap<Uuid, GwPerson>,
    local_gw: &HashMap<Uuid, GwPerson>,
    pairs: &mut HashMap<Uuid, Uuid>,
    taken: &mut HashSet<Uuid>,
) -> u32 {
    let mut by_children: HashMap<Vec<Uuid>, Vec<Uuid>> = HashMap::new();
    for family in local.family_ids() {
        let spouses = local.spouses_of(family);
        if spouses.is_empty()
            || spouses
                .iter()
                .any(|s| taken.contains(&s.person_id) || !local_gw.contains_key(&s.person_id))
        {
            continue;
        }
        let mut children: Vec<Uuid> = local
            .children_of(family)
            .iter()
            .map(|child| child.person_id)
            .collect();
        if children.is_empty() {
            continue;
        }
        children.sort();
        by_children.entry(children).or_default().push(family);
    }
    let mut found = 0;
    for family in remote.family_ids() {
        let spouses = ordered_spouses(remote, family);
        if spouses.is_empty()
            || spouses
                .iter()
                .any(|s| pairs.contains_key(&s.person_id) || !remote_gw.contains_key(&s.person_id))
        {
            continue;
        }
        let children: Option<Vec<Uuid>> = remote
            .children_of(family)
            .iter()
            .map(|child| pairs.get(&child.person_id).copied())
            .collect();
        let Some(mut children) = children.filter(|children| !children.is_empty()) else {
            continue;
        };
        children.sort();
        let Some(&[tree_family]) = by_children.get(&children).map(Vec::as_slice) else {
            continue;
        };
        let partners = ordered_spouses(local, tree_family);
        let fits = partners.len() == spouses.len()
            && spouses.iter().zip(&partners).all(|(one, other)| {
                one.role == other.role
                    && !taken.contains(&other.person_id)
                    && rename::alike(&remote_gw[&one.person_id], &local_gw[&other.person_id])
            });
        if !fits {
            continue;
        }
        for (one, other) in spouses.iter().zip(&partners) {
            pairs.insert(one.person_id, other.person_id);
            taken.insert(other.person_id);
            found += 1;
        }
    }
    found
}

/// A family's spouses in the order they pair in ([`role_rank`], then the
/// family's order).
fn ordered_spouses<'a>(index: &Index<'a>, family: Uuid) -> Vec<&'a FamilySpouse> {
    let mut spouses = index.spouses_of(family);
    spouses.sort_by_key(|spouse| (role_rank(spouse.role), spouse.sort_order));
    spouses
}

/// The order a family's spouses pair in: the husband, a partner of no
/// stated role, then the wife.
const fn role_rank(role: SpouseRole) -> u8 {
    match role {
        SpouseRole::Husband => 0,
        SpouseRole::Partner => 1,
        SpouseRole::Wife => 2,
    }
}

/// The tree persons of the export's families the tree lacks, which their
/// creation changes.
fn families_to_name(
    remote: &Index<'_>,
    pairs: &HashMap<Uuid, Uuid>,
    family_pairs: &HashMap<Uuid, Uuid>,
) -> BTreeSet<Uuid> {
    let mut named = BTreeSet::new();
    for family in remote.family_ids() {
        if family_pairs.contains_key(&family) {
            continue;
        }
        let (father, mother) = remote.couple(family);
        let children = remote.children_of(family);
        let members = [father, mother]
            .into_iter()
            .flatten()
            .chain(children.iter().map(|c| c.person_id));
        named.extend(members.filter_map(|id| pairs.get(&id).copied()));
    }
    named
}

/// A person's folded surname and first names, the key without its
/// occurrence.
fn name_key(surname: &str, first_name: &str) -> String {
    let key = RemoteKey::folded(surname, first_name, 0);
    format!("{}|{}", key.n, key.p)
}

/// The families of the export whose spouses the tree has as a family:
/// export family → tree family.
fn pair_families(
    remote: &Index<'_>,
    local: &Index<'_>,
    pairs: &HashMap<Uuid, Uuid>,
) -> HashMap<Uuid, Uuid> {
    let mut out = HashMap::new();
    let mut taken = HashSet::new();
    for family in remote.family_ids() {
        let (father, mother) = remote.couple(family);
        let spouses: BTreeSet<Uuid> = [father, mother]
            .into_iter()
            .flatten()
            .filter_map(|id| pairs.get(&id).copied())
            .collect();
        let wanted = [father, mother].into_iter().flatten().count();
        if spouses.is_empty() || spouses.len() != wanted {
            continue;
        }
        let first = *spouses.iter().next().expect("one spouse");
        let found = local.unions_of(first).into_iter().find(|candidate| {
            let (f, m) = local.couple(*candidate);
            let theirs: BTreeSet<Uuid> = [f, m].into_iter().flatten().collect();
            theirs == spouses && !taken.contains(candidate)
        });
        if let Some(found) = found {
            taken.insert(found);
            out.insert(family, found);
        }
    }
    out
}

/// The link's base rows `exported`, the export's records, against the
/// tree's base `existing` (docs/geneanet-sync.md §5, step 4): a record
/// whose base an import or an earlier link agreed on, in the current
/// form, keeps it, with the export's record beside it as Geneanet's state
/// to review when it differs; any other takes the export's record, in place
/// of a row of an older form. Returns the rows to insert and those to
/// rewrite in place.
fn keep_agreed_bases(
    existing: &[GeneanetBase],
    exported: Vec<GeneanetBase>,
) -> (Vec<GeneanetBase>, Vec<GeneanetBase>) {
    let by_record: HashMap<(GeneanetBaseKind, Uuid), &GeneanetBase> = existing
        .iter()
        .map(|row| ((row.kind, row.entity_id), row))
        .collect();
    let mut inserts = Vec::new();
    let mut rewrites = Vec::new();
    for row in exported {
        match by_record.get(&(row.kind, row.entity_id)) {
            None => inserts.push(row),
            Some(agreed) if agreed.format_version != canonical::FORMAT_VERSION => {
                rewrites.push(GeneanetBase {
                    id: agreed.id,
                    ..row
                });
            }
            Some(agreed) => {
                let remote_record = (agreed.record != row.record).then_some(row.record);
                if remote_record.is_some() || agreed.remote_key != row.remote_key {
                    rewrites.push(GeneanetBase {
                        remote_key: row.remote_key,
                        remote_record,
                        chosen: false,
                        ..(*agreed).clone()
                    });
                }
            }
        }
    }
    (inserts, rewrites)
}

/// A base row of the link: the export's record, agreed by both sides.
pub(super) fn base_row<T: canonical::Canonical>(
    tree_id: Uuid,
    kind: GeneanetBaseKind,
    entity_id: Uuid,
    remote_key: Option<String>,
    record: &T,
) -> GeneanetBase {
    GeneanetBase {
        id: Uuid::now_v7(),
        tree_id,
        kind,
        entity_id,
        remote_key,
        remote_index: None,
        record: canonical::to_json(record),
        format_version: canonical::FORMAT_VERSION,
        digest: None,
        waiting: false,
        remote_record: None,
        refusal: None,
        chosen: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(entity: u128, record: &str, format_version: i32) -> GeneanetBase {
        GeneanetBase {
            id: Uuid::from_u128(100 + entity),
            tree_id: Uuid::nil(),
            kind: GeneanetBaseKind::Person,
            entity_id: Uuid::from_u128(entity),
            remote_key: Some(format!("branch a|person {entity}|")),
            remote_index: None,
            record: record.to_owned(),
            format_version,
            digest: None,
            waiting: false,
            remote_record: None,
            refusal: None,
            chosen: false,
        }
    }

    /// A record whose base is agreed keeps it, the export's state beside it
    /// when it differs; one without, or with an older form's, takes the
    /// export's.
    #[test]
    fn a_link_keeps_the_agreed_base_and_puts_the_export_beside_it() {
        let current = canonical::FORMAT_VERSION;
        let existing = [
            row(1, "{\"same\":1}", current),
            row(2, "{\"old\":1}", current),
            row(3, "{\"older\":1}", current - 1),
        ];
        let exported = vec![
            GeneanetBase {
                id: Uuid::from_u128(201),
                ..row(1, "{\"same\":1}", current)
            },
            GeneanetBase {
                id: Uuid::from_u128(202),
                ..row(2, "{\"new\":1}", current)
            },
            GeneanetBase {
                id: Uuid::from_u128(203),
                ..row(3, "{\"new\":1}", current)
            },
            GeneanetBase {
                id: Uuid::from_u128(204),
                ..row(4, "{\"new\":1}", current)
            },
        ];
        let (inserts, rewrites) = keep_agreed_bases(&existing, exported);
        assert_eq!(inserts.len(), 1);
        assert_eq!(inserts[0].entity_id, Uuid::from_u128(4));
        assert_eq!(rewrites.len(), 2, "{rewrites:?}");
        let kept = &rewrites[0];
        assert_eq!(
            (kept.id, kept.record.as_str()),
            (Uuid::from_u128(102), "{\"old\":1}")
        );
        assert_eq!(kept.remote_record.as_deref(), Some("{\"new\":1}"));
        let replaced = &rewrites[1];
        assert_eq!(replaced.id, Uuid::from_u128(103));
        assert_eq!(replaced.record, "{\"new\":1}");
        assert_eq!(replaced.format_version, current);
        assert_eq!(replaced.remote_record, None);
    }
}
