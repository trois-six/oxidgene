//! The creation on Geneanet of the persons and families OxidGene created
//! (docs/geneanet-sync.md §9.1), as the website creates them: no mode
//! creates a lone person, so a person is created with a family, as a child
//! or as a parent.
//!
//! - A new family is created with `API_ADD_FAMILY_OK` through a spouse
//!   Geneanet holds, read just before and sent back as read; without one,
//!   with `API_ADD_PARENTS_OK` through a child Geneanet holds; without
//!   either, with both spouses created (`index_person` `-1`). Its children
//!   Geneanet holds are linked with it.
//! - A new child of a family is created with `API_ADD_CHILD_OK`.
//!
//! A person is created bare — names, sex, death, privacy — and the family
//! without its events: once created, the family is read again, which gives
//! each new person their index and key, and both are then written whole as
//! any waiting record is ([`super::Change::Person`],
//! [`super::Change::Family`]), their events, notes and sources included.
//! A new person of whom nothing on Geneanet is a spouse, child or parent
//! waits, and so does a new family of one spouse.

use oxidgene_contract::geneanet_sync::GeneanetAnswer;
use oxidgene_core::error::OxidGeneError;
use oxidgene_db::entities::sea_enums::GeneanetBaseKind;
use std::collections::{HashMap, HashSet};

use oxidgene_db::repo::{GeneanetBase, GeneanetIdentity, GeneanetRecord, GeneanetRepo};
use oxidgene_db::sea_orm::DatabaseConnection;
use oxidgene_geneanet::key::RemoteKey;
use oxidgene_geneanet::sync::canonical::{self, GwFamily, GwPerson, GwRef};
use oxidgene_geneanet::sync::proto::{read, write};
use oxidgene_geneanet::sync::{local, remote};
use uuid::Uuid;

use super::super::records::{Index, remote_family, remote_person};
use super::super::sync::decoded;
use super::{Ask, Change, Job, Outcome, WriteSession, reason};

/// A person of a family to create.
pub(in super::super) struct Relative {
    pub(in super::super) person: Uuid,
    pub(in super::super) local: GwPerson,
    /// The person as read on Geneanet, for a spouse it holds.
    pub(in super::super) read: Option<write::Person>,
}

/// A family to create.
pub(in super::super) struct FamilyToCreate {
    pub(in super::super) family: Uuid,
    pub(in super::super) agreed: GwFamily,
    pub(in super::super) father: Relative,
    pub(in super::super) mother: Relative,
    pub(in super::super) children: Vec<Relative>,
    /// The family's index once created, and the spouse it is read through.
    pub(in super::super) family_index: Option<i32>,
    pub(in super::super) through: Option<i32>,
    /// Created through a child Geneanet holds.
    pub(in super::super) by_child: Option<i32>,
}

/// A child to create in a family Geneanet holds.
pub(in super::super) struct ChildToCreate {
    pub(in super::super) child: Relative,
    /// The family, in the tree.
    pub(in super::super) family: Uuid,
    /// The family's index, once known: the parent's graph names it, on
    /// the other parent's node.
    pub(in super::super) family_index: Option<i32>,
    /// The parent the family is written through, and the other one.
    pub(in super::super) parent: Uuid,
    pub(in super::super) other: Option<Uuid>,
    pub(in super::super) parent_index: Option<i32>,
}

/// A person created bare: names, sex, death and privacy; the rest is
/// written after (module doc).
pub(in super::super) fn bare(person: &GwPerson) -> write::Person {
    write::Person {
        digest: String::new(),
        create_link: write::CreateOrLink::CreateDefaultOcc as i32,
        index: -1,
        sex: person.sex as i32,
        lastname: person.surname.clone(),
        firstname: person.first_name.clone(),
        death_type: if person.dead {
            write::DeathType::DeadDontKnowWhen
        } else {
            write::DeathType::DontKnowIfDead
        } as i32,
        access: Some(if person.private {
            write::Access::AccessPrivate
        } else {
            write::Access::AccessIftitles
        } as i32),
        ..write::Person::default()
    }
}

impl WriteSession {
    /// Geneanet's key and index of a person, as the identities hold them
    /// now: a person a creation earlier in the pass made is held.
    fn held(&self, person: Uuid) -> Option<(Option<RemoteKey>, Option<i32>)> {
        let identity = self.identities.get(&person)?;
        let key = identity.remote_key.as_deref().and_then(RemoteKey::parse);
        let index = identity.remote_index.and_then(|i| i32::try_from(i).ok());
        (key.is_some() || index.is_some()).then_some((key, index))
    }

