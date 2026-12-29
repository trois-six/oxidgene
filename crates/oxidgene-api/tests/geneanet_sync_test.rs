//! The synchronisation with a Geneanet tree (docs/geneanet-sync.md), driven
//! through REST and GraphQL as the desktop drives it, against a fake remote
//! that answers each step's requests as Geneanet would: history pages, the
//! saisie API's protobuf messages, a media collection and a medium's bytes.
//! On SQLite and, under `just test-postgres`, PostgreSQL. No request leaves
//! the test.
//!
//! All data is fictitious.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::http::{Method, StatusCode};
use base64::Engine as _;
use oxidgene_api::{AppState, build_router};
use oxidgene_core::history::RecordType;
use oxidgene_db::entities::sea_enums::GeneanetBaseKind;
use oxidgene_db::repo::{
    GeneanetBase, GeneanetIdentity, GeneanetRecord, GeneanetRepo, HistoryRepo, MediaLinkRepo,
    MediaRepo, NoteRepo, PlaceRepo, SourceRepo,
};
use oxidgene_db::sea_orm::DatabaseConnection;
use oxidgene_geneanet::key::RemoteKey;
use oxidgene_geneanet::sync::canonical::{self, GwDate, GwEventName, GwFamily, GwPerson};
use oxidgene_geneanet::sync::proto::{read, write};
use oxidgene_geneanet::sync::{remote, request};
use oxidgene_service::service::background_job::BackgroundJobWorker;
use serde_json::{Value, json};
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;
use uuid::Uuid;

use crate::common::populated::{png, upload_page};
#[cfg(feature = "graphql")]
use crate::common::{gql, gql_error_code, gql_ok};
use crate::common::{import_job, ok, send, setup_db};
use crate::query_scaling_test::StatementCounter;

/// A couple, married, with a son of occurrence 2 and a daughter.
const FAMILY_GW: &str = "encoding: utf-8\n\n\
fam BRANCH_A person_a.0 +1/5/1925 BRANCH_B person_b.0\n\
beg\n\
- h person_c.2\n\
- f person_d.0\n\
end\n";

/// [`FAMILY_GW`] and a second couple the tree does not have.
const EXPORT_GW: &str = "encoding: utf-8\n\n\
fam BRANCH_A person_a.0 +1/5/1925 BRANCH_B person_b.0\n\
beg\n\
- h person_c.2\n\
- f person_d.0\n\
end\n\n\
fam BRANCH_E person_e.0 + BRANCH_F person_f.0\n";

/// A couple of two unknown spouses (`? ?`) with two named children.
const UNKNOWN_COUPLE_GW: &str = "encoding: utf-8\n\n\
fam ? ? + ? ?\n\
beg\n\
- h person_u BRANCH_U\n\
- f person_v BRANCH_U\n\
end\n";

/// [`FAMILY_GW`] with a person's note written as GeneWeb writes notes: its
/// lines closed by each spelling of a break, and a URL with a bare `&`.
const NOTED_GW: &str = "encoding: utf-8\n\n\
fam BRANCH_A person_a.0 +1/5/1925 BRANCH_B person_b.0\n\
beg\n\
- h person_c.2\n\
- f person_d.0\n\
end\n\n\
notes BRANCH_A person_a.0\n\
beg\n\
First line<br>\n\
Second line</br>\n\
Third line<br />\n\
See https://example.org/record?a=1&b=2 and <i>more</i><BR>\n\
end notes\n";

/// [`FAMILY_GW`] with person sources, person a's register page alone and
/// person b's shared by person c, and births: person c's in town b, person
/// d's in town a with a source of its own.
const SOURCED_GW: &str = "encoding: utf-8\n\n\
fam BRANCH_A person_a.0 #src Register_page_1 +1/5/1925 BRANCH_B person_b.0 #src Register_page_2\n\
beg\n\
- h person_c.2 #src Register_page_2 1902 #bp Town_B\n\
- f person_d.0 1900 #bp Town_A #bs Register_page_3\n\
end\n";

const KEY_A: &str = "branch a|person a|";
const KEY_B: &str = "branch b|person b|";
const KEY_C: &str = "branch a|person c|2";
const KEY_D: &str = "branch a|person d|";
const KEY_G: &str = "branch a|person g|";

struct Fixture {
    db: DatabaseConnection,
    app: Router,
    worker: BackgroundJobWorker,
    tree: String,
    _media: tempfile::TempDir,
}

impl Fixture {
    async fn new() -> Self {
        let db = setup_db().await;
        let media = tempfile::tempdir().expect("a media root");
        let state = AppState::new(db.clone(), media.path());
        let worker = BackgroundJobWorker::new(
            state.db.clone(),
            Arc::clone(&state.profiles),
            Arc::clone(&state.media),
            "geneanet-sync-worker",
        );
        let app = build_router(state);
        let tree = ok(
            &app,
            Method::POST,
            "/api/v1/trees",
            Some(json!({ "name": "Synchronised" })),
        )
        .await["id"]
            .as_str()
            .expect("a tree id")
            .to_owned();
        Self {
            db,
            app,
            worker,
            tree,
            _media: media,
        }
    }

    fn uri(&self, path: &str) -> String {
        format!("/api/v1/trees/{}{path}", self.tree)
    }

    fn tree_id(&self) -> Uuid {
        self.tree.parse().expect("a tree id")
    }

    async fn import_gw(&self, gw: &str) {
        let status = import_job(
            &self.app,
            &self.worker,
            &self.tree,
            "format=geneweb&filename=family.gw",
            gw.as_bytes().to_vec(),
        )
        .await;
        assert_eq!(status["phase"], "completed", "import: {status}");
    }

    async fn call(&self, method: Method, path: &str, body: Option<Value>) -> Value {
        ok(&self.app, method, &self.uri(path), body).await
    }

    /// The local person holding `key`.
    async fn person(&self, key: &str) -> Uuid {
        let identities = GeneanetRepo::identities_in_tree(&self.db, self.tree_id())
            .await
            .unwrap();
        identities
            .iter()
            .find_map(|identity| match identity.record {
                GeneanetRecord::Person(id) if identity.remote_key.as_deref() == Some(key) => {
                    Some(id)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("a person holding {key}"))
    }

    async fn bases(&self) -> Vec<GeneanetBase> {
        GeneanetRepo::base_of_tree(&self.db, self.tree_id())
            .await
            .unwrap()
    }

    /// Answers every request of `step` from `remote` until the
    /// conversation asks for nothing more; the last step.
    async fn converse(&self, mut step: Value, remote: &Remote) -> Value {
        let mut rounds = 0;
        while !step["requests"].as_array().is_none_or(Vec::is_empty) {
            rounds += 1;
            assert!(rounds < 20, "the conversation does not end: {step}");
            let answers: Vec<Value> = step["requests"]
                .as_array()
                .unwrap()
                .iter()
                .map(|request| remote.answer(request))
                .collect();
            step = self
                .call(
                    Method::POST,
                    "/geneanet/sync/answers",
                    Some(json!({ "answers": answers })),
                )
                .await;
        }
        assert!(step["failure"].is_null(), "the conversation failed: {step}");
        assert_eq!(step["phase"], "ready", "{step}");
        step
    }

    /// [`Self::converse`] with a remote the conversation's writes change.
    async fn converse_writes(&self, mut step: Value, remote: &mut Remote) -> Value {
        let mut rounds = 0;
        while !step["requests"].as_array().is_none_or(Vec::is_empty) {
            rounds += 1;
            assert!(rounds < 60, "the conversation does not end: {step}");
            let answers: Vec<Value> = step["requests"]
                .as_array()
                .unwrap()
                .iter()
                .map(|request| remote.answer_mut(request))
                .collect();
            step = self
                .call(
                    Method::POST,
                    "/geneanet/sync/answers",
                    Some(json!({ "answers": answers })),
                )
                .await;
        }
        assert!(step["failure"].is_null(), "the conversation failed: {step}");
        assert_eq!(step["phase"], "ready", "{step}");
        step
    }

    /// Links the tree to [`EXPORT_GW`] or `gw`, accepting the matching.
    async fn link(&self, gw: &str, local_only: Vec<String>) -> Value {
        self.link_named(gw, "export.gw", local_only).await
    }

    /// [`Self::link`], the export named `file_name`.
    async fn link_named(&self, gw: &str, file_name: &str, local_only: Vec<String>) -> Value {
        let proposal = self.propose_named(gw, file_name).await;
        let status = self
            .call(
                Method::POST,
                "/geneanet/sync/link/confirm",
                Some(json!({ "local_only": local_only })),
            )
            .await;
        assert_eq!(status["linked"], true, "{status}");
        proposal
    }

    /// Starts linking the tree to `gw`, up to its matching; the matching.
    async fn propose(&self, gw: &str) -> Value {
        self.propose_named(gw, "export.gw").await
    }

    /// [`Self::propose`], the export named `file_name`. The window reads
    /// one entry in the edit history, of 2026-01-01, and none in the media
    /// history.
    async fn propose_named(&self, gw: &str, file_name: &str) -> Value {
        let step = self
            .call(
                Method::POST,
                "/geneanet/sync/link",
                Some(json!({
                    "gw_base64": base64::engine::general_purpose::STANDARD.encode(gw),
                    "file_name": file_name,
                    "base": "base_a",
                    "sosa_reference": 1,
                })),
            )
            .await;
        let remote = Remote {
            editing: vec![edit(2, "2026-01-01T10:00:00+00:00", KEY_A, true)],
            ..Remote::default()
        };
        self.converse(step, &remote).await;
        self.call(Method::GET, "/geneanet/sync/link", None).await
    }

    /// The remote as the link left it: each person and family of the base,
    /// numbered.
    async fn remote(&self) -> Remote {
        let mut remote = Remote::default();
        let mut index = 0;
        for base in self.bases().await {
            index += 1;
            match base.kind {
                GeneanetBaseKind::Person => {
                    let record: GwPerson =
                        canonical::from_json(&base.record, canonical::FORMAT_VERSION).unwrap();
                    let key = base.remote_key.clone().unwrap();
                    remote.persons.insert(
                        index,
                        to_person(&record, &key, index, &format!("digest-{index}")),
                    );
                }
                GeneanetBaseKind::Family => {
                    let record: GwFamily =
                        canonical::from_json(&base.record, canonical::FORMAT_VERSION).unwrap();
                    remote.family_records.insert(index, record);
                }
            }
        }
        remote
    }
}

/// A fake Geneanet: what each request of the window would answer.
#[derive(Default, Clone)]
struct Remote {
    /// Persons by index.
    persons: BTreeMap<i32, write::Person>,
    /// Families by index, in the canonical form.
    family_records: BTreeMap<i32, GwFamily>,
    /// The edit history, newest first.
    editing: Vec<Value>,
    /// The media history, newest first.
    media: Vec<Value>,
    collection: Option<Value>,
    files: HashMap<String, Vec<u8>>,
    /// Keys whose graph Geneanet answers with bytes that are no graph.
    garbled: Vec<String>,
    /// Whether Geneanet hands its saisie answers back converted to text:
    /// each byte read as Latin-1 and written as UTF-8.
    as_text: bool,
    /// Keys whose writes Geneanet refuses, with its reason.
    refuse: HashMap<String, String>,
    /// The media deposits, by id.
    deposits: BTreeMap<i64, Deposit>,
    /// The next id Geneanet gives a deposit, a view or a reference.
    next: i64,
    /// Whether the writes enter the histories, as the user's own changes;
    /// how many did.
    logs: bool,
    logged: u32,
    /// The requests answered: the mode of a saisie one, the kind of another.
    asked: Vec<String>,
}

/// A deposit of the fake Geneanet.
#[derive(Default, Clone, Debug)]
struct Deposit {
    title: String,
    kind: String,
    private: bool,
    views: Vec<i64>,
    references: BTreeMap<i64, Reference>,
    transcripts: HashMap<i64, String>,
}

/// A reference of the fake Geneanet: its person's key, and its box.
#[derive(Default, Clone, Debug)]
struct Reference {
    key: String,
    face: Option<[i64; 4]>,
}

impl Remote {
    fn index_of(&self, key: &str) -> i32 {
        self.persons
            .iter()
            .find(|(_, p)| key_of(p) == key)
            .map(|(index, _)| *index)
            .unwrap_or_else(|| panic!("no remote person {key}"))
    }

    /// Answers `request` as [`Self::answer`] does, a write changing the
    /// remote as Geneanet would.
    fn answer_mut(&mut self, request: &Value) -> Value {
        let url = request["url"].as_str().unwrap_or("");
        let kind = request["kind"].as_str().unwrap();
        self.asked.push(match kind {
            "saisie" => query(url, "arbre").to_owned(),
            _ => kind.to_owned(),
        });
        if request["kind"] == "saisie" && query(url, "arbre").ends_with("_ok") {
            let body = request::body_bytes(request["body"].as_str().unwrap()).unwrap();
            let bytes = self.write(query(url, "arbre"), &body);
            let data = base64::engine::general_purpose::STANDARD.encode(bytes);
            return json!({ "id": request["id"], "status": 200, "data": data });
        }
        if request["kind"] == "media" {
            let form: Value = serde_json::from_str(request["body"].as_str().unwrap()).unwrap();
            let (status, data) = self.media_write(url, &form);
            return json!({ "id": request["id"], "status": status, "data": data });
        }
        self.answer(request)
    }

    /// A date for the next entry of a history, later than the others.
    fn next_second(&mut self) -> String {
        self.logged += 1;
        format!("2026-01-03 10:00:{:02}", self.logged)
    }

    /// Enters a write of the person of `key` in the edit history.
    fn log_edit(&mut self, kind: i64, key: &str) {
        if self.logs {
            let date = format!("{}+00:00", self.next_second().replace(' ', "T"));
            self.editing.insert(0, edit(kind, &date, key, true));
        }
    }

    /// Enters a picture of the person of `key` in the media history.
    fn log_media(&mut self, key: &str) {
        if self.logs {
            let date = self.next_second();
            let key = RemoteKey::parse(key).unwrap();
            self.media.insert(
                0,
                json!({
                    "modification_type": "ADD_MEDIA_PORTRAIT",
                    "editor": "account-a",
                    "date": date,
                    "person": {"n": key.n, "p": key.p, "oc": key.oc},
                }),
            );
        }
    }

    fn give_id(&mut self) -> i64 {
        self.next += 1;
        1_000 + self.next
    }

    /// A write of the media API, as Geneanet was observed to take it: the
    /// box of a boxed reference stays where it is.
    fn media_write(&mut self, url: &str, form: &Value) -> (u16, String) {
        let method = form["method"].as_str().unwrap();
        let field = |name: &str| {
            form["fields"]
                .as_array()
                .unwrap()
                .iter()
                .find(|pair| pair[0] == name)
                .map(|pair| pair[1].as_str().unwrap().to_owned())
        };
        let face = || -> Option<[i64; 4]> {
            let side = |name: &str| {
                field(&format!("reference[face][position][{name}]"))?
                    .parse()
                    .ok()
            };
            Some([side("x1")?, side("y1")?, side("x2")?, side("y2")?])
        };
        let path: Vec<&str> = url
            .strip_prefix("/media/api/deposits")
            .expect("a deposit's address")
            .split('/')
            .filter(|part| !part.is_empty())
            .collect();
        let number = |at: usize| path[at].parse::<i64>().unwrap();
        if path.is_empty() {
            if let Some(why) = refused_upload(&form["files"], &field("deposit[title]").unwrap()) {
                return (400, why);
            }
            let id = self.give_id();
            let views: Vec<i64> = form["files"]
                .as_array()
                .unwrap()
                .iter()
                .map(|_| self.give_id())
                .collect();
            let private = field("deposit[private]").as_deref() == Some("1");
            let answer = json!({
                "id": id, "private": private,
                "views": views.iter().zip(1..).map(|(id, page)| json!({ "id": id, "page": page }))
                    .collect::<Vec<_>>(),
            });
            self.deposits.insert(
                id,
                Deposit {
                    title: field("deposit[title]").unwrap(),
                    kind: field("deposit[type]").unwrap(),
                    private,
                    views,
                    ..Deposit::default()
                },
            );
            return (201, answer.to_string());
        }
        if !self.deposits.contains_key(&number(0)) {
            return (404, String::new());
        }
        if path.len() == 1 {
            assert_eq!(method, "DELETE");
            self.deposits.remove(&number(0));
            return (204, String::new());
        }
        let new = self.give_id();
        let deposit = self.deposits.get_mut(&number(0)).unwrap();
        assert!(deposit.views.contains(&number(2)), "{url}");
        match (path[3], path.get(4), method) {
            ("transcripts", None, "POST") => {
                let text = field("transcript[content]").unwrap();
                deposit.transcripts.insert(number(2), text);
                (200, json!({ "id": new }).to_string())
            }
            ("references", None, "POST") => {
                let key = field("reference[geneweb][ref]").unwrap();
                let face = face();
                let named = key.clone();
                deposit.references.insert(new, Reference { key, face });
                self.log_media(&named);
                (201, json!({ "id": new }).to_string())
            }
            ("references", Some(_), "PATCH") => {
                let reference = deposit.references.get_mut(&number(4)).unwrap();
                match face() {
                    Some(face) => {
                        reference.face.get_or_insert(face);
                    }
                    None => reference.face = None,
                }
                (200, "{}".to_owned())
            }
            ("references", Some(_), "DELETE") => {
                deposit.references.remove(&number(4));
                (204, String::new())
            }
            other => panic!("unexpected media write {other:?}"),
        }
    }

    /// A write's answer: refused for a key [`Self::refuse`] names or a
    /// stale digest, otherwise made, each person written given a new
    /// digest.
    fn write(&mut self, mode: &str, body: &[u8]) -> Vec<u8> {
        let refused = |reason: &str| {
            request::encode(&write::ModificationStatus {
                is_base_updated: false,
                base_warnings: vec![reason.to_owned()],
                ..write::ModificationStatus::default()
            })
        };
        let taken = |index: i32| {
            request::encode(&write::ModificationStatus {
                is_base_updated: true,
                index_person: Some(index),
                ..write::ModificationStatus::default()
            })
        };
        match mode {
            "edit_person_ok" => {
                let mut person = request::decode::<write::Person>(body).unwrap();
                if let Some(reason) = self.refuse.get(&key_of(&person)) {
                    return refused(reason);
                }
                let held = &self.persons[&person.index];
                if held.digest != person.digest {
                    return refused("The base has changed");
                }
                person.digest = format!("{}+", held.digest);
                let index = person.index;
                let key = key_of(&person);
                self.persons.insert(index, person);
                self.log_edit(2, &key);
                taken(index)
            }
            "edit_family_ok" => {
                let asked = request::decode::<write::EditFamilyOk>(body).unwrap();
                let family = asked.family;
                for spouse in [&family.father, &family.mother] {
                    if self.persons[&spouse.index].digest != spouse.digest {
                        return refused("The base has changed");
                    }
                }
                self.family_records
                    .insert(family.index, remote::family(&family));
                // The write gives the spouses another digest.
                for spouse in [&family.father, &family.mother] {
                    self.persons
                        .get_mut(&spouse.index)
                        .unwrap()
                        .digest
                        .push('*');
                }
                self.log_edit(8, &key_of(&family.father));
                taken(asked.index_person)
            }
            "del_family_ok" => {
                let asked = request::decode::<write::IndexPersonAndFamily>(body).unwrap();
                self.family_records.remove(&asked.index_family);
                taken(asked.index_person)
            }
            "add_family_ok" => {
                let asked = request::decode::<write::AddFamilyOk>(body).unwrap();
                let (family, father) = self.create_family(asked.family);
                request::encode(&write::ModificationStatus {
                    is_base_updated: true,
                    index_person: Some(if asked.index_person >= 0 {
                        asked.index_person
                    } else {
                        father
                    }),
                    index_family: Some(family),
                    ..write::ModificationStatus::default()
                })
            }
            "add_parents_ok" => {
                let asked = request::decode::<write::AddParentsOk>(body).unwrap();
                let (family, father) = self.create_family(asked.family);
                let father = self.persons[&father].clone();
                self.persons.get_mut(&asked.index_person).unwrap().father =
                    Some(write::SimplePerson {
                        index: father.index,
                        lastname: father.lastname,
                        firstname: father.firstname,
                        ..write::SimplePerson::default()
                    });
                request::encode(&write::ModificationStatus {
                    is_base_updated: true,
                    index_person: Some(asked.index_person),
                    index_family: Some(family),
                    ..write::ModificationStatus::default()
                })
            }
            "add_child_ok" => {
                let asked = request::decode::<write::AddChildOk>(body).unwrap();
                let child = self.create_person(asked.child);
                let key = key_of(&self.persons[&child]);
                self.family_records
                    .get_mut(&asked.index_family)
                    .unwrap()
                    .children
                    .push(canonical::GwRef(key));
                taken(asked.index_person)
            }
            "del_person_ok" => {
                let asked = request::decode::<write::IndexPerson>(body).unwrap();
                self.persons.remove(&asked.index);
                taken(asked.index)
            }
            other => panic!("unexpected write {other}"),
        }
    }

    /// A person a write creates: the next index, a digest of its own.
    fn create_person(&mut self, mut person: write::Person) -> i32 {
        if person.create_link == write::CreateOrLink::Link as i32 {
            return person.index;
        }
        let index = self.persons.keys().max().copied().unwrap_or(0) + 100;
        person.index = index;
        person.create_link = write::CreateOrLink::Link as i32;
        person.digest = format!("created-{index}");
        self.persons.insert(index, person);
        index
    }

    /// A family a write creates, with its spouses created or linked; its
    /// index and its father's.
    fn create_family(&mut self, family: write::Family) -> (i32, i32) {
        let father = self.create_person(family.father);
        let mother = self.create_person(family.mother);
        let index = self.family_records.keys().max().copied().unwrap_or(0) + 100;
        let key = |index: i32| canonical::GwRef(key_of(&self.persons[&index]));
        let record = GwFamily {
            father: Some(key(father)),
            mother: Some(key(mother)),
            children: family
                .children
                .iter()
                .map(|child| key(child.index))
                .collect(),
            events: Vec::new(),
            notes: None,
            sources: None,
        };
        self.family_records.insert(index, record);
        (index, father)
    }

    fn person_mut(&mut self, key: &str) -> &mut write::Person {
        let index = self.index_of(key);
        self.persons.get_mut(&index).unwrap()
    }

    fn answer(&self, request: &Value) -> Value {
        let id = request["id"].clone();
        let url = request["url"].as_str().unwrap_or("");
        let data = match request["kind"].as_str().unwrap() {
            "history" => {
                let entries = if url.contains("/editing") {
                    &self.editing
                } else {
                    &self.media
                };
                let offset: usize = query(url, "offset").parse().unwrap();
                let limit: usize = query(url, "limit").parse().unwrap();
                let page: Vec<&Value> = entries.iter().skip(offset).take(limit).collect();
                json!({ "elements": page, "total_elements": entries.len() }).to_string()
            }
            "saisie" => {
                let body = request::body_bytes(request["body"].as_str().unwrap()).unwrap();
                let mut bytes = self.saisie(url, &body);
                if self.as_text {
                    bytes = bytes
                        .iter()
                        .map(|b| char::from(*b))
                        .collect::<String>()
                        .into_bytes();
                }
                base64::engine::general_purpose::STANDARD.encode(bytes)
            }
            "media_collection" => self.collection.clone().unwrap().to_string(),
            "fetch" => base64::engine::general_purpose::STANDARD.encode(&self.files[url]),
            other => panic!("unexpected request {other}"),
        };
        json!({ "id": id, "status": 200, "data": data })
    }

    fn saisie(&self, url: &str, body: &[u8]) -> Vec<u8> {
        match query(url, "arbre") {
            "edit_person" => {
                let asked = request::decode::<write::IndexPerson>(body).unwrap();
                request::encode(&self.persons[&asked.index])
            }
            "graph_v2" => {
                let asked = request::decode::<read::GraphTreeParams>(body).unwrap();
                let wanted = RemoteKey::folded(
                    asked.identifier_person.n.as_deref().unwrap(),
                    asked.identifier_person.p.as_deref().unwrap(),
                    u32::try_from(asked.identifier_person.oc.unwrap_or(0)).unwrap(),
                )
                .to_string();
                if self.garbled.contains(&wanted) {
                    return vec![0xff; 8];
                }
                // A key Geneanet does not find answers an empty graph.
                if !self.persons.values().any(|p| key_of(p) == wanted) {
                    return request::encode(&read::GraphTree::default());
                }
                let node = |id: i64, key: &str, ifam: Option<i64>| {
                    let index = self.index_of(key);
                    let person = &self.persons[&index];
                    let key = RemoteKey::parse(key).unwrap();
                    read::Node {
                        id,
                        person: read::PersonTree {
                            index,
                            lastname: person.lastname.clone(),
                            firstname: person.firstname.clone(),
                            n: key.n,
                            p: key.p,
                            occ: i32::try_from(key.oc).unwrap(),
                            ..read::PersonTree::default()
                        },
                        ifam,
                    }
                };
                // The person, then each spouse reached through their family,
                // as Geneanet's graph names them.
                let spouses = self
                    .family_records
                    .iter()
                    .filter_map(|(family, record)| {
                        let (father, mother) = (record.father.as_ref()?, record.mother.as_ref()?);
                        let other = if father.0 == wanted {
                            mother
                        } else if mother.0 == wanted {
                            father
                        } else {
                            return None;
                        };
                        Some((other.0.clone(), i64::from(*family)))
                    })
                    .collect::<Vec<_>>();
                request::encode(&read::GraphTree {
                    nodes_asc: vec![node(1, &wanted, None)],
                    nodes_desc: spouses
                        .iter()
                        .zip(2..)
                        .map(|((key, family), id)| node(id, key, Some(*family)))
                        .collect(),
                    ..read::GraphTree::default()
                })
            }
            "edit_family" => {
                let asked = request::decode::<write::IndexPersonAndFamily>(body).unwrap();
                let record = &self.family_records[&asked.index_family];
                let spouse = |reference: &Option<canonical::GwRef>| {
                    reference
                        .as_ref()
                        .map(|r| self.persons[&self.index_of(&r.0)].clone())
                        .unwrap_or_default()
                };
                request::encode(&write::EditFamily {
                    family: write::Family {
                        index: asked.index_family,
                        father: spouse(&record.father),
                        mother: spouse(&record.mother),
                        children: record
                            .children
                            .iter()
                            .map(|child| {
                                let person = &self.persons[&self.index_of(&child.0)];
                                write::PersonLink {
                                    index: person.index,
                                    lastname: person.lastname.clone(),
                                    firstname: person.firstname.clone(),
                                    occ: person.occ,
                                    ..write::PersonLink::default()
                                }
                            })
                            .collect(),
                        fevents: record.events.iter().map(to_fevent).collect(),
                        comment: record.notes.clone(),
                        fsources: record.sources.clone(),
                        ..write::Family::default()
                    },
                    ..write::EditFamily::default()
                })
            }
            "get_config" => request::encode(&write::Config {
                gwf_place_format: "town, country".to_owned(),
                ..write::Config::default()
            }),
            other => panic!("unexpected mode {other}"),
        }
    }
}

fn query<'a>(url: &'a str, name: &str) -> &'a str {
    url.split(['?', '&'])
        .find_map(|part| part.strip_prefix(&format!("{name}=")))
        .unwrap_or_else(|| panic!("{name} in {url}"))
}

