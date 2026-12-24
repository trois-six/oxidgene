//! Integration tests for the Geneanet synchronisation's repository
//! (`geneanet_link`, `geneanet_identity`, `geneanet_base`).
//!
//! All tests run against a fresh database (`common::setup_db`). All data is
//! fictitious.

use chrono::{NaiveDate, SubsecRound as _, Utc};
use oxidgene_core::enums::Sex;
use oxidgene_db::entities::sea_enums::GeneanetBaseKind;
use oxidgene_db::repo::{
    GeneanetBase, GeneanetIdentity, GeneanetLink, GeneanetRecord, GeneanetRepo, HistoryCursor,
    PersonRepo, TreeRepo,
};
use sea_orm::DatabaseConnection;
use uuid::Uuid;

use crate::common::setup_db;

async fn create_tree(db: &DatabaseConnection) -> Uuid {
    let id = Uuid::now_v7();
    TreeRepo::create(db, id, "Test Tree".into(), None)
        .await
        .expect("create tree");
    id
}

async fn create_person(db: &DatabaseConnection, tree_id: Uuid) -> Uuid {
    let id = Uuid::now_v7();
    PersonRepo::create(db, id, tree_id, Sex::Unknown)
        .await
        .expect("create person");
    id
}

fn keyed(tree_id: Uuid, person_id: Uuid, key: &str) -> GeneanetIdentity {
    GeneanetIdentity {
        remote_key: Some(key.to_owned()),
        ..GeneanetIdentity::new(tree_id, GeneanetRecord::Person(person_id))
    }
}

#[tokio::test]
async fn an_identity_reads_back_as_written_and_moves_onto_another_record() {
    let db = setup_db().await;
    let tree = create_tree(&db).await;
    let kept = create_person(&db, tree).await;
    let merged = create_person(&db, tree).await;
    let written = vec![
        keyed(tree, kept, "branch a|person a|"),
        GeneanetIdentity {
            remote_index: Some(12),
            ..keyed(tree, merged, "branch a|person a|1")
        },
    ];
    GeneanetRepo::insert_identities(&db, written.clone())
        .await
        .expect("records the identities");
    assert_eq!(
        GeneanetRepo::identities_in_tree(&db, tree).await.unwrap(),
        written
    );

    GeneanetRepo::repoint(
        &db,
        GeneanetRecord::Person(merged),
        GeneanetRecord::Person(kept),
    )
    .await
    .expect("moves the identity");
    let held = GeneanetRepo::identities_of(&db, GeneanetRecord::Person(kept))
        .await
        .unwrap();
    assert_eq!(held.len(), 2);
    assert!(
        GeneanetRepo::identities_of(&db, GeneanetRecord::Person(merged))
            .await
            .unwrap()
            .is_empty()
    );

    // An identity never changes kind.
    let refused = GeneanetRepo::repoint(
        &db,
        GeneanetRecord::Person(kept),
        GeneanetRecord::Family(merged),
    )
    .await;
    assert!(refused.is_err());
}

#[tokio::test]
async fn an_identity_names_a_record_of_its_own_tree() {
    let db = setup_db().await;
    let tree = create_tree(&db).await;
    let other = create_tree(&db).await;
    let stranger = create_person(&db, other).await;

    let crossed = GeneanetRepo::insert_identities(&db, vec![keyed(tree, stranger, "x|y|")]).await;
    assert!(crossed.is_err(), "a person of another tree is refused");
}

#[tokio::test]
async fn a_link_is_written_once_per_tree_and_replaced() {
    let db = setup_db().await;
    let tree = create_tree(&db).await;
    assert_eq!(GeneanetRepo::link(&db, tree).await.unwrap(), None);

    let mut link = GeneanetLink {
        tree_id: tree,
        base: "fixture_base".to_owned(),
        editing_cursor: None,
        media_cursor: None,
        local_cursor: None,
        synced_at: None,
        record_writes: false,
        place_format: None,
        replaced_at: None,
        outside_tree: false,
    };
    GeneanetRepo::save_link(&db, &link).await.expect("links");
    link.editing_cursor = Some(HistoryCursor {
        at: NaiveDate::from_ymd_opt(2026, 1, 2)
            .unwrap()
            .and_hms_opt(3, 4, 5)
            .unwrap(),
        count: 2,
    });
    link.local_cursor = Some(Uuid::now_v7());
    // Whole seconds: both databases keep them as written.
    link.synced_at = Some(Utc::now().trunc_subsecs(0));
    link.record_writes = true;
    link.place_format = Some("town, area, country".to_owned());
    GeneanetRepo::save_link(&db, &link).await.expect("updates");

    assert_eq!(GeneanetRepo::link(&db, tree).await.unwrap(), Some(link));
}