    /// The link of a held person, by index, named as OxidGene names them.
    fn link(&self, member: &Relative, index: i32) -> write::PersonLink {
        write::PersonLink {
            create_link: write::CreateOrLink::Link as i32,
            index,
            sex: member.local.sex as i32,
            lastname: member.local.surname.clone(),
            firstname: member.local.first_name.clone(),
            occ: None,
            dates: None,
        }
    }

    /// The next request of a creation: a held member's index, then a held
    /// spouse's read, then the creation.
    pub(super) fn advance(&mut self, mut job: Job) -> Outcome {
        let members: Vec<Uuid> = match &job.change {
            Change::Create(creation) => [&creation.father, &creation.mother]
                .into_iter()
                .chain(&creation.children)
                .map(|member| member.person)
                .collect(),
            Change::AddChild(new) => {
                // The family's index is on the other parent's node of the
                // parent's graph.
                if new.family_index.is_none()
                    && let Some((Some(key), _)) = self.held(new.parent)
                {
                    let call = self.call.resolve_key(&key);
                    self.conversation.saisie(Ask::Resolve, &call);
                    job.key = Some(key);
                    return Outcome::Asked(job);
                }
                vec![new.parent]
            }
            _ => return Outcome::Done,
        };
        for person in members {
            if let Some((Some(key), None)) = self.held(person) {
                let call = self.call.resolve_key(&key);
                self.conversation.saisie(Ask::Resolve, &call);
                job.key = Some(key);
                return Outcome::Asked(job);
            }
        }
        let unread = match &job.change {
            Change::Create(creation) => [&creation.father, &creation.mother]
                .into_iter()
                .filter(|member| member.read.is_none())
                .find_map(|member| self.held(member.person).and_then(|(_, index)| index)),
            _ => None,
        };
        if let Some(index) = unread {
            let call = self.call.read_person(index);
            self.conversation.saisie(Ask::Read, &call);
            return Outcome::Asked(job);
        }
        let call = match self.creation_call(&mut job) {
            Ok(call) => call,
            Err(why) => return Outcome::Kept(job, why.to_owned()),
        };
        self.conversation.saisie(Ask::Write, &call);
        job.sent = Some(call);
        Outcome::Asked(job)
    }