fn key_of(person: &write::Person) -> String {
    oxidgene_geneanet::sync::remote::person_key(person)
        .unwrap()
        .to_string()
}

/// An edit history entry of the person of `key`.
fn edit(kind: i64, date: &str, key: &str, exists: bool) -> Value {
    let key = RemoteKey::parse(key).unwrap();
    json!({
        "modification_type": kind,
        "editor": "account-a",
        "date": date,
        "person": {"n": key.n, "p": key.p, "oc": key.oc, "exists": exists},
    })
}

/// A Geneanet person saying what `record` says.
fn to_person(record: &GwPerson, key: &str, index: i32, digest: &str) -> write::Person {
    let key = RemoteKey::parse(key).unwrap();
    write::Person {
        digest: digest.to_owned(),
        index,
        sex: record.sex as i32,
        lastname: record.surname.clone(),
        firstname: record.first_name.clone(),
        occ: Some(i32::try_from(key.oc).unwrap()),
        qualifiers: record.qualifiers.clone(),
        occupation: record.occupation.clone(),
        psources: record.sources.clone(),
        notes: record.notes.clone(),
        access: Some(if record.private {
            write::Access::AccessPrivate
        } else {
            write::Access::AccessIftitles
        } as i32),
        death_type: if record.dead {
            write::DeathType::DeadDontKnowWhen
        } else {
            write::DeathType::DontKnowIfDead
        } as i32,
        pevents: record
            .events
            .iter()
            .map(|event| write::Pevent {
                pevent_type: match &event.name {
                    GwEventName::Person(kind) => Some(*kind as i32),
                    _ => None,
                },
                date: event.date.as_ref().map(to_date),
                place: event.place.clone(),
                note: event.note.clone(),
                src: event.source.clone(),
                ..write::Pevent::default()
            })
            .collect(),
        ..write::Person::default()
    }
}

fn to_fevent(event: &canonical::GwEvent) -> write::Fevent {
    write::Fevent {
        fevent_type: match &event.name {
            GwEventName::Family(kind) => Some(*kind as i32),
            _ => None,
        },
        date: event.date.as_ref().map(to_date),
        place: event.place.clone(),
        note: event.note.clone(),
        src: event.source.clone(),
        ..write::Fevent::default()
    }
}

fn to_date(date: &GwDate) -> write::Date {
    match date {
        GwDate::Dmy {
            calendar,
            precision,
            dmy,
            dmy2,
        } => {
            let dmy_of = |d: &canonical::GwDmy| write::Dmy {
                day: Some(i32::from(d.day)),
                month: Some(i32::from(d.month)),
                year: Some(d.year),
                delta: None,
            };
            write::Date {
                cal: Some(*calendar as i32),
                prec: Some(*precision as i32),
                dmy: Some(dmy_of(dmy)),
                dmy2: dmy2.as_ref().map(dmy_of),
                text: None,
            }
        }
        GwDate::Text(text) => write::Date {
            text: Some(text.clone()),
            ..write::Date::default()
        },
    }
}

/// The given names of a person's primary name.
async fn given_names(fixture: &Fixture, person: Uuid) -> String {
    let names = fixture
        .call(Method::GET, &format!("/persons/{person}/names"), None)
        .await;
    let names = names.as_array().cloned().unwrap_or_default();
    names
        .iter()
        .find(|name| name["is_primary"] == true)
        .and_then(|name| name["given_names"].as_str())
        .unwrap_or_default()
        .to_owned()
}

#[tokio::test]
async fn a_link_matches_by_identity_creates_the_rest_and_lists_what_stays_unmatched() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    let local = fixture
        .call(Method::POST, "/persons", Some(json!({ "sex": "unknown" })))
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let proposal = fixture.link(EXPORT_GW, vec![local.clone()]).await;
    assert_eq!(proposal["base"], "base_a");
    assert_eq!(proposal["remote_count"], 6);
    assert_eq!(proposal["by_identity"], 4, "{proposal}");
    let remote_unmatched: Vec<&str> = proposal["remote_unmatched"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["key"].as_str().unwrap())
        .collect();
    assert_eq!(
        remote_unmatched,
        ["branch e|person e|", "branch f|person f|"]
    );
    let local_unmatched = proposal["local_unmatched"].as_array().unwrap();
    assert_eq!(local_unmatched.len(), 1);
    assert_eq!(local_unmatched[0]["person_id"], local.as_str());

    // The export's other couple is created, with its family.
    let persons = fixture.call(Method::GET, "/persons?first=50", None).await;
    assert_eq!(persons["edges"].as_array().unwrap().len(), 7, "{persons}");
    let person_e = fixture.person("branch e|person e|").await;
    let person_f = fixture.person("branch f|person f|").await;
    assert_ne!(person_e, person_f);
    let bases = fixture.bases().await;
    assert_eq!(
        bases
            .iter()
            .filter(|b| b.kind == GeneanetBaseKind::Person)
            .count(),
        6
    );
    assert_eq!(
        bases
            .iter()
            .filter(|b| b.kind == GeneanetBaseKind::Family)
            .count(),
        2
    );
    let link = GeneanetRepo::link(&fixture.db, fixture.tree_id())
        .await
        .unwrap()
        .expect("linked");
    assert_eq!(link.base, "base_a");
    assert_eq!(link.place_format.as_deref(), Some("town, country"));
    assert_eq!(link.editing_cursor.map(|c| c.count), Some(1));
    assert_eq!(link.local_cursor, None);
    // The person kept local is marked so, and waits for nothing.
    let status = fixture.call(Method::GET, "/geneanet/sync", None).await;
    assert_eq!(status["linked"], true);
    assert_eq!(status["waiting"], 0, "{status}");

    // A second link is refused; unlinking keeps the base and the keys.
    let (code, _) = send(
        &fixture.app,
        Method::POST,
        &fixture.uri("/geneanet/sync/link"),
        Some(json!({
            "gw_base64": base64::engine::general_purpose::STANDARD.encode(EXPORT_GW),
            "file_name": "export.gw",
            "base": "base_a",
        })),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT);
    let (code, _) = send(
        &fixture.app,
        Method::DELETE,
        &fixture.uri("/geneanet/sync/link"),
        None,
    )
    .await;
    assert_eq!(code, StatusCode::NO_CONTENT);
    let kept = fixture.bases().await;
    assert_eq!(kept.len(), 8);
    assert!(
        kept.iter()
            .all(|row| !row.waiting && row.remote_record.is_none())
    );
    let persons = fixture.call(Method::GET, "/persons?first=50", None).await;
    assert_eq!(persons["edges"].as_array().unwrap().len(), 7);
    // What each person is on Geneanet stays, without the link's marks: the
    // person kept local is no longer marked, and indexes are read again.
    let identities = GeneanetRepo::identities_in_tree(&fixture.db, fixture.tree_id())
        .await
        .unwrap();
    assert_eq!(identities.len(), 6, "{identities:?}");
    assert!(
        identities
            .iter()
            .all(|identity| identity.remote_key.is_some()
                && identity.remote_index.is_none()
                && !identity.local_only)
    );
    // A new link finds every person by that identity.
    let proposal = fixture.link(EXPORT_GW, vec![local]).await;
    assert_eq!(proposal["by_identity"], 6, "{proposal}");
    assert!(proposal["remote_unmatched"].as_array().unwrap().is_empty());
    let persons = fixture.call(Method::GET, "/persons?first=50", None).await;
    assert_eq!(persons["edges"].as_array().unwrap().len(), 7);
}