#[tokio::test]
async fn a_base_row_outlives_its_record() {
    let db = setup_db().await;
    let tree = create_tree(&db).await;
    let person = create_person(&db, tree).await;
    let row = GeneanetBase {
        id: Uuid::now_v7(),
        tree_id: tree,
        kind: GeneanetBaseKind::Person,
        entity_id: person,
        remote_key: Some("branch a|person a|".to_owned()),
        remote_index: Some(3),
        record: "{}".to_owned(),
        format_version: 1,
        digest: Some("fixture-digest".to_owned()),
        waiting: false,
        remote_record: None,
        refusal: None,
        chosen: false,
    };
    GeneanetRepo::insert_base(&db, std::slice::from_ref(&row))
        .await
        .expect("records the base");
    GeneanetRepo::insert_identities(&db, vec![keyed(tree, person, "branch a|person a|")])
        .await
        .expect("records the identity");

    PersonRepo::delete(&db, person).await.expect("deletes");

    assert!(
        GeneanetRepo::identities_in_tree(&db, tree)
            .await
            .unwrap()
            .is_empty(),
        "the identity goes with its person"
    );
    assert_eq!(
        GeneanetRepo::base_of_tree(&db, tree).await.unwrap(),
        vec![row],
        "the base keeps the person's last state"
    );
}

#[tokio::test]
async fn an_identity_is_rewritten_in_place_and_unlinking_keeps_what_names_a_geneanet_record_and_the_base()
 {
    let db = setup_db().await;
    let tree = create_tree(&db).await;
    let person = create_person(&db, tree).await;
    let mut identity = keyed(tree, person, "branch a|person a|");
    GeneanetRepo::insert_identities(&db, vec![identity.clone()])
        .await
        .expect("records the identity");
    identity.remote_key = Some("branch a|person b|".to_owned());
    identity.remote_index = Some(4);
    identity.local_only = true;
    identity.reference_person = Some("branch a|person b|".to_owned());
    identity.reference_box = Some("[1.0,2.0,3.0,4.0]".to_owned());
    identity.transcript_hash = Some("hash-a".to_owned());
    GeneanetRepo::update_identity(&db, &identity)
        .await
        .expect("rewrites");
    assert_eq!(
        GeneanetRepo::identities_in_tree(&db, tree).await.unwrap(),
        vec![identity.clone()]
    );

    let mut row = GeneanetBase {
        id: Uuid::now_v7(),
        tree_id: tree,
        kind: GeneanetBaseKind::Person,
        entity_id: person,
        remote_key: Some("branch a|person b|".to_owned()),
        remote_index: Some(4),
        record: "{}".to_owned(),
        format_version: 1,
        digest: None,
        waiting: false,
        remote_record: None,
        refusal: None,
        chosen: false,
    };
    GeneanetRepo::save_base(&db, tree, std::slice::from_ref(&row))
        .await
        .expect("adds");
    row.waiting = true;
    row.record = "{\"a\":1}".to_owned();
    row.remote_record = Some("{\"a\":2}".to_owned());
    GeneanetRepo::save_base(&db, tree, std::slice::from_ref(&row))
        .await
        .expect("replaces");
    assert_eq!(
        GeneanetRepo::base_of_tree(&db, tree).await.unwrap(),
        vec![row.clone()]
    );
    let link = GeneanetLink {
        tree_id: tree,
        base: "fixture_base".to_owned(),
        editing_cursor: None,
        media_cursor: None,
        local_cursor: None,
        synced_at: None,
        record_writes: false,
        place_format: None,
        replaced_at: None,
        outside_tree: false,
    };
    GeneanetRepo::save_link(&db, &link).await.expect("links");

    // A person waiting to be created on Geneanet: a mark of the link.
    let waiting = create_person(&db, tree).await;
    GeneanetRepo::insert_identities(
        &db,
        vec![GeneanetIdentity::new(tree, GeneanetRecord::Person(waiting))],
    )
    .await
    .expect("records the mark");

    GeneanetRepo::unlink(&db, tree).await.expect("unlinks");
    assert!(GeneanetRepo::link(&db, tree).await.unwrap().is_none());
    // The key stays, without the index, the choice and the media base.
    assert_eq!(
        GeneanetRepo::identities_in_tree(&db, tree).await.unwrap(),
        vec![GeneanetIdentity {
            remote_index: None,
            local_only: false,
            reference_person: None,
            reference_box: None,
            transcript_hash: None,
            ..identity
        }]
    );
    // The base stays, the last state both sides agreed on, without the
    // index, the waiting mark and Geneanet's unreviewed state.
    assert_eq!(
        GeneanetRepo::base_of_tree(&db, tree).await.unwrap(),
        vec![GeneanetBase {
            remote_index: None,
            waiting: false,
            remote_record: None,
            refusal: None,
            chosen: false,
            ..row
        }]
    );
    // Nothing else goes: the person stays.
    PersonRepo::get(&db, person).await.expect("still there");
}