    /// The write that creates the job's record.
    fn creation_call(
        &self,
        job: &mut Job,
    ) -> Result<oxidgene_geneanet::sync::request::Call, &'static str> {
        match &mut job.change {
            Change::AddChild(new) => {
                let parent = self
                    .held(new.parent)
                    .and_then(|(_, index)| index)
                    .ok_or(reason::NOT_ON_GENEANET)?;
                let family = new.family_index.ok_or(reason::NOT_ON_GENEANET)?;
                new.parent_index = Some(parent);
                Ok(self.call.add_child(parent, family, bare(&new.child.local)))
            }
            Change::Create(creation) => {
                let spouse = |member: &Relative| match &member.read {
                    Some(read) => {
                        let mut person = read.clone();
                        person.create_link = write::CreateOrLink::Link as i32;
                        person
                    }
                    None => bare(&member.local),
                };
                let mut children = Vec::new();
                let mut held_child = None;
                for child in &creation.children {
                    if let Some((_, Some(index))) = self.held(child.person) {
                        children.push(self.link(child, index));
                        held_child.get_or_insert(index);
                    }
                }
                let family = write::Family {
                    index: -1,
                    father: spouse(&creation.father),
                    mother: spouse(&creation.mother),
                    children,
                    ..write::Family::default()
                };
                let anchor = [&creation.father, &creation.mother]
                    .into_iter()
                    .find_map(|member| member.read.as_ref().map(|read| read.index));
                Ok(match (anchor, held_child) {
                    (Some(spouse), _) => self.call.add_family(spouse, family),
                    (None, Some(child)) => {
                        creation.by_child = Some(child);
                        self.call.add_parents(child, family)
                    }
                    (None, None) => self.call.add_family(-1, family),
                })
            }
            _ => Err(reason::REFUSED),
        }
    }

    /// The graph of a member of a creation: their index, and for a new child
    /// the index of the family they are created in.
    async fn creation_resolved(
        &mut self,
        db: &DatabaseConnection,
        mut job: Job,
        answer: &GeneanetAnswer,
    ) -> Result<Outcome, OxidGeneError> {
        let graph = match decoded::<read::GraphTree>(answer) {
            Ok(graph) => graph,
            Err(failure) => return Ok(Outcome::Failed(failure)),
        };
        let wanted = job.key.take();
        let located = oxidgene_geneanet::sync::request::indexes(&graph);
        self.learn(db, wanted.as_ref(), &located).await?;
        let found = located
            .iter()
            .find(|node| node.key.is_some() && node.key == wanted)
            .cloned();
        let Some(found) = found else {
            return Ok(Outcome::Kept(job, reason::NOT_ON_GENEANET.to_owned()));
        };
        if let Change::AddChild(new) = &mut job.change {
            let other = new
                .other
                .and_then(|other| self.held(other))
                .and_then(|(key, _)| key);
            new.family_index = located
                .iter()
                .find(|node| node.key.is_some() && node.key == other)
                .and_then(|node| node.family_index)
                .and_then(|family| i32::try_from(family).ok());
            if new.family_index.is_none() {
                return Ok(Outcome::Kept(job, reason::NOT_ON_GENEANET.to_owned()));
            }
        }
        let person = self
            .identities
            .iter()
            .find(|(_, identity)| {
                identity.remote_key.as_deref().and_then(RemoteKey::parse) == wanted
            })
            .map(|(person, _)| *person);
        if let Some(person) = person {
            self.rekey(db, person, None, found.index).await?;
        }
        Ok(self.advance(job))
    }

    /// An answer to a request of a creation.
    pub(super) async fn creation_answer(
        &mut self,
        db: &DatabaseConnection,
        ask: Ask,
        mut job: Job,
        answer: &GeneanetAnswer,
    ) -> Result<Outcome, OxidGeneError> {
        match ask {
            Ask::Resolve => self.creation_resolved(db, job, answer).await,
            Ask::Read => {
                let read = match decoded::<write::Person>(answer) {
                    Ok(read) => read,
                    Err(failure) => return Ok(Outcome::Failed(failure)),
                };
                if let Change::Create(creation) = &mut job.change {
                    for member in [&mut creation.father, &mut creation.mother] {
                        let index = self.held(member.person).and_then(|(_, index)| index);
                        if member.read.is_none() && index == Some(read.index) {
                            member.read = Some(read);
                            break;
                        }
                    }
                }
                Ok(self.advance(job))
            }
            Ask::Write => self.created(job, answer),
            Ask::Parents => {
                // Created through a child: the child read names a parent
                // the family is read through.
                let read = match decoded::<write::Person>(answer) {
                    Ok(read) => read,
                    Err(failure) => return Ok(Outcome::Failed(failure)),
                };
                let parent = read.father.or(read.mother).map(|parent| parent.index);
                let Change::Create(creation) = &mut job.change else {
                    return Ok(Outcome::Done);
                };
                let (Some(parent), Some(family)) = (parent, creation.family_index) else {
                    return Ok(Outcome::Kept(job, reason::REFUSED.to_owned()));
                };
                creation.through = Some(parent);
                let call = self.call.read_family(parent, family);
                self.conversation.saisie(Ask::Reread, &call);
                Ok(Outcome::Asked(job))
            }
            Ask::Reread => Box::pin(self.recorded(db, job, answer)).await,
            // The media are written once no record is left.
            Ask::Media | Ask::Page(_) => Ok(Outcome::Done),
        }
    }

    /// Geneanet's answer to a creation: refused, the record waits with
    /// Geneanet's reason; taken, the family is read again.
    fn created(&mut self, mut job: Job, answer: &GeneanetAnswer) -> Result<Outcome, OxidGeneError> {
        let status = match decoded::<write::ModificationStatus>(answer) {
            Ok(status) => status,
            Err(failure) => return Ok(Outcome::Failed(failure)),
        };
        if !status.is_base_updated {
            let why = if status.base_warnings.is_empty() {
                reason::REFUSED.to_owned()
            } else {
                status.base_warnings.join("\n")
            };
            return Ok(Outcome::Kept(job, why));
        }
        let call = match &mut job.change {
            Change::Create(creation) => {
                let Some(family) = status.index_family else {
                    return Ok(Outcome::Kept(job, reason::REFUSED.to_owned()));
                };
                creation.family_index = Some(family);
                if let Some(child) = creation.by_child {
                    let call = self.call.read_person(child);
                    self.conversation.saisie(Ask::Parents, &call);
                    return Ok(Outcome::Asked(job));
                }
                let through = [&creation.father, &creation.mother]
                    .into_iter()
                    .find_map(|member| member.read.as_ref().map(|read| read.index))
                    .or(status.index_person);
                let Some(through) = through else {
                    return Ok(Outcome::Kept(job, reason::REFUSED.to_owned()));
                };
                creation.through = Some(through);
                self.call.read_family(through, family)
            }
            Change::AddChild(new) => {
                let parent = new.parent_index.unwrap_or(-1);
                self.call
                    .read_family(parent, new.family_index.unwrap_or(-1))
            }
            _ => return Ok(Outcome::Done),
        };
        self.conversation.saisie(Ask::Reread, &call);
        Ok(Outcome::Asked(job))
    }

    /// The family read after a creation: each person it created takes their
    /// key and index, and a base waiting to be written whole; so does the
    /// family.
    async fn recorded(
        &mut self,
        db: &DatabaseConnection,
        job: Job,
        answer: &GeneanetAnswer,
    ) -> Result<Outcome, OxidGeneError> {
        let family = match decoded::<write::EditFamily>(answer) {
            Ok(read) => read.family,
            Err(failure) => return Ok(Outcome::Failed(failure)),
        };
        match job.change {
            Change::Create(creation) => {
                let FamilyToCreate {
                    family: entity,
                    agreed,
                    father,
                    mother,
                    children,
                    family_index,
                    through,
                    ..
                } = *creation;
                let (parent, other) = (father.person, mother.person);
                for (member, person) in [(father, &family.father), (mother, &family.mother)] {
                    if member.read.is_none() {
                        self.made(db, member, person).await?;
                    }
                }
                let index = family_index.unwrap_or(family.index);
                self.family_made(db, entity, &agreed, &family, index, through)
                    .await?;
                // The children it did not link are created in it now.
                for child in children.into_iter().rev() {
                    if self.held(child.person).is_none() {
                        self.jobs.push_front(new_child_job(
                            child,
                            entity,
                            Some(index),
                            parent,
                            Some(other),
                        ));
                        self.total += 1;
                    }
                }
            }
            Change::AddChild(new) => {
                let ChildToCreate {
                    child,
                    family: entity,
                    ..
                } = *new;
                self.family_read(db, entity, &family).await?;
                let created = family
                    .children
                    .iter()
                    .filter(|link| {
                        link.lastname == child.local.surname
                            && link.firstname == child.local.first_name
                    })
                    .max_by_key(|link| link.index)
                    .cloned();
                let Some(created) = created else {
                    self.left += 1;
                    return Ok(Outcome::Done);
                };
                let person = write::Person {
                    index: created.index,
                    lastname: created.lastname,
                    firstname: created.firstname,
                    occ: created.occ,
                    ..write::Person::default()
                };
                self.made(db, child, &person).await?;
            }
            _ => return Ok(Outcome::Done),
        }
        self.written += 1;
        Ok(Outcome::Done)
    }

    /// A person a creation made: their identity takes the key and index
    /// Geneanet gave them, and their base waits for the write of the
    /// whole person, queued next.
    async fn made(
        &mut self,
        db: &DatabaseConnection,
        member: Relative,
        person: &write::Person,
    ) -> Result<(), OxidGeneError> {
        let key = remote::person_key(person).map(|key| key.to_string());
        self.rekey(db, member.person, key.clone(), person.index)
            .await?;
        // The records written after name them by their key, and link them
        // by their index.
        let before = GwRef(format!("@{}", member.person));
        if let Some(key) = &key {
            self.created.push((before.clone(), GwRef(key.clone())));
            self.known
                .0
                .insert(GwRef(key.clone()), self.link(&member, person.index));
        }
        self.known
            .0
            .insert(before, self.link(&member, person.index));
        let base = GeneanetBase {
            id: Uuid::now_v7(),
            tree_id: self.tree_id,
            kind: GeneanetBaseKind::Person,
            entity_id: member.person,
            remote_key: key.clone(),
            remote_index: Some(i64::from(person.index)),
            record: canonical::to_json(&remote_person(person)),
            format_version: canonical::FORMAT_VERSION,
            // No digest: the write that follows reads the person first and
            // takes theirs.
            digest: None,
            waiting: true,
            remote_record: None,
            refusal: None,
            chosen: true,
        };
        GeneanetRepo::save_base(db, self.tree_id, std::slice::from_ref(&base)).await?;
        self.jobs.push_front(Job {
            change: Change::Person(Box::new(member.local)),
            index: Some(person.index),
            spouse: Some(person.index),
            key: key.as_deref().and_then(RemoteKey::parse),
            other: None,
            sent: None,
            retried: false,
            base,
        });
        self.total += 1;
        Ok(())
    }

    /// The family a creation made: its identity takes its index, and its
    /// base Geneanet's state, waiting for the write of its events, notes
    /// and sources when OxidGene's differs.
    async fn family_made(
        &mut self,
        db: &DatabaseConnection,
        entity: Uuid,
        agreed: &GwFamily,
        family: &write::Family,
        index: i32,
        through: Option<i32>,
    ) -> Result<(), OxidGeneError> {
        if let Some(identity) = self.families.get_mut(&entity) {
            identity.remote_index = Some(i64::from(index));
            identity.refusal = None;
            identity.chosen = false;
            GeneanetRepo::update_identity(db, identity).await?;
        }
        let state = remote_family(family);
        let waiting = state != *agreed;
        let base = GeneanetBase {
            id: Uuid::now_v7(),
            tree_id: self.tree_id,
            kind: GeneanetBaseKind::Family,
            entity_id: entity,
            remote_key: None,
            remote_index: Some(i64::from(index)),
            record: canonical::to_json(&state),
            format_version: canonical::FORMAT_VERSION,
            digest: None,
            waiting,
            remote_record: None,
            refusal: None,
            chosen: waiting,
        };
        GeneanetRepo::save_base(db, self.tree_id, std::slice::from_ref(&base)).await?;
        if waiting {
            // Written after its persons, whose writes come first.
            self.jobs.push_back(Job {
                change: Change::Family(agreed.clone()),
                index: Some(index),
                spouse: through,
                key: None,
                other: None,
                sent: None,
                retried: false,
                base,
            });
            self.total += 1;
        }
        Ok(())
    }
}