#[tokio::test]
async fn a_link_without_identities_matches_by_key_years_and_parents() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    let identities: Vec<Uuid> = GeneanetRepo::identities_in_tree(&fixture.db, fixture.tree_id())
        .await
        .unwrap()
        .iter()
        .map(|identity| identity.id)
        .collect();
    GeneanetRepo::delete_identities(&fixture.db, fixture.tree_id(), &identities)
        .await
        .unwrap();

    let proposal = fixture.link(FAMILY_GW, Vec::new()).await;
    assert_eq!(proposal["by_identity"], 0);
    assert_eq!(proposal["by_key"], 4, "{proposal}");
    assert!(proposal["remote_unmatched"].as_array().unwrap().is_empty());
    // Matched, not created: the tree keeps its four persons.
    let persons = fixture.call(Method::GET, "/persons?first=50", None).await;
    assert_eq!(persons["edges"].as_array().unwrap().len(), 4);
    assert_ne!(fixture.person(KEY_A).await, fixture.person(KEY_C).await);
}

#[tokio::test]
async fn a_sync_applies_geneanet_keeps_oxidgene_waiting_and_settles_conflicts() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    let (a, b, c, d) = (
        fixture.person(KEY_A).await,
        fixture.person(KEY_B).await,
        fixture.person(KEY_C).await,
        fixture.person(KEY_D).await,
    );
    let mut remote = fixture.remote().await;

    // OxidGene: person b made private; person c given a note; person d
    // made a man, as on Geneanet.
    fixture
        .call(
            Method::PUT,
            &format!("/persons/{b}"),
            Some(json!({ "privacy": "private" })),
        )
        .await;
    fixture
        .call(
            Method::POST,
            "/notes",
            Some(json!({ "person_id": c, "text": "Local note." })),
        )
        .await;
    fixture
        .call(
            Method::PUT,
            &format!("/persons/{d}"),
            Some(json!({ "sex": "male" })),
        )
        .await;
    // Geneanet: person a's occupation, person c's note, person d's sex.
    remote.person_mut(KEY_A).occupation = Some("Carpenter".to_owned());
    remote.person_mut(KEY_A).digest = "digest-a2".to_owned();
    remote.person_mut(KEY_C).notes = Some("Remote note.".to_owned());
    remote.person_mut(KEY_C).digest = "digest-c2".to_owned();
    remote.person_mut(KEY_D).sex = write::Sex::Male as i32;
    remote.person_mut(KEY_D).digest = "digest-d2".to_owned();
    remote.editing = vec![
        edit(2, "2026-01-02T10:00:06+00:00", KEY_D, true),
        edit(2, "2026-01-02T10:00:05+00:00", KEY_C, true),
        edit(17, "2026-01-02T10:00:04+00:00", KEY_A, true),
        edit(2, "2026-01-01T10:00:00+00:00", KEY_A, true),
    ];
    // Geneanet: a new photograph of person a.
    let rendition = "https://gw.geneanet.org/public/img/media/view50/normal.png";
    remote.files.insert(rendition.to_owned(), png(60, 40));
    remote.media = vec![json!({
        "modification_type": "ADD_MEDIA_PORTRAIT",
        "editor": "account-a",
        "date": "2026-01-02 11:00:00",
        "person": {"n": "branch a", "p": "person a", "oc": "", "ref": KEY_A},
    })];
    remote.collection = Some(json!({
        "deposits": [{"id": 5, "title": "Portrait", "type": "portraits", "private": true,
                       "views": [{"id": 50, "page": 1, "files": {"normal": rendition}}]}],
        "references": [{
            "id": 501,
            "deposit": {"id": 5, "views": [{"id": 50}]},
            "firstname": "person_a", "lastname": "BRANCH_A",
            "reference_extra_geneweb": {"ref": KEY_A},
        }],
        "view_references": {},
    }));

    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/start",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    fixture.converse(step, &remote).await;
    let review = fixture
        .call(Method::GET, "/geneanet/sync/review", None)
        .await;
    let records = review["records"].as_array().unwrap();
    let record = |person: Uuid| {
        records
            .iter()
            .find(|r| r["entity_id"] == person.to_string())
            .unwrap_or_else(|| panic!("{person} in {review}"))
            .clone()
    };
    // Conflicts first.
    assert_eq!(records[0]["entity_id"], c.to_string(), "{review}");
    assert_eq!(record(c)["conflict"], true);
    assert_eq!(record(c)["lines"][0]["kind"], "conflict");
    assert_eq!(record(c)["lines"][0]["field"], "notes");
    assert_eq!(record(c)["lines"][0]["geneanet"], "Remote note.");
    assert_eq!(record(c)["editor"], "account-a");
    assert_eq!(record(a)["to_oxidgene"], true);
    assert_eq!(record(a)["lines"][0]["field"], "occupation");
    assert_eq!(record(b)["to_geneanet"], true);
    assert_eq!(record(b)["to_oxidgene"], false);
    // Changed alike on both sides: not listed.
    assert!(
        records.iter().all(|r| r["entity_id"] != d.to_string()),
        "{review}"
    );
    assert_eq!(review["media"][0]["kind"], "new_medium", "{review}");
    assert_eq!(
        review["media"][0]["records"][0]["entity_id"],
        a.to_string(),
        "{review}"
    );

    // Refused, and nothing applied: a record the review does not list, a
    // direction with nothing to send, a conflict without a side.
    for resolution in [
        json!({ "record": Uuid::now_v7().to_string(), "side": "geneanet" }),
        json!({ "record": record(b)["id"], "side": "geneanet" }),
        json!({ "record": record(c)["id"], "fields": [{ "path": "sex", "side": "geneanet" }] }),
    ] {
        let (code, _) = send(
            &fixture.app,
            Method::POST,
            &fixture.uri("/geneanet/sync/apply"),
            Some(json!({ "resolutions": [resolution] })),
        )
        .await;
        assert_eq!(code, StatusCode::BAD_REQUEST, "{resolution}");
    }
    let receipt = fixture
        .apply(all_of(&review, &[(&record(c)["id"], "geneanet")]))
        .await;
    assert_eq!(receipt["review_changed"], false, "{receipt}");
    assert_eq!(receipt["persons_changed"], 2, "{receipt}");
    assert_eq!(receipt["waiting"], 1, "{receipt}");
    assert_eq!(receipt["media_changes"], 1, "{receipt}");

    // OxidGene took Geneanet's changes.
    let events = fixture
        .call(
            Method::GET,
            &format!("/events?person_id={a}&first=50"),
            None,
        )
        .await;
    assert!(
        events["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["node"]["description"] == "Carpenter"),
        "{events}"
    );
    let notes = fixture
        .call(Method::GET, &format!("/notes?person_id={c}"), None)
        .await;
    let texts: Vec<&str> = notes
        .as_array()
        .or_else(|| notes["edges"].as_array())
        .unwrap()
        .iter()
        .map(|n| n["text"].as_str().or(n["node"]["text"].as_str()).unwrap())
        .collect();
    assert_eq!(texts, ["Remote note."]);
    let person_b = fixture
        .call(Method::GET, &format!("/persons/{b}"), None)
        .await;
    assert_eq!(person_b["privacy"], "private");
    let media = GeneanetRepo::identities_in_tree(&fixture.db, fixture.tree_id())
        .await
        .unwrap();
    assert!(
        media.iter().any(
            |i| matches!(i.record, GeneanetRecord::MediaLink(_)) && i.reference_id == Some(501)
        )
    );

    // The base took Geneanet's state, with its digest and index; person b
    // waits, Geneanet's state still its base.
    let bases = fixture.bases().await;
    let base = |person: Uuid| bases.iter().find(|b| b.entity_id == person).unwrap();
    assert_eq!(base(a).digest.as_deref(), Some("digest-a2"));
    assert_eq!(
        base(a).remote_index,
        Some(i64::from(remote.index_of(KEY_A)))
    );
    assert!(!base(a).waiting);
    assert!(base(b).waiting);
    assert_eq!(base(d).digest.as_deref(), Some("digest-d2"));
    let status = fixture.call(Method::GET, "/geneanet/sync", None).await;
    assert_eq!(status["waiting"], 1);
    assert!(status["synced_at"].is_string());
    let link = GeneanetRepo::link(&fixture.db, fixture.tree_id())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        link.editing_cursor.map(|c| c.at.to_string()).as_deref(),
        Some("2026-01-02 10:00:06")
    );
    assert_eq!(
        link.media_cursor.map(|c| c.at.to_string()).as_deref(),
        Some("2026-01-02 11:00:00")
    );
    assert!(link.local_cursor.is_some());
    // The change history records the sync's writes under its source.
    let log = fixture
        .call(Method::GET, "/audit?category=import", None)
        .await;
    let entries = log["edges"]
        .as_array()
        .or_else(|| log["entries"].as_array());
    assert!(
        entries
            .unwrap()
            .iter()
            .any(|e| e["node"]["details"]["format"] == "geneanet_sync"
                || e["details"]["format"] == "geneanet_sync"),
        "{log}"
    );

    // A second sync: person c renamed on Geneanet, person b deleted there
    // while waiting here, person d deleted there; person a deleted here.
    let mut renamed = remote.person_mut(KEY_C).clone();
    renamed.firstname = "person_g".to_owned();
    renamed.occ = Some(0);
    renamed.digest = "digest-g".to_owned();
    let index_c = remote.index_of(KEY_C);
    remote.persons.insert(index_c, renamed);
    let index_b = remote.index_of(KEY_B);
    let index_d = remote.index_of(KEY_D);
    remote.persons.remove(&index_b);
    remote.persons.remove(&index_d);
    remote.editing = vec![
        edit(3, "2026-01-03T10:00:03+00:00", KEY_D, false),
        edit(3, "2026-01-03T10:00:02+00:00", KEY_B, false),
        edit(2, "2026-01-03T10:00:01+00:00", KEY_G, true),
        edit(2, "2026-01-02T10:00:05+00:00", KEY_C, false),
        edit(2, "2026-01-02T10:00:06+00:00", KEY_D, false),
    ];
    remote
        .editing
        .sort_by(|x, y| y["date"].as_str().cmp(&x["date"].as_str()));
    remote.media.clear();
    fixture
        .call(Method::DELETE, &format!("/persons/{a}"), None)
        .await;

    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/start",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    fixture.converse(step, &remote).await;
    let review = fixture
        .call(Method::GET, "/geneanet/sync/review", None)
        .await;
    let records = review["records"].as_array().unwrap().clone();
    let find = |change: &str| {
        records
            .iter()
            .find(|r| r["change"] == change)
            .unwrap_or_else(|| panic!("{change} in {review}"))
            .clone()
    };
    // Deleted on Geneanet, changed here: a conflict.
    let conflict = records
        .iter()
        .find(|r| r["entity_id"] == b.to_string())
        .unwrap();
    assert_eq!(conflict["conflict"], true);
    let deleted = records
        .iter()
        .find(|r| r["entity_id"] == d.to_string())
        .unwrap();
    assert_eq!(deleted["change"], "deleted_on_geneanet");
    assert_eq!(find("deleted_in_oxidgene")["to_geneanet"], true);
    // The rename is found again by its index: a change of the name only.
    let renamed = records
        .iter()
        .find(|r| r["entity_id"] == c.to_string())
        .unwrap_or_else(|| panic!("the renamed person in {review}"));
    assert_eq!(renamed["change"], "changed");
    assert_eq!(renamed["lines"][0]["field"], "first_name", "{renamed}");

    let receipt = fixture
        .apply(all_of(
            &review,
            &[(&conflict["id"], "oxidgene"), (&deleted["id"], "geneanet")],
        ))
        .await;
    assert_eq!(receipt["persons_deleted"], 1, "{receipt}");
    assert_eq!(given_names(&fixture, c).await, "person_g");
    assert_eq!(fixture.person(KEY_G).await, c);
    let (code, _) = send(
        &fixture.app,
        Method::GET,
        &fixture.uri(&format!("/persons/{d}")),
        None,
    )
    .await;
    assert_eq!(code, StatusCode::NOT_FOUND);
    // Person b stays, waiting to be created on Geneanet; person a's
    // deletion waits too, and so does the family that lost them.
    fixture
        .call(Method::GET, &format!("/persons/{b}"), None)
        .await;
    let status = fixture.call(Method::GET, "/geneanet/sync", None).await;
    assert_eq!(status["waiting"], 3, "{status}");
}

#[tokio::test]
async fn a_record_left_alone_comes_back_at_the_next_sync() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    let a = fixture.person(KEY_A).await;
    let mut remote = fixture.remote().await;
    remote.person_mut(KEY_A).occupation = Some("Weaver".to_owned());
    remote.person_mut(KEY_A).digest = "digest-a2".to_owned();
    remote.editing = vec![
        edit(17, "2026-01-02T10:00:00+00:00", KEY_A, true),
        edit(2, "2026-01-01T10:00:00+00:00", KEY_A, true),
    ];
    for round in 0..2 {
        let step = fixture
            .call(
                Method::POST,
                "/geneanet/sync/start",
                Some(json!({ "base": "base_a" })),
            )
            .await;
        fixture.converse(step, &remote).await;
        let review = fixture
            .call(Method::GET, "/geneanet/sync/review", None)
            .await;
        let record = review["records"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["entity_id"] == a.to_string())
            .unwrap_or_else(|| panic!("round {round}: {review}"))
            .clone();
        let choices = match round {
            0 => json!({}),
            _ => all_of(&review, &[]),
        };
        let receipt = fixture.apply(choices).await;
        assert_eq!(receipt["untouched"], u32::from(round == 0), "{receipt}");
        assert_eq!(receipt["persons_changed"], round, "{receipt}");
        assert!(record["chosen"] == false);
    }
    let events = fixture
        .call(
            Method::GET,
            &format!("/events?person_id={a}&first=50"),
            None,
        )
        .await;
    assert!(
        events["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["node"]["description"] == "Weaver"),
        "{events}"
    );
}

#[tokio::test]
async fn a_refused_mode_or_a_signed_out_window_ends_the_conversation() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/link",
            Some(json!({
                "gw_base64": base64::engine::general_purpose::STANDARD.encode(FAMILY_GW),
                "file_name": "export.gw",
                "base": "base_a",
            })),
        )
        .await;
    // The configuration answered with an HTML page: a refused mode.
    let answers: Vec<Value> = step["requests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|request| match request["kind"].as_str().unwrap() {
            "saisie" => json!({
                "id": request["id"], "status": 200,
                "data": base64::engine::general_purpose::STANDARD.encode(b"<html>error</html>"),
            }),
            _ => json!({
                "id": request["id"], "status": 200,
                "data": json!({"elements": [], "total_elements": 0}).to_string(),
            }),
        })
        .collect();
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/answers",
            Some(json!({ "answers": answers })),
        )
        .await;
    assert_eq!(step["failure"], "refused", "{step}");
    // The conversation is over.
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/answers",
            Some(json!({ "answers": [] })),
        )
        .await;
    assert_eq!(step["failure"], "no_session");

    fixture.link(FAMILY_GW, Vec::new()).await;
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/start",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    let id = step["requests"][0]["id"].clone();
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/answers",
            Some(json!({ "answers": [{ "id": id, "status": 403, "error": "HTTP 403" }] })),
        )
        .await;
    assert_eq!(step["failure"], "signed_out");
    // Another tree than the one linked.
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/start",
            Some(json!({ "base": "base_b" })),
        )
        .await;
    assert_eq!(step["failure"], "wrong_tree");
}

/// A Geneanet account holds one tree, linked to one tree at a time: the
/// link of a second tree to the same account ends at once, on both
/// surfaces, and the first link stays.
#[tokio::test]
async fn an_account_s_tree_is_linked_to_one_tree_at_a_time() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    let other = ok(
        &fixture.app,
        Method::POST,
        "/api/v1/trees",
        Some(json!({ "name": "Another" })),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let step = ok(
        &fixture.app,
        Method::POST,
        &format!("/api/v1/trees/{other}/geneanet/sync/link"),
        Some(json!({
            "gw_base64": base64::engine::general_purpose::STANDARD.encode(FAMILY_GW),
            "file_name": "export.gw",
            "base": "base_a",
        })),
    )
    .await;
    assert_eq!(step["failure"], "linked_elsewhere", "{step}");
    assert!(step["requests"].as_array().unwrap().is_empty());
    #[cfg(feature = "graphql")]
    {
        let data = gql_ok(
            &fixture.app,
            "mutation($t: ID!, $i: GeneanetLinkInput!) {
            startGeneanetLink(treeId: $t, input: $i) { requests { id } failure }
        }",
            json!({ "t": other, "i": {
                "gwBase64": base64::engine::general_purpose::STANDARD.encode(FAMILY_GW),
                "fileName": "export.gw",
                "base": "base_a",
            }}),
        )
        .await;
        assert_eq!(data["startGeneanetLink"]["failure"], "LINKED_ELSEWHERE");
    }
    let status = ok(
        &fixture.app,
        Method::GET,
        &format!("/api/v1/trees/{other}/geneanet/sync"),
        None,
    )
    .await;
    assert_eq!(status["linked"], false);
    let status = fixture.call(Method::GET, "/geneanet/sync", None).await;
    assert_eq!(status["linked"], true);
    assert_eq!(status["base"], "base_a");
}

