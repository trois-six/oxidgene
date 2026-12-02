//! REST and GraphQL answer the same request the same way.
//!
//! Each test drives one behaviour through both surfaces — the validation they
//! apply, the records they accept from another tree, the error they report —
//! so that a rule enforced on one and forgotten on the other fails here. All
//! data is fictitious.

#[cfg(feature = "graphql")]
use crate::common;

#[cfg(feature = "graphql")]
use axum::http::{Method, StatusCode};
#[cfg(feature = "graphql")]
use serde_json::json;

#[cfg(feature = "graphql")]
use common::{gql, gql_error_code, send, setup_app};

// ── Errors ──────────────────────────────────────────────────────────────

#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_second_job_on_a_busy_tree_is_a_conflict() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Busy").await;

    let uri = format!("/api/v1/trees/{tree_id}/export-jobs");
    let (status, _) = send(&app, Method::POST, &uri, None).await;
    assert_eq!(status, StatusCode::ACCEPTED);

    // No worker runs in the tests, so the first job stays queued and holds
    // the tree.
    let (status, body) = send(&app, Method::POST, &uri, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "conflict");
    assert!(
        body.get("request_id").is_none(),
        "an expected outcome: {body}"
    );

    let response = gql(
        &app,
        "mutation($t: ID!) { startExportJob(treeId: $t) { jobId } }",
        json!({ "t": tree_id }),
    )
    .await;
    assert_eq!(gql_error_code(&response), "CONFLICT");
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn reference_lookups_report_errors_alike() {
    let app = setup_app().await;

    // A sheet that exists.
    let (status, body) = send(
        &app,
        Method::GET,
        "/api/v1/reference/fr/given-names?term=Jean",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = send(
        &app,
        Method::GET,
        "/api/v1/reference/fr/occupations?term=Laboureur",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // A term without a sheet: a REST 404 in the envelope, a GraphQL null.
    let (status, body) = send(
        &app,
        Method::GET,
        "/api/v1/reference/fr/occupations?term=__unknown__",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "not_found", "{body}");
    let (status, body) = send(
        &app,
        Method::GET,
        "/api/v1/reference/fr/given-names?term=__unknown__",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "not_found", "{body}");
    let response = gql(
        &app,
        r#"{ occupationReference(language: "fr", term: "__unknown__") { label } }"#,
        json!({}),
    )
    .await;
    assert!(
        response["data"]["occupationReference"].is_null(),
        "{response}"
    );

    // An unknown language: a validation error on both.
    let (status, body) = send(
        &app,
        Method::GET,
        "/api/v1/reference/xx/given-names?term=Jean",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "validation_error", "{body}");
    let (status, body) = send(
        &app,
        Method::GET,
        "/api/v1/reference/xx/places?q=paris",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "validation_error", "{body}");
    let response = gql(
        &app,
        r#"{ givenNameReference(language: "xx", term: "Jean") { label } }"#,
        json!({}),
    )
    .await;
    assert_eq!(gql_error_code(&response), "VALIDATION_ERROR");
}

// ── Live trees ──────────────────────────────────────────────────────────

#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_deleted_or_unknown_tree_is_not_found_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Gone").await;
    common::new_person(&app, &tree_id).await;
    let (status, _) = send(
        &app,
        Method::DELETE,
        &format!("/api/v1/trees/{tree_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let unknown = uuid::Uuid::now_v7().to_string();

    for tree in [&tree_id, &unknown] {
        let (status, body) = send(
            &app,
            Method::GET,
            &format!("/api/v1/trees/{tree}/persons"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
        let (status, _) = send(
            &app,
            Method::POST,
            &format!("/api/v1/trees/{tree}/persons"),
            Some(json!({ "sex": "female" })),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        // Reads answer NOT_FOUND rather than the purge window's rows, or a
        // database error for a tree that never existed.
        let response = gql(
            &app,
            "query($t: ID!) { persons(treeId: $t) { totalCount } }",
            json!({ "t": tree }),
        )
        .await;
        assert_eq!(gql_error_code(&response), "NOT_FOUND", "{response}");
        let response = gql(
            &app,
            "query($t: ID!) { events(treeId: $t) { totalCount } }",
            json!({ "t": tree }),
        )
        .await;
        assert_eq!(gql_error_code(&response), "NOT_FOUND", "{response}");

        // Writes are refused.
        let response = gql(
            &app,
            "mutation($t: ID!) { createPerson(treeId: $t, input: { sex: FEMALE }) { id } }",
            json!({ "t": tree }),
        )
        .await;
        assert_eq!(gql_error_code(&response), "NOT_FOUND", "{response}");
    }
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_malformed_identifier_is_a_validation_error_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Ids").await;

    let (status, body) = send(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/persons/not-a-uuid"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "validation_error");

    let response = gql(
        &app,
        "query($t: ID!) { person(treeId: $t, id: \"not-a-uuid\") { id } }",
        json!({ "t": tree_id }),
    )
    .await;
    assert_eq!(gql_error_code(&response), "VALIDATION_ERROR", "{response}");
}

/// An identifier inside an input — the contract's `Id`, the `ID` scalar of
/// GraphQL — is read before the write runs: malformed, it is a validation
/// error on both surfaces, as a literal and as a variable alike.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_malformed_identifier_in_an_input_is_a_validation_error_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Input ids").await;

    let (status, body) = send(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/events"),
        Some(json!({ "event_type": "birth", "person_id": "not-a-uuid" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"], "validation_error");

    let response = gql(
        &app,
        r#"mutation($t: ID!) {
            createEvent(treeId: $t, input: { eventType: BIRTH, personId: "not-a-uuid" }) { id }
        }"#,
        json!({ "t": tree_id }),
    )
    .await;
    assert_eq!(gql_error_code(&response), "VALIDATION_ERROR", "{response}");

    let response = gql(
        &app,
        r#"mutation($t: ID!, $input: CreateEventInput!) {
            createEvent(treeId: $t, input: $input) { id }
        }"#,
        json!({ "t": tree_id, "input": { "eventType": "BIRTH", "personId": "not-a-uuid" } }),
    )
    .await;
    assert_eq!(gql_error_code(&response), "VALIDATION_ERROR", "{response}");
}

/// The identifiers inside the inputs of the other operation families are
/// `Id`s as well: a malformed one is refused before the operation runs, a
/// validation error on REST and on GraphQL, whatever the family.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_malformed_identifier_in_every_input_family_is_a_validation_error_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Input families").await;
    let person = common::new_person(&app, &tree_id).await;
    let other = common::new_person(&app, &tree_id).await;
    let bad = "not-a-uuid";
    let base = format!("/api/v1/trees/{tree_id}");
    let cases = [
        (
            "tree settings",
            Method::PUT,
            base.clone(),
            json!({ "sosa_root_person_id": bad }),
            format!(
                r#"mutation {{ updateTree(id: "{tree_id}", input: {{ sosaRootPersonId: "{bad}" }}) {{ id }} }}"#
            ),
        ),
        (
            "a media link",
            Method::POST,
            format!("{base}/media-links"),
            json!({ "media_id": bad }),
            format!(
                r#"mutation {{ createMediaLink(treeId: "{tree_id}", input: {{ mediaId: "{bad}" }}) {{ id }} }}"#
            ),
        ),
        (
            "a vignette",
            Method::POST,
            format!("{base}/media/{person}/vignettes"),
            json!({ "x": 0, "y": 0, "width": 1, "height": 1, "person_id": bad }),
            format!(
                r#"mutation {{ createVignette(treeId: "{tree_id}", mediaId: "{person}", input: {{ x: 0, y: 0, width: 1, height: 1, personId: "{bad}" }}) {{ id }} }}"#
            ),
        ),
        (
            "an exclusion",
            Method::POST,
            format!("{base}/exclusions"),
            json!({ "kind": "person", "person_id": bad }),
            format!(
                r#"mutation {{ createExclusion(treeId: "{tree_id}", input: {{ kind: PERSON, personId: "{bad}" }}) {{ id }} }}"#
            ),
        ),
        (
            "a tag target",
            Method::POST,
            format!("{base}/tags/target"),
            json!({ "target": { "persons": [bad] } }),
            format!(
                r#"query {{ tagTarget(treeId: "{tree_id}", target: {{ persons: ["{bad}"] }}) {{ total }} }}"#
            ),
        ),
        (
            "the choices of a merge",
            Method::POST,
            format!("{base}/persons/{person}/merge"),
            json!({ "duplicate_id": other, "choices": { "left_out_events": [bad] } }),
            format!(
                r#"mutation {{ mergePersons(treeId: "{tree_id}", personId: "{person}", duplicateId: "{other}", choices: {{ leftOutEvents: ["{bad}"] }}) {{ id }} }}"#
            ),
        ),
    ];
    for (family, method, uri, body, query) in cases {
        let (status, response) = send(&app, method, &uri, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{family}: {response}");
        assert_eq!(response["error"], "validation_error", "{family}");
        let response = gql(&app, &query, json!({})).await;
        assert_eq!(
            gql_error_code(&response),
            "VALIDATION_ERROR",
            "{family}: {response}"
        );
    }
}

// ── Trees ───────────────────────────────────────────────────────────────

#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_tree_needs_a_name_on_both_surfaces() {
    let app = setup_app().await;
    let (status, body) = send(
        &app,
        Method::POST,
        "/api/v1/trees",
        Some(json!({ "name": "  " })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let response = gql(
        &app,
        r#"mutation { createTree(input: { name: "  " }) { id } }"#,
        json!({}),
    )
    .await;
    assert_eq!(gql_error_code(&response), "VALIDATION_ERROR", "{response}");

    let tree_id = common::new_tree(&app, "Named").await;
    let (status, _) = send(
        &app,
        Method::PUT,
        &format!("/api/v1/trees/{tree_id}"),
        Some(json!({ "name": "" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let response = gql(
        &app,
        r#"mutation($t: ID!) { updateTree(id: $t, input: { name: "" }) { id } }"#,
        json!({ "t": tree_id }),
    )
    .await;
    assert_eq!(gql_error_code(&response), "VALIDATION_ERROR", "{response}");
    let response = gql(
        &app,
        r#"mutation($t: ID!) { duplicateTree(treeId: $t, name: "") { id } }"#,
        json!({ "t": tree_id }),
    )
    .await;
    assert_eq!(gql_error_code(&response), "VALIDATION_ERROR", "{response}");
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn tree_settings_only_name_persons_of_the_tree() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Home").await;
    let other_tree = common::new_tree(&app, "Elsewhere").await;
    let stranger = common::new_person(&app, &other_tree).await;
    let member = common::new_person(&app, &tree_id).await;

    for field in ["sosa_root_person_id", "self_person_id"] {
        let (status, body) = send(
            &app,
            Method::PUT,
            &format!("/api/v1/trees/{tree_id}"),
            Some(json!({ field: stranger })),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{field}: {body}");
    }
    for field in ["sosaRootPersonId", "selfPersonId"] {
        let response = gql(
            &app,
            &format!(
                "mutation($t: ID!, $p: ID!) {{ updateTree(id: $t, input: {{ {field}: $p }}) {{ id }} }}"
            ),
            json!({ "t": tree_id, "p": stranger }),
        )
        .await;
        assert_eq!(
            gql_error_code(&response),
            "NOT_FOUND",
            "{field}: {response}"
        );
    }

    // A person of the tree itself is accepted, and clearing works.
    let (status, body) = send(
        &app,
        Method::PUT,
        &format!("/api/v1/trees/{tree_id}"),
        Some(json!({ "sosa_root_person_id": member })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["sosa_root_person_id"], member);
    let data = common::gql_ok(
        &app,
        "mutation($t: ID!) { updateTree(id: $t, input: { sosaRootPersonId: null }) { sosaRootPersonId } }",
        json!({ "t": tree_id }),
    )
    .await;
    assert!(data["updateTree"]["sosaRootPersonId"].is_null(), "{data}");
}

/// The submitter settings are set, kept and cleared alike on both surfaces,
/// a blank value clearing like null.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn submitter_settings_behave_alike_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Submitted").await;
    let uri = format!("/api/v1/trees/{tree_id}");
    let set = common::ok(
        &app,
        Method::PUT,
        &uri,
        Some(json!({
            "submitter_name": " Alpha Fixture ",
            "submitter_email": "alpha@example.org",
            "submitter_address": "1 Fixture Road\nSampleton",
        })),
    )
    .await;
    assert_eq!(set["submitter_name"], "Alpha Fixture");
    assert_eq!(set["submitter_address"], "1 Fixture Road\nSampleton");
    let kept = common::ok(&app, Method::PUT, &uri, Some(json!({ "name": "Renamed" }))).await;
    assert_eq!(kept["submitter_email"], "alpha@example.org");
    let cleared = common::ok(
        &app,
        Method::PUT,
        &uri,
        Some(json!({ "submitter_email": null, "submitter_address": " " })),
    )
    .await;
    assert!(cleared["submitter_email"].is_null() && cleared["submitter_address"].is_null());

    let vars = json!({ "t": tree_id });
    let set = common::gql_ok(
        &app,
        r#"mutation($t: ID!) { updateTree(id: $t, input: { submitterEmail: "beta@example.org", submitterAddress: "2 Sample Lane" }) { submitterName submitterEmail submitterAddress } }"#,
        vars.clone(),
    )
    .await;
    assert_eq!(set["updateTree"]["submitterName"], "Alpha Fixture");
    assert_eq!(set["updateTree"]["submitterEmail"], "beta@example.org");
    let cleared = common::gql_ok(
        &app,
        r#"mutation($t: ID!) { updateTree(id: $t, input: { submitterName: null, submitterEmail: "" }) { submitterName submitterEmail submitterAddress } }"#,
        vars,
    )
    .await;
    assert!(cleared["updateTree"]["submitterName"].is_null());
    assert!(cleared["updateTree"]["submitterEmail"].is_null());
    assert_eq!(cleared["updateTree"]["submitterAddress"], "2 Sample Lane");
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn the_tree_list_reports_a_running_import_on_both_surfaces() {
    let app = setup_app().await;
    let idle = common::new_tree(&app, "Idle").await;
    let busy = common::new_tree(&app, "Busy").await;
    // No worker runs in the tests: the job stays queued.
    let (status, body) = send(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{busy}/import-jobs?format=gedcom"),
        Some(json!("0 HEAD\n0 TRLR\n")),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let job_id = body["job_id"].as_str().unwrap().to_owned();

    let list = common::ok(&app, Method::GET, "/api/v1/trees", None).await;
    let node = |id: &str| {
        list["edges"]
            .as_array()
            .unwrap()
            .iter()
            .find(|edge| edge["node"]["id"] == id)
            .unwrap()["node"]
            .clone()
    };
    assert_eq!(node(&busy)["import_in_progress"], true);
    assert_eq!(node(&busy)["import_job_id"], job_id);
    assert_eq!(node(&idle)["import_in_progress"], false);
    assert!(node(&idle)["import_job_id"].is_null());

    let data = common::gql_ok(
        &app,
        "{ trees { edges { node { id importInProgress importJobId } } } }",
        json!({}),
    )
    .await;
    let edges = data["trees"]["edges"].as_array().unwrap();
    let gql_node =
        |id: &str| edges.iter().find(|edge| edge["node"]["id"] == id).unwrap()["node"].clone();
    assert_eq!(gql_node(&busy)["importInProgress"], true);
    assert_eq!(gql_node(&busy)["importJobId"], job_id);
    assert_eq!(gql_node(&idle)["importInProgress"], false);

    // A single tree answers the same.
    let data = common::gql_ok(
        &app,
        "query($t: ID!) { tree(id: $t) { importInProgress importJobId } }",
        json!({ "t": busy }),
    )
    .await;
    assert_eq!(data["tree"]["importJobId"], job_id);
}

// ── Persons ─────────────────────────────────────────────────────────────

#[cfg(feature = "graphql")]
#[tokio::test]
async fn the_person_list_filters_by_name_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Names").await;
    for (given, surname) in [("Alice", "Ashdown"), ("Bernard", "Birchley")] {
        let person_id = common::new_person(&app, &tree_id).await;
        common::ok(
            &app,
            Method::POST,
            &format!("/api/v1/trees/{tree_id}/persons/{person_id}/names"),
            Some(json!({
                "name_type": "birth",
                "given_names": given,
                "surname": surname,
                "is_primary": true
            })),
        )
        .await;
    }

    let list = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/persons?search=Birch"),
        None,
    )
    .await;
    assert_eq!(list["total_count"], 1, "{list}");
    let data = common::gql_ok(
        &app,
        r#"query($t: ID!) { persons(treeId: $t, search: "Birch") { totalCount } }"#,
        json!({ "t": tree_id }),
    )
    .await;
    assert_eq!(data["persons"]["totalCount"], 1, "{data}");

    let all = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/persons"),
        None,
    )
    .await;
    assert_eq!(all["total_count"], 2);
}

/// The `search` of the person and place lists ignores case on both
/// backends: a bare `LIKE` does on SQLite only, so on PostgreSQL "birch"
/// found no "Birchley".
#[cfg(feature = "graphql")]
#[tokio::test]
async fn the_list_searches_ignore_case_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Cases").await;
    let person_id = common::new_person(&app, &tree_id).await;
    common::ok(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/persons/{person_id}/names"),
        Some(json!({
            "name_type": "birth",
            "given_names": "Bernard",
            "surname": "Birchley",
            "is_primary": true
        })),
    )
    .await;
    new_place(&app, &tree_id, "Southfield, Shire").await;

    for search in ["birch", "BIRCHLEY", "bErNaRd"] {
        let list = common::ok(
            &app,
            Method::GET,
            &format!("/api/v1/trees/{tree_id}/persons?search={search}"),
            None,
        )
        .await;
        assert_eq!(list["total_count"], 1, "{search}: {list}");
        let data = common::gql_ok(
            &app,
            r#"query($t: ID!, $s: String!) { persons(treeId: $t, search: $s) { totalCount } }"#,
            json!({ "t": tree_id, "s": search }),
        )
        .await;
        assert_eq!(data["persons"]["totalCount"], 1, "{search}: {data}");
    }
    for search in ["southfield", "SHIRE"] {
        let list = common::ok(
            &app,
            Method::GET,
            &format!("/api/v1/trees/{tree_id}/places?search={search}"),
            None,
        )
        .await;
        assert_eq!(list["total_count"], 1, "{search}: {list}");
        let data = common::gql_ok(
            &app,
            r#"query($t: ID!, $s: String!) { places(treeId: $t, search: $s) { totalCount } }"#,
            json!({ "t": tree_id, "s": search }),
        )
        .await;
        assert_eq!(data["places"]["totalCount"], 1, "{search}: {data}");
    }
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn ancestry_depth_is_bounded_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Depth").await;
    let person_id = common::new_person(&app, &tree_id).await;

    for depth in ["-1", "0", "65"] {
        let (status, body) = send(
            &app,
            Method::GET,
            &format!("/api/v1/trees/{tree_id}/persons/{person_id}/ancestors?max_depth={depth}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{depth}: {body}");
        let response = gql(
            &app,
            "query($t: ID!, $p: ID!, $d: Int!) { descendants(treeId: $t, personId: $p, maxDepth: $d) { depth } }",
            json!({ "t": tree_id, "p": person_id, "d": depth.parse::<i32>().unwrap() }),
        )
        .await;
        assert_eq!(
            gql_error_code(&response),
            "VALIDATION_ERROR",
            "{depth}: {response}"
        );
    }
    let (status, _) = send(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/persons/{person_id}/descendants?max_depth=64"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_sosa_root_of_another_tree_is_no_root() {
    let db = common::setup_db().await;
    let app = common::app_on(db.clone());
    let tree_id = common::new_tree(&app, "Home").await;
    let other_tree = common::new_tree(&app, "Elsewhere").await;
    let member = common::new_person(&app, &tree_id).await;
    let stranger = common::new_person(&app, &other_tree).await;

    // Stored before the settings were checked: the API refuses it now.
    oxidgene_db::repo::TreeRepo::update(
        &db,
        tree_id.parse().unwrap(),
        oxidgene_db::repo::TreeChanges {
            sosa_root_person_id: Some(Some(stranger.parse().unwrap())),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    let (status, _) = send(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/persons/sosa/1"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let data = common::gql_ok(
        &app,
        "query($t: ID!) { personBySosa(treeId: $t, number: 1) { id } }",
        json!({ "t": tree_id }),
    )
    .await;
    assert!(data["personBySosa"].is_null(), "{data}");
    let person = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/persons/{member}"),
        None,
    )
    .await;
    assert!(person["sosa_number"].is_null(), "{person}");
}

// ── Person names ────────────────────────────────────────────────────────

#[cfg(feature = "graphql")]
/// A person of `tree_id` with one primary name; the person's id and the
/// name's.
async fn named_person(app: &axum::Router, tree_id: &str, given: &str) -> (String, String) {
    let person_id = common::new_person(app, tree_id).await;
    let name = common::ok(
        app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/persons/{person_id}/names"),
        Some(json!({
            "name_type": "birth",
            "given_names": given,
            "surname": "Coldwell",
            "is_primary": true
        })),
    )
    .await;
    (person_id, name["id"].as_str().unwrap().to_owned())
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_name_is_only_reachable_through_its_own_person() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Names").await;
    let (alice, alice_name) = named_person(&app, &tree_id, "Alice").await;
    let (bernard, _) = named_person(&app, &tree_id, "Bernard").await;

    // Bernard's path, Alice's name.
    let uri = format!("/api/v1/trees/{tree_id}/persons/{bernard}/names/{alice_name}");
    let (status, _) = send(&app, Method::PUT, &uri, Some(json!({ "given_names": "X" }))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(&app, Method::DELETE, &uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let vars = json!({ "t": tree_id, "p": bernard, "n": alice_name });
    let response = gql(
        &app,
        r#"mutation($t: ID!, $p: ID!, $n: ID!) {
            updatePersonName(treeId: $t, personId: $p, id: $n, input: { givenNames: "X" }) { id }
        }"#,
        vars.clone(),
    )
    .await;
    assert_eq!(gql_error_code(&response), "NOT_FOUND", "{response}");
    let response = gql(
        &app,
        "mutation($t: ID!, $p: ID!, $n: ID!) { deletePersonName(treeId: $t, personId: $p, id: $n) }",
        vars,
    )
    .await;
    assert_eq!(gql_error_code(&response), "NOT_FOUND", "{response}");

    // Untouched.
    let profile = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/profiles/{alice}"),
        None,
    )
    .await;
    assert_eq!(profile["primary_name"]["given_names"], "Alice", "{profile}");

    // Through its own person, GraphQL rewrites the owner's projection as REST
    // does.
    common::gql_ok(
        &app,
        r#"mutation($t: ID!, $p: ID!, $n: ID!) {
            updatePersonName(treeId: $t, personId: $p, id: $n, input: { givenNames: "Alicia" }) { id }
        }"#,
        json!({ "t": tree_id, "p": alice, "n": alice_name }),
    )
    .await;
    let profile = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/profiles/{alice}"),
        None,
    )
    .await;
    assert_eq!(
        profile["primary_name"]["given_names"], "Alicia",
        "{profile}"
    );
}

// ── Families ────────────────────────────────────────────────────────────

#[cfg(feature = "graphql")]
/// A new family of `tree_id`; its id.
async fn new_family(app: &axum::Router, tree_id: &str) -> String {
    common::ok(
        app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/families"),
        None,
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_family_link_is_only_removed_through_its_own_family() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Links").await;
    let first = new_family(&app, &tree_id).await;
    let second = new_family(&app, &tree_id).await;
    let parent = common::new_person(&app, &tree_id).await;
    let child = common::new_person(&app, &tree_id).await;
    let spouse_link = common::ok(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/families/{second}/spouses"),
        Some(json!({ "person_id": parent, "role": "husband" })),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let child_link = common::ok(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/families/{second}/children"),
        Some(json!({ "person_id": child, "child_type": "biological" })),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Through the first family, the second's links are not found.
    for (kind, link) in [("spouses", &spouse_link), ("children", &child_link)] {
        let (status, _) = send(
            &app,
            Method::DELETE,
            &format!("/api/v1/trees/{tree_id}/families/{first}/{kind}/{link}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{kind}");
    }
    for (mutation, link) in [("removeSpouse", &spouse_link), ("removeChild", &child_link)] {
        let response = gql(
            &app,
            &format!("mutation($t: ID!, $f: ID!, $l: ID!) {{ {mutation}(treeId: $t, familyId: $f, id: $l) }}"),
            json!({ "t": tree_id, "f": first, "l": link }),
        )
        .await;
        assert_eq!(
            gql_error_code(&response),
            "NOT_FOUND",
            "{mutation}: {response}"
        );
    }

    // Both links are still there, and the parent's projection still shows
    // the family.
    for kind in ["spouses", "children"] {
        let links = common::ok(
            &app,
            Method::GET,
            &format!("/api/v1/trees/{tree_id}/families/{second}/{kind}"),
            None,
        )
        .await;
        assert_eq!(links.as_array().unwrap().len(), 1, "{kind}");
    }
    let profile = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/profiles/{parent}"),
        None,
    )
    .await;
    assert_eq!(
        profile["families_as_spouse"].as_array().unwrap().len(),
        1,
        "{profile}"
    );

    // Through its own family, GraphQL removes it and refreshes the parent.
    common::gql_ok(
        &app,
        "mutation($t: ID!, $f: ID!, $l: ID!) { removeSpouse(treeId: $t, familyId: $f, id: $l) }",
        json!({ "t": tree_id, "f": second, "l": spouse_link }),
    )
    .await;
    let profile = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/profiles/{parent}"),
        None,
    )
    .await;
    assert!(profile["families_as_spouse"].is_null(), "{profile}");
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_malformed_family_update_is_refused() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Families").await;
    let family_id = new_family(&app, &tree_id).await;
    let uri = format!("/api/v1/trees/{tree_id}/families/{family_id}");

    let (status, body) = send(&app, Method::PUT, &uri, Some(json!({ "privacy": 42 }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"], "validation_error");
    let response = gql(
        &app,
        "mutation($t: ID!, $f: ID!) { updateFamily(treeId: $t, id: $f, input: { privacy: 42 }) { id } }",
        json!({ "t": tree_id, "f": family_id }),
    )
    .await;
    assert!(response["errors"].is_array(), "{response}");

    // No body at all still touches the family.
    let (status, _) = send(&app, Method::PUT, &uri, None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = send(
        &app,
        Method::PUT,
        &uri,
        Some(json!({ "privacy": "private" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["privacy"], "private");
}

// ── Events ──────────────────────────────────────────────────────────────

#[cfg(feature = "graphql")]
/// A birth of `person_id` in `tree_id`; its id.
async fn new_birth(app: &axum::Router, tree_id: &str, person_id: &str) -> String {
    common::ok(
        app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/events"),
        Some(json!({ "event_type": "birth", "date_value": "1850", "person_id": person_id })),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[cfg(feature = "graphql")]
/// A place named `name` in `tree_id`; its id.
async fn new_place(app: &axum::Router, tree_id: &str, name: &str) -> String {
    common::ok(
        app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/places"),
        Some(json!({ "name": name })),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// A search offset past what SQL can skip is refused, never wrapped into a
/// negative OFFSET — on both surfaces.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_search_offset_past_the_signed_range_is_refused_alike() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Offsets").await;

    let (status, body) = send(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/persons/search?q=&offset=18446744073709551615"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"], "validation_error", "{body}");

    let response = gql(
        &app,
        "query($t: ID!) { searchPersons(treeId: $t, query: \"\", offset: 9223372036854775808) { totalCount } }",
        json!({ "t": tree_id }),
    )
    .await;
    assert_eq!(gql_error_code(&response), "VALIDATION_ERROR", "{response}");
}

/// An event belongs to a person or to a family: one naming both is refused,
/// and nothing is written — on both surfaces.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn an_event_owned_by_both_a_person_and_a_family_is_refused_alike() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Owners").await;
    let person_id = common::new_person(&app, &tree_id).await;
    let family_id = new_family(&app, &tree_id).await;
    let events = format!("/api/v1/trees/{tree_id}/events");

    let (status, body) = send(
        &app,
        Method::POST,
        &events,
        Some(json!({
            "event_type": "marriage", "person_id": person_id, "family_id": family_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"], "validation_error", "{body}");

    let response = gql(
        &app,
        "mutation($t: ID!, $p: String!, $f: String!) { createEvent(treeId: $t, input: { eventType: MARRIAGE, personId: $p, familyId: $f }) { id } }",
        json!({ "t": tree_id, "p": person_id, "f": family_id }),
    )
    .await;
    assert_eq!(gql_error_code(&response), "VALIDATION_ERROR", "{response}");

    let listed = common::ok(&app, Method::GET, &events, None).await;
    assert_eq!(
        listed["edges"].as_array().map(Vec::len),
        Some(0),
        "{listed}"
    );
}

/// An event's age is stored in canonical GEDCOM form, an age that is not
/// one is refused, a family event takes none, and an update leaves age and
/// agency alone when omitted and clears them on null — on both surfaces.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn an_event_age_and_agency_behave_alike_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Ages").await;
    let person_id = common::new_person(&app, &tree_id).await;
    let family_id = new_family(&app, &tree_id).await;
    let events = format!("/api/v1/trees/{tree_id}/events");

    // REST.
    let created = common::ok(
        &app,
        Method::POST,
        &events,
        Some(json!({
            "event_type": "death", "person_id": person_id,
            "age": "1y6m", "agency": "Parish of Northwick"
        })),
    )
    .await;
    assert_eq!(created["age"], "1y 6m");
    assert_eq!(created["agency"], "Parish of Northwick");
    let uri = format!("{events}/{}", created["id"].as_str().unwrap());
    let kept = common::ok(&app, Method::PUT, &uri, Some(json!({ "cause": "Fever" }))).await;
    assert_eq!(
        (&kept["age"], &kept["agency"]),
        (&json!("1y 6m"), &json!("Parish of Northwick"))
    );
    let cleared = common::ok(
        &app,
        Method::PUT,
        &uri,
        Some(json!({ "age": null, "agency": null })),
    )
    .await;
    assert!(
        cleared["age"].is_null() && cleared["agency"].is_null(),
        "{cleared}"
    );
    for (method, uri, body) in [
        (
            Method::POST,
            events.clone(),
            json!({ "event_type": "death", "person_id": person_id, "age": "majeur" }),
        ),
        (Method::PUT, uri.clone(), json!({ "age": "1000y" })),
        (
            Method::POST,
            events.clone(),
            json!({ "event_type": "marriage", "family_id": family_id, "age": "30y" }),
        ),
    ] {
        let (status, response) = send(&app, method, &uri, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {response}");
        assert_eq!(response["error"], "validation_error", "{response}");
    }

    // GraphQL.
    let vars = json!({ "t": tree_id, "p": person_id, "f": family_id });
    let created = common::gql_ok(
        &app,
        r#"mutation($t: ID!, $p: String!) { createEvent(treeId: $t, input: { eventType: DEATH, personId: $p, age: "< 1y", agency: "Parish of Northwick" }) { id age agency } }"#,
        vars.clone(),
    )
    .await;
    let event = &created["createEvent"];
    assert_eq!(
        (&event["age"], &event["agency"]),
        (&json!("< 1y"), &json!("Parish of Northwick"))
    );
    let evars = json!({ "t": tree_id, "e": event["id"] });
    let kept = common::gql_ok(
        &app,
        r#"mutation($t: ID!, $e: ID!) { updateEvent(treeId: $t, id: $e, input: { cause: "Fever" }) { age agency } }"#,
        evars.clone(),
    )
    .await;
    assert_eq!(kept["updateEvent"]["age"], "< 1y");
    let cleared = common::gql_ok(
        &app,
        "mutation($t: ID!, $e: ID!) { updateEvent(treeId: $t, id: $e, input: { age: null, agency: null }) { age agency } }",
        evars.clone(),
    )
    .await;
    assert!(cleared["updateEvent"]["age"].is_null() && cleared["updateEvent"]["agency"].is_null());
    for (mutation, vars) in [
        (
            r#"mutation($t: ID!, $p: String!) { createEvent(treeId: $t, input: { eventType: DEATH, personId: $p, age: "majeur" }) { id } }"#,
            vars.clone(),
        ),
        (
            r#"mutation($t: ID!, $e: ID!) { updateEvent(treeId: $t, id: $e, input: { age: "1000y" }) { id } }"#,
            evars.clone(),
        ),
        (
            r#"mutation($t: ID!, $f: String!) { createEvent(treeId: $t, input: { eventType: MARRIAGE, familyId: $f, age: "30y" }) { id } }"#,
            vars.clone(),
        ),
    ] {
        let response = gql(&app, mutation, vars).await;
        assert_eq!(
            gql_error_code(&response),
            "VALIDATION_ERROR",
            "{mutation}: {response}"
        );
    }
}

#[cfg(feature = "graphql")]
/// A couple: a family of `tree_id` with a husband and a wife; the family's,
/// the husband's and the wife's ids.
async fn couple(app: &axum::Router, tree_id: &str) -> (String, String, String) {
    let family_id = new_family(app, tree_id).await;
    let husband = common::new_person(app, tree_id).await;
    let wife = common::new_person(app, tree_id).await;
    for (person, role) in [(&husband, "husband"), (&wife, "wife")] {
        common::ok(
            app,
            Method::POST,
            &format!("/api/v1/trees/{tree_id}/families/{family_id}/spouses"),
            Some(json!({ "person_id": person, "role": role })),
        )
        .await;
    }
    (family_id, husband, wife)
}

/// A family event records each spouse's age, canonical, replaced as a whole
/// by an update; a person outside the couple, an individual event and a
/// value that is not an age are refused — on both surfaces. Each spouse's
/// profile carries their own age.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn spouse_ages_behave_alike_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Couples").await;
    let (family_id, husband, wife) = couple(&app, &tree_id).await;
    let stranger = common::new_person(&app, &tree_id).await;
    let events = format!("/api/v1/trees/{tree_id}/events");

    // REST.
    let created = common::ok(
        &app,
        Method::POST,
        &events,
        Some(json!({
            "event_type": "marriage", "family_id": family_id, "date_value": "1850",
            "spouse_ages": [
                { "person_id": husband, "age": "25" },
                { "person_id": wife, "age": "" },
            ],
        })),
    )
    .await;
    assert_eq!(
        created["spouse_ages"],
        json!([{ "person_id": husband, "age": "25y" }])
    );
    let uri = format!("{events}/{}", created["id"].as_str().unwrap());
    let read = common::ok(&app, Method::GET, &uri, None).await;
    assert_eq!(read["spouse_ages"], created["spouse_ages"]);
    let profile = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/profiles/{husband}"),
        None,
    )
    .await;
    assert_eq!(profile["families_as_spouse"][0]["events"][0]["age"], "25y");
    let kept = common::ok(&app, Method::PUT, &uri, Some(json!({ "cause": "x" }))).await;
    assert_eq!(kept["spouse_ages"], created["spouse_ages"]);
    let replaced = common::ok(
        &app,
        Method::PUT,
        &uri,
        Some(json!({ "spouse_ages": [{ "person_id": wife, "age": "< 20y" }] })),
    )
    .await;
    assert_eq!(
        replaced["spouse_ages"],
        json!([{ "person_id": wife, "age": "< 20y" }])
    );
    let birth = new_birth(&app, &tree_id, &husband).await;
    for (method, uri, body) in [
        (
            Method::PUT,
            uri.clone(),
            json!({ "spouse_ages": [{ "person_id": stranger, "age": "30y" }] }),
        ),
        (
            Method::PUT,
            uri.clone(),
            json!({ "spouse_ages": [{ "person_id": wife, "age": "majeur" }] }),
        ),
        (
            Method::PUT,
            format!("{events}/{birth}"),
            json!({ "spouse_ages": [{ "person_id": husband, "age": "1d" }] }),
        ),
    ] {
        let (status, response) = send(&app, method, &uri, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {response}");
    }
    let cleared = common::ok(&app, Method::PUT, &uri, Some(json!({ "spouse_ages": [] }))).await;
    assert_eq!(cleared["spouse_ages"], json!([]));

    // GraphQL.
    let vars = json!({ "t": tree_id, "f": family_id, "h": husband, "w": wife });
    let created = common::gql_ok(
        &app,
        r#"mutation($t: ID!, $f: String!, $h: ID!) { createEvent(treeId: $t, input: { eventType: MARRIAGE, familyId: $f, spouseAges: [{ personId: $h, age: "25" }] }) { id spouseAges { personId age } } }"#,
        vars.clone(),
    )
    .await;
    let event = &created["createEvent"];
    assert_eq!(
        event["spouseAges"],
        json!([{ "personId": husband, "age": "25y" }])
    );
    let evars = json!({ "t": tree_id, "e": event["id"], "w": wife, "s": stranger, "b": birth });
    let replaced = common::gql_ok(
        &app,
        r#"mutation($t: ID!, $e: ID!, $w: ID!) { updateEvent(treeId: $t, id: $e, input: { spouseAges: [{ personId: $w, age: "< 20y" }] }) { spouseAges { personId age } } }"#,
        evars.clone(),
    )
    .await;
    assert_eq!(
        replaced["updateEvent"]["spouseAges"],
        json!([{ "personId": wife, "age": "< 20y" }])
    );
    for mutation in [
        r#"mutation($t: ID!, $e: ID!, $s: ID!) { updateEvent(treeId: $t, id: $e, input: { spouseAges: [{ personId: $s, age: "30y" }] }) { id } }"#,
        r#"mutation($t: ID!, $e: ID!, $w: ID!) { updateEvent(treeId: $t, id: $e, input: { spouseAges: [{ personId: $w, age: "majeur" }] }) { id } }"#,
        r#"mutation($t: ID!, $b: ID!, $w: ID!) { updateEvent(treeId: $t, id: $b, input: { spouseAges: [{ personId: $w, age: "1d" }] }) { id } }"#,
    ] {
        let response = gql(&app, mutation, evars.clone()).await;
        assert_eq!(
            gql_error_code(&response),
            "VALIDATION_ERROR",
            "{mutation}: {response}"
        );
    }
    let cleared = common::gql_ok(
        &app,
        "mutation($t: ID!, $e: ID!) { updateEvent(treeId: $t, id: $e, input: { spouseAges: [] }) { spouseAges { age } } }",
        evars,
    )
    .await;
    assert_eq!(cleared["updateEvent"]["spouseAges"], json!([]));
}

/// A source's agency is set, kept and cleared alike on both surfaces.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_source_agency_behaves_alike_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Agencies").await;
    let sources = format!("/api/v1/trees/{tree_id}/sources");
    let created = common::ok(
        &app,
        Method::POST,
        &sources,
        Some(json!({ "title": "Register", "agency": "Sample archives" })),
    )
    .await;
    assert_eq!(created["agency"], "Sample archives");
    let uri = format!("{sources}/{}", created["id"].as_str().unwrap());
    let kept = common::ok(
        &app,
        Method::PUT,
        &uri,
        Some(json!({ "title": "Registers" })),
    )
    .await;
    assert_eq!(kept["agency"], "Sample archives");
    let cleared = common::ok(&app, Method::PUT, &uri, Some(json!({ "agency": null }))).await;
    assert!(cleared["agency"].is_null());

    let created = common::gql_ok(
        &app,
        r#"mutation($t: ID!) { createSource(treeId: $t, input: { title: "Register", agency: "Sample archives" }) { id agency } }"#,
        json!({ "t": tree_id }),
    )
    .await;
    assert_eq!(created["createSource"]["agency"], "Sample archives");
    let vars = json!({ "t": tree_id, "s": created["createSource"]["id"] });
    for (input, expected) in [
        (r#"{ title: "Registers" }"#, json!("Sample archives")),
        ("{ agency: null }", serde_json::Value::Null),
    ] {
        let updated = common::gql_ok(
            &app,
            &format!(
                "mutation($t: ID!, $s: ID!) {{ updateSource(treeId: $t, id: $s, input: {input}) {{ agency }} }}"
            ),
            vars.clone(),
        )
        .await;
        assert_eq!(updated["updateSource"]["agency"], expected, "{input}");
    }
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn an_event_cannot_move_to_a_place_of_another_tree() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Home").await;
    let other_tree = common::new_tree(&app, "Elsewhere").await;
    let person_id = common::new_person(&app, &tree_id).await;
    let event_id = new_birth(&app, &tree_id, &person_id).await;
    let foreign_place = new_place(&app, &other_tree, "Northfield").await;

    let (status, body) = send(
        &app,
        Method::PUT,
        &format!("/api/v1/trees/{tree_id}/events/{event_id}"),
        Some(json!({ "place_id": foreign_place })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let response = gql(
        &app,
        "mutation($t: ID!, $e: ID!, $p: String!) { updateEvent(treeId: $t, id: $e, input: { placeId: $p }) { id } }",
        json!({ "t": tree_id, "e": event_id, "p": foreign_place }),
    )
    .await;
    assert_eq!(gql_error_code(&response), "NOT_FOUND", "{response}");

    let event = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/events/{event_id}"),
        None,
    )
    .await;
    assert!(event["place_id"].is_null(), "{event}");
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn an_event_filter_naming_another_tree_is_not_found_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Home").await;
    let other_tree = common::new_tree(&app, "Elsewhere").await;
    let stranger = common::new_person(&app, &other_tree).await;

    let (status, _) = send(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/events?person_id={stranger}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let response = gql(
        &app,
        "query($t: ID!, $p: ID!) { events(treeId: $t, personId: $p) { totalCount } }",
        json!({ "t": tree_id, "p": stranger }),
    )
    .await;
    assert_eq!(gql_error_code(&response), "NOT_FOUND", "{response}");
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_witness_is_only_removed_through_its_own_event() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Witnesses").await;
    let person_id = common::new_person(&app, &tree_id).await;
    let witness_person = common::new_person(&app, &tree_id).await;
    let first = new_birth(&app, &tree_id, &person_id).await;
    let second = new_birth(&app, &tree_id, &person_id).await;
    let witness_id = common::ok(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/events/{second}/witnesses"),
        Some(json!({ "person_id": witness_person, "relation": "godfather" })),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let (status, _) = send(
        &app,
        Method::DELETE,
        &format!("/api/v1/trees/{tree_id}/events/{first}/witnesses/{witness_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let response = gql(
        &app,
        "mutation($t: ID!, $e: ID!, $w: ID!) { removeEventWitness(treeId: $t, id: $w, eventId: $e) }",
        json!({ "t": tree_id, "e": first, "w": witness_id }),
    )
    .await;
    assert_eq!(gql_error_code(&response), "NOT_FOUND", "{response}");
    let witnesses = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/events/{second}/witnesses"),
        None,
    )
    .await;
    assert_eq!(witnesses.as_array().unwrap().len(), 1);

    common::gql_ok(
        &app,
        "mutation($t: ID!, $e: ID!, $w: ID!) { removeEventWitness(treeId: $t, id: $w, eventId: $e) }",
        json!({ "t": tree_id, "e": second, "w": witness_id }),
    )
    .await;
}

// ── Places, sources, citations, notes ───────────────────────────────────

#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_place_needs_a_name_and_a_source_a_title_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Blank").await;
    let place_id = new_place(&app, &tree_id, "Southmere").await;
    let source_id = common::ok(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/sources"),
        Some(json!({ "title": "Parish register" })),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    for (method, uri, body) in [
        (
            Method::POST,
            format!("/api/v1/trees/{tree_id}/places"),
            json!({ "name": " " }),
        ),
        (
            Method::PUT,
            format!("/api/v1/trees/{tree_id}/places/{place_id}"),
            json!({ "name": "" }),
        ),
        (
            Method::POST,
            format!("/api/v1/trees/{tree_id}/sources"),
            json!({ "title": " " }),
        ),
        (
            Method::PUT,
            format!("/api/v1/trees/{tree_id}/sources/{source_id}"),
            json!({ "title": "" }),
        ),
    ] {
        let (status, response) = send(&app, method, &uri, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {response}");
    }

    let vars = json!({ "t": tree_id, "p": place_id, "s": source_id });
    for mutation in [
        r#"mutation($t: ID!) { createPlace(treeId: $t, input: { name: " " }) { id } }"#,
        r#"mutation($t: ID!, $p: ID!) { updatePlace(treeId: $t, id: $p, input: { name: "" }) { id } }"#,
        r#"mutation($t: ID!) { createSource(treeId: $t, input: { title: " " }) { id } }"#,
        r#"mutation($t: ID!, $s: ID!) { updateSource(treeId: $t, id: $s, input: { title: "" }) { id } }"#,
    ] {
        let response = gql(&app, mutation, vars.clone()).await;
        assert_eq!(
            gql_error_code(&response),
            "VALIDATION_ERROR",
            "{mutation}: {response}"
        );
    }

    let place = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/places/{place_id}"),
        None,
    )
    .await;
    assert_eq!(place["name"], "Southmere");
}

/// A citation's confidence is optional: omitted at creation it is not
/// assessed (null), an update leaves it alone when omitted and clears it on
/// null — on both surfaces.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_citation_confidence_is_optional_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Assessed").await;
    let person_id = common::new_person(&app, &tree_id).await;
    let source_id = common::ok(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/sources"),
        Some(json!({ "title": "Parish register" })),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // REST.
    let created = common::ok(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/citations"),
        Some(json!({ "source_id": source_id, "person_id": person_id })),
    )
    .await;
    assert!(created["confidence"].is_null(), "{created}");
    let uri = format!(
        "/api/v1/trees/{tree_id}/citations/{}",
        created["id"].as_str().unwrap()
    );
    let assessed = common::ok(
        &app,
        Method::PUT,
        &uri,
        Some(json!({ "confidence": "low" })),
    )
    .await;
    assert_eq!(assessed["confidence"], "low");
    let kept = common::ok(&app, Method::PUT, &uri, Some(json!({ "page": "f. 2" }))).await;
    assert_eq!(kept["confidence"], "low");
    let cleared = common::ok(&app, Method::PUT, &uri, Some(json!({ "confidence": null }))).await;
    assert!(cleared["confidence"].is_null(), "{cleared}");

    // GraphQL.
    let vars = json!({ "t": tree_id, "s": source_id, "p": person_id });
    let created = common::gql_ok(
        &app,
        "mutation($t: ID!, $s: String!, $p: String!) { createCitation(treeId: $t, input: { sourceId: $s, personId: $p }) { id confidence } }",
        vars,
    )
    .await;
    let citation = &created["createCitation"];
    assert!(citation["confidence"].is_null(), "{created}");
    let vars = json!({ "t": tree_id, "c": citation["id"] });
    for (input, expected) in [
        ("{ confidence: LOW }", json!("LOW")),
        (r#"{ page: "f. 2" }"#, json!("LOW")),
        ("{ confidence: null }", serde_json::Value::Null),
    ] {
        let updated = common::gql_ok(
            &app,
            &format!(
                "mutation($t: ID!, $c: ID!) {{ updateCitation(treeId: $t, id: $c, input: {input}) {{ confidence }} }}"
            ),
            vars.clone(),
        )
        .await;
        assert_eq!(updated["updateCitation"]["confidence"], expected, "{input}");
    }
}

// ── Repositories ────────────────────────────────────────────────────────

#[cfg(feature = "graphql")]
/// A source titled `title` in `tree_id`; its id.
async fn new_source(app: &axum::Router, tree_id: &str, title: &str) -> String {
    common::ok(
        app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/sources"),
        Some(json!({ "title": title })),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// A repository is written, read and deleted alike on both surfaces: a blank
/// name is refused, a cleanup delete keeps one still holding a source.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn repositories_behave_alike_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Archives").await;
    let repositories = format!("/api/v1/trees/{tree_id}/repositories");

    // REST.
    let created = common::ok(
        &app,
        Method::POST,
        &repositories,
        Some(json!({
            "name": " Sample Archives ",
            "address": "1 Fixture Road\nSampleton",
            "phone": "",
            "website": "https://archives.example",
        })),
    )
    .await;
    assert_eq!(created["name"], "Sample Archives");
    assert!(created["phone"].is_null(), "{created}");
    let id = created["id"].as_str().unwrap().to_owned();
    let uri = format!("{repositories}/{id}");
    let updated = common::ok(
        &app,
        Method::PUT,
        &uri,
        Some(json!({ "email": "desk@archives.example", "website": null })),
    )
    .await;
    assert_eq!(updated["email"], "desk@archives.example");
    assert!(updated["website"].is_null());
    assert_eq!(updated["address"], "1 Fixture Road\nSampleton");
    let listed = common::ok(&app, Method::GET, &repositories, None).await;
    assert_eq!(listed["total_count"], 1);
    for (method, uri, body) in [
        (Method::POST, repositories.clone(), json!({ "name": " " })),
        (Method::PUT, uri.clone(), json!({ "name": "" })),
    ] {
        let (status, response) = send(&app, method, &uri, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {response}");
    }

    // GraphQL.
    let created = common::gql_ok(
        &app,
        r#"mutation($t: ID!) { createRepository(treeId: $t, input: { name: "Parish office", phone: "0100" }) { id name phone } }"#,
        json!({ "t": tree_id }),
    )
    .await;
    let gql_id = created["createRepository"]["id"].clone();
    assert_eq!(created["createRepository"]["phone"], "0100");
    let vars = json!({ "t": tree_id, "r": gql_id });
    let updated = common::gql_ok(
        &app,
        "mutation($t: ID!, $r: ID!) { updateRepository(treeId: $t, id: $r, input: { phone: null, email: \"office@example.org\" }) { phone email } }",
        vars.clone(),
    )
    .await;
    assert!(updated["updateRepository"]["phone"].is_null());
    let read = common::gql_ok(
        &app,
        "query($t: ID!, $r: ID!) { repository(treeId: $t, id: $r) { name email } repositories(treeId: $t) { totalCount } }",
        vars.clone(),
    )
    .await;
    assert_eq!(read["repository"]["email"], "office@example.org");
    assert_eq!(read["repositories"]["totalCount"], 2);
    for mutation in [
        r#"mutation($t: ID!) { createRepository(treeId: $t, input: { name: " " }) { id } }"#,
        r#"mutation($t: ID!, $r: ID!) { updateRepository(treeId: $t, id: $r, input: { name: "" }) { id } }"#,
    ] {
        let response = gql(&app, mutation, vars.clone()).await;
        assert_eq!(
            gql_error_code(&response),
            "VALIDATION_ERROR",
            "{mutation}: {response}"
        );
    }

    // A repository holding a source survives a cleanup, on both surfaces.
    let source = new_source(&app, &tree_id, "Register").await;
    common::ok(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/sources/{source}/repositories"),
        Some(json!({ "repository_id": id })),
    )
    .await;
    let (status, _) = send(
        &app,
        Method::DELETE,
        &format!("{uri}?only_if_unused=true"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "kept");
    let kept = common::gql_ok(
        &app,
        "mutation($t: ID!, $r: ID!) { deleteRepository(treeId: $t, id: $r, onlyIfUnused: true) }",
        json!({ "t": tree_id, "r": id }),
    )
    .await;
    assert_eq!(kept["deleteRepository"], false);
    let deleted = common::gql_ok(
        &app,
        "mutation($t: ID!, $r: ID!) { deleteRepository(treeId: $t, id: $r, onlyIfUnused: true) }",
        vars,
    )
    .await;
    assert_eq!(deleted["deleteRepository"], true);
    let (status, _) = send(&app, Method::DELETE, &uri, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(&app, Method::GET, &uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// A source's repository links are added, updated, listed and removed alike
/// on both surfaces; a link of another source and a repository of another
/// tree are not found.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn source_repository_links_behave_alike_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Holdings").await;
    let other_tree = common::new_tree(&app, "Elsewhere").await;
    let source = new_source(&app, &tree_id, "Register").await;
    let other_source = new_source(&app, &tree_id, "Census").await;
    let repository = |tree: String, name: &'static str| {
        let app = app.clone();
        async move {
            common::ok(
                &app,
                Method::POST,
                &format!("/api/v1/trees/{tree}/repositories"),
                Some(json!({ "name": name })),
            )
            .await["id"]
                .as_str()
                .unwrap()
                .to_owned()
        }
    };
    let archives = repository(tree_id.clone(), "Sample Archives").await;
    let foreign = repository(other_tree.clone(), "Foreign Archives").await;
    let links = format!("/api/v1/trees/{tree_id}/sources/{source}/repositories");

    // REST.
    let link = common::ok(
        &app,
        Method::POST,
        &links,
        Some(json!({ "repository_id": archives, "call_number": "E 123", "media_type": "film" })),
    )
    .await;
    assert_eq!(link["call_number"], "E 123");
    assert_eq!(link["media_type"], "film");
    let link_uri = format!("{links}/{}", link["id"].as_str().unwrap());
    let updated = common::ok(
        &app,
        Method::PUT,
        &link_uri,
        Some(json!({ "media_type": null, "call_number": "E 124" })),
    )
    .await;
    assert!(updated["media_type"].is_null());
    assert_eq!(updated["call_number"], "E 124");
    let listed = common::ok(&app, Method::GET, &links, None).await;
    assert_eq!(listed.as_array().unwrap().len(), 1);
    let held = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/repositories/{archives}/sources"),
        None,
    )
    .await;
    assert_eq!(held[0]["source"]["title"], "Register");
    assert_eq!(held[0]["call_number"], "E 124");
    let dictionary = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/dictionary/sources"),
        None,
    )
    .await;
    let register = dictionary
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["title"] == "Register")
        .unwrap();
    assert_eq!(register["repositories"], json!(["Sample Archives"]));
    for (method, uri, body) in [
        (
            Method::POST,
            links.clone(),
            Some(json!({ "repository_id": foreign })),
        ),
        (
            Method::PUT,
            link_uri.replace(&source, &other_source),
            Some(json!({ "call_number": "x" })),
        ),
        (
            Method::DELETE,
            link_uri.replace(&source, &other_source),
            None,
        ),
    ] {
        let (status, response) = send(&app, method, &uri, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}: {response}");
    }

    // GraphQL.
    let vars = json!({ "t": tree_id, "s": other_source, "r": archives, "f": foreign, "o": source });
    let added = common::gql_ok(
        &app,
        r#"mutation($t: ID!, $s: ID!, $r: ID!) { addSourceRepository(treeId: $t, sourceId: $s, input: { repositoryId: $r, callNumber: "C 9", mediaType: BOOK }) { id callNumber mediaType repository { name } } }"#,
        vars.clone(),
    )
    .await;
    let added = &added["addSourceRepository"];
    assert_eq!(added["mediaType"], "BOOK");
    assert_eq!(added["repository"]["name"], "Sample Archives");
    let lvars = json!({ "t": tree_id, "s": other_source, "o": source, "l": added["id"] });
    let updated = common::gql_ok(
        &app,
        "mutation($t: ID!, $s: ID!, $l: ID!) { updateSourceRepository(treeId: $t, sourceId: $s, id: $l, input: { callNumber: null }) { callNumber } }",
        lvars.clone(),
    )
    .await;
    assert!(updated["updateSourceRepository"]["callNumber"].is_null());
    let read = common::gql_ok(
        &app,
        "query($t: ID!, $s: ID!) { source(treeId: $t, id: $s) { repositories { callNumber repository { name } } } dictionarySources(treeId: $t) { source { title } repositories } }",
        json!({ "t": tree_id, "s": other_source }),
    )
    .await;
    assert_eq!(read["source"]["repositories"].as_array().unwrap().len(), 1);
    assert!(
        read["dictionarySources"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["repositories"] == json!(["Sample Archives"]))
    );
    for (mutation, vars) in [
        (
            "mutation($t: ID!, $s: ID!, $f: ID!) { addSourceRepository(treeId: $t, sourceId: $s, input: { repositoryId: $f }) { id } }",
            vars.clone(),
        ),
        (
            "mutation($t: ID!, $o: ID!, $l: ID!) { updateSourceRepository(treeId: $t, sourceId: $o, id: $l, input: { sortOrder: 2 }) { id } }",
            lvars.clone(),
        ),
        (
            "mutation($t: ID!, $o: ID!, $l: ID!) { removeSourceRepository(treeId: $t, sourceId: $o, id: $l) }",
            lvars.clone(),
        ),
    ] {
        let response = gql(&app, mutation, vars).await;
        assert_eq!(
            gql_error_code(&response),
            "NOT_FOUND",
            "{mutation}: {response}"
        );
    }
    let removed = common::gql_ok(
        &app,
        "mutation($t: ID!, $s: ID!, $l: ID!) { removeSourceRepository(treeId: $t, sourceId: $s, id: $l) }",
        lvars,
    )
    .await;
    assert_eq!(removed["removeSourceRepository"], true);
    let (status, _) = send(&app, Method::DELETE, &link_uri, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

/// A note about a repository is written and listed alike on both surfaces.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn repository_notes_are_listed_alike_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Notes").await;
    let repository = common::ok(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/repositories"),
        Some(json!({ "name": "Sample Archives" })),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    common::ok(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/notes"),
        Some(json!({ "text": "Closed on Mondays", "repository_id": repository })),
    )
    .await;
    let rest = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/notes?repository_id={repository}"),
        None,
    )
    .await;
    assert_eq!(rest["edges"][0]["node"]["text"], "Closed on Mondays");
    common::gql_ok(
        &app,
        r#"mutation($t: ID!, $r: String!) { createNote(treeId: $t, input: { text: "Ask for the reading room", repositoryId: $r }) { id } }"#,
        json!({ "t": tree_id, "r": repository }),
    )
    .await;
    let gql = common::gql_ok(
        &app,
        "query($t: ID!, $r: ID!) { notes(treeId: $t, repositoryId: $r) { totalCount } }",
        json!({ "t": tree_id, "r": repository }),
    )
    .await;
    assert_eq!(gql["notes"]["totalCount"], 2);
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_citation_filter_naming_another_tree_is_not_found_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Home").await;
    let other_tree = common::new_tree(&app, "Elsewhere").await;
    let foreign_source = common::ok(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{other_tree}/sources"),
        Some(json!({ "title": "Census" })),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let (status, _) = send(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/citations?source_id={foreign_source}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let response = gql(
        &app,
        "query($t: ID!, $s: ID!) { citations(treeId: $t, sourceId: $s) { totalCount } }",
        json!({ "t": tree_id, "s": foreign_source }),
    )
    .await;
    assert_eq!(gql_error_code(&response), "NOT_FOUND", "{response}");
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_single_note_is_readable_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Notes").await;
    let other_tree = common::new_tree(&app, "Elsewhere").await;
    let person_id = common::new_person(&app, &tree_id).await;
    let note_id = common::ok(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/notes"),
        Some(json!({ "text": "Moved to the coast.", "person_id": person_id })),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let note = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/notes/{note_id}"),
        None,
    )
    .await;
    assert_eq!(note["text"], "Moved to the coast.");
    let data = common::gql_ok(
        &app,
        "query($t: ID!, $n: ID!) { note(treeId: $t, id: $n) { id text } }",
        json!({ "t": tree_id, "n": note_id }),
    )
    .await;
    assert_eq!(data["note"]["text"], "Moved to the coast.");

    // Through another tree, it is not there.
    let (status, _) = send(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{other_tree}/notes/{note_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let data = common::gql_ok(
        &app,
        "query($t: ID!, $n: ID!) { note(treeId: $t, id: $n) { id } }",
        json!({ "t": other_tree, "n": note_id }),
    )
    .await;
    assert!(data["note"].is_null(), "{data}");
}

// ── Media ───────────────────────────────────────────────────────────────

#[cfg(feature = "graphql")]
/// A document of `tree_id` with one page naming a remote picture, linked to
/// `person_id`; the document's id and the page's.
async fn linked_document(app: &axum::Router, tree_id: &str, person_id: &str) -> (String, String) {
    let document = common::ok(
        app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/media/document"),
        Some(json!({ "title": "Portrait" })),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let page = common::ok(
        app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/media"),
        Some(json!({
            "document_id": document,
            "file_name": "portrait.jpg",
            "mime_type": "image/jpeg",
            "file_path": "https://example.org/portrait.jpg",
            "file_size": 0
        })),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    common::ok(
        app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/media-links"),
        Some(json!({ "media_id": document, "person_id": person_id })),
    )
    .await;
    (document, page)
}

#[cfg(feature = "graphql")]
/// The projection of `person_id`.
async fn profile(app: &axum::Router, tree_id: &str, person_id: &str) -> serde_json::Value {
    common::ok(
        app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/profiles/{person_id}"),
        None,
    )
    .await
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn deleting_a_media_rewrites_the_cards_that_drew_it_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Album").await;
    let rest_person = common::new_person(&app, &tree_id).await;
    let gql_person = common::new_person(&app, &tree_id).await;
    let (rest_document, _) = linked_document(&app, &tree_id, &rest_person).await;
    let (gql_document, _) = linked_document(&app, &tree_id, &gql_person).await;
    for person in [&rest_person, &gql_person] {
        let card = profile(&app, &tree_id, person).await;
        assert!(card["primary_media"].is_object(), "{card}");
        assert_eq!(card["media_count"], 1);
    }

    let (status, _) = send(
        &app,
        Method::DELETE,
        &format!("/api/v1/trees/{tree_id}/media/{rest_document}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    common::gql_ok(
        &app,
        "mutation($t: ID!, $m: ID!) { deleteMedia(treeId: $t, id: $m) }",
        json!({ "t": tree_id, "m": gql_document }),
    )
    .await;

    for person in [&rest_person, &gql_person] {
        let card = profile(&app, &tree_id, person).await;
        assert!(card["primary_media"].is_null(), "{card}");
        assert!(
            card["media_count"].is_null(),
            "a zero count is left out: {card}"
        );
    }
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn deleting_the_page_a_card_drew_rewrites_the_card_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Pages").await;
    let rest_person = common::new_person(&app, &tree_id).await;
    let gql_person = common::new_person(&app, &tree_id).await;
    let (rest_document, rest_page) = linked_document(&app, &tree_id, &rest_person).await;
    let (gql_document, gql_page) = linked_document(&app, &tree_id, &gql_person).await;

    let (status, _) = send(
        &app,
        Method::DELETE,
        &format!("/api/v1/trees/{tree_id}/media/{rest_document}/pages/{rest_page}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    common::gql_ok(
        &app,
        "mutation($t: ID!, $d: ID!, $p: ID!) { deleteMediaPage(treeId: $t, documentId: $d, pageId: $p) }",
        json!({ "t": tree_id, "d": gql_document, "p": gql_page }),
    )
    .await;

    // The documents stand, linked and empty: nothing left to draw.
    for person in [&rest_person, &gql_person] {
        let card = profile(&app, &tree_id, person).await;
        assert!(card["primary_media"].is_null(), "{card}");
    }
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn media_writes_validate_alike_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Media").await;
    let other_tree = common::new_tree(&app, "Elsewhere").await;
    let person_id = common::new_person(&app, &tree_id).await;
    let (document, page) = linked_document(&app, &tree_id, &person_id).await;
    let foreign_place = new_place(&app, &other_tree, "Westford").await;

    // A page needs a file name.
    let (status, _) = send(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/media"),
        Some(json!({
            "document_id": document,
            "file_name": " ",
            "mime_type": "image/jpeg",
            "file_path": "https://example.org/x.jpg",
            "file_size": 0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let response = gql(
        &app,
        r#"mutation($t: ID!, $d: String!) {
            uploadMedia(treeId: $t, input: {
                documentId: $d, fileName: " ", mimeType: "image/jpeg",
                filePath: "https://example.org/x.jpg", fileSize: 0
            }) { id }
        }"#,
        json!({ "t": tree_id, "d": document }),
    )
    .await;
    assert_eq!(gql_error_code(&response), "VALIDATION_ERROR", "{response}");

    // A place of another tree is not found, and the error is classified.
    let (status, _) = send(
        &app,
        Method::PUT,
        &format!("/api/v1/trees/{tree_id}/media/{page}"),
        Some(json!({ "place_id": foreign_place })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let response = gql(
        &app,
        "mutation($t: ID!, $m: ID!, $p: ID!) { updateMedia(treeId: $t, id: $m, input: { placeId: $p }) { id } }",
        json!({ "t": tree_id, "m": page, "p": foreign_place }),
    )
    .await;
    assert_eq!(gql_error_code(&response), "NOT_FOUND", "{response}");

    // A stored-file rule refused by the service keeps its code over GraphQL.
    let response = gql(
        &app,
        "mutation($t: ID!, $m: ID!) { updateMedia(treeId: $t, id: $m, input: { width: 10 }) { id } }",
        json!({ "t": tree_id, "m": page }),
    )
    .await;
    assert_eq!(gql_error_code(&response), "VALIDATION_ERROR", "{response}");
}

// ── Vignettes and media links ───────────────────────────────────────────

#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_vignette_only_names_persons_and_events_of_its_tree() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Crops").await;
    let other_tree = common::new_tree(&app, "Elsewhere").await;
    let person_id = common::new_person(&app, &tree_id).await;
    let stranger = common::new_person(&app, &other_tree).await;
    let foreign_event = new_birth(&app, &other_tree, &stranger).await;
    let (_, page) = linked_document(&app, &tree_id, &person_id).await;

    // Creation.
    let (status, _) = send(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/media/{page}/vignettes"),
        Some(json!({ "x": 0, "y": 0, "width": 10, "height": 10, "person_id": stranger })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let response = gql(
        &app,
        r#"mutation($t: ID!, $m: ID!, $p: ID!) {
            createVignette(treeId: $t, mediaId: $m, input: { x: 0, y: 0, width: 10, height: 10, personId: $p }) { id }
        }"#,
        json!({ "t": tree_id, "m": page, "p": stranger }),
    )
    .await;
    assert_eq!(gql_error_code(&response), "NOT_FOUND", "{response}");

    // Update.
    let vignette = common::ok(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/media/{page}/vignettes"),
        Some(json!({ "x": 0, "y": 0, "width": 10, "height": 10, "person_id": person_id })),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    for body in [
        json!({ "person_id": stranger }),
        json!({ "event_id": foreign_event }),
    ] {
        let (status, response) = send(
            &app,
            Method::PUT,
            &format!("/api/v1/trees/{tree_id}/vignettes/{vignette}"),
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{response}");
    }
    for input in ["personId: $x", "eventId: $x"] {
        let response = gql(
            &app,
            &format!(
                "mutation($t: ID!, $v: ID!, $x: ID!) {{ updateVignette(treeId: $t, id: $v, input: {{ {input} }}) {{ id }} }}"
            ),
            json!({ "t": tree_id, "v": vignette, "x": if input.starts_with("person") { &stranger } else { &foreign_event } }),
        )
        .await;
        assert_eq!(
            gql_error_code(&response),
            "NOT_FOUND",
            "{input}: {response}"
        );
    }
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn deleting_a_portrait_crop_rewrites_the_card_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Crops").await;
    let rest_person = common::new_person(&app, &tree_id).await;
    let gql_person = common::new_person(&app, &tree_id).await;
    let mut crops = Vec::new();
    for person in [&rest_person, &gql_person] {
        let (_, page) = linked_document(&app, &tree_id, person).await;
        let vignette = common::ok(
            &app,
            Method::POST,
            &format!("/api/v1/trees/{tree_id}/media/{page}/vignettes"),
            Some(json!({ "x": 1, "y": 1, "width": 5, "height": 5, "person_id": person })),
        )
        .await["id"]
            .as_str()
            .unwrap()
            .to_owned();
        common::ok(
            &app,
            Method::PUT,
            &format!("/api/v1/trees/{tree_id}/persons/{person}/portrait"),
            Some(json!({ "vignette_id": vignette })),
        )
        .await;
        let card = profile(&app, &tree_id, person).await;
        assert_eq!(card["primary_media"]["vignette_id"], vignette, "{card}");
        crops.push(vignette);
    }

    let (status, _) = send(
        &app,
        Method::DELETE,
        &format!("/api/v1/trees/{tree_id}/vignettes/{}", crops[0]),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    common::gql_ok(
        &app,
        "mutation($t: ID!, $v: ID!) { deleteVignette(treeId: $t, id: $v) }",
        json!({ "t": tree_id, "v": crops[1] }),
    )
    .await;

    // Back to the first linked picture, whole.
    for person in [&rest_person, &gql_person] {
        let card = profile(&app, &tree_id, person).await;
        assert!(card["primary_media"].is_object(), "{card}");
        assert!(card["primary_media"]["vignette_id"].is_null(), "{card}");
    }
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn linking_a_picture_over_graphql_rewrites_the_card_as_rest_does() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Links").await;
    let owner = common::new_person(&app, &tree_id).await;
    let person_id = common::new_person(&app, &tree_id).await;
    let (document, _) = linked_document(&app, &tree_id, &owner).await;

    let data = common::gql_ok(
        &app,
        "mutation($t: ID!, $m: ID!, $p: ID!) { createMediaLink(treeId: $t, input: { mediaId: $m, personId: $p }) { id } }",
        json!({ "t": tree_id, "m": document, "p": person_id }),
    )
    .await;
    let card = profile(&app, &tree_id, &person_id).await;
    assert_eq!(card["media_count"], 1, "{card}");
    assert!(card["primary_media"].is_object(), "{card}");

    common::gql_ok(
        &app,
        "mutation($t: ID!, $l: ID!) { deleteMediaLink(treeId: $t, id: $l) }",
        json!({ "t": tree_id, "l": data["createMediaLink"]["id"] }),
    )
    .await;
    let card = profile(&app, &tree_id, &person_id).await;
    assert!(
        card["media_count"].is_null(),
        "a zero count is left out: {card}"
    );
    assert!(card["primary_media"].is_null(), "{card}");
}

// ── Import and export ───────────────────────────────────────────────────

#[cfg(feature = "graphql")]
/// The export entries of `tree_id`'s audit log.
async fn exports(app: &axum::Router, tree_id: &str) -> Vec<serde_json::Value> {
    common::ok(
        app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/audit?category=export"),
        None,
    )
    .await["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| edge["node"].clone())
        .collect()
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_gedcom_export_is_audited_on_both_surfaces() {
    let db = common::setup_db().await;
    let app = common::app_on(db.clone());
    let tree_id = common::new_tree(&app, "Exported").await;

    common::export_gedcom(&app, &db, &tree_id, "").await;
    assert_eq!(exports(&app, &tree_id).await.len(), 1);

    let data = common::gql_export_gedcom(&app, &db, &tree_id, "").await;
    assert!(data["gedcom"].as_str().unwrap().starts_with("0 HEAD"));
    let entries = exports(&app, &tree_id).await;
    assert_eq!(entries.len(), 2, "{entries:?}");
    assert!(
        entries
            .iter()
            .all(|entry| entry["details"]["format"] == "gedcom")
    );
}

#[cfg(feature = "graphql")]
/// A person with a note and a cited source.
const DOCUMENTED_GEDCOM: &str = "\
0 HEAD
1 GEDC
2 VERS 5.5.1
0 @S1@ SOUR
1 TITL Sample register
0 @I1@ INDI
1 NAME Alder /Sample/
1 NOTE Person remark
1 SOUR @S1@
2 PAGE folio 1
0 TRLR
";

#[cfg(feature = "graphql")]
/// The `gedcom.ged` of the GEDZIP export job `job_id` once `worker` has run
/// it.
async fn exported_archive(
    app: &axum::Router,
    worker: &oxidgene_service::service::background_job::BackgroundJobWorker,
    tree_id: &str,
    job_id: &str,
) -> String {
    use http_body_util::BodyExt as _;
    use std::io::Read as _;
    use tower::ServiceExt as _;

    assert!(worker.run_once().await.expect("runs the export job"));
    let status = common::ok(
        app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/export-jobs/{job_id}"),
        None,
    )
    .await;
    assert_eq!(status["phase"], "completed", "{status}");
    let request = axum::http::Request::builder()
        .uri(status["download_url"].as_str().expect("download URL"))
        .body(axum::body::Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a ZIP");
    assert_eq!(archive.len(), 1, "no media in the archive");
    let mut gedcom = String::new();
    archive
        .by_name("gedcom.ged")
        .expect("the GEDCOM entry")
        .read_to_string(&mut gedcom)
        .unwrap();
    gedcom
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn export_choices_travel_alike_on_both_surfaces() {
    let db = common::setup_db().await;
    let app = common::app_on(db.clone());
    let tree_id = common::new_tree(&app, "Documented").await;
    common::import_gedcom(&app, &db, &tree_id, DOCUMENTED_GEDCOM).await;
    let complete = common::export_gedcom(&app, &db, &tree_id, "").await;
    assert!(
        complete["gedcom"]
            .as_str()
            .unwrap()
            .contains("Person remark"),
        "{complete}"
    );

    // A plain GEDCOM.
    let rest = common::export_gedcom(&app, &db, &tree_id, "include_notes_and_sources=false").await
        ["gedcom"]
        .as_str()
        .unwrap()
        .to_owned();
    let data =
        common::gql_export_gedcom(&app, &db, &tree_id, ", includeNotesAndSources: false").await;
    assert_eq!(data["gedcom"], rest.as_str());
    for absent in ["remark", "Sample register", "folio"] {
        assert!(!rest.contains(absent), "{absent} in:\n{rest}");
    }

    // A GEDZIP job, which also packs no media.
    let worker = common::worker_on(&db);
    let started = common::ok(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/export-jobs?include_notes_and_sources=false&include_media=false"),
        None,
    )
    .await;
    let job_id = started["job_id"].as_str().unwrap();
    let rest_archive = exported_archive(&app, &worker, &tree_id, job_id).await;
    let data = common::gql_ok(
        &app,
        "mutation($t: ID!) { startExportJob(treeId: $t, includeNotesAndSources: false, includeMedia: false) { jobId } }",
        json!({ "t": tree_id }),
    )
    .await;
    let job_id = data["startExportJob"]["jobId"].as_str().unwrap();
    let gql_archive = exported_archive(&app, &worker, &tree_id, job_id).await;
    assert_eq!(rest_archive, gql_archive);
    // The same records, in the GEDCOM 7.0 a GEDZIP holds.
    assert!(
        rest_archive.starts_with("\u{feff}0 HEAD\n1 GEDC\n2 VERS 7.0\n"),
        "{rest_archive}"
    );
    assert!(
        rest_archive.contains("1 NAME Alder /Sample/\n"),
        "{rest_archive}"
    );
    for absent in ["remark", "Sample register", "folio"] {
        assert!(
            !rest_archive.contains(absent),
            "{absent} in:\n{rest_archive}"
        );
    }
}

#[cfg(feature = "graphql")]
/// A person with two occupations, which Geneanet reads as one field.
const TWO_OCCUPATIONS_GEDCOM: &str = "\
0 HEAD
1 GEDC
2 VERS 5.5.1
0 @I1@ INDI
1 NAME Alder /Sample/
1 OCCU Weaver
1 OCCU Miller
0 TRLR
";

#[cfg(feature = "graphql")]
#[tokio::test]
async fn the_export_destinations_are_listed_alike_on_both_surfaces() {
    let app = setup_app().await;
    let rest = common::ok(
        &app,
        Method::GET,
        "/api/v1/gedcom/export-destinations",
        None,
    )
    .await;
    let data = common::gql_ok(
        &app,
        "{ exportDestinations { id label version standard toBeVerified } }",
        json!({}),
    )
    .await;
    let rest = rest.as_array().expect("a list");
    let gql = data["exportDestinations"].as_array().expect("a list");
    assert_eq!(rest.len(), gql.len());
    for (rest, gql) in rest.iter().zip(gql) {
        assert_eq!(rest["id"], gql["id"]);
        assert_eq!(rest["label"], gql["label"]);
        assert_eq!(rest["version"], gql["version"]);
        assert_eq!(rest["standard"], gql["standard"]);
        assert_eq!(rest["to_be_verified"], gql["toBeVerified"]);
    }
    // The standard versions first, then the programs.
    assert_eq!(rest[0]["id"], "generic-551");
    assert_eq!(rest[0]["version"], "5.5.1");
    assert_eq!(rest[1]["id"], "generic-70");
    assert_eq!(rest[1]["version"], "7.0");
    assert!(
        rest[..2]
            .iter()
            .all(|d| d["standard"] == true && d["to_be_verified"] == false)
    );
    let geneanet = rest
        .iter()
        .find(|d| d["id"] == "geneanet")
        .expect("Geneanet is a destination");
    assert_eq!(geneanet["label"], "Geneanet");
    assert_eq!(geneanet["standard"], false);
    assert_eq!(geneanet["to_be_verified"], true);
}

/// The interface describes every destination it lists in one translated
/// line, and names the standard versions in the reader's language: a
/// destination a later `oxidged` adds fails here until it is described
/// (`assets/i18n/*.json`, `export_destination.desc.<id>`, `-` as `_`).
#[test]
fn every_export_destination_is_described() {
    let tables = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/i18n/en.json");
    let english: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(tables).expect("reads en.json")).unwrap();
    let translations = english["translations"].as_object().expect("translations");
    let mut missing = Vec::new();
    for destination in oxidgene_service::service::gedcom::export_destinations() {
        let key = destination.id.replace('-', "_");
        let mut wanted = vec![format!("export_destination.desc.{key}")];
        if destination.standard {
            wanted.push(format!("export_destination.name.{key}"));
        }
        missing.extend(wanted.into_iter().filter(|k| !translations.contains_key(k)));
    }
    assert!(missing.is_empty(), "undescribed destinations: {missing:?}");
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn an_export_destination_travels_alike_on_both_surfaces() {
    let db = common::setup_db().await;
    let app = common::app_on(db.clone());
    let tree_id = common::new_tree(&app, "Destinations").await;
    common::import_gedcom(&app, &db, &tree_id, TWO_OCCUPATIONS_GEDCOM).await;
    let export = format!("/api/v1/trees/{tree_id}/export-jobs?format=gedcom");
    let query = "mutation($t: ID!, $d: String) { startExportJob(treeId: $t, format: \"gedcom\", destination: $d) { jobId } }";

    // Standard GEDCOM 5.5.1 by default: every occupation, nothing lost.
    let standard = common::export_gedcom(&app, &db, &tree_id, "").await;
    let text = standard["gedcom"].as_str().unwrap();
    assert!(text.contains("2 VERS 5.5.1\n"), "{text}");
    assert!(
        text.contains("1 OCCU Weaver\n") && text.contains("1 OCCU Miller\n"),
        "{text}"
    );
    assert_eq!(standard["report"]["destination"], "generic-551");
    assert_eq!(standard["report"]["losses"], json!([]));
    assert_eq!(standard["report"]["limits"], json!([]));

    // Written for Geneanet: one occupation field, and the loss reported.
    let rest = common::export_gedcom(&app, &db, &tree_id, "destination=geneanet").await;
    let graphql =
        &common::gql_export_gedcom(&app, &db, &tree_id, r#", destination: "geneanet""#).await;
    assert_eq!(graphql["gedcom"], rest["gedcom"]);
    let text = rest["gedcom"].as_str().unwrap();
    assert!(text.contains("1 OCCU Weaver, Miller\n"), "{text}");
    assert_eq!(rest["report"]["destination"], "geneanet");
    assert_eq!(graphql["report"]["destination"], "geneanet");
    assert_eq!(graphql["report"]["losses"], rest["report"]["losses"]);
    assert_eq!(graphql["report"]["limits"], rest["report"]["limits"]);
    let losses = rest["report"]["losses"].as_array().unwrap();
    assert!(
        losses
            .iter()
            .any(|loss| loss["kind"] == "merged" && loss["record"] == "@I1@"),
        "{losses:?}"
    );

    // Standard GEDCOM 7.0, as a `.ged`.
    let seven = common::export_gedcom(&app, &db, &tree_id, "destination=generic-70").await;
    assert!(
        seven["gedcom"].as_str().unwrap().contains("2 VERS 7.0\n"),
        "{seven}"
    );

    // An unknown destination is refused on both surfaces.
    let (status, body) = send(
        &app,
        Method::POST,
        &format!("{export}&destination=nowhere"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"], "validation_error", "{body}");
    let response = gql(&app, query, json!({ "t": tree_id, "d": "nowhere" })).await;
    assert_eq!(gql_error_code(&response), "VALIDATION_ERROR", "{response}");

    // A GEDZIP is standard GEDCOM 7.0: it takes no destination.
    let (status, body) = send(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/export-jobs?format=gedzip&destination=geneanet"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"], "validation_error", "{body}");
    let response = gql(
        &app,
        "mutation($t: ID!) { startExportJob(treeId: $t, destination: \"geneanet\") { jobId } }",
        json!({ "t": tree_id }),
    )
    .await;
    assert_eq!(gql_error_code(&response), "VALIDATION_ERROR", "{response}");
}

#[cfg(feature = "graphql")]
/// The tree's export still to download, as both surfaces report it: `null`
/// or the same fields.
async fn downloadable_export_on_both(app: &axum::Router, tree_id: &str) -> serde_json::Value {
    let rest = common::ok(
        app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/export-jobs/downloadable"),
        None,
    )
    .await;
    let data = common::gql_ok(
        app,
        "query($t: ID!) { downloadableExport(treeId: $t) { jobId format downloadUrl expiresAt sizeBytes includeNotesAndSources includeMedia } }",
        json!({ "t": tree_id }),
    )
    .await;
    let gql = &data["downloadableExport"];
    if rest.is_null() {
        assert!(gql.is_null(), "{gql}");
        return rest;
    }
    let instant = |value: &serde_json::Value| {
        value
            .as_str()
            .expect("an expiry")
            .parse::<chrono::DateTime<chrono::Utc>>()
            .expect("RFC 3339")
    };
    assert_eq!(instant(&rest["expires_at"]), instant(&gql["expiresAt"]));
    for (rest_field, gql_field) in [
        ("job_id", "jobId"),
        ("format", "format"),
        ("download_url", "downloadUrl"),
        ("size_bytes", "sizeBytes"),
        ("include_notes_and_sources", "includeNotesAndSources"),
        ("include_media", "includeMedia"),
    ] {
        assert_eq!(rest[rest_field], gql[gql_field], "{rest_field}");
    }
    rest
}

/// A reloaded page finds the export it can download again: the tree's
/// latest, while its archive is kept, and nothing once it has expired or
/// is gone.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn the_downloadable_export_reads_alike_on_both_surfaces() {
    use oxidgene_db::entities::background_job;
    use oxidgene_db::sea_orm::{ActiveModelTrait as _, ActiveValue::Set};

    let db = common::setup_db().await;
    let app = common::app_on(db.clone());
    let worker = common::worker_on(&db);
    let tree_id = common::new_tree(&app, "Kept export").await;
    assert!(downloadable_export_on_both(&app, &tree_id).await.is_null());

    let mut job_ids = Vec::new();
    for query in ["", "?include_notes_and_sources=false&include_media=false"] {
        let started = common::ok(
            &app,
            Method::POST,
            &format!("/api/v1/trees/{tree_id}/export-jobs{query}"),
            None,
        )
        .await;
        job_ids.push(started["job_id"].as_str().unwrap().to_owned());
        assert!(worker.run_once().await.expect("runs the export job"));
    }
    let export = downloadable_export_on_both(&app, &tree_id).await;
    assert_eq!(
        export["job_id"],
        job_ids[1].as_str(),
        "the latest: {export}"
    );
    assert_eq!(export["format"], "gedzip");
    assert_eq!(export["include_notes_and_sources"], false);
    assert_eq!(export["include_media"], false);
    let status = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/export-jobs/{}", job_ids[1]),
        None,
    )
    .await;
    assert_eq!(export["download_url"], status["download_url"]);
    assert_eq!(export["expires_at"], status["expires_at"]);
    assert_eq!(export["size_bytes"], status["size_bytes"]);
    let artifact = std::fs::metadata(
        std::env::temp_dir()
            .join("oxidgene-test-media/jobs")
            .join(&job_ids[1])
            .join("artifact.gdz"),
    )
    .expect("the stored archive");
    assert_eq!(export["size_bytes"], artifact.len());

    // Past its hour, the latest is no longer offered, and the earlier one
    // is not offered in its place.
    for job_id in &job_ids {
        background_job::ActiveModel {
            id: Set(job_id.parse().unwrap()),
            finished_at: Set(Some(chrono::Utc::now() - chrono::Duration::minutes(61))),
            ..Default::default()
        }
        .update(&db)
        .await
        .expect("backdates the export");
    }
    assert!(downloadable_export_on_both(&app, &tree_id).await.is_null());

    // An archive missing from the store is not offered either.
    let started = common::ok(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/export-jobs"),
        None,
    )
    .await;
    let job_id = started["job_id"].as_str().unwrap();
    assert!(worker.run_once().await.expect("runs the export job"));
    assert!(!downloadable_export_on_both(&app, &tree_id).await.is_null());
    std::fs::remove_dir_all(
        std::env::temp_dir()
            .join("oxidgene-test-media/jobs")
            .join(job_id),
    )
    .expect("removes the archive");
    assert!(downloadable_export_on_both(&app, &tree_id).await.is_null());
}

#[cfg(feature = "graphql")]
#[tokio::test]
async fn job_status_reads_alike_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Jobs").await;
    let import = common::ok(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/import-jobs?format=gedcom"),
        Some(json!("0 HEAD\n0 TRLR\n")),
    )
    .await["job_id"]
        .as_str()
        .unwrap()
        .to_owned();

    let rest = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/import-jobs/{import}"),
        None,
    )
    .await;
    let data = common::gql_ok(
        &app,
        "query($t: ID!, $j: ID!) { importJobStatus(treeId: $t, jobId: $j) { phase done total error } }",
        json!({ "t": tree_id, "j": import }),
    )
    .await;
    let gql_status = &data["importJobStatus"];
    assert_eq!(rest["phase"], gql_status["phase"]);
    assert_eq!(rest["done"], gql_status["done"]);
    assert_eq!(rest["total"], gql_status["total"]);
    assert!(rest.get("result").is_none(), "{rest}");

    // An import job is not an export job, on either surface.
    let (status, _) = send(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/export-jobs/{import}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let response = gql(
        &app,
        "query($t: ID!, $j: ID!) { exportJobStatus(treeId: $t, jobId: $j) { phase } }",
        json!({ "t": tree_id, "j": import }),
    )
    .await;
    assert_eq!(gql_error_code(&response), "NOT_FOUND", "{response}");
}

// ── Pedigrees ───────────────────────────────────────────────────────────

#[cfg(feature = "graphql")]
#[tokio::test]
async fn pedigree_depths_are_bounded_alike_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Pedigree").await;
    let root = common::new_person(&app, &tree_id).await;

    // Within the limit, both answer.
    common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/pedigree/{root}?ancestor_depth=10&descendant_depth=0"),
        None,
    )
    .await;
    common::gql_ok(
        &app,
        "query($t: ID!, $r: ID!) { pedigree(treeId: $t, rootPersonId: $r, ancestorDepth: 10, descendantDepth: 0) { ancestorDepthLoaded } }",
        json!({ "t": tree_id, "r": root }),
    )
    .await;

    // Past it, or negative, both refuse.
    let (status, _) = send(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/pedigree/{root}?ancestor_depth=11&descendant_depth=0"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &app,
        Method::POST,
        &format!("/api/v1/trees/{tree_id}/pedigrees"),
        Some(json!({ "root_person_ids": [root], "ancestor_depth": 2, "descendant_depth": 11 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &app,
        Method::GET,
        &format!(
            "/api/v1/trees/{tree_id}/pedigree/{root}/expand?direction=ancestors&from_depth=2&to_depth=11"
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let vars = json!({ "t": tree_id, "r": root });
    for operation in [
        "query($t: ID!, $r: ID!) { pedigree(treeId: $t, rootPersonId: $r, ancestorDepth: -1, descendantDepth: 0) { ancestorDepthLoaded } }",
        "query($t: ID!, $r: ID!) { pedigree(treeId: $t, rootPersonId: $r, ancestorDepth: 11, descendantDepth: 0) { ancestorDepthLoaded } }",
        "query($t: ID!, $r: ID!) { pedigrees(treeId: $t, rootPersonIds: [$r], ancestorDepth: 2, descendantDepth: -3) { rootPersonId } }",
        "query($t: ID!, $r: ID!) { expandPedigree(treeId: $t, rootPersonId: $r, direction: ANCESTORS, fromDepth: 2, toDepth: 11) { ancestorDepthLoaded } }",
        "query($t: ID!, $r: ID!) { expandPedigree(treeId: $t, rootPersonId: $r, direction: ANCESTORS, fromDepth: -2, toDepth: 3) { ancestorDepthLoaded } }",
    ] {
        let response = gql(&app, operation, vars.clone()).await;
        assert_eq!(
            gql_error_code(&response),
            "VALIDATION_ERROR",
            "{operation}: {response}"
        );
    }
}

/// A child of the window's families who has no node — here the root's
/// sister — carries only what a chart draws of them, the same on both
/// surfaces: no display name and no event ids, and their birth reduced to
/// its kind, its date and the line under it.
#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_member_outside_the_window_carries_what_the_chart_draws_on_both_surfaces() {
    let db = common::setup_db().await;
    let app = common::app_on(db.clone());
    let tree_id = common::new_tree(&app, "Members").await;
    let gedcom = "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n1 CHAR UTF-8\n\
        0 @I1@ INDI\n1 NAME Root /Ashdown/\n1 SEX M\n1 FAMC @F1@\n\
        0 @I2@ INDI\n1 NAME Sister /Ashdown/\n1 SEX F\n1 BAPM\n2 DATE ABT 1702\n2 PLAC Fictland\n1 FAMC @F1@\n\
        0 @I3@ INDI\n1 NAME Parent /Ashdown/\n1 SEX M\n1 FAMS @F1@\n\
        0 @F1@ FAM\n1 HUSB @I3@\n1 CHIL @I1@\n1 CHIL @I2@\n0 TRLR\n";
    common::import_gedcom(&app, &db, &tree_id, gedcom).await;
    let person = |given: &str, profiles: &[serde_json::Value]| {
        profiles
            .iter()
            .find(|p| p["primary_name"]["given_names"] == given)
            .map(|p| p["person_id"].as_str().unwrap().to_owned())
            .unwrap()
    };
    let profiles = common::all_profiles(&app, &tree_id).await;
    let (root, sister) = (person("Root", &profiles), person("Sister", &profiles));

    let rest = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/pedigree/{root}?ancestor_depth=1&descendant_depth=0"),
        None,
    )
    .await;
    let members: Vec<&serde_json::Value> = rest["families"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|family| family["members"].as_array().into_iter().flatten())
        .collect();
    assert_eq!(members.len(), 1, "{rest}");
    let member = members[0];
    assert_eq!(
        *member,
        json!({
            "person_id": sister,
            "sex": "female",
            "given_names": "Sister",
            "surname": "Ashdown",
            "birth": {
                "event_type": "baptism",
                "date_value": member["birth"]["date_value"],
                "date_sort": member["birth"]["date_sort"],
                "date_qualifier": "about",
                "place": "Fictland",
            },
        })
    );
    assert!(member["birth"]["date_sort"].is_string(), "{member}");

    let gql = common::gql_ok(
        &app,
        "query($t: ID!, $r: ID!) { pedigree(treeId: $t, rootPersonId: $r, ancestorDepth: 1, descendantDepth: 0) {
            families { members { personId sex givenNames surname
                birth { eventType dateValue dateSort dateQualifier calendar place tags { id } }
                death { eventType } } }
        } }",
        json!({ "t": tree_id, "r": root }),
    )
    .await;
    let members: Vec<&serde_json::Value> = gql["pedigree"]["families"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|family| family["members"].as_array().unwrap())
        .collect();
    assert_eq!(
        members,
        [&json!({
            "personId": sister,
            "sex": "FEMALE",
            "givenNames": "Sister",
            "surname": "Ashdown",
            "birth": {
                "eventType": "BAPTISM",
                "dateValue": member["birth"]["date_value"],
                "dateSort": member["birth"]["date_sort"],
                "dateQualifier": "ABOUT",
                "calendar": "GREGORIAN",
                "place": "Fictland",
                "tags": [],
            },
            "death": null,
        })]
    );
}

// ── GraphQL nested lists ────────────────────────────────────────────────

#[cfg(feature = "graphql")]
#[tokio::test]
async fn graphql_nested_lists_are_complete_past_a_hundred() {
    use oxidgene_core::{Calendar, Confidence, DateQualifier, EventType, SpouseRole};
    use oxidgene_db::repo::{
        CitationRepo, EventRepo, FamilyRepo, FamilySpouseRepo, MediaLinkRepo, MediaRepo, SourceRepo,
    };
    use uuid::Uuid;

    const MANY: usize = 101;
    let db = common::setup_db().await;
    let app = common::app_on(db.clone());
    let tree_id = common::new_tree(&app, "Large").await;
    let person_id = common::new_person(&app, &tree_id).await;
    let (tree, person): (Uuid, Uuid) = (tree_id.parse().unwrap(), person_id.parse().unwrap());
    let event = |event_type| {
        let db = db.clone();
        async move {
            EventRepo::create(
                &db,
                Uuid::now_v7(),
                tree,
                event_type,
                None,
                None,
                None,
                Some(person),
                None,
                None,
                DateQualifier::default(),
                None,
                Calendar::default(),
                Default::default(),
            )
            .await
            .unwrap()
        }
    };
    let birth = event(EventType::Birth).await;
    let mut family_ids = Vec::new();
    for i in 0..MANY {
        let family = FamilyRepo::create(&db, Uuid::now_v7(), tree).await.unwrap();
        FamilySpouseRepo::create(
            &db,
            Uuid::now_v7(),
            family.id,
            person,
            SpouseRole::Husband,
            0,
        )
        .await
        .unwrap();
        family_ids.push(family.id);
        let source = SourceRepo::create(
            &db,
            Uuid::now_v7(),
            tree,
            format!("Register {i}"),
            None,
            None,
            None,
            None,
        )
        .await
        .unwrap();
        for (person_id, event_id) in [(Some(person), None), (None, Some(birth.id))] {
            CitationRepo::create(
                &db,
                Uuid::now_v7(),
                source.id,
                person_id,
                event_id,
                None,
                None,
                Some(Confidence::Medium),
                None,
            )
            .await
            .unwrap();
        }
        let document = MediaRepo::create_document(
            &db,
            Uuid::now_v7(),
            tree,
            Some(format!("Scan {i}")),
            chrono::Utc::now(),
        )
        .await
        .unwrap();
        for (person_id, event_id) in [(Some(person), None), (None, Some(birth.id))] {
            MediaLinkRepo::create(
                &db,
                Uuid::now_v7(),
                document.id,
                person_id,
                event_id,
                None,
                None,
                i as i32,
            )
            .await
            .unwrap();
        }
        event(EventType::Residence).await;
    }

    let data = common::gql_ok(
        &app,
        r#"query($t: ID!, $p: ID!, $b: ID!) {
            person(treeId: $t, id: $p) {
                families { id spouses { person { id } } }
                citations { id }
                media { id }
                events { id }
            }
            event(treeId: $t, id: $b) { citations { id } media { id } }
            tree(id: $t) { personCount familyCount }
        }"#,
        json!({ "t": tree_id, "p": person_id, "b": birth.id }),
    )
    .await;
    let person = &data["person"];
    let len = |value: &serde_json::Value| value.as_array().unwrap().len();
    assert_eq!(len(&person["families"]), MANY);
    assert!(
        person["families"]
            .as_array()
            .unwrap()
            .iter()
            .all(|family| family["spouses"][0]["person"]["id"] == person_id)
    );
    assert_eq!(len(&person["citations"]), MANY);
    assert_eq!(len(&person["media"]), MANY);
    assert_eq!(len(&person["events"]), MANY + 1);
    assert_eq!(len(&data["event"]["citations"]), MANY);
    assert_eq!(len(&data["event"]["media"]), MANY);
    assert_eq!(data["tree"]["personCount"], 1);
    assert_eq!(data["tree"]["familyCount"], MANY);
}

// ── Audit log ───────────────────────────────────────────────────────────

#[cfg(feature = "graphql")]
#[tokio::test]
async fn a_single_audit_entry_is_readable_on_both_surfaces() {
    let app = setup_app().await;
    let tree_id = common::new_tree(&app, "Audited").await;
    let other_tree = common::new_tree(&app, "Elsewhere").await;
    common::new_person(&app, &tree_id).await;
    let page = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/audit"),
        None,
    )
    .await;
    let newest = page["edges"][0]["node"].clone();
    let entry_id = newest["id"].as_str().unwrap().to_owned();

    let entry = common::ok(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{tree_id}/audit/{entry_id}"),
        None,
    )
    .await;
    assert_eq!(entry, newest);
    let data = common::gql_ok(
        &app,
        "query($t: ID!, $e: ID!) { auditEntry(treeId: $t, id: $e) { id } }",
        json!({ "t": tree_id, "e": entry_id }),
    )
    .await;
    assert_eq!(data["auditEntry"]["id"], entry_id);

    // Another tree's log does not hold it.
    let (status, body) = send(
        &app,
        Method::GET,
        &format!("/api/v1/trees/{other_tree}/audit/{entry_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let response = gql(
        &app,
        "query($t: ID!, $e: ID!) { auditEntry(treeId: $t, id: $e) { id } }",
        json!({ "t": other_tree, "e": entry_id }),
    )
    .await;
    assert_eq!(gql_error_code(&response), "NOT_FOUND", "{response}");
}