fn new_child_job(
    child: Relative,
    family: Uuid,
    family_index: Option<i32>,
    parent: Uuid,
    other: Option<Uuid>,
) -> Job {
    Job {
        base: placeholder(child.person),
        change: Change::AddChild(Box::new(ChildToCreate {
            child,
            family,
            family_index,
            parent,
            other,
            parent_index: None,
        })),
        index: None,
        spouse: None,
        key: None,
        other: None,
        sent: None,
        retried: false,
    }
}

impl WriteSession {
    /// A family Geneanet holds, read after a child was created in it: its
    /// base takes the state read, so that its own write, later in the
    /// pass, does not take the child for a change made on Geneanet.
    async fn family_read(
        &mut self,
        db: &DatabaseConnection,
        entity: Uuid,
        family: &write::Family,
    ) -> Result<(), OxidGeneError> {
        let record = canonical::to_json(&remote_family(family));
        let queued = self.jobs.iter_mut().find(|job| {
            matches!(job.change, Change::Family(_) | Change::DeleteFamily)
                && job.base.entity_id == entity
        });
        let base = match queued {
            Some(job) => {
                job.base.record.clone_from(&record);
                job.base.clone()
            }
            None => {
                let Some(mut base) = GeneanetRepo::base_of_tree(db, self.tree_id)
                    .await?
                    .into_iter()
                    .find(|base| base.entity_id == entity)
                else {
                    return Ok(());
                };
                base.record = record;
                base
            }
        };
        GeneanetRepo::save_base(db, self.tree_id, &[base]).await
    }
}