#[tokio::test]
async fn record_writes_are_turned_on_and_off_over_rest_and_graphql() {
    let fixture = Fixture::new().await;
    // An unlinked tree has no switch to turn.
    let (refused, _) = send(
        &fixture.app,
        Method::PUT,
        &format!("/api/v1/trees/{}/geneanet/sync/record-writes", fixture.tree),
        Some(json!({ "enabled": true })),
    )
    .await;
    assert_eq!(refused, StatusCode::CONFLICT);

    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    let status = fixture.call(Method::GET, "/geneanet/sync", None).await;
    assert_eq!(status["record_writes"], false, "off by default: {status}");
    let status = fixture
        .call(
            Method::PUT,
            "/geneanet/sync/record-writes",
            Some(json!({ "enabled": true })),
        )
        .await;
    assert_eq!(status["record_writes"], true);
    assert_eq!(status["linked"], true);

    #[cfg(feature = "graphql")]
    {
        let data = gql_ok(
            &fixture.app,
            "mutation($t: ID!) {
            setGeneanetRecordWrites(treeId: $t, enabled: false) { recordWrites linked }
        }",
            json!({ "t": fixture.tree }),
        )
        .await;
        assert_eq!(data["setGeneanetRecordWrites"]["recordWrites"], false);
        let data = gql_ok(
            &fixture.app,
            "query($t: ID!) { geneanetSyncStatus(treeId: $t) { recordWrites } }",
            json!({ "t": fixture.tree }),
        )
        .await;
        assert_eq!(data["geneanetSyncStatus"]["recordWrites"], false);
    }
}

/// The persons outside the tree are left out unless asked for, over REST
/// and GraphQL alike.
#[tokio::test]
async fn the_persons_outside_the_tree_are_asked_for_over_rest_and_graphql() {
    let fixture = Fixture::new().await;
    let enabled = Some(json!({ "enabled": true }));
    let (refused, _) = send(
        &fixture.app,
        Method::PUT,
        &fixture.uri("/geneanet/sync/outside-tree"),
        enabled.clone(),
    )
    .await;
    assert_eq!(refused, StatusCode::CONFLICT);
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    let status = fixture.call(Method::GET, "/geneanet/sync", None).await;
    assert_eq!(status["outside_tree"], false, "off by default: {status}");
    let status = fixture
        .call(Method::PUT, "/geneanet/sync/outside-tree", enabled)
        .await;
    assert_eq!(status["outside_tree"], true);
    assert_eq!(status["record_writes"], false, "the other switch is kept");
    #[cfg(feature = "graphql")]
    {
        let data = gql_ok(
            &fixture.app,
            "mutation($t: ID!) {
            setGeneanetOutsideTree(treeId: $t, enabled: false) { outsideTree linked }
        }",
            json!({ "t": fixture.tree }),
        )
        .await;
        assert_eq!(data["setGeneanetOutsideTree"]["outsideTree"], false);
    }
}

/// Person b made private in OxidGene, a sync applied: b waits for
/// Geneanet. With the record-by-record writes on, the pass finds b by key,
/// reads them, writes them and reads them again: Geneanet holds the change
/// and b's base no longer waits. A write Geneanet refuses keeps its record
/// waiting with Geneanet's reason, on the status.
#[tokio::test]
async fn waiting_records_are_written_on_geneanet_one_at_a_time() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    let (b, c) = (fixture.person(KEY_B).await, fixture.person(KEY_C).await);
    let mut remote = fixture.remote().await;
    fixture
        .call(
            Method::PUT,
            &format!("/persons/{b}"),
            Some(json!({ "privacy": "private" })),
        )
        .await;
    fixture
        .call(
            Method::PUT,
            &format!("/persons/{c}"),
            Some(json!({ "privacy": "private" })),
        )
        .await;
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/start",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    fixture.converse(step, &remote).await;
    let receipt = fixture.apply_all().await;
    assert_eq!(receipt["waiting"], 2, "{receipt}");

    // Off, nothing is written.
    let (refused, _) = send(
        &fixture.app,
        Method::POST,
        &format!("/api/v1/trees/{}/geneanet/sync/writes", fixture.tree),
        Some(json!({ "base": "base_a" })),
    )
    .await;
    assert_eq!(refused, StatusCode::CONFLICT);

    fixture
        .call(
            Method::PUT,
            "/geneanet/sync/record-writes",
            Some(json!({ "enabled": true })),
        )
        .await;
    remote
        .refuse
        .insert(KEY_C.to_owned(), "A reason of Geneanet's".to_owned());
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/writes",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    assert_eq!(step["phase"], "writing", "{step}");
    fixture.converse_writes(step, &mut remote).await;

    assert_eq!(
        remote.person_mut(KEY_B).access,
        Some(write::Access::AccessPrivate as i32)
    );
    assert_ne!(
        remote.person_mut(KEY_C).access,
        Some(write::Access::AccessPrivate as i32)
    );
    let bases = fixture.bases().await;
    let base_of = |person: Uuid| bases.iter().find(|base| base.entity_id == person).unwrap();
    assert!(!base_of(b).waiting, "b written");
    assert!(
        base_of(b)
            .digest
            .as_deref()
            .is_some_and(|d| d.ends_with('+'))
    );
    assert!(base_of(c).waiting, "c refused");
    // The tree's history says what left for Geneanet, as an export.
    let log = fixture
        .call(Method::GET, "/audit?category=export", None)
        .await;
    let entries = log["edges"]
        .as_array()
        .or_else(|| log["entries"].as_array())
        .unwrap()
        .clone();
    let pass = entries
        .iter()
        .map(|entry| entry.get("node").unwrap_or(entry))
        .find(|entry| entry["details"]["format"] == "geneanet_sync")
        .unwrap_or_else(|| panic!("an entry of the writes in {log}"));
    assert_eq!(pass["action"], "export", "{pass}");
    assert_eq!(pass["details"]["count"], 1, "b alone was written: {pass}");
    let status = fixture.call(Method::GET, "/geneanet/sync", None).await;
    assert_eq!(status["waiting"], 1, "{status}");
    let refused = &status["refused"][0];
    assert_eq!(refused["entity_id"], c.to_string(), "{status}");
    assert_eq!(refused["reason"], "geneanet");
    assert_eq!(refused["message"], "A reason of Geneanet's");

    // Accepted at last, the next pass, started over GraphQL where the build
    // has it, clears the reason.
    remote.refuse.clear();
    #[cfg(feature = "graphql")]
    let step = {
        let data = gql_ok(
            &fixture.app,
            "mutation($t: ID!) {
            startGeneanetWrites(treeId: $t, base: \"base_a\") {
                phase requests { id kind url body }
            }
        }",
            json!({ "t": fixture.tree }),
        )
        .await;
        let mut step = data["startGeneanetWrites"].clone();
        assert_eq!(step["phase"], "WRITING", "{step}");
        for request in step["requests"].as_array_mut().unwrap() {
            request["kind"] = json!(request["kind"].as_str().unwrap().to_lowercase());
        }
        step
    };
    #[cfg(not(feature = "graphql"))]
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/writes",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    fixture.converse_writes(step, &mut remote).await;
    assert_eq!(
        remote.person_mut(KEY_C).access,
        Some(write::Access::AccessPrivate as i32)
    );
    let status = fixture.call(Method::GET, "/geneanet/sync", None).await;
    assert_eq!(status["waiting"], 0, "{status}");
    assert_eq!(status["refused"], json!([]));
}

/// A family's change is written through one of its spouses, the family
/// found by the spouse's graph; a person changed on Geneanet since their
/// base is left for the next sync, which merges them, and not overwritten.
#[tokio::test]
async fn a_family_is_written_and_a_record_changed_on_geneanet_is_left_alone() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    fixture
        .call(
            Method::PUT,
            "/geneanet/sync/record-writes",
            Some(json!({ "enabled": true })),
        )
        .await;
    let b = fixture.person(KEY_B).await;
    let family = fixture
        .bases()
        .await
        .into_iter()
        .find(|base| base.kind == GeneanetBaseKind::Family)
        .unwrap()
        .entity_id;
    let mut remote = fixture.remote().await;
    let sync_and_write = async |remote: &mut Remote| {
        let step = fixture
            .call(
                Method::POST,
                "/geneanet/sync/start",
                Some(json!({ "base": "base_a" })),
            )
            .await;
        fixture.converse(step, remote).await;
        fixture.apply_all().await;
        let step = fixture
            .call(
                Method::POST,
                "/geneanet/sync/writes",
                Some(json!({ "base": "base_a" })),
            )
            .await;
        fixture.converse_writes(step, remote).await;
    };

    // The family's note, and person b made private.
    fixture
        .call(
            Method::POST,
            "/notes",
            Some(json!({ "family_id": family, "text": "A family note." })),
        )
        .await;
    fixture
        .call(
            Method::PUT,
            &format!("/persons/{b}"),
            Some(json!({ "privacy": "private" })),
        )
        .await;
    sync_and_write(&mut remote).await;
    let (_, written) = remote.family_records.iter().next().unwrap();
    assert_eq!(written.notes.as_deref(), Some("A family note."));
    let status = fixture.call(Method::GET, "/geneanet/sync", None).await;
    assert_eq!(status["waiting"], 0, "{status}");

    // b changed again in OxidGene, and on Geneanet since the write: the
    // pass reads another digest and leaves b alone, waiting.
    fixture
        .call(
            Method::PUT,
            &format!("/persons/{b}"),
            Some(json!({ "sex": "unknown" })),
        )
        .await;
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/start",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    fixture.converse(step, &remote).await;
    fixture.apply_all().await;
    remote.person_mut(KEY_B).occupation = Some("Weaver".to_owned());
    remote.person_mut(KEY_B).digest = "changed-on-geneanet".to_owned();
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/writes",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    fixture.converse_writes(step, &mut remote).await;
    assert_eq!(
        remote.person_mut(KEY_B).sex,
        write::Sex::Female as i32,
        "not overwritten"
    );
    let status = fixture.call(Method::GET, "/geneanet/sync", None).await;
    assert_eq!(status["waiting"], 1, "{status}");
    assert_eq!(
        status["refused"],
        json!([]),
        "left for the next sync, not refused"
    );
}

/// Persons and families created in OxidGene are created on Geneanet as the
/// website creates them: a child in the family Geneanet holds, a family
/// through the spouse Geneanet holds, each new person then written whole.
/// A person nothing on Geneanet is related to waits, saying why.
#[tokio::test]
async fn created_records_are_created_on_geneanet_through_a_held_relative() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    fixture
        .call(
            Method::PUT,
            "/geneanet/sync/record-writes",
            Some(json!({ "enabled": true })),
        )
        .await;
    let c = fixture.person(KEY_C).await;
    let held_family = fixture
        .bases()
        .await
        .into_iter()
        .find(|base| base.kind == GeneanetBaseKind::Family)
        .unwrap()
        .entity_id;
    let named = async |surname: &str, given: &str| {
        let person = fixture
            .call(Method::POST, "/persons", Some(json!({ "sex": "female" })))
            .await["id"]
            .as_str()
            .unwrap()
            .to_owned();
        fixture
            .call(
                Method::POST,
                &format!("/persons/{person}/names"),
                Some(json!({
                    "name_type": "birth",
                    "given_names": given,
                    "surname": surname,
                    "is_primary": true
                })),
            )
            .await;
        person
    };
    // A new child of the family Geneanet holds.
    let child = named("BRANCH_A", "Person_n").await;
    fixture
        .call(
            Method::POST,
            &format!("/families/{held_family}/children"),
            Some(json!({ "person_id": child, "child_type": "biological", "sort_order": 2 })),
        )
        .await;
    // A new wife of person c, in a new family.
    let wife = named("BRANCH_G", "Person_g").await;
    let family = fixture
        .call(Method::POST, "/families", Some(json!({})))
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    for (person, role) in [(c.to_string(), "husband"), (wife.clone(), "wife")] {
        fixture
            .call(
                Method::POST,
                &format!("/families/{family}/spouses"),
                Some(json!({ "person_id": person, "role": role, "sort_order": 0 })),
            )
            .await;
    }
    // A person related to nobody.
    let lone = named("BRANCH_L", "Person_l").await;

    let mut remote = fixture.remote().await;
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/start",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    fixture.converse(step, &remote).await;
    let receipt = fixture.apply_all().await;
    assert!(receipt["waiting"].as_u64().unwrap() >= 3, "{receipt}");
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/writes",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    fixture.converse_writes(step, &mut remote).await;

    let remote_person = |remote: &Remote, key: &str| {
        remote
            .persons
            .values()
            .find(|person| key_of(person) == key)
            .cloned()
            .unwrap_or_else(|| panic!("{key} on Geneanet"))
    };
    let created_child = remote_person(&remote, "branch a|person n|");
    assert_eq!(
        created_child.sex,
        write::Sex::Female as i32,
        "written whole"
    );
    let (_, held) = remote
        .family_records
        .iter()
        .find(|(_, record)| record.father.as_ref().is_some_and(|f| f.0 == KEY_A))
        .unwrap();
    assert!(
        held.children
            .iter()
            .any(|child| child.0 == "branch a|person n|")
    );
    remote_person(&remote, "branch g|person g|");
    assert!(
        remote.family_records.values().any(|record| {
            record.father.as_ref().is_some_and(|f| f.0 == KEY_C)
                && record
                    .mother
                    .as_ref()
                    .is_some_and(|m| m.0 == "branch g|person g|")
        }),
        "the new family links person c"
    );
    assert!(
        !remote
            .persons
            .values()
            .any(|p| key_of(p) == "branch l|person l|")
    );

    let status = fixture.call(Method::GET, "/geneanet/sync", None).await;
    let refused = status["refused"].as_array().unwrap();
    assert_eq!(refused.len(), 1, "{status}");
    assert_eq!(refused[0]["entity_id"], lone, "{status}");
    assert_eq!(refused[0]["reason"], "not_on_geneanet");
    assert_eq!(status["waiting"], 1, "{status}");
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn graphql_links_and_reads_as_rest_does() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    let tree = fixture.tree.clone();
    let data = gql_ok(
        &fixture.app,
        "query($t: ID!) { geneanetSyncStatus(treeId: $t) { linked waiting review } }",
        json!({ "t": tree }),
    )
    .await;
    assert_eq!(data["geneanetSyncStatus"]["linked"], false);
    let errors = gql(
        &fixture.app,
        "mutation($t: ID!) { startGeneanetSync(treeId: $t, base: \"base_a\") { phase } }",
        json!({ "t": tree }),
    )
    .await;
    assert_eq!(gql_error_code(&errors), "CONFLICT");
    let errors = gql(
        &fixture.app,
        "query($t: ID!) { geneanetReview(treeId: $t) { indexedRecords } }",
        json!({ "t": tree }),
    )
    .await;
    assert_eq!(gql_error_code(&errors), "CONFLICT");

    let data = gql_ok(
        &fixture.app,
        "mutation($t: ID!, $i: GeneanetLinkInput!) {
            startGeneanetLink(treeId: $t, input: $i) {
                phase requests { id kind url body } failure
            }
        }",
        json!({ "t": tree, "i": {
            "gwBase64": base64::engine::general_purpose::STANDARD.encode(FAMILY_GW),
            "fileName": "export.gw",
            "base": "base_a",
        }}),
    )
    .await;
    let remote = Remote::default();
    let answers: Vec<Value> = data["startGeneanetLink"]["requests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            let request = json!({
                "id": r["id"], "kind": r["kind"].as_str().unwrap().to_lowercase(),
                "url": r["url"], "body": r["body"],
            });
            remote.answer(&request)
        })
        .collect();
    let data = gql_ok(
        &fixture.app,
        "mutation($t: ID!, $i: GeneanetAnswersInput!) {
            answerGeneanet(treeId: $t, input: $i) { phase failure requests { id } }
        }",
        json!({ "t": tree, "i": { "answers": answers } }),
    )
    .await;
    assert_eq!(data["answerGeneanet"]["phase"], "READY", "{data}");
    let data = gql_ok(
        &fixture.app,
        "query($t: ID!) { geneanetLinkProposal(treeId: $t) { byIdentity remoteCount } }",
        json!({ "t": tree }),
    )
    .await;
    assert_eq!(data["geneanetLinkProposal"]["byIdentity"], 4);
    let data = gql_ok(
        &fixture.app,
        "mutation($t: ID!) {
            confirmGeneanetLink(treeId: $t, input: {}) { linked base waiting }
        }",
        json!({ "t": tree }),
    )
    .await;
    assert_eq!(data["confirmGeneanetLink"]["linked"], true);
    assert_eq!(data["confirmGeneanetLink"]["base"], "base_a");

    let data = gql_ok(
        &fixture.app,
        "mutation($t: ID!) { startGeneanetSync(treeId: $t, base: \"base_a\") { phase requests { id kind url } } }",
        json!({ "t": tree }),
    )
    .await;
    let answers: Vec<Value> = data["startGeneanetSync"]["requests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            json!({"id": r["id"], "status": 200,
                   "data": json!({"elements": [], "total_elements": 0}).to_string()})
        })
        .collect();
    let data = gql_ok(
        &fixture.app,
        "mutation($t: ID!, $i: GeneanetAnswersInput!) {
            answerGeneanet(treeId: $t, input: $i) { phase }
        }",
        json!({ "t": tree, "i": { "answers": answers } }),
    )
    .await;
    assert_eq!(data["answerGeneanet"]["phase"], "READY");
    let data = gql_ok(
        &fixture.app,
        "query($t: ID!) { geneanetReview(treeId: $t) { records { id } media { id } } }",
        json!({ "t": tree }),
    )
    .await;
    // At the first sync every linked record is compared, and the tree is
    // the export: nothing differs.
    assert_eq!(data["geneanetReview"]["records"], json!([]), "{data}");
    let data = gql_ok(
        &fixture.app,
        "mutation($t: ID!) {
            applyGeneanetSync(treeId: $t, input: {}) { reviewChanged waiting canReplace }
        }",
        json!({ "t": tree }),
    )
    .await;
    assert_eq!(data["applyGeneanetSync"]["waiting"], 0);
    assert_eq!(data["applyGeneanetSync"]["canReplace"], true);
    let data = gql_ok(
        &fixture.app,
        "mutation($t: ID!) { unlinkGeneanet(treeId: $t) }",
        json!({ "t": tree }),
    )
    .await;
    assert_eq!(data["unlinkGeneanet"], true);
}

/// Two unknown spouses (`? ?`) of one family wait for each other: the
/// couple rule pairs them by role once their children are matched.
#[tokio::test]
async fn the_unknown_spouses_of_one_family_are_matched_as_a_couple() {
    let fixture = Fixture::new().await;
    fixture.import_gw(UNKNOWN_COUPLE_GW).await;
    let proposal = fixture.link(UNKNOWN_COUPLE_GW, Vec::new()).await;
    assert_eq!(proposal["remote_count"], 4, "{proposal}");
    assert_eq!(proposal["by_identity"], 2, "{proposal}");
    assert_eq!(proposal["by_structure"], 2, "{proposal}");
    assert!(proposal["remote_unmatched"].as_array().unwrap().is_empty());
    assert!(proposal["local_unmatched"].as_array().unwrap().is_empty());
    // Matched, not created: the tree keeps its four persons.
    let persons = fixture.call(Method::GET, "/persons?first=50", None).await;
    assert_eq!(persons["edges"].as_array().unwrap().len(), 4);
    // The base names the unknown spouses as the tree's records do, by the
    // tree person (`@<id>`), never by the export's own ids.
    let tree_persons: Vec<String> = persons["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| edge["node"]["id"].as_str().unwrap().to_owned())
        .collect();
    let family = fixture
        .bases()
        .await
        .into_iter()
        .find(|base| base.kind == GeneanetBaseKind::Family)
        .expect("the family's base");
    let named: Vec<&str> = family
        .record
        .split("\"@")
        .skip(1)
        .map(|rest| &rest[..36])
        .collect();
    assert_eq!(named.len(), 2, "{}", family.record);
    assert!(
        named.iter().all(|id| tree_persons.iter().any(|p| p == id)),
        "{}",
        family.record
    );
}

/// A person Geneanet identifies on its media outside its tree is no
/// person of the export: counted apart and kept local; an export person
/// GeneWeb names by no key is listed, without a key, and created.
#[tokio::test]
async fn persons_outside_the_tree_are_kept_local_and_keyless_ones_are_listed() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    let named = |surname: &'static str, given: &'static str| {
        let fixture = &fixture;
        async move {
            let person = fixture
                .call(Method::POST, "/persons", Some(json!({ "sex": "unknown" })))
                .await["id"]
                .as_str()
                .unwrap()
                .to_owned();
            fixture
                .call(
                    Method::POST,
                    &format!("/persons/{person}/names"),
                    Some(json!({
                        "name_type": "birth",
                        "given_names": given,
                        "surname": surname,
                        "is_primary": true
                    })),
                )
                .await;
            person
        }
    };
    let outside = named("BRANCH_X", "person_x").await;
    let local = named("BRANCH_Y", "person_y").await;
    // The photograph Geneanet identifies the first on, by one reference.
    let document = MediaRepo::create_document(
        &fixture.db,
        Uuid::now_v7(),
        fixture.tree_id(),
        Some("Photograph".to_owned()),
        chrono::Utc::now(),
    )
    .await
    .unwrap();
    let link = MediaLinkRepo::create(
        &fixture.db,
        Uuid::now_v7(),
        document.id,
        Some(outside.parse().unwrap()),
        None,
        None,
        None,
        0,
    )
    .await
    .unwrap();
    GeneanetRepo::insert_identities(
        &fixture.db,
        vec![GeneanetIdentity {
            reference_id: Some(31),
            ..GeneanetIdentity::new(fixture.tree_id(), GeneanetRecord::MediaLink(link.id))
        }],
    )
    .await
    .unwrap();
    // The second, linked to a medium by no reference, is a tree person.
    MediaLinkRepo::create(
        &fixture.db,
        Uuid::now_v7(),
        document.id,
        Some(local.parse().unwrap()),
        None,
        None,
        None,
        1,
    )
    .await
    .unwrap();

    let export = format!("{FAMILY_GW}\nfam BRANCH_A person_a.0 + ? ?\n");
    let proposal = fixture.propose(&export).await;
    assert_eq!(proposal["outside_tree"], 1, "{proposal}");
    let local_unmatched: Vec<&str> = proposal["local_unmatched"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["person_id"].as_str().unwrap())
        .collect();
    assert_eq!(local_unmatched, [local.as_str()]);
    let remote_unmatched = proposal["remote_unmatched"].as_array().unwrap();
    assert_eq!(remote_unmatched.len(), 1, "{proposal}");
    assert!(remote_unmatched[0]["key"].is_null());
    assert!(remote_unmatched[0]["person_id"].is_null());
    #[cfg(feature = "graphql")]
    {
        // GraphQL reads the same matching.
        let data = gql_ok(
            &fixture.app,
            "query($t: ID!) { geneanetLinkProposal(treeId: $t) {
            outsideTree remoteUnmatched { key label } localUnmatched { personId }
        } }",
            json!({ "t": fixture.tree }),
        )
        .await;
        let gql_proposal = &data["geneanetLinkProposal"];
        assert_eq!(gql_proposal["outsideTree"], 1);
        assert!(gql_proposal["remoteUnmatched"][0]["key"].is_null());
        assert_eq!(
            gql_proposal["localUnmatched"][0]["personId"],
            local.as_str()
        );
    }

    let status = fixture
        .call(
            Method::POST,
            "/geneanet/sync/link/confirm",
            Some(json!({ "local_only": [] })),
        )
        .await;
    assert_eq!(status["linked"], true, "{status}");
    // Kept local without being ticked; the keyless person created.
    let identities = GeneanetRepo::identities_in_tree(&fixture.db, fixture.tree_id())
        .await
        .unwrap();
    let local_only = |person: &str| {
        let person: Uuid = person.parse().unwrap();
        identities
            .iter()
            .find(|identity| identity.record == GeneanetRecord::Person(person))
            .is_some_and(|identity| identity.local_only)
    };
    assert!(local_only(&outside));
    assert!(!local_only(&local));
    let persons = fixture.call(Method::GET, "/persons?first=50", None).await;
    assert_eq!(persons["edges"].as_array().unwrap().len(), 7, "{persons}");

    // Unlinking keeps the medium's reference: a new link still tells the
    // person outside the tree apart.
    let (code, _) = send(
        &fixture.app,
        Method::DELETE,
        &fixture.uri("/geneanet/sync/link"),
        None,
    )
    .await;
    assert_eq!(code, StatusCode::NO_CONTENT);
    let proposal = fixture.propose(&export).await;
    assert_eq!(proposal["outside_tree"], 1, "{proposal}");
}

/// A tree imported from a `.gw` whose notes GeneWeb writes with break tags
/// and bare ampersands, linked to the same file, has nothing to synchronise:
/// the notes compare as OxidGene stores them on both sides.
#[tokio::test]
async fn notes_written_as_geneweb_writes_them_compare_with_the_stored_ones() {
    let fixture = Fixture::new().await;
    fixture.import_gw(NOTED_GW).await;
    let person = fixture.person(KEY_A).await;
    // Stored as HTML, its breaks as newlines.
    let notes = NoteRepo::list_by_persons(&fixture.db, fixture.tree_id(), &[person])
        .await
        .unwrap();
    assert_eq!(notes.len(), 1);
    assert!(
        notes[0].text.contains("First line\nSecond line") && notes[0].text.contains("a=1&amp;b=2"),
        "{}",
        notes[0].text
    );
    fixture.link(NOTED_GW, Vec::new()).await;

    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/start",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    fixture.converse(step, &Remote::default()).await;
    let review = fixture
        .call(Method::GET, "/geneanet/sync/review", None)
        .await;
    assert!(review["records"].as_array().unwrap().is_empty(), "{review}");
}

/// The tree's family as Geneanet changed it since the import of
/// [`FAMILY_GW`]: the marriage a day later, and the daughter made a man.
const CHANGED_GW: &str = "encoding: utf-8\n\n\
fam BRANCH_A person_a.0 +2/5/1925 BRANCH_B person_b.0\n\
beg\n\
- h person_c.2\n\
- h person_d.0\n\
end\n";

/// The sync's review once the tree is linked to `gw`: its records by
/// entity.
async fn first_review(fixture: &Fixture, gw: &str) -> HashMap<String, Value> {
    fixture.link(gw, Vec::new()).await;
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/start",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    fixture.converse(step, &Remote::default()).await;
    let review = fixture
        .call(Method::GET, "/geneanet/sync/review", None)
        .await;
    review["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|record| {
            (
                record["entity_id"].as_str().unwrap().to_owned(),
                record.clone(),
            )
        })
        .collect()
}

/// A tree imported from an export and linked later to that same export,
/// which Geneanet's name dates: what changed on Geneanet between the export
/// and the link shows at the first sync, its cursors starting at the
/// export's day rather than at the newest entry the window read
/// (docs/geneanet-sync.md §5).
#[tokio::test]
async fn a_link_reads_what_changed_on_geneanet_since_the_export_s_day() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture
        .link_named(FAMILY_GW, "base_a_2025-12-31.gw", Vec::new())
        .await;
    let link = GeneanetRepo::link(&fixture.db, fixture.tree_id())
        .await
        .unwrap()
        .expect("linked");
    let cursor = |cursor: Option<oxidgene_db::repo::HistoryCursor>| {
        cursor.map(|c| (c.at.to_string(), c.count))
    };
    assert_eq!(
        cursor(link.editing_cursor),
        Some(("2025-12-30 22:00:00".to_owned(), 0))
    );
    assert_eq!(
        cursor(link.media_cursor),
        Some(("2025-12-31 00:00:00".to_owned(), 0))
    );

    // Geneanet, after the export and before the link: person a's
    // occupation, the history's newest entry, which the link's window read.
    let a = fixture.person(KEY_A).await;
    let mut remote = fixture.remote().await;
    remote.person_mut(KEY_A).occupation = Some("Carpenter".to_owned());
    remote.person_mut(KEY_A).digest = "digest-a2".to_owned();
    remote.editing = vec![edit(2, "2026-01-01T10:00:00+00:00", KEY_A, true)];
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/start",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    fixture.converse(step, &remote).await;
    let review = fixture
        .call(Method::GET, "/geneanet/sync/review", None)
        .await;
    let records = review["records"].as_array().unwrap();
    assert_eq!(records.len(), 1, "{review}");
    assert_eq!(records[0]["entity_id"], a.to_string());
    assert_eq!(records[0]["to_oxidgene"], true, "{review}");
    // The review says what it read, and since when.
    assert_eq!(
        review["read"],
        json!({
            "since": "2025-12-30T22:00:00Z",
            "edit_entries": 1,
            "media_entries": 0,
            "persons": 1,
            "families": 0,
            "not_found": [],
        })
    );
}

/// Geneanet hands its binary answers back converted to text, every byte
/// over 127 written as UTF-8: the sync reads them back as they were
/// (docs/geneanet-sync.md §3).
#[tokio::test]
async fn answers_converted_to_text_are_read_back() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    let a = fixture.person(KEY_A).await;
    let mut remote = fixture.remote().await;
    remote.as_text = true;
    // Indexes and lengths over 127, and a name past ASCII.
    for person in remote.persons.values_mut() {
        person.index += 1000;
    }
    remote.persons = remote
        .persons
        .into_values()
        .map(|person| (person.index, person))
        .collect();
    remote.person_mut(KEY_A).occupation = Some(format!("Charpentier {}", "é".repeat(80)));
    remote.person_mut(KEY_A).digest = "digest-a2".to_owned();
    remote.editing = vec![edit(2, "2026-01-02T10:00:00+00:00", KEY_A, true)];
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/start",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    fixture.converse(step, &remote).await;
    let review = fixture
        .call(Method::GET, "/geneanet/sync/review", None)
        .await;
    assert_eq!(review["read"]["not_found"], json!([]), "{review}");
    assert_eq!(review["read"]["persons"], 1, "{review}");
    let records = review["records"].as_array().unwrap();
    assert_eq!(records.len(), 1, "{review}");
    assert_eq!(records[0]["entity_id"], a.to_string());
    assert_eq!(records[0]["to_oxidgene"], true, "{review}");
}

/// A person the edit history names whom Geneanet does not find by their
/// key is not read: the review lists them, the replacement waits, and
/// applying keeps the cursor before their entry, so that the next sync
/// reads it again (docs/geneanet-sync.md §6.2).
#[tokio::test]
async fn a_person_geneanet_does_not_find_is_listed_and_read_again() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    let mut remote = fixture.remote().await;
    remote.persons.retain(|_, person| key_of(person) != KEY_A);
    // Person b's graph comes back as bytes that are no graph: listed too,
    // the sync going on without them.
    remote.garbled = vec![KEY_B.to_owned()];
    remote.editing = vec![
        edit(2, "2026-01-02T10:00:01+00:00", KEY_B, true),
        edit(2, "2026-01-02T10:00:00+00:00", KEY_A, true),
        edit(2, "2026-01-01T10:00:00+00:00", KEY_A, true),
    ];
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/start",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    fixture.converse(step, &remote).await;
    let review = fixture
        .call(Method::GET, "/geneanet/sync/review", None)
        .await;
    assert!(review["records"].as_array().unwrap().is_empty(), "{review}");
    assert_eq!(review["read"]["edit_entries"], 2, "{review}");
    assert_eq!(review["read"]["persons"], 0, "{review}");
    assert_eq!(
        review["read"]["not_found"],
        json!([KEY_A, KEY_B]),
        "{review}"
    );

    // Replacing the Geneanet tree would lose what was not read.
    let push = fixture
        .call(Method::POST, "/geneanet/sync/push", Some(json!({})))
        .await;
    assert_eq!(push["failure"], "review_pending", "{push}");

    fixture
        .call(
            Method::POST,
            "/geneanet/sync/apply",
            Some(json!({ "resolutions": [] })),
        )
        .await;
    let link = GeneanetRepo::link(&fixture.db, fixture.tree_id())
        .await
        .unwrap()
        .expect("linked");
    assert_eq!(
        link.editing_cursor.map(|c| (c.at.to_string(), c.count)),
        Some(("2026-01-02 10:00:00".to_owned(), 0))
    );
}