/// The base a creation job carries, which nothing saves: a record created
/// keeps its reason on its identity.
pub(super) fn placeholder(entity: Uuid) -> GeneanetBase {
    GeneanetBase {
        id: Uuid::nil(),
        tree_id: Uuid::nil(),
        kind: GeneanetBaseKind::Person,
        entity_id: entity,
        remote_key: None,
        remote_index: None,
        record: String::new(),
        format_version: canonical::FORMAT_VERSION,
        digest: None,
        waiting: true,
        remote_record: None,
        refusal: None,
        chosen: true,
    }
}

/// The records OxidGene created and Geneanet does not hold: identities
/// without key, index nor base, not kept local.
struct New<'a> {
    /// Each one, and whether the user chose it.
    records: HashMap<Uuid, bool>,
    held_families: &'a HashMap<Uuid, Option<i32>>,
}

impl New<'_> {
    fn is_chosen(&self, entity: Uuid) -> bool {
        self.records.get(&entity).copied().unwrap_or(false)
    }

    /// Whether Geneanet holds the person, or the user chose them.
    fn is_wanted(&self, person: Uuid) -> bool {
        self.records.get(&person).copied().unwrap_or(true)
    }

    /// The family Geneanet holds a person is a child of.
    fn held_parents(&self, index: &Index<'_>, person: Uuid) -> Option<(Uuid, Option<i32>)> {
        self.held_families
            .iter()
            .find(|(family, _)| {
                let children = index.children_of(**family);
                children.iter().any(|child| child.person_id == person)
            })
            .map(|(family, family_index)| (*family, *family_index))
    }

    /// Whether a new family is created: chosen, or the only way to create
    /// a person chosen, whom Geneanet creates with a family alone.
    fn creates(&self, index: &Index<'_>, family: Uuid) -> bool {
        let (father, mother) = index.couple(family);
        let children = index.children_of(family);
        let children = children.iter().map(|c| c.person_id);
        let mut members = [father, mother].into_iter().flatten().chain(children);
        self.is_chosen(family)
            || members
                .any(|person| self.is_chosen(person) && self.held_parents(index, person).is_none())
    }
}