/// What a sync leaves unused goes with it (docs/geneanet-sync.md §7.4): a
/// source whose string was corrected on Geneanet, a birth's place and
/// source once Geneanet deleted the birth, each last state kept by the
/// sync's history entry. A source or a place something else still uses
/// stays, and so does a source the tree catalogued without citing it.
#[tokio::test]
async fn a_sync_leaves_no_source_or_place_it_made_unused() {
    let fixture = Fixture::new().await;
    fixture.import_gw(SOURCED_GW).await;
    fixture.link(SOURCED_GW, Vec::new()).await;
    fixture
        .call(
            Method::POST,
            "/sources",
            Some(json!({ "title": "Catalogued register" })),
        )
        .await;
    let tree_id = fixture.tree_id();
    let sources = || async {
        let mut sources: Vec<(String, Uuid)> = SourceRepo::list_all(&fixture.db, tree_id)
            .await
            .unwrap()
            .into_iter()
            .map(|source| (source.title, source.id))
            .collect();
        sources.sort();
        sources
    };
    let places = || async {
        let mut places: Vec<(String, Uuid)> = PlaceRepo::list_all(&fixture.db, tree_id)
            .await
            .unwrap()
            .into_iter()
            .map(|place| (place.name, place.id))
            .collect();
        places.sort();
        places
    };
    let titles = |list: &[(String, Uuid)]| list.iter().map(|(t, _)| t.clone()).collect::<Vec<_>>();
    let before = sources().await;
    assert_eq!(
        titles(&before),
        [
            "Catalogued register",
            "Register page 1",
            "Register page 2",
            "Register page 3"
        ]
    );
    let town_a = places().await;
    assert_eq!(titles(&town_a), ["Town A", "Town B"]);

    let mut remote = fixture.remote().await;
    remote.person_mut(KEY_A).psources = Some("Register page 1b".to_owned());
    remote.person_mut(KEY_A).digest = "digest-a2".to_owned();
    remote.person_mut(KEY_B).psources = Some("Register page 2b".to_owned());
    remote.person_mut(KEY_B).digest = "digest-b2".to_owned();
    remote.person_mut(KEY_D).pevents.clear();
    remote.person_mut(KEY_D).digest = "digest-d2".to_owned();
    remote.editing = vec![
        edit(2, "2026-01-02T10:00:02+00:00", KEY_D, true),
        edit(2, "2026-01-02T10:00:01+00:00", KEY_B, true),
        edit(2, "2026-01-02T10:00:00+00:00", KEY_A, true),
        edit(2, "2026-01-01T10:00:00+00:00", KEY_A, true),
    ];
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/start",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    fixture.converse(step, &remote).await;
    let receipt = fixture.apply_all().await;
    assert_eq!(receipt["persons_changed"], 3, "{receipt}");

    assert_eq!(
        titles(&sources().await),
        [
            "Catalogued register",
            "Register page 1b",
            "Register page 2",
            "Register page 2b"
        ]
    );
    assert_eq!(titles(&places().await), ["Town B"]);
    for (record_type, id) in [
        (RecordType::Source, before[1].1),
        (RecordType::Source, before[3].1),
        (RecordType::Place, town_a[0].1),
    ] {
        let kept = HistoryRepo::last_stored_state(&fixture.db, record_type, id)
            .await
            .unwrap();
        assert!(
            kept.is_some(),
            "the last state of {record_type:?} {id} is kept"
        );
    }
}

/// An import records each record as imported, the base a later link merges
/// from: linked to an export Geneanet changed since, the first sync takes
/// Geneanet's changes to OxidGene, sends OxidGene's to Geneanet, and sets a
/// field both changed differently as a conflict; unlinking and linking
/// again merges from the same base.
#[tokio::test]
async fn a_link_merges_from_the_records_as_imported() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    let bases = fixture.bases().await;
    let count = |kind: GeneanetBaseKind| bases.iter().filter(|b| b.kind == kind).count();
    assert_eq!(count(GeneanetBaseKind::Person), 4, "{bases:?}");
    assert_eq!(count(GeneanetBaseKind::Family), 1, "{bases:?}");
    let (b, d) = (fixture.person(KEY_B).await, fixture.person(KEY_D).await);
    let family = bases
        .iter()
        .find(|row| row.kind == GeneanetBaseKind::Family)
        .unwrap()
        .entity_id
        .to_string();
    // OxidGene since the import: person b made private, person d of
    // unknown sex.
    fixture
        .call(
            Method::PUT,
            &format!("/persons/{b}"),
            Some(json!({ "privacy": "private" })),
        )
        .await;
    fixture
        .call(
            Method::PUT,
            &format!("/persons/{d}"),
            Some(json!({ "sex": "unknown" })),
        )
        .await;

    let check = |records: &HashMap<String, Value>| {
        assert_eq!(records[&family]["to_oxidgene"], true, "{records:?}");
        assert_eq!(records[&family]["to_geneanet"], false, "{records:?}");
        assert_eq!(records[&b.to_string()]["to_geneanet"], true, "{records:?}");
        assert_eq!(records[&b.to_string()]["to_oxidgene"], false, "{records:?}");
        assert_eq!(records[&d.to_string()]["conflict"], true, "{records:?}");
        assert_eq!(records.len(), 3, "{records:?}");
    };
    check(&first_review(&fixture, CHANGED_GW).await);
    // The base is still the import's, Geneanet's state beside it.
    let kept = fixture.bases().await;
    let family_row = kept
        .iter()
        .find(|row| row.entity_id.to_string() == family)
        .unwrap();
    assert!(family_row.remote_record.is_some());
    assert_eq!(kept.len(), 5);

    let (code, _) = send(
        &fixture.app,
        Method::DELETE,
        &fixture.uri("/geneanet/sync/link"),
        None,
    )
    .await;
    assert_eq!(code, StatusCode::NO_CONTENT);
    check(&first_review(&fixture, CHANGED_GW).await);
}

/// Starts a sync answered by a remote that changed nothing, up to its
/// review.
async fn sync_unchanged(fixture: &Fixture) -> Value {
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/start",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    fixture.converse(step, &Remote::default()).await;
    fixture
        .call(Method::GET, "/geneanet/sync/review", None)
        .await
}

/// The Geneanet tree is replaced only once the review of a sync lists
/// nothing for OxidGene, which the replacement would lose; then the tree
/// syncs no more until linked again after the replacement, or the
/// replacement cancelled (docs/geneanet-sync.md §9.2).
#[tokio::test]
async fn the_geneanet_tree_is_replaced_only_after_a_review_with_nothing_for_oxidgene() {
    // A review listing Geneanet's changes refuses the replacement.
    let changed = Fixture::new().await;
    changed.import_gw(FAMILY_GW).await;
    let records = first_review(&changed, CHANGED_GW).await;
    assert!(
        records.values().any(|record| record["to_oxidgene"] == true),
        "{records:?}"
    );
    let status = changed.call(Method::GET, "/geneanet/sync", None).await;
    assert_eq!(status["can_replace"], false, "{status}");
    let push = changed
        .call(Method::POST, "/geneanet/sync/push", Some(json!({})))
        .await;
    assert_eq!(push["failure"], "review_pending", "{push}");
    assert!(push["gw"].is_null());

    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    // A person the reader leaves out of the synchronisation at the link.
    let kept_local = fixture
        .call(Method::POST, "/persons", Some(json!({ "sex": "unknown" })))
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    fixture
        .call(
            Method::POST,
            &format!("/persons/{kept_local}/names"),
            Some(json!({
                "name_type": "birth",
                "given_names": "person_y",
                "surname": "BRANCH_Y",
                "is_primary": true
            })),
        )
        .await;
    fixture.link(FAMILY_GW, vec![kept_local]).await;
    // No review held.
    let push = fixture
        .call(Method::POST, "/geneanet/sync/push", Some(json!({})))
        .await;
    assert_eq!(push["failure"], "review_pending", "{push}");
    let review = sync_unchanged(&fixture).await;
    assert!(review["records"].as_array().unwrap().is_empty(), "{review}");
    let status = fixture.call(Method::GET, "/geneanet/sync", None).await;
    assert_eq!(status["can_replace"], true, "{status}");
    assert!(status["replaced_at"].is_null());

    let push = fixture
        .call(Method::POST, "/geneanet/sync/push", Some(json!({})))
        .await;
    assert!(push["failure"].is_null(), "{push}");
    assert_eq!(push["file_name"], "base_a.gw");
    let gw = push["gw"].as_str().unwrap();
    // Every person under the key the import recorded, occurrence 0 unsaid.
    for key in [
        "BRANCH_A person_a + BRANCH_B person_b",
        "person_c.2",
        "person_d ",
    ] {
        assert!(gw.contains(key), "{key} in {gw}");
    }
    assert!(!gw.contains("person_y"), "{gw}");
    let status = fixture.call(Method::GET, "/geneanet/sync", None).await;
    assert!(status["replaced_at"].is_string(), "{status}");
    assert_eq!(status["can_replace"], false);
    assert_eq!(status["review"], false);

    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/start",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    assert_eq!(step["failure"], "replacement_pending", "{step}");
    let push = fixture
        .call(Method::POST, "/geneanet/sync/push", Some(json!({})))
        .await;
    assert_eq!(push["failure"], "replacement_pending", "{push}");

    let status = fixture
        .call(Method::DELETE, "/geneanet/sync/push", None)
        .await;
    assert!(status["replaced_at"].is_null(), "{status}");
    assert_eq!(status["linked"], true);
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/start",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    assert!(step["failure"].is_null(), "{step}");
}

/// After the replacement, the tree is linked again to a fresh export: every
/// person found again by their key — one created in OxidGene by the key
/// the file gave them, their name, years and parents —, the base rebuilt
/// from the export, the indexes taken afresh and the cursors at the newest
/// entries, so that the replacement's own history is not read as
/// Geneanet's changes (docs/geneanet-sync.md §9.2).
#[tokio::test]
async fn a_tree_is_linked_again_after_its_geneanet_tree_is_replaced() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    // A person created in OxidGene since the link.
    let created = fixture
        .call(Method::POST, "/persons", Some(json!({ "sex": "unknown" })))
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    fixture
        .call(
            Method::POST,
            &format!("/persons/{created}/names"),
            Some(json!({
                "name_type": "birth",
                "given_names": "person_g",
                "surname": "BRANCH_A",
                "is_primary": true
            })),
        )
        .await;
    let old: HashSet<Uuid> = fixture.bases().await.iter().map(|base| base.id).collect();
    sync_unchanged(&fixture).await;
    let push = fixture
        .call(Method::POST, "/geneanet/sync/push", Some(json!({})))
        .await;
    assert!(push["failure"].is_null(), "{push}");
    let gw = push["gw"].as_str().unwrap().to_owned();

    // Geneanet's export after the replacement: the file sent.
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/link",
            Some(json!({
                "gw_base64": base64::engine::general_purpose::STANDARD.encode(&gw),
                "file_name": "export.gw",
                "base": "base_a",
                "sosa_reference": 1,
            })),
        )
        .await;
    let remote = Remote {
        editing: vec![edit(2, "2026-03-01T10:00:00+00:00", KEY_A, true)],
        ..Remote::default()
    };
    fixture.converse(step, &remote).await;
    let proposal = fixture.call(Method::GET, "/geneanet/sync/link", None).await;
    assert_eq!(proposal["by_identity"], 4, "{proposal}");
    assert_eq!(proposal["by_key"], 1, "{proposal}");
    assert!(proposal["remote_unmatched"].as_array().unwrap().is_empty());
    assert!(proposal["local_unmatched"].as_array().unwrap().is_empty());
    let status = fixture
        .call(Method::POST, "/geneanet/sync/link/confirm", Some(json!({})))
        .await;
    assert_eq!(status["linked"], true, "{status}");
    assert!(status["replaced_at"].is_null(), "{status}");

    assert_eq!(fixture.person(KEY_G).await.to_string(), created);
    let bases = fixture.bases().await;
    assert_eq!(bases.len(), 6, "{bases:?}");
    assert!(
        bases
            .iter()
            .all(|base| !old.contains(&base.id) && base.remote_record.is_none() && !base.waiting),
        "{bases:?}"
    );
    let identities = GeneanetRepo::identities_in_tree(&fixture.db, fixture.tree_id())
        .await
        .unwrap();
    assert!(
        identities
            .iter()
            .all(|identity| identity.remote_index.is_none())
    );
    let link = GeneanetRepo::link(&fixture.db, fixture.tree_id())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        link.editing_cursor.map(|cursor| cursor.at.to_string()),
        Some("2026-03-01 10:00:00".to_owned())
    );
    assert_eq!(link.local_cursor, None);
    assert_eq!(link.replaced_at, None);

    // The tree is what Geneanet holds: the next sync finds nothing.
    let review = sync_unchanged(&fixture).await;
    assert!(review["records"].as_array().unwrap().is_empty(), "{review}");
}

/// A review applied whole lets the Geneanet tree be replaced at once, by
/// REST and GraphQL; one that leaves a change of Geneanet's does not.
#[tokio::test]
async fn a_review_applied_whole_lets_the_tree_be_replaced() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    first_review(&fixture, CHANGED_GW).await;
    let receipt = fixture.apply(json!({})).await;
    assert_eq!(receipt["can_replace"], false, "{receipt}");
    let push = fixture
        .call(Method::POST, "/geneanet/sync/push", Some(json!({})))
        .await;
    assert_eq!(push["failure"], "review_pending", "{push}");

    sync_unchanged(&fixture).await;
    let receipt = fixture.apply_all().await;
    assert_eq!(receipt["can_replace"], true, "{receipt}");
    #[cfg(feature = "graphql")]
    {
        let data = gql_ok(
            &fixture.app,
            "query($t: ID!) { geneanetSyncStatus(treeId: $t) { canReplace } }",
            json!({ "t": fixture.tree.clone() }),
        )
        .await;
        assert_eq!(data["geneanetSyncStatus"]["canReplace"], true);
    }
    let push = fixture
        .call(Method::POST, "/geneanet/sync/push", Some(json!({})))
        .await;
    assert!(push["failure"].is_null(), "{push}");
}

/// The export of the Geneanet tree kept before its replacement is read
/// again, plain or in Geneanet's ZIP archive: the file and it say how many
/// persons they hold, by REST and GraphQL. One that cannot be read replaces
/// nothing.
#[tokio::test]
async fn a_replacement_counts_the_persons_of_both_sides() {
    use std::io::Write as _;
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    sync_unchanged(&fixture).await;
    let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
    for broken in [encode(b"PK\x03\x04"), "not base64".to_owned()] {
        let (code, _) = send(
            &fixture.app,
            Method::POST,
            &fixture.uri("/geneanet/sync/push"),
            Some(json!({ "backup_base64": broken })),
        )
        .await;
        assert_eq!(code, StatusCode::BAD_REQUEST);
    }
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("base_a.gw", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(FAMILY_GW.as_bytes()).unwrap();
    let zipped = encode(zip.finish().unwrap().get_ref());
    let push = fixture
        .call(
            Method::POST,
            "/geneanet/sync/push",
            Some(json!({ "backup_base64": zipped })),
        )
        .await;
    assert!(push["failure"].is_null(), "{push}");
    assert_eq!(push["persons"], 4, "{push}");
    assert_eq!(push["persons_on_geneanet"], 4, "{push}");

    #[cfg(feature = "graphql")]
    {
        fixture
            .call(Method::DELETE, "/geneanet/sync/push", None)
            .await;
        sync_unchanged(&fixture).await;
        let data = gql_ok(
        &fixture.app,
        "mutation($t: ID!, $i: GeneanetPushInput) {
            startGeneanetPush(treeId: $t, input: $i) { persons personsOnGeneanet }
        }",
        json!({ "t": fixture.tree.clone(), "i": { "backupBase64": encode(FAMILY_GW.as_bytes()) } }),
    )
    .await;
        assert_eq!(data["startGeneanetPush"]["persons"], 4, "{data}");
        assert_eq!(data["startGeneanetPush"]["personsOnGeneanet"], 4, "{data}");
    }
}

/// GraphQL replaces the Geneanet tree and cancels the replacement as REST
/// does.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn graphql_replaces_and_cancels_as_rest_does() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    let tree = fixture.tree.clone();
    let push = "mutation($t: ID!) {
        startGeneanetPush(treeId: $t) { gw fileName warnings failure }
    }";
    let data = gql_ok(&fixture.app, push, json!({ "t": tree })).await;
    assert_eq!(data["startGeneanetPush"]["failure"], "REVIEW_PENDING");
    sync_unchanged(&fixture).await;
    let status = "query($t: ID!) { geneanetSyncStatus(treeId: $t) { canReplace replacedAt } }";
    let data = gql_ok(&fixture.app, status, json!({ "t": tree })).await;
    assert_eq!(data["geneanetSyncStatus"]["canReplace"], true);
    let data = gql_ok(&fixture.app, push, json!({ "t": tree })).await;
    assert!(data["startGeneanetPush"]["failure"].is_null(), "{data}");
    assert_eq!(data["startGeneanetPush"]["fileName"], "base_a.gw");
    assert!(
        data["startGeneanetPush"]["gw"]
            .as_str()
            .unwrap()
            .contains("person_c.2")
    );
    let data = gql_ok(
        &fixture.app,
        "mutation($t: ID!) { startGeneanetSync(treeId: $t, base: \"base_a\") { failure } }",
        json!({ "t": tree }),
    )
    .await;
    assert_eq!(data["startGeneanetSync"]["failure"], "REPLACEMENT_PENDING");
    let data = gql_ok(
        &fixture.app,
        "mutation($t: ID!) { cancelGeneanetPush(treeId: $t) { linked replacedAt canReplace } }",
        json!({ "t": tree }),
    )
    .await;
    assert_eq!(data["cancelGeneanetPush"]["linked"], true);
    assert!(data["cancelGeneanetPush"]["replacedAt"].is_null());
}

/// The choices taking everything of `review`: each record to Geneanet when
/// OxidGene has something to send, to OxidGene otherwise, or from the side
/// `sides` gives it, and every change of the media.
fn all_of(review: &Value, sides: &[(&Value, &str)]) -> Value {
    let list = |of: &str| review[of].as_array().unwrap().clone();
    let resolutions: Vec<Value> = list("records")
        .iter()
        .map(|record| {
            let given = sides.iter().find(|(id, _)| **id == record["id"]);
            let side = match given {
                Some((_, side)) => side,
                None if record["to_geneanet"] == true => "oxidgene",
                None => "geneanet",
            };
            json!({ "record": record["id"], "side": side })
        })
        .collect();
    let media: Vec<Value> = list("media").iter().map(|m| m["id"].clone()).collect();
    json!({ "resolutions": resolutions, "take_media": media })
}

impl Fixture {
    /// Applies the review open, everything taken ([`all_of`]).
    async fn apply_all(&self) -> Value {
        let review = self.call(Method::GET, "/geneanet/sync/review", None).await;
        self.apply(all_of(&review, &[])).await
    }

    async fn record_writes_on(&self) {
        self.call(
            Method::PUT,
            "/geneanet/sync/record-writes",
            Some(json!({ "enabled": true })),
        )
        .await;
    }

    /// A sync up to its review.
    async fn review(&self, remote: &Remote) -> Value {
        let step = self
            .call(
                Method::POST,
                "/geneanet/sync/start",
                Some(json!({ "base": "base_a" })),
            )
            .await;
        self.converse(step, remote).await;
        self.call(Method::GET, "/geneanet/sync/review", None).await
    }

    async fn apply(&self, choices: Value) -> Value {
        self.call(Method::POST, "/geneanet/sync/apply", Some(choices))
            .await
    }

    async fn write(&self, remote: &mut Remote) {
        let step = self
            .call(
                Method::POST,
                "/geneanet/sync/writes",
                Some(json!({ "base": "base_a" })),
            )
            .await;
        self.converse_writes(step, remote).await;
        assert_eq!(self.waiting_media().await, 0);
    }

    /// Chooses to send medium `document`, `writes` writes then waiting.
    async fn send_media(&self, remote: &Remote, document: &str, writes: u64) {
        self.review(remote).await;
        let receipt = self.apply(json!({ "send_media": [document] })).await;
        assert_eq!(receipt["waiting_media"], writes, "{receipt}");
    }

    async fn waiting_media(&self) -> u64 {
        let status = self.call(Method::GET, "/geneanet/sync", None).await;
        status["waiting_media"].as_u64().unwrap()
    }
}