/// The creations a pass makes of the records OxidGene created that the user
/// chose, and those none can reach, with why. A family is created with its
/// two spouses, chosen or not, and with the children chosen.
pub(super) fn creations(
    identities: &[GeneanetIdentity],
    based: &HashSet<Uuid>,
    held_families: &HashMap<Uuid, Option<i32>>,
    index: &Index<'_>,
    named: &impl Fn(Uuid) -> GwRef,
) -> (Vec<Job>, Vec<(GeneanetRecord, &'static str)>) {
    let new = New {
        records: identities
            .iter()
            .filter(|identity| {
                !identity.local_only
                    && identity.remote_key.is_none()
                    && identity.remote_index.is_none()
                    && !based.contains(&identity.record.id())
            })
            .map(|identity| (identity.record.id(), identity.chosen))
            .collect(),
        held_families,
    };
    let member = |person: Uuid| {
        Some(Relative {
            person,
            local: local::person(&index.local_person(person, named)?),
            read: None,
        })
    };
    let mut jobs = Vec::new();
    let mut unplaced = Vec::new();
    let mut covered: HashSet<Uuid> = HashSet::new();
    for identity in identities {
        let GeneanetRecord::Family(family) = identity.record else {
            continue;
        };
        if !new.records.contains_key(&family)
            || !index.is_family(family)
            || !new.creates(index, family)
        {
            continue;
        }
        let (Some(father), Some(mother)) = index.couple(family) else {
            unplaced.push((identity.record, reason::ONE_SPOUSE));
            continue;
        };
        let (Some(father), Some(mother), Some(agreed)) = (
            member(father),
            member(mother),
            index.local_family(family, named),
        ) else {
            continue;
        };
        let children: Vec<Relative> = index
            .children_of(family)
            .iter()
            .filter(|child| new.is_wanted(child.person_id))
            .filter_map(|child| member(child.person_id))
            .collect();
        covered.extend([father.person, mother.person]);
        covered.extend(children.iter().map(|child| child.person));
        jobs.push(Job {
            base: placeholder(family),
            change: Change::Create(Box::new(FamilyToCreate {
                family,
                agreed: local::family(&agreed),
                father,
                mother,
                children,
                family_index: None,
                through: None,
                by_child: None,
            })),
            index: None,
            spouse: None,
            key: None,
            other: None,
            sent: None,
            retried: false,
        });
    }
    for identity in identities {
        let GeneanetRecord::Person(person) = identity.record else {
            continue;
        };
        if !new.is_chosen(person) || !index.has_person(person) || covered.contains(&person) {
            continue;
        }
        // A child of a family Geneanet holds is created in it.
        let parents = new
            .held_parents(index, person)
            .map(|(family, family_index)| (family, index.couple(family), family_index));
        match (parents, member(person)) {
            (Some((family, (Some(parent), other), family_index)), Some(child)) => {
                jobs.push(new_child_job(child, family, family_index, parent, other));
            }
            _ => unplaced.push((identity.record, reason::NOT_ON_GENEANET)),
        }
    }
    (jobs, unplaced)
}