/// A medium of the tree is sent only once chosen, private, with the persons
/// it shows; its links and boxes then follow the tree's, and the deposit of
/// a medium deleted in OxidGene goes only once its deletion is confirmed.
#[tokio::test]
async fn a_medium_is_sent_once_chosen_and_deleted_once_confirmed() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    let (a, b) = (fixture.person(KEY_A).await, fixture.person(KEY_B).await);
    let mut remote = fixture.remote().await;
    let document = fixture
        .call(
            Method::POST,
            "/media/document",
            Some(json!({ "title": "Group picture" })),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let page = upload_page(&fixture.app, &fixture.tree, &document, &png(200, 100)).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let link = fixture
        .call(
            Method::POST,
            "/media-links",
            Some(json!({ "media_id": document, "person_id": a })),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let vignette = fixture
        .call(
            Method::POST,
            &format!("/media/{page}/vignettes"),
            Some(json!({ "x": 20, "y": 10, "width": 40, "height": 30, "person_id": b })),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Offered while the writes are off too: they send, they do not list.
    let review = fixture.review(&remote).await;
    fixture.record_writes_on().await;
    let unsent = &review["unsent_media"][0];
    assert_eq!(unsent["media_id"], document, "{review}");
    assert_eq!(unsent["title"], "Group picture");
    assert_eq!(unsent["pages"], 1);
    // Under each person it shows, linked or boxed.
    let mut records: Vec<&str> = unsent["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|record| record["record"].as_str().unwrap())
        .collect();
    records.sort_unstable();
    let mut persons = [format!("p:{a}"), format!("p:{b}")];
    persons.sort();
    assert_eq!(records, persons, "{review}");

    // Not chosen, it stays.
    let receipt = fixture.apply(json!({})).await;
    assert_eq!(receipt["waiting_media"], 0, "{receipt}");
    fixture.write(&mut remote).await;
    assert!(remote.deposits.is_empty());

    fixture.review(&remote).await;
    let receipt = fixture.apply(json!({ "send_media": [document] })).await;
    assert_eq!(receipt["waiting_media"], 1, "{receipt}");
    fixture.write(&mut remote).await;
    assert_eq!(remote.deposits.len(), 1);
    let sent = remote.deposits.values().next().unwrap().clone();
    assert!(sent.private, "{sent:?}");
    assert_eq!(sent.title, "Group picture");
    let faces = |remote: &Remote| -> HashMap<String, Option<[i64; 4]>> {
        let deposit = remote.deposits.values().next().unwrap();
        deposit
            .references
            .values()
            .map(|r| (r.key.clone(), r.face))
            .collect()
    };
    let expected = HashMap::from([
        (KEY_A.to_owned(), None),
        (KEY_B.to_owned(), Some([10, 10, 30, 40])),
    ]);
    assert_eq!(faces(&remote), expected);

    // A box moved, then a link removed: each change is chosen again.
    fixture
        .call(
            Method::PUT,
            &format!("/vignettes/{vignette}"),
            Some(json!({ "x": 100, "y": 50, "width": 40, "height": 30 })),
        )
        .await;
    let review = fixture.review(&remote).await;
    assert_eq!(review["unsent_media"], json!([]), "{review}");
    let changed = &review["changed_media"][0];
    assert_eq!(changed["media_id"], document, "{review}");
    assert_eq!(changed["changes"], 1, "{review}");
    assert_eq!(changed["chosen"], false, "{review}");
    fixture.apply(json!({})).await;
    fixture.write(&mut remote).await;
    assert_eq!(faces(&remote), expected, "not chosen");
    fixture.send_media(&remote, &document, 1).await;
    fixture.write(&mut remote).await;
    assert_eq!(faces(&remote)[KEY_B], Some([50, 50, 70, 80]));
    let (gone, _) = send(
        &fixture.app,
        Method::DELETE,
        &fixture.uri(&format!("/media-links/{link}")),
        None,
    )
    .await;
    assert!(gone.is_success(), "{gone}");
    fixture.send_media(&remote, &document, 1).await;
    fixture.write(&mut remote).await;
    assert_eq!(
        faces(&remote).into_keys().collect::<Vec<_>>(),
        vec![KEY_B.to_owned()]
    );

    // The medium deleted: its deposit waits for a confirmation.
    let (gone, _) = send(
        &fixture.app,
        Method::DELETE,
        &fixture.uri(&format!("/media/{document}")),
        None,
    )
    .await;
    assert!(gone.is_success(), "{gone}");
    fixture.write(&mut remote).await;
    assert_eq!(remote.deposits.len(), 1, "unconfirmed");
    let review = fixture.review(&remote).await;
    let orphan = &review["orphan_deposits"][0];
    assert_eq!(orphan["title"], "Group picture", "{review}");
    let receipt = fixture
        .apply(json!({ "delete_deposits": [orphan["id"]] }))
        .await;
    assert_eq!(receipt["waiting_media"], 1, "{receipt}");
    fixture.write(&mut remote).await;
    assert!(remote.deposits.is_empty(), "confirmed");
    let review = fixture.review(&remote).await;
    assert_eq!(review["orphan_deposits"], json!([]), "{review}");
}

/// A transcript Geneanet holds follows the note made of it; a note of
/// OxidGene's own is not sent. A link deleted in OxidGene does not come
/// back from Geneanet before it is removed there.
#[tokio::test]
async fn a_transcript_follows_its_note_and_a_deleted_link_stays_deleted() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    fixture.record_writes_on().await;
    let mut remote = fixture.remote().await;
    let rendition = "https://gw.geneanet.org/public/img/media/view50/normal.png";
    remote.files.insert(rendition.to_owned(), png(60, 40));
    let entry = |date: &str| {
        json!({
            "modification_type": "ADD_MEDIA_PORTRAIT",
            "editor": "account-a",
            "date": date,
            "person": {"n": "branch a", "p": "person a", "oc": "", "ref": KEY_A},
        })
    };
    remote.media = vec![entry("2026-01-02 11:00:00")];
    remote.collection = Some(json!({
        "deposits": [{"id": 5, "title": "Letter", "type": "autres", "private": true,
                       "views": [{"id": 50, "page": 1, "files": {"normal": rendition}}]}],
        "details": [{"id": 5, "views": [{"id": 50, "page": 1,
                     "last_transcript": {"id": 1, "content": "Text & <more>"}}]}],
        "references": [{
            "id": 501,
            "deposit": {"id": 5, "views": [{"id": 50}]},
            "firstname": "person_a", "lastname": "BRANCH_A",
            "reference_extra_geneweb": {"ref": KEY_A},
        }],
        "view_references": {},
    }));
    remote.deposits.insert(
        5,
        Deposit {
            title: "Letter".to_owned(),
            private: true,
            views: vec![50],
            references: BTreeMap::from([(
                501,
                Reference {
                    key: KEY_A.to_owned(),
                    face: None,
                },
            )]),
            ..Deposit::default()
        },
    );
    fixture.review(&remote).await;
    let receipt = fixture.apply(json!({})).await;
    assert_eq!(receipt["media_changes"], 0, "not taken: {receipt}");
    assert_eq!(receipt["untouched"], 1, "{receipt}");
    fixture.review(&remote).await;
    let receipt = fixture.apply_all().await;
    assert_eq!(receipt["media_changes"], 1, "{receipt}");
    assert_eq!(receipt["waiting_media"], 0, "as read: {receipt}");

    let identities = GeneanetRepo::identities_in_tree(&fixture.db, fixture.tree_id())
        .await
        .unwrap();
    let page = identities
        .iter()
        .find_map(|identity| match identity.record {
            GeneanetRecord::Media(id) if identity.view_id == Some(50) => Some(id),
            _ => None,
        })
        .unwrap();
    let link = identities
        .iter()
        .find_map(|identity| match identity.record {
            GeneanetRecord::MediaLink(id) => Some(id),
            _ => None,
        })
        .unwrap();
    let notes =
        oxidgene_db::repo::NoteRepo::list_by_medias(&fixture.db, fixture.tree_id(), &[page])
            .await
            .unwrap();
    fixture
        .call(
            Method::PUT,
            &format!("/notes/{}", notes[0].id),
            Some(json!({ "text": "Text & <b>more</b>" })),
        )
        .await;
    let (gone, _) = send(
        &fixture.app,
        Method::DELETE,
        &fixture.uri(&format!("/media-links/{link}")),
        None,
    )
    .await;
    assert!(gone.is_success(), "{gone}");
    assert_eq!(fixture.waiting_media().await, 0, "not chosen");

    // The media history moved, the reference still there: no news.
    remote.media.insert(0, entry("2026-01-03 11:00:00"));
    let review = fixture.review(&remote).await;
    assert_eq!(review["media"], json!([]), "{review}");
    let changed = &review["changed_media"][0];
    assert_eq!(changed["changes"], 2, "{review}");
    let receipt = fixture
        .apply(json!({ "send_media": [changed["media_id"]] }))
        .await;
    assert_eq!(receipt["waiting_media"], 2, "{receipt}");

    fixture.write(&mut remote).await;
    let deposit = &remote.deposits[&5];
    assert_eq!(deposit.transcripts[&50], "Text & more");
    assert!(deposit.references.is_empty(), "{deposit:?}");
}

/// The status is asked each time the settings open: the media and records
/// that wait unchosen are not read for it. It used to read the whole tree's.
#[tokio::test]
async fn the_status_costs_nothing_by_what_waits_unchosen() {
    let counter = Arc::new(AtomicUsize::new(0));
    let _guard = tracing_subscriber::registry()
        .with(StatementCounter(counter.clone()))
        .set_default();
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    let cost = async || {
        counter.store(0, Ordering::Relaxed);
        fixture.waiting_media().await;
        counter.load(Ordering::Relaxed)
    };
    let before = cost().await;
    let person = fixture.person(KEY_A).await;
    let document = fixture
        .call(
            Method::POST,
            "/media/document",
            Some(json!({ "title": "Scan" })),
        )
        .await;
    fixture
        .call(
            Method::POST,
            "/media-links",
            Some(json!({ "media_id": document["id"], "person_id": person })),
        )
        .await;
    assert_eq!(cost().await, before);
    // The tree, twice, and its link; two counts of the records chosen, the
    // media chosen and the deletions confirmed; the two kinds of refusals.
    assert!(before <= 9, "{before} statements");
}

/// Only the record given a direction is sent: another person changed, one
/// created and one deleted in OxidGene stay as they are on both sides, and
/// come back at the next sync. A choice not sent yet is shown again.
#[tokio::test]
async fn only_the_records_given_a_direction_are_sent() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    fixture.record_writes_on().await;
    let (a, b, d) = (
        fixture.person(KEY_A).await,
        fixture.person(KEY_B).await,
        fixture.person(KEY_D).await,
    );
    for person in [a, b] {
        fixture
            .call(
                Method::PUT,
                &format!("/persons/{person}"),
                Some(json!({ "privacy": "private" })),
            )
            .await;
    }
    fixture
        .call(Method::DELETE, &format!("/persons/{d}"), None)
        .await;
    let mut remote = fixture.remote().await;
    let count = remote.persons.len();
    let review = fixture.review(&remote).await;
    let ids = |review: &Value| -> HashSet<String> {
        let records = review["records"].as_array().unwrap().iter();
        records
            .map(|r| r["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let listed = ids(&review);
    let records = review["records"].as_array().unwrap();
    let id_of = |person: Uuid| {
        let mut of = records
            .iter()
            .filter(|r| r["entity_id"] == person.to_string());
        of.next().unwrap()["id"].as_str().unwrap().to_owned()
    };
    let (of_a, of_b) = (id_of(a), id_of(b));
    assert!(listed.contains(&of_a), "{review}");
    assert!(
        records.iter().any(|r| r["change"] == "deleted_in_oxidgene"),
        "{review}"
    );

    let choice = json!({ "resolutions": [{ "record": of_b, "side": "oxidgene" }] });
    let receipt = fixture.apply(choice.clone()).await;
    assert_eq!(receipt["waiting"], 1, "{receipt}");
    assert_eq!(receipt["untouched"], listed.len() - 1, "{receipt}");
    // Not sent yet, the choice is shown again.
    let review = fixture.review(&remote).await;
    assert_eq!(ids(&review), listed);
    for record in review["records"].as_array().unwrap() {
        assert_eq!(record["chosen"], record["id"] == of_b, "{record}");
    }
    fixture.apply(choice).await;
    fixture.write(&mut remote).await;
    let access = |remote: &mut Remote, key: &str| remote.person_mut(key).access;
    let private = Some(write::Access::AccessPrivate as i32);
    assert_eq!(access(&mut remote, KEY_B), private);
    assert_ne!(access(&mut remote, KEY_A), private);
    assert_eq!(remote.persons.len(), count, "nobody deleted");
    let status = fixture.call(Method::GET, "/geneanet/sync", None).await;
    assert_eq!(status["waiting"], 0, "{status}");

    let review = fixture.review(&remote).await;
    let mut left = listed;
    left.remove(&of_b);
    assert_eq!(ids(&review), left, "{review}");
}

/// A line of a review says which event its field belongs to, with its date.
#[tokio::test]
async fn a_line_names_the_event_its_note_belongs_to() {
    let fixture = Fixture::new().await;
    fixture.import_gw(SOURCED_GW).await;
    fixture.link(SOURCED_GW, Vec::new()).await;
    let d = fixture.person(KEY_D).await;
    let events = fixture
        .call(
            Method::GET,
            &format!("/events?person_id={d}&first=50"),
            None,
        )
        .await;
    let birth = events["edges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["node"]["event_type"] == "birth")
        .unwrap()["node"]
        .clone();
    for note in [
        json!({ "event_id": birth["id"], "text": "Of the birth." }),
        json!({ "person_id": d, "text": "Of the person." }),
    ] {
        fixture.call(Method::POST, "/notes", Some(note)).await;
    }
    let review = fixture.review(&fixture.remote().await).await;
    let record = review["records"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["entity_id"] == d.to_string())
        .unwrap();
    let line = |text: &str| {
        let lines = record["lines"].as_array().unwrap().iter();
        let mut of = lines.filter(|l| l["oxidgene"].as_str().is_some_and(|v| v.contains(text)));
        of.next()
            .unwrap_or_else(|| panic!("{text} in {record}"))
            .clone()
    };
    assert!(line("Of the person.")["of_event"].is_null());
    let of_event = &line("Of the birth.")["of_event"];
    assert_eq!(of_event["event"]["event_type"], "birth", "{record}");
    assert_eq!(of_event["date_value"], birth["date_value"], "{record}");
}

/// A medium linked to a couple's event only is sent with both spouses, once
/// each, and is then in step.
#[tokio::test]
async fn a_medium_of_a_family_event_is_sent_with_both_spouses() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    fixture.record_writes_on().await;
    let family = fixture
        .bases()
        .await
        .into_iter()
        .find(|base| base.kind == GeneanetBaseKind::Family)
        .unwrap()
        .entity_id;
    let events = fixture
        .call(
            Method::GET,
            &format!("/events?family_id={family}&first=50"),
            None,
        )
        .await;
    let marriage = events["edges"][0]["node"]["id"].clone();
    let document = fixture
        .call(
            Method::POST,
            "/media/document",
            Some(json!({ "title": "Marriage record" })),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    upload_page(&fixture.app, &fixture.tree, &document, &png(200, 100)).await;
    let link = fixture
        .call(
            Method::POST,
            "/media-links",
            Some(json!({ "media_id": document, "event_id": marriage })),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut remote = fixture.remote().await;
    let review = fixture.review(&remote).await;
    let unsent = &review["unsent_media"][0];
    assert_eq!(unsent["media_id"], document, "{review}");
    // Under the family, with its marriage.
    let records = unsent["records"].as_array().unwrap();
    assert_eq!(records.len(), 1, "{review}");
    assert_eq!(records[0]["kind"], "family", "{review}");
    let event = &records[0]["events"][0];
    assert_eq!(event["event"]["event_type"], "marriage", "{review}");
    assert_eq!(event["date_value"], "1 MAY 1925", "{review}");
    let receipt = fixture.apply(json!({ "send_media": [document] })).await;
    assert_eq!(receipt["waiting_media"], 1, "{receipt}");
    fixture.write(&mut remote).await;
    let keys = |remote: &Remote| {
        let deposit = remote.deposits.values().next().unwrap();
        let mut keys: Vec<String> = deposit.references.values().map(|r| r.key.clone()).collect();
        keys.sort();
        keys
    };
    assert_eq!(keys(&remote), [KEY_A, KEY_B]);
    let review = fixture.review(&remote).await;
    assert_eq!(review["unsent_media"], json!([]), "{review}");
    assert_eq!(review["changed_media"], json!([]), "{review}");

    // The link gone, both references go.
    let (gone, _) = send(
        &fixture.app,
        Method::DELETE,
        &fixture.uri(&format!("/media-links/{link}")),
        None,
    )
    .await;
    assert!(gone.is_success(), "{gone}");
    fixture.apply(json!({})).await;
    fixture.send_media(&remote, &document, 2).await;
    fixture.write(&mut remote).await;
    assert_eq!(keys(&remote), Vec::<String>::new());
}

/// Unless the tree takes the persons outside it, a photograph brings none
/// of those it identifies outside the Geneanet tree, and one showing only
/// such persons is no news.
#[tokio::test]
async fn the_persons_outside_the_tree_come_only_when_asked_for() {
    for outside in [false, true] {
        let fixture = Fixture::new().await;
        fixture.import_gw(FAMILY_GW).await;
        fixture.link(FAMILY_GW, Vec::new()).await;
        if outside {
            fixture
                .call(
                    Method::PUT,
                    "/geneanet/sync/outside-tree",
                    Some(json!({ "enabled": true })),
                )
                .await;
        }
        let mut remote = fixture.remote().await;
        let rendition =
            |view: i64| format!("https://gw.geneanet.org/public/img/media/view{view}/normal.png");
        for view in [50, 60] {
            remote.files.insert(rendition(view), png(60, 40));
        }
        remote.media = vec![json!({
            "modification_type": "ADD_MEDIA_PORTRAIT",
            "editor": "account-a",
            "date": "2026-01-02 11:00:00",
            "person": {"n": "branch a", "p": "person a", "oc": "", "ref": KEY_A},
        })];
        let deposit = |id: i64, view: i64| {
            json!({"id": id, "title": format!("Group {id}"), "type": "portraits", "private": true,
                   "views": [{"id": view, "page": 1, "files": {"normal": rendition(view)}}]})
        };
        let stranger = |id: i64, deposit: i64, view: i64| {
            json!({"id": id, "deposit": {"id": deposit, "views": [{"id": view}]},
                   "firstname": "person_x", "lastname": "BRANCH_X"})
        };
        remote.collection = Some(json!({
            "deposits": [deposit(5, 50), deposit(6, 60)],
            "references": [
                {"id": 501, "deposit": {"id": 5, "views": [{"id": 50}]},
                 "firstname": "person_a", "lastname": "BRANCH_A",
                 "reference_extra_geneweb": {"ref": KEY_A}},
                stranger(502, 5, 50),
                stranger(601, 6, 60),
            ],
            "view_references": {},
        }));
        let review = fixture.review(&remote).await;
        let count = if outside { 2 } else { 1 };
        let media = review["media"].as_array().unwrap();
        assert_eq!(media.len(), count, "{review}");
        let receipt = fixture.apply_all().await;
        assert_eq!(receipt["media_changes"], count, "{receipt}");
        let persons = fixture.call(Method::GET, "/persons?first=50", None).await;
        let persons = persons["edges"].as_array().unwrap().len();
        assert_eq!(persons > 4, outside, "{persons} persons");
    }
}

impl Fixture {
    /// Makes the person of `key` private in OxidGene.
    async fn make_private(&self, key: &str) {
        let person = self.person(key).await;
        self.call(
            Method::PUT,
            &format!("/persons/{person}"),
            Some(json!({ "privacy": "private" })),
        )
        .await;
    }

    /// Runs a sync up to its review; what it asked of Geneanet but the first
    /// pages of the histories, and the review.
    async fn sync_asking(&self, remote: &mut Remote) -> (Vec<String>, Value) {
        remote.asked.clear();
        let step = self
            .call(
                Method::POST,
                "/geneanet/sync/start",
                Some(json!({ "base": "base_a" })),
            )
            .await;
        self.converse_writes(step, remote).await;
        assert_eq!(remote.asked[..2], ["history", "history"]);
        let review = self.call(Method::GET, "/geneanet/sync/review", None).await;
        (remote.asked[2..].to_vec(), review)
    }
}

/// The choices sending the person or family `entity` to Geneanet.
fn sending(review: &Value, entity: Uuid) -> Value {
    let record = review["records"]
        .as_array()
        .unwrap()
        .iter()
        .find(|record| record["entity_id"] == entity.to_string())
        .unwrap_or_else(|| panic!("{entity} in {review}"));
    json!({ "resolutions": [{ "record": record["id"], "side": "oxidgene" }] })
}

/// The entries the pass's own writes made in the history read nobody again;
/// an entry after them reads its person, and nobody else.
#[tokio::test]
async fn a_sync_does_not_read_back_what_it_wrote() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    let mut remote = fixture.remote().await;
    remote.logs = true;
    fixture.record_writes_on().await;
    for key in [KEY_A, KEY_B] {
        fixture.make_private(key).await;
    }
    fixture.review(&remote).await;
    let receipt = fixture.apply_all().await;
    assert_eq!(receipt["waiting"], 2, "{receipt}");
    remote.asked.clear();
    fixture.write(&mut remote).await;
    // One graph finds both spouses; each is read, written, read again; and
    // one page of the history tells the pass its own entries.
    assert_eq!(
        remote.asked,
        [
            "graph_v2",
            "edit_person",
            "edit_person_ok",
            "edit_person",
            "edit_person",
            "edit_person_ok",
            "edit_person",
            "history"
        ]
    );
    assert_eq!(remote.editing.len(), 2, "both writes are in the history");

    let (asked, review) = fixture.sync_asking(&mut remote).await;
    assert_eq!(asked, Vec::<String>::new());
    assert_eq!(review["read"]["edit_entries"], 0, "{review}");
    assert_eq!(review["records"], json!([]), "{review}");

    // Someone changes one of them on Geneanet after.
    remote.person_mut(KEY_B).occupation = Some("Weaver".to_owned());
    remote.person_mut(KEY_B).digest = "digest-b2".to_owned();
    remote.log_edit(17, KEY_B);
    let (asked, review) = fixture.sync_asking(&mut remote).await;
    assert_eq!(asked, ["edit_person"]);
    assert_eq!(review["read"]["edit_entries"], 1, "{review}");
    assert_eq!(review["records"].as_array().unwrap().len(), 1, "{review}");
}

/// A change of Geneanet's left alone is read again at each sync, but not
/// the records the syncs after it wrote or read.
#[tokio::test]
async fn a_record_left_alone_brings_no_other_back() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    let mut remote = fixture.remote().await;
    remote.logs = true;
    fixture.record_writes_on().await;
    let (a, b) = (fixture.person(KEY_A).await, fixture.person(KEY_B).await);
    remote.person_mut(KEY_A).occupation = Some("Weaver".to_owned());
    remote.person_mut(KEY_A).digest = "digest-a2".to_owned();
    remote.log_edit(17, KEY_A);
    // An entry that changes nothing: read once.
    remote.log_edit(2, KEY_D);
    fixture.make_private(KEY_B).await;

    let (asked, review) = fixture.sync_asking(&mut remote).await;
    let persons = |asked: &[String]| asked.iter().filter(|mode| *mode == "edit_person").count();
    assert_eq!(persons(&asked), 2, "{asked:?}");
    let receipt = fixture.apply(sending(&review, b)).await;
    assert_eq!(receipt["untouched"], 1, "{receipt}");
    fixture.write(&mut remote).await;
    for _ in 0..2 {
        let (asked, review) = fixture.sync_asking(&mut remote).await;
        assert_eq!(persons(&asked), 1, "{asked:?}");
        assert_eq!(review["records"].as_array().unwrap().len(), 1, "{review}");
        assert_eq!(review["records"][0]["entity_id"], a.to_string());
        fixture.apply(json!({})).await;
    }
}

/// A family's write is its own too, and the spouses keep a base whose digest
/// is the one it gave them: they are written next without being read back.
#[tokio::test]
async fn a_family_written_is_not_read_back_and_its_spouses_stay_writable() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    let mut remote = fixture.remote().await;
    remote.logs = true;
    fixture.record_writes_on().await;
    let a = fixture.person(KEY_A).await;
    // Read once, so that the bases hold a digest.
    for key in [KEY_A, KEY_B] {
        remote.log_edit(2, key);
    }
    fixture.review(&remote).await;
    fixture.apply(json!({})).await;
    let families = fixture.call(Method::GET, "/families?first=5", None).await;
    let family = families["edges"][0]["node"]["id"].as_str().unwrap();
    fixture
        .call(
            Method::POST,
            "/notes",
            Some(json!({ "family_id": family, "text": "Family note." })),
        )
        .await;
    fixture.review(&remote).await;
    fixture.apply_all().await;
    fixture.write(&mut remote).await;
    let (asked, _) = fixture.sync_asking(&mut remote).await;
    assert_eq!(asked, Vec::<String>::new());

    fixture.make_private(KEY_A).await;
    let (_, review) = fixture.sync_asking(&mut remote).await;
    fixture.apply(sending(&review, a)).await;
    fixture.write(&mut remote).await;
    assert_eq!(
        remote.person_mut(KEY_A).access,
        Some(write::Access::AccessPrivate as i32)
    );
}

/// The media a pass sent do not make the next sync read the whole media
/// collection; one added on Geneanet does.
#[tokio::test]
async fn the_media_sent_do_not_bring_the_collection_back() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    let mut remote = fixture.remote().await;
    remote.logs = true;
    fixture.record_writes_on().await;
    let a = fixture.person(KEY_A).await;
    let document = fixture
        .call(
            Method::POST,
            "/media/document",
            Some(json!({ "title": "Group picture" })),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    upload_page(&fixture.app, &fixture.tree, &document, &png(200, 100)).await;
    fixture
        .call(
            Method::POST,
            "/media-links",
            Some(json!({ "media_id": document, "person_id": a })),
        )
        .await;
    fixture.send_media(&remote, &document, 1).await;
    fixture.write(&mut remote).await;
    assert_eq!(remote.media.len(), 1, "the picture is in the history");
    let (asked, _) = fixture.sync_asking(&mut remote).await;
    assert_eq!(asked, Vec::<String>::new());

    remote.log_media(KEY_B);
    remote.collection = Some(json!({ "deposits": [] }));
    let (asked, _) = fixture.sync_asking(&mut remote).await;
    assert_eq!(asked, ["media_collection"]);
}

/// A document imported from Geneanet, both spouses boxed on it without the
/// person their references name being recorded, then linked to their
/// marriage: Geneanet links it to both already, and nothing is offered.
#[tokio::test]
async fn a_couple_boxed_on_geneanet_is_not_offered_for_their_marriage() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    let mut remote = fixture.remote().await;
    let families = fixture.call(Method::GET, "/families?first=5", None).await;
    let family = families["edges"][0]["node"]["id"].as_str().unwrap();
    let events = fixture
        .call(
            Method::GET,
            &format!("/events?family_id={family}&first=5"),
            None,
        )
        .await;
    let marriage = events["edges"][0]["node"]["id"].clone();
    let document = fixture
        .call(
            Method::POST,
            "/media/document",
            Some(json!({ "title": "Marriage picture" })),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let page = upload_page(&fixture.app, &fixture.tree, &document, &png(200, 100)).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    for (at, key) in [(20, KEY_A), (120, KEY_B)] {
        let person = fixture.person(key).await;
        fixture
            .call(
                Method::POST,
                &format!("/media/{page}/vignettes"),
                Some(json!({
                    "x": at, "y": 10, "width": 40, "height": 30, "person_id": person,
                })),
            )
            .await;
    }
    fixture.record_writes_on().await;
    fixture.send_media(&remote, &document, 1).await;
    fixture.write(&mut remote).await;
    let identities = GeneanetRepo::identities_in_tree(&fixture.db, fixture.tree_id())
        .await
        .unwrap();
    let mut boxes = 0;
    for mut identity in identities {
        if matches!(identity.record, GeneanetRecord::Vignette(_)) {
            boxes += 1;
            assert!(identity.reference_person.take().is_some());
            GeneanetRepo::update_identity(&fixture.db, &identity)
                .await
                .unwrap();
        }
    }
    assert_eq!(boxes, 2);
    fixture
        .call(
            Method::POST,
            "/media-links",
            Some(json!({ "media_id": document, "event_id": marriage })),
        )
        .await;
    let review = fixture.review(&remote).await;
    assert_eq!(review["changed_media"], json!([]), "{review}");
}

/// Geneanet takes no JPEG XL, the format of many archives' pictures, nor a
/// long title: such a page is sent as a JPEG under a title cut in its middle,
/// and stays as it is in OxidGene.
#[tokio::test]
async fn an_archive_picture_is_sent_as_geneanet_takes_it() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    let person = fixture.person(KEY_A).await;
    let mut remote = fixture.remote().await;
    let document = fixture
        .call(
            Method::POST,
            "/media/document",
            Some(json!({ "title": "Town A - BMS - 1700-1710 - ".repeat(4) + "vue 12d/345" })),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    fixture
        .call(
            Method::PUT,
            &format!("/media/{document}"),
            Some(json!({ "document_category": "civil_record" })),
        )
        .await;
    let scan = crate::common::jxl::rgb(60, 40);
    let page = upload_page(&fixture.app, &fixture.tree, &document, &scan).await;
    assert_eq!(page["mime_type"], "image/jxl", "{page}");
    fixture
        .call(
            Method::POST,
            "/media-links",
            Some(json!({ "media_id": document, "person_id": person })),
        )
        .await;
    fixture.record_writes_on().await;
    fixture.send_media(&remote, &document, 1).await;
    fixture.write(&mut remote).await;
    let sent = remote.deposits.values().next().unwrap();
    assert!(sent.title.ends_with("vue 12d/345"), "{sent:?}");
    assert_eq!(sent.kind, "etat_civil");
    assert_eq!(fixture.waiting_media().await, 0);
    let id = page["id"].as_str().unwrap();
    let kept = fixture
        .call(Method::GET, &format!("/media/{id}"), None)
        .await;
    assert_eq!(kept["mime_type"], "image/jxl", "{kept}");
}

/// An upload Geneanet refuses waits, with what Geneanet said of it.
#[tokio::test]
async fn a_refused_upload_says_what_geneanet_answered() {
    let fixture = Fixture::new().await;
    fixture.import_gw(FAMILY_GW).await;
    fixture.link(FAMILY_GW, Vec::new()).await;
    let person = fixture.person(KEY_A).await;
    let mut remote = fixture.remote().await;
    let document = fixture
        .call(
            Method::POST,
            "/media/document",
            Some(json!({ "title": "Refused" })),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    upload_page(&fixture.app, &fixture.tree, &document, &png(60, 40)).await;
    fixture
        .call(
            Method::POST,
            "/media-links",
            Some(json!({ "media_id": document, "person_id": person })),
        )
        .await;
    fixture.record_writes_on().await;
    fixture.send_media(&remote, &document, 1).await;
    let step = fixture
        .call(
            Method::POST,
            "/geneanet/sync/writes",
            Some(json!({ "base": "base_a" })),
        )
        .await;
    fixture.converse_writes(step, &mut remote).await;
    assert!(remote.deposits.is_empty());
    let status = fixture.call(Method::GET, "/geneanet/sync", None).await;
    assert_eq!(status["waiting_media"], 1, "{status}");
    assert_eq!(status["refused"][0]["label"], "Refused", "{status}");
    assert_eq!(
        status["refused"][0]["message"], "Not this title",
        "{status}"
    );
}

/// What Geneanet answers to an upload it does not take: a file of another
/// format, or a title it refuses.
fn refused_upload(files: &Value, title: &str) -> Option<String> {
    let taken = |file: &Value| {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(file["data"].as_str().unwrap())
            .unwrap();
        let name = file["name"].as_str().unwrap();
        match file["mime"].as_str().unwrap() {
            "image/jpeg" => name.ends_with(".jpg") && bytes.starts_with(&[0xFF, 0xD8]),
            "image/png" => bytes.starts_with(b"\x89PNG"),
            _ => false,
        }
    };
    if !files.as_array().unwrap().iter().all(taken) {
        return Some(String::new());
    }
    (title == "Refused" || title.chars().count() > 70)
        .then(|| json!({ "errors": { "title": { "errors": ["Not this title"] } } }).to_string())
}
