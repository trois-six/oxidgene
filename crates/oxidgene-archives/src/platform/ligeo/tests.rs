//! The adapter over anonymized answers shaped like those of the Ain,
//! Ardèche and Haute-Garonne portals (`fixtures/ligeo/`, written by its
//! `generate.py`), with the catalogue's own settings for the three archives.

use std::pin::pin;
use std::sync::Mutex;
use std::task::{Context, Poll, Waker};

use super::*;
use crate::platform::Access;
use crate::transport::{FetchError, PortalRequest};
use crate::{ArchiveRegistry, platform};

const AIN_SEVERAL: &str = include_str!("../../../fixtures/ligeo/ain-several.html");
const AIN_ONE: &str = include_str!("../../../fixtures/ligeo/ain-one.html");
const AIN_NONE: &str = include_str!("../../../fixtures/ligeo/ain-none.html");
const AIN_PAGINATED: &str = include_str!("../../../fixtures/ligeo/ain-paginated.html");
const AIN_TABLES: &str = include_str!("../../../fixtures/ligeo/ain-tables.html");
const ARDECHE_CIVIL: &str = include_str!("../../../fixtures/ligeo/ardeche-civil.html");
const ARDECHE_PARISH: &str = include_str!("../../../fixtures/ligeo/ardeche-parish.html");
const HG_SEVERAL: &str = include_str!("../../../fixtures/ligeo/hg-several.html");
const SECTIONS: &str = include_str!("../../../fixtures/ligeo/sections.html");
const SECTION_ONE: &str = include_str!("../../../fixtures/ligeo/section-one.html");
const RENAMED: &str = include_str!("../../../fixtures/ligeo/renamed.html");
const MANIFEST: &str = include_str!("../../../fixtures/ligeo/manifest.json");
const INFO_WIDE: &str = include_str!("../../../fixtures/ligeo/info-wide.json");
const INFO_TALL: &str = include_str!("../../../fixtures/ligeo/info-tall.json");
const INFO_SMALL: &str = include_str!("../../../fixtures/ligeo/info-small.json");

const AIN: &str = "https://www.archives.ain.fr";
const ARDECHE: &str = "https://archives.ardeche.fr";

/// Drives a future whose every step completes at once.
fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let mut context = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
    }
}

/// Answers a search, a manifest and an image service's `info.json` with
/// their fixtures, and records the requests.
struct Fixtures {
    search: &'static str,
    /// The answer to a search by call number, where it differs.
    by_call_number: Option<&'static str>,
    /// Searches answered otherwise, by a text their address holds.
    answers: Vec<(&'static str, &'static str)>,
    manifest: &'static str,
    info: &'static str,
    requests: Mutex<Vec<String>>,
}

impl Fixtures {
    fn new(search: &'static str) -> Self {
        Self {
            search,
            by_call_number: None,
            answers: Vec::new(),
            manifest: MANIFEST,
            info: INFO_TALL,
            requests: Mutex::new(Vec::new()),
        }
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

impl PortalFetch for Fixtures {
    fn request<'a>(
        &'a self,
        request: &'a PortalRequest,
    ) -> BoxFuture<'a, Result<String, FetchError>> {
        Box::pin(async move {
            self.requests.lock().unwrap().push(request.url.clone());
            let url = request.url.as_str();
            let answer = self
                .by_call_number
                .filter(|_| url.contains("RECH_cote="))
                .or_else(|| {
                    self.answers
                        .iter()
                        .find(|(part, _)| url.contains(part))
                        .map(|(_, answer)| *answer)
                });
            let body = if let Some(answer) = answer {
                answer
            } else if url.contains("/resultats/") || url.contains("/fonds/") {
                self.search
            } else if url.starts_with("/ark:/") && url.ends_with("/manifest") {
                self.manifest
            } else if url.starts_with("/iiif/") && url.ends_with("/info.json") {
                self.info
            } else {
                return Err(FetchError::Status(404));
            };
            Ok(body.to_owned())
        })
    }
}

/// Resolves `title` in the first collection the registry would try.
fn resolve(
    registry: &ArchiveRegistry,
    title: &str,
    fetch: &Fixtures,
) -> Result<ArchiveTarget, ResolveError> {
    let citation = registry.parse(title).expect("a normalized citation");
    let (archive, collections) = registry.candidates(&citation).expect("a catalogued act");
    block_on(Ligeo.resolve(archive, collections[0], &citation, fetch))
}

fn embedded(title: &str, search: &'static str) -> (Result<ArchiveTarget, ResolveError>, Fixtures) {
    let fetch = Fixtures::new(search);
    let target = resolve(ArchiveRegistry::embedded(), title, &fetch);
    (target, fetch)
}

/// Resolves `title` as [`resolve`] does, its archive taken as `display:
/// "iiif"`: the IIIF reads of the adapter, over the Ain and Ardèche
/// fixtures, whose archives are `portal` since their searches answer a
/// browser only (Archive Portals §3.1).
fn resolve_iiif(title: &str, fetch: &Fixtures) -> Result<ArchiveTarget, ResolveError> {
    let registry = ArchiveRegistry::embedded();
    let citation = registry.parse(title).expect("a normalized citation");
    let (archive, collections) = registry.candidates(&citation).expect("a catalogued act");
    let archive = Archive {
        display: Display::Iiif,
        ..archive.clone()
    };
    block_on(Ligeo.resolve(&archive, collections[0], &citation, fetch))
}

fn embedded_iiif(
    title: &str,
    search: &'static str,
) -> (Result<ArchiveTarget, ResolveError>, Fixtures) {
    let fetch = Fixtures::new(search);
    let target = resolve_iiif(title, &fetch);
    (target, fetch)
}

/// The register of a `View` target, as its address ends the viewer path.
fn viewed(target: &ArchiveTarget) -> &str {
    let url = target.url();
    let start = url.find("/ark:/99999/").expect("a register ARK") + "/ark:/99999/".len();
    &url[start..start + url[start..].find('/').expect("a viewer path")]
}

fn matches(target: &Result<ArchiveTarget, ResolveError>) -> Option<usize> {
    match target {
        Ok(ArchiveTarget::Results { matches, .. }) => *matches,
        other => panic!("expected results, got {other:?}"),
    }
}

#[test]
fn one_register_opens_on_the_cited_view_with_its_images() {
    let (target, fetch) = embedded_iiif(
        "AD01 - Exampleville - (aucun) - N - 1880 - 9 E 99 - vue 5/6",
        AIN_ONE,
    );
    let base = format!("{AIN}/ark:/99999/vtaexample0011");
    let image_base = format!("{AIN}/iiif/EC/EX_0011/EX_0011_005.jpg");
    assert_eq!(
        target,
        Ok(ArchiveTarget::View {
            licence: None,
            url: format!("{base}/daogrp/0/5"),
            views: vec![ArchiveView {
                original: Some(OriginalImage::Iiif {
                    service: image_base.clone(),
                    url: format!("{image_base}/full/full/0/default.jpg"),
                }),
                view: 5,
                url: format!("{base}/daogrp/0/5"),
                ark: Some(format!("{base}/img:EX_0011_005")),
                // Sized by its service, not by the manifest's canvas.
                image: Some(ArchiveImage {
                    picture: format!("{image_base}/full/,2048/0/default.jpg"),
                    thumbnail: format!("{image_base}/full/150,/0/default.jpg"),
                    width: 1780,
                    height: 2704,
                }),
            }],
            // The manifest's count, not the row's.
            view_count: Some(6),
            // The portal shows an internal reference, not a call number: the
            // cited one stands.
            call_number: Some("9 E 99".to_owned()),
            attribution: Some("Archives départementales de l'Ain, 9 E 99, vue 5".to_owned()),
            renumbering: None,
        })
    );

    // The search, the register's manifest, the view's image service:
    // nothing more.
    assert_eq!(
        fetch.requests(),
        [
            "/archive/resultats/etatcivil/n:88?RECH_commune=Exampleville&RECH_acte%5B%5D=N\
             &RECH_unitdate_debut=1880&RECH_unitdate_fin=1880&type=etatcivil",
            "/ark:/99999/vtaexample0011/manifest",
            "/iiif/EC/EX_0011/EX_0011_005.jpg/info.json",
        ]
    );
    // The portal learns the locality, act and year, never the rest.
    for private in ["9%20E", "vue", "120"] {
        assert!(!fetch.requests()[0].contains(private), "{private}");
    }
    // The manifest's own host names the portal's internal side.
    let serialized = serde_json::to_string(target.as_ref().unwrap()).unwrap();
    assert!(!serialized.contains("invalid"), "{serialized}");
}

#[test]
fn images_are_sized_by_their_service_on_the_level_1_service() {
    // Wider than tall, taller than wide, and below the bound, whatever the
    // canvases declare.
    for (info, picture, size) in [
        (INFO_WIDE, "full/2048,", (2704, 1780)),
        (INFO_TALL, "full/,2048", (1780, 2704)),
        (INFO_SMALL, "full/full", (1000, 800)),
    ] {
        let mut fetch = Fixtures::new(AIN_ONE);
        fetch.info = info;
        let target = resolve_iiif(
            "AD01 - Exampleville - (aucun) - N - 1880 - vue 1/120",
            &fetch,
        );
        let Ok(ArchiveTarget::View { views, .. }) = target else {
            panic!("expected a view, got {target:?}");
        };
        let image = views[0].image.as_ref().unwrap();
        assert!(
            image
                .picture
                .ends_with(&format!("/EX_0011_001.jpg/{picture}/0/default.jpg")),
            "{}",
            image.picture
        );
        assert_eq!((image.width, image.height), size);
    }

    let (target, fetch) = embedded_iiif(
        "AD01 - Exampleville - (aucun) - N - 1880 - vue 1-6/120",
        AIN_ONE,
    );
    let Ok(ArchiveTarget::View {
        views, attribution, ..
    }) = target
    else {
        panic!("expected a view, got {target:?}");
    };
    assert_eq!(views.len(), 6);
    // One service per view.
    assert_eq!(fetch.requests().len(), 2 + 6);
    assert_eq!(
        attribution.as_deref(),
        Some("Archives départementales de l'Ain, , vue 1-6")
    );
    // A service whose `info.json` lacks a size is a changed answer.
    let mut fetch = Fixtures::new(AIN_ONE);
    fetch.info = "<html>maintenance</html>";
    let target = resolve_iiif(
        "AD01 - Exampleville - (aucun) - N - 1880 - vue 1/120",
        &fetch,
    );
    assert!(matches!(target, Err(ResolveError::UnexpectedResponse(_))));
}

#[test]
fn several_registers_give_the_filtered_results_unless_the_citation_tells_them_apart() {
    // The substring match also returned `Exampleville-lès-Bois`: not a
    // candidate.
    let (target, fetch) = embedded("AD01 - Exampleville - (aucun) - B - 1700", AIN_SEVERAL);
    assert_eq!(matches(&target), Some(3));
    assert_eq!(fetch.requests().len(), 1);
    let Ok(ArchiveTarget::Results {
        url, candidates, ..
    }) = &target
    else {
        unreachable!("results");
    };
    // The rows are described for the reader, each with its verdict on the
    // citation's parts.
    assert!(!candidates.is_empty());
    assert!(
        candidates
            .iter()
            .all(|candidate| candidate.agreement.iter().any(|part| part.part == "year"))
    );
    assert_eq!(
        url,
        &format!(
            "{AIN}/archive/resultats/etatcivil/n:88?RECH_commune=Exampleville&RECH_acte%5B%5D=B\
             &RECH_unitdate_debut=1700&RECH_unitdate_fin=1700&type=etatcivil"
        )
    );

    // The image count tells the registers apart, and the rows' acts: `T, B`
    // is a register of baptisms, `T, S` of burials.
    let (target, _) = embedded(
        "AD01 - Exampleville - (aucun) - B - 1700 - vue 3/77",
        AIN_SEVERAL,
    );
    assert_eq!(viewed(&target.unwrap()), "vtaexample0001");
    let (target, _) = embedded("AD01 - Exampleville - (aucun) - S - 1700", AIN_SEVERAL);
    assert_eq!(matches(&target), Some(3));
    let (target, _) = embedded(
        "AD01 - Exampleville - (aucun) - S - 1700 - vue 3/294",
        AIN_SEVERAL,
    );
    assert_eq!(viewed(&target.unwrap()), "vtaexample0004");

    // A combined act repeats the checkbox once per kind and keeps the
    // registers holding all of them.
    let (target, fetch) = embedded("AD01 - Exampleville - (aucun) - BMS - 1700", AIN_SEVERAL);
    assert_eq!(matches(&target), Some(2));
    assert!(fetch.requests()[0].contains("RECH_acte%5B%5D=B&RECH_acte%5B%5D=M&RECH_acte%5B%5D=S&"));
}

#[test]
fn decennial_tables_are_searched_and_read_as_tables() {
    let (target, fetch) = embedded("AD01 - Exampleville - (aucun) - TD - 1880", AIN_TABLES);
    assert_eq!(viewed(&target.unwrap()), "vtaexample0021");
    assert!(fetch.requests()[0].contains("RECH_acte%5B%5D=tables&"));
}

#[test]
fn no_register_gives_empty_results() {
    let (target, fetch) = embedded("AD01 - Exampleville - (aucun) - B - 1500", AIN_NONE);
    assert_eq!(matches(&target), Some(0));
    assert_eq!(fetch.requests().len(), 1);
}

const MAINTENANCE: &str = include_str!("../../../fixtures/ligeo/maintenance.html");

#[test]
fn a_portal_down_for_maintenance_is_unreachable_not_changed() {
    use crate::live::{Outcome, Probe, Step};
    // The Gironde's host answered every address, the search form and the
    // results alike, with its maintenance page and a success status: an
    // outage, which the live check reports as `unreachable`, not `drift`.
    let (target, _) = embedded("AD33 - Exampleville - D - 1893", MAINTENANCE);
    assert!(
        matches!(target, Err(ResolveError::Unreachable)),
        "{target:?}"
    );

    let registry = ArchiveRegistry::embedded();
    let fetch = Fixtures {
        answers: vec![("/recherche/", MAINTENANCE)],
        ..Fixtures::new(MAINTENANCE)
    };
    for collection in &registry.archive("AD33").unwrap().collections {
        let failure = block_on(Ligeo.search_page(collection, &fetch)).unwrap_err();
        assert_eq!(
            (failure.step, failure.outcome, failure.received.as_str()),
            (
                Step::SearchPage,
                Outcome::Unreachable,
                "a maintenance page in place of the portal"
            ),
            "{}",
            collection.id
        );
    }
}

#[test]
fn a_paginated_answer_is_not_guessed_from_its_first_page() {
    // The first page alone would select a register; the count says more.
    let (target, _) = embedded(
        "AD01 - Exampleville - (aucun) - B - 1700 - vue 3/77",
        AIN_PAGINATED,
    );
    assert_eq!(matches(&target), Some(59));
}

/// A city's registers of one year, its parishes' together, fill more than
/// a page: a form that takes a parish is searched once more with the cited
/// one, whose registers are kept unless there are none.
#[test]
fn a_paginated_answer_is_searched_again_with_the_cited_parish() {
    let registry = ArchiveRegistry::embedded();
    let archive = registry.archive("AD01").unwrap();
    let with_parish = collection_with(|portal| portal["fields"]["parish"] = "RECH_paroisse".into());
    let resolve_in = |collection: &Collection, title: &str, fetch: &Fixtures| {
        let citation = registry.parse(title).expect("a normalized citation");
        block_on(Ligeo.resolve(archive, collection, &citation, fetch))
    };
    let parish = "AD01 - Exampleville - Saint-Exemple - B - 1700 - vue 3/77";

    let mut fetch = Fixtures::new(AIN_PAGINATED);
    fetch.answers = vec![("RECH_paroisse=", AIN_SEVERAL)];
    let target = resolve_in(&with_parish, parish, &fetch).unwrap();
    assert_eq!(viewed(&target), "vtaexample0001");
    let requests = fetch.requests();
    assert_eq!(requests.len(), 2, "{requests:?}");
    assert!(!requests[0].contains("RECH_paroisse"));
    assert!(
        requests[1].contains("&RECH_paroisse=Saint-Exemple&"),
        "{}",
        requests[1]
    );

    // The parish written otherwise by the portal finds nothing: the first
    // answer stands.
    let mut fetch = Fixtures::new(AIN_PAGINATED);
    fetch.answers = vec![("RECH_paroisse=", AIN_NONE)];
    assert_eq!(matches(&resolve_in(&with_parish, parish, &fetch)), Some(59));
    assert_eq!(fetch.requests().len(), 2);

    // No parish cited, no parish input, or one page: one search.
    for (collection, title, search) in [
        (
            &with_parish,
            "AD01 - Exampleville - (aucun) - B - 1700 - vue 3/77",
            AIN_PAGINATED,
        ),
        (&collection_with(|_| {}), parish, AIN_PAGINATED),
        (&with_parish, parish, AIN_SEVERAL),
    ] {
        let fetch = Fixtures::new(search);
        let target = resolve_in(collection, title, &fetch);
        assert!(target.is_ok(), "{title}: {target:?}");
        assert_eq!(fetch.requests().len(), 1, "{title}");
    }
}

#[test]
fn a_changed_answer_is_reported_as_such() {
    let title = "AD01 - Exampleville - (aucun) - N - 1880";
    let renamed: &'static str = AIN_ONE.replace("Type d’acte", "Genre").leak();
    for search in ["<html>maintenance</html>", "", renamed] {
        let (target, _) = embedded(title, search);
        assert!(
            matches!(target, Err(ResolveError::UnexpectedResponse(_))),
            "{search}: {target:?}"
        );
    }

    let mut fetch = Fixtures::new(AIN_ONE);
    for manifest in [
        "{}",
        r#"{"sequences": [{"canvases": []}]}"#,
        r#"{"sequences": [{"canvases": [{"width": 0, "height": 10}]}]}"#,
    ] {
        fetch.manifest = manifest;
        let target = resolve_iiif(title, &fetch);
        assert!(
            matches!(target, Err(ResolveError::UnexpectedResponse(_))),
            "{manifest}: {target:?}"
        );
    }
    // An image service outside the portal's image path is not followed.
    fetch.manifest = Box::leak(
        MANIFEST
            .replace("/iiif/EC/", "/elsewhere/EC/")
            .into_boxed_str(),
    );
    let target = resolve_iiif("AD01 - Exampleville - (aucun) - N - 1880 - vue 1/6", &fetch);
    assert!(matches!(target, Err(ResolveError::UnexpectedResponse(_))));
}

#[test]
fn an_anti_bot_challenge_is_not_drift() {
    let anubis = r#"<!doctype html><html><head><title>Making sure you're not a bot!</title>
        <script id="anubis_version" type="application/json">"1.0"</script></head></html>"#;
    let f5 = r#"<html><head><script>window["bobcmn"]="1011...";</script>
        <script src="/TSPD/0842?type=25"></script></head></html>"#;
    let denied = "<html><body><h1>Request Rejected</h1></body></html>";
    for answer in [anubis, f5, denied] {
        let (target, _) = embedded("AD01 - Exampleville - (aucun) - N - 1880", answer);
        assert_eq!(target, Err(ResolveError::Challenged), "{answer}");
    }
    assert_eq!(ResolveError::Challenged.code(), "challenged");
}

#[test]
fn civil_status_filters_by_document_type_and_act_and_reads_a_shared_call_number() {
    let (target, fetch) = embedded("AD07 - Exampleville - (aucun) - M - 1880", ARDECHE_CIVIL);
    // The locality cell carries the thesaurus qualifier, which is dropped.
    let target = target.unwrap();
    assert_eq!(
        target,
        ArchiveTarget::View {
            licence: None,
            url: format!("{ARDECHE}/ark:/99999/vtaexample0033/daogrp/0/1"),
            views: Vec::new(),
            // The row's count, with no manifest read for a `portal` archive.
            view_count: Some(46),
            call_number: Some("NC 99001".to_owned()),
            attribution: Some("Archives départementales de l'Ardèche, NC 99001, vue ".to_owned()),
            renumbering: None,
        }
    );
    assert_eq!(
        fetch.requests()[0],
        "/archive/resultats/etatcivil/n:96?RECH_comm=Exampleville&RECH_acte2=%2Aariage%2A\
         &RECH_doc=EC&RECH_unitdate_debut=1880&RECH_unitdate_fin=1880&type=etatcivil"
    );

    // Two births of 1880: the shared call number only breaks the tie.
    let (target, _) = embedded("AD07 - Exampleville - (aucun) - N - 1880", ARDECHE_CIVIL);
    assert_eq!(matches(&target), Some(2));
    for (cited, register) in [
        ("NC 99002", "vtaexample0032"),
        ("NC99001", "vtaexample0031"),
    ] {
        let (target, _) = embedded(
            &format!("AD07 - Exampleville - (aucun) - N - 1880 - {cited}"),
            ARDECHE_CIVIL,
        );
        assert_eq!(viewed(&target.unwrap()), register, "{cited}");
    }
    // A call number no row carries does not discard them either.
    let (target, _) = embedded(
        "AD07 - Exampleville - (aucun) - N - 1880 - NC 99999",
        ARDECHE_CIVIL,
    );
    assert_eq!(matches(&target), Some(2));
    // A call number does not decide alone: the act does.
    let (target, _) = embedded(
        "AD07 - Exampleville - (aucun) - D - 1880 - NC 99001",
        ARDECHE_CIVIL,
    );
    assert_eq!(viewed(&target.unwrap()), "vtaexample0034");
}

#[test]
fn a_register_filed_under_no_act_is_searched_without_the_act_filter() {
    // The Ardèche civil status with its act as an input of its own and the
    // document type a parameter, as the Val-d'Oise files them.
    let registry = ArchiveRegistry::embedded();
    let archive = registry.archive("AD07").unwrap();
    let mut collection = archive
        .collections
        .iter()
        .find(|collection| collection.id == "civil-status")
        .unwrap()
        .clone();
    collection.portal["fields"]["act"] = "RECH_acte2".into();
    collection.portal["params"] = serde_json::json!({"RECH_doc": "EC"});
    for (act, value) in [
        ("N", "*aissanc*"),
        ("M", "*ariage*"),
        ("P", "*ublication*"),
        ("D", "*écès"),
    ] {
        collection.portal["acts"][act] = value.into();
    }
    let resolve_in = |title: &str, fetch: &Fixtures| {
        let citation = registry.parse(title).expect("a normalized citation");
        block_on(Ligeo.resolve(archive, &collection, &citation, fetch))
    };
    // The search for births shows other call numbers than the cited one;
    // without the act filter, the portal lists the cited register too.
    let filtered: &'static str = Box::leak(
        ARDECHE_CIVIL
            .replace("NC 99002", "NC 99009")
            .into_boxed_str(),
    );
    let title = "AD07 - Exampleville - (aucun) - N - 1880 - NC 99002";
    let mut fetch = Fixtures::new(ARDECHE_CIVIL);
    fetch.answers = vec![("RECH_acte2=", filtered)];
    let target = resolve_in(title, &fetch).unwrap();
    assert_eq!(viewed(&target), "vtaexample0032");
    let requests = fetch.requests();
    assert_eq!(requests.len(), 2, "{requests:?}");
    assert!(requests[0].contains("RECH_acte2="));
    assert!(!requests[1].contains("RECH_acte2="), "{}", requests[1]);
    assert!(requests[1].contains("RECH_doc=EC"), "{}", requests[1]);

    // The cited call number found at once: one search; found nowhere: the
    // first answer stands.
    let fetch = Fixtures::new(ARDECHE_CIVIL);
    assert!(resolve_in(title, &fetch).is_ok());
    assert_eq!(fetch.requests().len(), 1);
    let fetch = Fixtures::new(ARDECHE_CIVIL);
    let target = resolve_in(
        "AD07 - Exampleville - (aucun) - N - 1880 - NC 99999",
        &fetch,
    );
    assert_eq!(matches(&target), Some(2));
    assert_eq!(fetch.requests().len(), 2);
}

#[test]
fn decennial_tables_of_the_civil_status_are_a_document_type() {
    let (target, fetch) = embedded("AD07 - Exampleville - (aucun) - TD - 1880", ARDECHE_CIVIL);
    // One table per act kind, which the cited act does not tell apart.
    assert_eq!(matches(&target), Some(3));
    let search = &fetch.requests()[0];
    assert!(search.contains("RECH_doc=TD&"), "{search}");
    assert!(!search.contains("RECH_acte2"), "{search}");
}

#[test]
fn parish_registers_open_in_the_group_the_row_link_names() {
    let (target, fetch) = embedded(
        "AD07 - Exampleville - (aucun) - B - 1700 - vue 3/392",
        ARDECHE_PARISH,
    );
    let register = format!("{ARDECHE}/ark:/99999/vtaexample0041");
    let Ok(ArchiveTarget::View { url, views, .. }) = &target else {
        panic!("expected a view, got {target:?}");
    };
    assert_eq!(url, &format!("{register}/daoloc/0/3"));
    assert_eq!(views[0].url, format!("{register}/daoloc/0/3"));
    assert_eq!(
        fetch.requests()[0],
        "/archive/resultats/paroissiaux/n:164?RECH_commune=Exampleville\
         &RECH_unitdate_debut=1700&RECH_unitdate_fin=1700&type=paroissiaux"
    );
    // The register is named `BMS` by the link's title, not by a column.
    let (target, _) = embedded("AD07 - Exampleville - (aucun) - S - 1790", ARDECHE_PARISH);
    assert_eq!(viewed(&target.unwrap()), "vtaexample0041");
}

#[test]
fn a_view_beyond_the_register_opens_its_first_image() {
    let (target, _) = embedded_iiif(
        "AD07 - Exampleville - (aucun) - B - 1700 - vue 7/392",
        ARDECHE_PARISH,
    );
    assert_eq!(
        target,
        Ok(ArchiveTarget::View {
            licence: None,
            url: format!("{ARDECHE}/ark:/99999/vtaexample0041/daoloc/0/1"),
            views: Vec::new(),
            view_count: Some(6),
            call_number: None,
            attribution: Some("Archives départementales de l'Ardèche, , vue ".to_owned()),
            renumbering: None,
        })
    );
}

#[test]
fn a_title_only_table_gives_everything_from_the_title() {
    let (target, fetch) = embedded("AD31 - Exampleville - Saint-Exemple - B - 1760", HG_SEVERAL);
    // The collection's registers (greffe) and the communal register of the
    // same parish both cover 1760.
    assert_eq!(matches(&target), Some(2));
    assert_eq!(
        fetch.requests()[0],
        "/archive/resultats/etatcivil/n:97?RECH_commune=Exampleville\
         &RECH_unitdate_debut=1760&RECH_unitdate_fin=1760&type=etatcivil"
    );

    let (target, _) = embedded(
        "AD31 - Exampleville - Saint-Exemple - B - 1760 - 1GG8",
        HG_SEVERAL,
    );
    assert_eq!(viewed(&target.unwrap()), "vtaexample0053");
    let (target, _) = embedded("AD31 - Exampleville - Saint-Autre - B - 1760", HG_SEVERAL);
    assert_eq!(viewed(&target.unwrap()), "vtaexample0052");
    // The table of 1850 is the decennial one, not the annual one.
    let (target, _) = embedded("AD31 - Exampleville - (aucun) - TD - 1850", HG_SEVERAL);
    assert_eq!(viewed(&target.unwrap()), "vtaexample0055");
}

#[test]
fn reads_each_field_of_a_title_row() {
    let columns = Columns {
        title: Some(Names::One("Intitulé".to_owned())),
        period: Some(Names::One("Date".to_owned())),
        ..Columns::default()
    };
    let found = page::results(HG_SEVERAL, &columns).unwrap();
    assert_eq!(found.total, Some(6));
    let fields: Vec<_> = found
        .rows
        .iter()
        .map(|row| {
            (
                row.locality.as_deref().unwrap(),
                row.parish.as_deref(),
                row.call_number.as_deref(),
                row.act.as_deref(),
                row.period.as_deref().unwrap(),
                row.images.unwrap(),
            )
        })
        .collect();
    assert_eq!(
        fields,
        [
            (
                "Exampleville",
                Some("Saint-Exemple"),
                None,
                Some("BMS"),
                "1756-1775",
                323
            ),
            (
                "Exampleville",
                Some("Saint-Autre"),
                None,
                Some("BMS"),
                "1737-1790",
                291
            ),
            (
                "Exampleville",
                Some("Saint-Exemple"),
                Some("1 GG 8"),
                Some("BMS"),
                "1751-1762",
                150
            ),
            (
                "Exampleville",
                Some("Saint-Exemple"),
                Some("1 GG 12"),
                Some("TA"),
                "1674-1802",
                20
            ),
            (
                "Exampleville",
                None,
                Some("4 E 1"),
                Some("TD"),
                "1802-1863",
                60
            ),
            (
                "Exampleville-lès-Bois",
                Some("Saint-Test"),
                Some("2 GG 1"),
                Some("BMS"),
                "1700-1750",
                80
            ),
        ]
    );
    // The notice link of the action cell is not the viewer link.
    assert!(found.rows.iter().all(|row| row.payload.register.is_some()));
}

#[test]
fn reads_the_acts_a_text_names() {
    use crate::platform::select::act_code;
    for (text, codes, expected) in [
        ("B, M, S", true, Some("BMS")),
        ("N", true, Some("N")),
        ("T, B", true, Some("B")),
        ("Naissances.", true, Some("N")),
        ("Tables décennales des décès.", true, Some("TD")),
        ("tables décennales", true, Some("TD")),
        ("BMS", true, Some("BMS")),
        ("Di", true, None),
        ("autres", true, None),
        ("Publications de mariages", true, Some("M")),
        // A document type naming a table first: the table of the acts it
        // indexes, not those acts.
        ("Table ; Naissance", true, Some("TD")),
        ("Table décennale ; Mariage", true, Some("TD")),
        ("Acte ; Baptême", true, Some("B")),
        ("Tables annuelles des naissances", false, Some("TA")),
        ("Table des successions collatérales", true, Some("TSA")),
        // The `N°` of a number is no birth, and a text naming the numbers a
        // volume spans first names that volume, whatever is bound with it.
        ("N° 495-990", true, None),
        ("N°\u{a0}991-1486", true, None),
        ("N° 1-500, table alphabétique.", true, None),
        ("N° 1-494. Dispensés : liste nominative.", true, None),
        ("N° 3 : naissances", true, Some("N")),
        // A title's initial is not an act, and an unrelated word is none.
        ("Exampleville (MQ S. 1762)", false, None),
        ("Saint-Jean-Baptiste", false, None),
        (
            "registre paroissial : baptêmes, sépultures",
            false,
            Some("BS"),
        ),
    ] {
        assert_eq!(act_code(text, codes).as_deref(), expected, "{text}");
    }
}

#[test]
fn reads_viewer_links_only_of_the_expected_shape() {
    for (href, expected) in [
        (
            "/ark:/99999/vtaexample0001/daogrp/0/layout:table/idsearch:RECH_x",
            Some("/ark:/99999/vtaexample0001/daogrp/0"),
        ),
        (
            "/ark:/99999/vtaexample0001/daoloc/0",
            Some("/ark:/99999/vtaexample0001/daoloc/0"),
        ),
        (
            "/ark:/99999/1178893.example/dao/0",
            Some("/ark:/99999/1178893.example/dao/0"),
        ),
        ("/ark:/99999/vtaexample0001", None),
        ("/ark:/99999/vtaexample0001/daogrp/x", None),
        ("/ark:/99999/vta example/daogrp/0", None),
        ("/ark:/99999/vtaexample0001/daogrp/0/9", None),
        ("/other/99999/vtaexample0001/daogrp/0", None),
    ] {
        let parsed = page::Register::parse(href).map(|register| register.viewer());
        assert_eq!(parsed.as_deref(), expected, "{href}");
    }
}

/// An archive of the Ain portal shown in the portal's own viewer only.
fn portal_registry() -> ArchiveRegistry {
    let portal = &ArchiveRegistry::embedded()
        .archive("AD01")
        .unwrap()
        .collections[0]
        .portal;
    let document = serde_json::json!({
        "id": "fr-ad00",
        "country": "FR",
        "level": "departmental",
        "name": "Archives départementales d'Exemple",
        "citation_codes": ["AD00"],
        "website": "https://archives.example.org",
        "collections": [{
            "id": "registers",
            "acts": ["B", "N", "M", "S", "D"],
            "platform": "ligeo",
            "portal": portal,
        }]
    })
    .to_string();
    ArchiveRegistry::new(&[("fr", document.as_str())], platform::builtin()).unwrap()
}

#[test]
fn a_portal_archive_reads_the_image_count_from_the_row_and_fetches_no_manifest() {
    let registry = portal_registry();
    let fetch = Fixtures::new(AIN_ONE);
    let target = resolve(
        &registry,
        "AD00 - Exampleville - (aucun) - N - 1880 - vue 5/120",
        &fetch,
    )
    .unwrap();
    assert_eq!(fetch.requests().len(), 1);
    let ArchiveTarget::View {
        views, view_count, ..
    } = &target
    else {
        panic!("expected a view, got {target:?}");
    };
    assert_eq!(*view_count, Some(120));
    assert_eq!(views.len(), 1);
    assert_eq!((views[0].ark.as_deref(), &views[0].image), (None, &None));

    let target = resolve(
        &registry,
        "AD00 - Exampleville - (aucun) - N - 1880 - vue 121/120",
        &Fixtures::new(AIN_ONE),
    )
    .unwrap();
    assert!(matches!(&target, ArchiveTarget::View { views, .. } if views.is_empty()));
}

#[test]
fn reads_the_endpoint_and_the_search_page_of_each_collection() {
    let registry = ArchiveRegistry::embedded();
    let ain = &registry.archive("AD01").unwrap().collections[0];
    let endpoint = Ligeo.endpoint(ain).unwrap();
    assert_eq!(endpoint.origin, AIN);
    assert_eq!(
        endpoint.start,
        format!("{AIN}/archive/recherche/etatcivil/n:88")
    );
    // Behind the Ligeo hosting's Anubis check: the search page is where a
    // browser passes it before the searches run as the page's requests.
    assert_eq!(endpoint.access, Access::Browser);
    assert!(endpoint.other_origins.is_empty());

    let ad07 = registry.archive("AD07").unwrap();
    assert_eq!(ad07.collections[0].id, "parish-registers");
    let citation = registry
        .parse("AD07 - Exampleville - (aucun) - B - 1700")
        .unwrap();
    let (_, collections) = registry.candidates(&citation).unwrap();
    assert_eq!(collections[0].id, "parish-registers");
    assert_eq!(
        Ligeo.results_url(collections[0], &citation).unwrap(),
        format!(
            "{ARDECHE}/archive/resultats/paroissiaux/n:164?RECH_commune=Exampleville\
             &RECH_unitdate_debut=1700&RECH_unitdate_fin=1700&type=paroissiaux"
        )
    );
    // A citation without a year leaves the years out.
    let citation = registry
        .parse("AD01 - Exampleville - (aucun) - N - acte 3")
        .unwrap();
    let (_, collections) = registry.candidates(&citation).unwrap();
    let url = Ligeo.results_url(collections[0], &citation).unwrap();
    assert_eq!(
        url,
        format!(
            "{AIN}/archive/resultats/etatcivil/n:88?RECH_commune=Exampleville&RECH_acte%5B%5D=N&type=etatcivil"
        )
    );
}

fn collection_with(change: impl FnOnce(&mut serde_json::Value)) -> Collection {
    let mut collection = ArchiveRegistry::embedded()
        .archive("AD01")
        .unwrap()
        .collections[0]
        .clone();
    change(&mut collection.portal);
    collection
}

#[test]
fn a_portal_under_the_archives_prefix_and_behind_a_challenge_is_a_setting() {
    let open = collection_with(|portal| portal["transport"] = "any".into());
    assert_eq!(Ligeo.endpoint(&open).unwrap().access, Access::Any);

    let collection = collection_with(|portal| {
        portal["prefix"] = "/archives".into();
        portal["transport"] = "browser".into();
    });
    assert_eq!(Ligeo.validate(&collection), Ok(()));
    let endpoint = Ligeo.endpoint(&collection).unwrap();
    assert_eq!(endpoint.access, Access::Browser);
    assert_eq!(
        endpoint.start,
        format!("{AIN}/archives/recherche/etatcivil/n:88")
    );
    let citation = ArchiveRegistry::embedded()
        .parse("AD01 - Exampleville - (aucun) - N - 1880")
        .unwrap();
    assert!(
        Ligeo
            .results_url(&collection, &citation)
            .unwrap()
            .starts_with(&format!("{AIN}/archives/resultats/etatcivil/n:88?"))
    );
}

#[test]
fn validates_its_settings_against_the_collection() {
    assert_eq!(Ligeo.validate(&collection_with(|_| {})), Ok(()));
    type Change = fn(&mut serde_json::Value);
    let cases: [(&str, Change); 13] = [
        ("unknown field", |p| p["thesaurus"] = "x".into()),
        ("https origin", |p| {
            p["origin"] = "http://archives.example.org".into()
        }),
        ("prefix must be a path", |p| p["prefix"] = "archive".into()),
        ("search and node", |p| p["search"] = "etat civil".into()),
        ("search and node", |p| p["node"] = 0.into()),
        ("input names", |p| p["fields"]["locality"] = "".into()),
        ("go together", |p| {
            p["fields"].as_object_mut().unwrap().remove("year_to");
        }),
        ("fields.act without acts", |p| {
            p.as_object_mut().unwrap().remove("acts");
        }),
        ("not an act code", |p| p["acts"]["X"] = "X".into()),
        ("no filter for `D`", |p| {
            p["acts"].as_object_mut().unwrap().remove("D");
        }),
        ("needs `fields.act`", |p| {
            p["fields"].as_object_mut().unwrap().remove("act");
        }),
        ("year replaces", |p| {
            p["fields"]["year"] = "RECH_annee".into()
        }),
        ("must not be blank", |p| p["columns"]["period"] = " ".into()),
    ];
    for (expected, change) in cases {
        let error = Ligeo
            .validate(&collection_with(change))
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected), "{expected}: {error}");
    }
}

const MATRICULES: &str = include_str!("../../../fixtures/ligeo/matricules.html");

/// A fictitious archive whose military registers are searched by bureau and
/// class, without an act filter; `columns` are the columns read.
fn matricules_registry(columns: serde_json::Value) -> ArchiveRegistry {
    let document = serde_json::json!({
        "id": "fr-ad00",
        "country": "FR",
        "level": "departmental",
        "name": "Archives départementales d'Exemple",
        "citation_codes": ["AD00"],
        "website": "https://archives.example.org",
        "collections": [{
            "id": "military-registers",
            "acts": ["RM"],
            "platform": "ligeo",
            "portal": {
                "origin": "https://archives.example.org",
                "search": "matricules",
                "node": 77,
                "fields": {
                    "locality": "RECH_bureau",
                    "year_from": "RECH_classe_debut",
                    "year_to": "RECH_classe_fin"
                },
                "columns": columns
            }
        }]
    })
    .to_string();
    ArchiveRegistry::new(&[("fr", document.as_str())], platform::builtin()).unwrap()
}

#[test]
fn a_military_register_is_chosen_by_bureau_class_and_matricule() {
    let registry = matricules_registry(serde_json::json!({
        "locality": "Bureau de recrutement",
        "period": "Classe",
        "call_number": "Cote",
        "numbers": "Matricules"
    }));
    // The matricule falls in the second volume of the class; the cited call
    // number, which no row carries, does not discard them.
    let fetch = Fixtures::new(MATRICULES);
    let target = resolve(
        &registry,
        "AD00 - Exampleville - Registres matricules - 1870 - 1 R 9999 - 612 - 300/398",
        &fetch,
    )
    .unwrap();
    assert_eq!(viewed(&target), "vtaexample0062");
    let ArchiveTarget::View {
        views,
        view_count,
        call_number,
        ..
    } = &target
    else {
        panic!("expected a view, got {target:?}");
    };
    assert_eq!(
        (views[0].view, *view_count, call_number.as_deref()),
        (300, Some(398), Some("1 R 902"))
    );
    // The portal learns the bureau and the class: no act filter, never the
    // matricule or the call number.
    assert_eq!(
        fetch.requests(),
        [
            "/archive/resultats/matricules/n:77?RECH_bureau=Exampleville\
          &RECH_classe_debut=1870&RECH_classe_fin=1870&type=matricules"
        ]
    );

    // The class written inside a free field, and the matricule after its
    // word.
    let target = resolve(
        &registry,
        "AD00 - Exampleville - Registre matricules - 1 R 9999 - \
         Bureau de Exampleville n° 1 à 500 (1870) - matricule 12 - vue 5/412",
        &Fixtures::new(MATRICULES),
    )
    .unwrap();
    assert_eq!(viewed(&target), "vtaexample0061");

    // Without a matricule or a view count, the two volumes of the class.
    let target = resolve(
        &registry,
        "AD00 - Exampleville - Registres matricules - 1870",
        &Fixtures::new(MATRICULES),
    );
    assert_eq!(matches(&target), Some(2));
}

#[test]
fn the_matricules_of_a_volume_are_read_from_its_title_without_their_column() {
    let registry = matricules_registry(serde_json::json!({
        "locality": "Bureau de recrutement",
        "period": "Classe"
    }));
    let target = resolve(
        &registry,
        "AD00 - Exampleville - Registres matricules - 1870 - matricule 501",
        &Fixtures::new(MATRICULES),
    )
    .unwrap();
    assert_eq!(viewed(&target), "vtaexample0062");
    // The rows read as military registers from their links' titles.
    let columns = Columns {
        locality: Some(Names::One("Bureau de recrutement".to_owned())),
        ..Columns::default()
    };
    let found = page::results(MATRICULES, &columns).unwrap();
    assert!(
        found
            .rows
            .iter()
            .all(|row| row.act.as_deref() == Some("RM"))
    );
    assert_eq!(found.rows[0].numbers, Some((1, 500)));
}

#[test]
fn a_series_collection_needs_a_filter_only_where_the_form_has_one() {
    let with_acts = |acts: serde_json::Value, portal: serde_json::Value| {
        let mut collection = collection_with(|p| *p = portal);
        collection.acts = serde_json::from_value(acts).unwrap();
        collection
    };
    let ain = collection_with(|_| {}).portal;
    // Ain's register search has an act filter: a census needs its value.
    let error = Ligeo
        .validate(&with_acts(serde_json::json!(["N", "RP"]), ain.clone()))
        .unwrap_err();
    assert!(error.to_string().contains("no filter for `RP`"), "{error}");
    let mut portal = ain;
    portal["acts"]["RP"] = "recensements".into();
    assert_eq!(
        Ligeo.validate(&with_acts(serde_json::json!(["N", "RP"]), portal)),
        Ok(())
    );
}

const NOTICES: &str = include_str!("../../../fixtures/ligeo/notices.html");
const QUALIFIED: &str = include_str!("../../../fixtures/ligeo/qualified.html");
const INDEX: &str = include_str!("../../../fixtures/ligeo/index.html");
const FONDS: &str = include_str!("../../../fixtures/ligeo/fonds.html");
const TITLES: &str = include_str!("../../../fixtures/ligeo/titles.html");

const EXAMPLE: &str = "https://archives.example.org";

/// A fictitious archive with one collection holding `acts`, searched with
/// the `portal` settings, shown in the portal's viewer.
fn registry_with(acts: serde_json::Value, portal: serde_json::Value) -> ArchiveRegistry {
    let document = serde_json::json!({
        "id": "fr-ad00",
        "country": "FR",
        "level": "departmental",
        "name": "Archives départementales d'Exemple",
        "citation_codes": ["AD00"],
        "website": EXAMPLE,
        "collections": [{
            "id": "registers",
            "acts": acts,
            "platform": "ligeo",
            "portal": portal,
        }]
    })
    .to_string();
    ArchiveRegistry::new(&[("fr", document.as_str())], platform::builtin()).unwrap()
}

/// The register a title resolves to over `search`, or the count of results.
fn chosen(registry: &ArchiveRegistry, title: &str, search: &'static str) -> Result<String, usize> {
    match resolve(registry, title, &Fixtures::new(search)) {
        Ok(target @ ArchiveTarget::View { .. }) => Ok(viewed(&target).to_owned()),
        Ok(ArchiveTarget::Results { matches, .. }) => Err(matches.unwrap_or_default()),
        Err(error) => panic!("{title}: {error:?}"),
    }
}

fn notices_registry() -> ArchiveRegistry {
    registry_with(
        serde_json::json!(["B", "M", "S", "N", "D", "TD"]),
        serde_json::json!({
            "origin": EXAMPLE,
            "search": "etatcivil",
            "node": 11,
            "fields": {
                "locality": "RECH_commune",
                "act": "RECH_acte[]",
                "year_from": "RECH_dates_debut",
                "year_to": "RECH_dates_fin"
            },
            "acts": {
                "B": "Bapteme", "N": "Naissance", "M": "Mariage",
                "S": "Sepulture", "D": "Deces", "TD": "Table"
            },
            "columns": {
                "locality": "Commune ou lieu-dit",
                "parish": "Paroisse",
                "acts": "Sujet",
                "period": "Dates",
                "call_number": "cote"
            }
        }),
    )
}

#[test]
fn notices_are_read_by_their_labels_and_their_heading() {
    let columns = Columns {
        locality: Some(Names::One("Commune ou lieu-dit".to_owned())),
        parish: Some(Names::One("Paroisse".to_owned())),
        acts: Some(Names::One("Sujet".to_owned())),
        period: Some(Names::One("Dates".to_owned())),
        call_number: Some(Names::One("cote".to_owned())),
        ..Columns::default()
    };
    let found = page::results(NOTICES, &columns).unwrap();
    assert_eq!(found.total, Some(5));
    let read: Vec<_> = found
        .rows
        .iter()
        .map(|row| {
            (
                row.locality.as_deref(),
                row.call_number.as_deref(),
                row.act.as_deref(),
                row.parish.as_deref(),
                row.period.as_deref(),
                row.images,
            )
        })
        .collect();
    assert_eq!(
        read[..4],
        [
            (
                Some("Exampleville"),
                Some("9 E 71/2"),
                Some("NMD"),
                None,
                Some("1829-1861"),
                Some(269)
            ),
            (
                Some("Exampleville"),
                Some("9 Mi 72"),
                Some("DMN"),
                None,
                Some("1841 1860"),
                Some(173)
            ),
            (
                Some("Exampleville"),
                Some("9 Mi 73"),
                Some("TD"),
                None,
                Some("1843 1852"),
                Some(16)
            ),
            (
                Some("Exampleville"),
                Some("9 Mi 74"),
                Some("BSM"),
                Some("Saint-Exemple"),
                Some("1620 1746"),
                Some(348)
            ),
        ]
    );
    // The notice of a register not digitised has no viewer link.
    assert_eq!(found.rows[4].payload.register, None);
    // The linear layout's links open the same viewer path.
    assert_eq!(
        found.rows[0]
            .payload
            .register
            .as_ref()
            .map(page::Register::viewer)
            .as_deref(),
        Some("/ark:/99999/vtaexample0071/daogrp/0")
    );
}

#[test]
fn notices_select_their_register_and_skip_one_not_digitised() {
    let registry = notices_registry();
    // Two registers of births cover 1850, written `1841 1860` and
    // `1829-1861`; the one not digitised is not a candidate.
    assert_eq!(
        chosen(
            &registry,
            "AD00 - Exampleville - (aucun) - N - 1850",
            NOTICES
        ),
        Err(2)
    );
    assert_eq!(
        chosen(
            &registry,
            "AD00 - Exampleville - (aucun) - N - 1850 - 9 Mi 72",
            NOTICES
        )
        .as_deref(),
        Ok("vtaexample0072")
    );
    assert_eq!(
        chosen(
            &registry,
            "AD00 - Exampleville - (aucun) - N - 1850 - 9 E 75/1",
            NOTICES
        ),
        Err(2)
    );
    assert_eq!(
        chosen(
            &registry,
            "AD00 - Exampleville - (aucun) - TD - 1850",
            NOTICES
        )
        .as_deref(),
        Ok("vtaexample0073")
    );
    assert_eq!(
        chosen(
            &registry,
            "AD00 - Exampleville - Saint-Exemple - B - 1700",
            NOTICES
        )
        .as_deref(),
        Ok("vtaexample0074")
    );
}

fn qualified_registry() -> ArchiveRegistry {
    registry_with(
        serde_json::json!(["B", "M", "S", "N", "D", "TD"]),
        serde_json::json!({
            "origin": EXAMPLE,
            "search": "etatcivil",
            "node": 12,
            "fields": {
                "locality": "RECH_commune",
                "year_from": "RECH_unitdate_debut",
                "year_to": "RECH_unitdate_fin"
            },
            "columns": {
                "locality": "Commune",
                "acts": ["Type de document", "Type d'acte"],
                "period": "Dates",
                "call_number": "Cote"
            }
        }),
    )
}

#[test]
fn a_locality_cell_names_its_commune_with_the_places_within_it() {
    let registry = qualified_registry();
    // The hamlet's register, dated with full dates, and the commune's.
    assert_eq!(
        chosen(
            &registry,
            "AD00 - Exampleville - (aucun) - B - 1700",
            QUALIFIED
        ),
        Err(2)
    );
    for (title, register) in [
        // The hamlet is the place within its commune, read as the parish.
        ("AD00 - Exampleville - Hameau - B - 1700", "vtaexample0081"),
        ("AD00 - Hameau - (aucun) - B - 1700", "vtaexample0081"),
        // A parish after its commune.
        (
            "AD00 - Exampleville - Saint-Exemple - B - 1700",
            "vtaexample0082",
        ),
        // A cell naming a former commune, a note and the current one.
        ("AD00 - Ancienne - (aucun) - N - 1850", "vtaexample0083"),
        (
            "AD00 - Exampleville - (aucun) - N - 1850 - 9 E 85/1",
            "vtaexample0085",
        ),
        // The document type tells the decennial table from the births.
        (
            "AD00 - Exampleville - (aucun) - TD - 1850",
            "vtaexample0084",
        ),
    ] {
        assert_eq!(
            chosen(&registry, title, QUALIFIED).as_deref(),
            Ok(register),
            "{title}"
        );
    }
    assert_eq!(
        chosen(
            &registry,
            "AD00 - Exampleville - (aucun) - N - 1850",
            QUALIFIED
        ),
        Err(2)
    );
    // The register of deaths, listed without a viewer link, is no
    // candidate: the act test would leave none, so the others of the year
    // remain.
    assert_eq!(
        chosen(
            &registry,
            "AD00 - Exampleville - (aucun) - D - 1850",
            QUALIFIED
        ),
        Err(3)
    );
}

#[test]
fn an_index_of_persons_finds_the_person_by_the_cited_matricule() {
    let registry = registry_with(
        serde_json::json!(["RM"]),
        serde_json::json!({
            "origin": EXAMPLE,
            "search": "matricules",
            "node": 91,
            "fields": {
                "locality": "RECH_bureau[]",
                "year": "RECH_Classe_exacte",
                "number": "rech_mat"
            },
            "columns": {
                "locality": "Bureau",
                "period": "Classe",
                "call_number": "Cote",
                "numbers": "Matricule"
            }
        }),
    );
    let fetch = Fixtures::new(INDEX);
    let target = resolve(
        &registry,
        "AD00 - Exampleville - Registres matricules - 1890 - 9 R 1 - 984 - 579/833",
        &fetch,
    )
    .unwrap();
    // The class is a single year's input; the matricule goes to the index.
    assert_eq!(
        fetch.requests(),
        [
            "/archive/resultats/matricules/n:91?RECH_bureau%5B%5D=Exampleville\
          &RECH_Classe_exacte=1890&rech_mat=984&type=matricules"
        ]
    );
    // The person's row opens on its one view, whatever the register's view
    // the citation counts.
    assert_eq!(
        target,
        ArchiveTarget::View {
            licence: None,
            url: format!("{EXAMPLE}/ark:/99999/vtaexample0091/daoloc/0/1"),
            views: Vec::new(),
            view_count: Some(1),
            call_number: Some("9R0001".to_owned()),
            attribution: None,
            renumbering: None,
        }
    );
}

#[test]
fn a_search_within_a_finding_aid_reads_the_commune_from_the_notices_path() {
    let registry = registry_with(
        serde_json::json!(["B", "M", "S", "N", "D"]),
        serde_json::json!({
            "origin": EXAMPLE,
            "prefix": "/archives",
            "fonds": "FRAD000_1",
            "search": "inventaire",
            "node": 3,
            "fields": { "locality": "RECH_S" },
            "params": { "RECH_eadid": "FRAD000_1" },
            "columns": {
                "locality": "Contexte",
                "acts": "unittitle",
                "period": "date",
                "call_number": "cote"
            }
        }),
    );
    let collection = &registry.archive("AD00").unwrap().collections[0];
    assert_eq!(
        Ligeo.endpoint(collection).unwrap().start,
        format!("{EXAMPLE}/archives/fonds/FRAD000_1")
    );
    let fetch = Fixtures::new(FONDS);
    let target = resolve(
        &registry,
        "AD00 - Exampleville - (aucun) - D - 1900",
        &fetch,
    )
    .unwrap();
    assert_eq!(viewed(&target), "vtaexample0102");
    assert_eq!(
        fetch.requests(),
        [
            "/archives/fonds/FRAD000_1/inventaire/n:3?RECH_S=Exampleville&RECH_eadid=FRAD000_1&type=inventaire"
        ]
    );
    let ArchiveTarget::View {
        url, call_number, ..
    } = &target
    else {
        unreachable!("a view");
    };
    assert_eq!(url, &format!("{EXAMPLE}/ark:/99999/vtaexample0102/dao/0/1"));
    assert_eq!(call_number.as_deref(), Some("9 NUM /1EC3"));
    // The text search also found another commune's notice naming this one.
    assert_eq!(
        chosen(&registry, "AD00 - Exampleville - (aucun) - N - 1874", FONDS).as_deref(),
        Ok("vtaexample0101")
    );
}

#[test]
fn a_title_ends_its_locality_at_a_full_stop_and_dash_and_may_start_with_a_call_number() {
    let columns = Columns {
        title: Some(Names::One("Commune et type d'acte".to_owned())),
        period: Some(Names::One("Date".to_owned())),
        ..Columns::default()
    };
    let found = page::results(TITLES, &columns).unwrap();
    let read: Vec<_> = found
        .rows
        .iter()
        .map(|row| {
            (
                row.locality.as_deref(),
                row.act.as_deref(),
                row.call_number.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        read,
        [
            (Some("Exampleville"), Some("BMS"), None),
            (Some("Exampleville"), Some("TD"), None),
            (Some("Exampleville"), Some("RP"), Some("9 M 99")),
        ]
    );
}

#[test]
fn layout_page_params_and_single_years_shape_the_addresses() {
    let collection = collection_with(|portal| {
        portal["layout"] = "Tableau".into();
        portal["page"] = "menu".into();
        portal["params"] = serde_json::json!({ "RECH_dep": "Exampledept" });
        let fields = portal["fields"].as_object_mut().unwrap();
        fields.remove("year_from");
        fields.remove("year_to");
        fields.insert("year".to_owned(), "RECH_annee".into());
    });
    assert_eq!(Ligeo.validate(&collection), Ok(()));
    assert_eq!(
        Ligeo.endpoint(&collection).unwrap().start,
        format!("{AIN}/archive/recherche/menu/n:88")
    );
    let citation = ArchiveRegistry::embedded()
        .parse("AD01 - Exampleville - (aucun) - N - 1880")
        .unwrap();
    assert_eq!(
        Ligeo.results_url(&collection, &citation).unwrap(),
        format!(
            "{AIN}/archive/resultats/etatcivil/Tableau/n:88?RECH_commune=Exampleville\
             &RECH_acte%5B%5D=N&RECH_dep=Exampledept&RECH_annee=1880&type=etatcivil"
        )
    );
    // A margin widens the years searched, for a portal indexing registers
    // by other years than their titles show.
    let widened = collection_with(|portal| portal["fields"]["year_margin"] = 1.into());
    assert!(
        Ligeo
            .results_url(&widened, &citation)
            .unwrap()
            .contains("&RECH_unitdate_debut=1879&RECH_unitdate_fin=1881&")
    );
}

#[test]
fn validates_the_settings_of_the_new_shapes() {
    type Change = fn(&mut serde_json::Value);
    let cases: [(&str, Change); 5] = [
        ("year replaces", |p| {
            p["fields"]["year"] = "RECH_annee".into()
        }),
        ("year_margin needs", |p| {
            let fields = p["fields"].as_object_mut().unwrap();
            fields.remove("year_from");
            fields.remove("year_to");
            fields.insert("year_margin".to_owned(), 1.into());
        }),
        ("page, fonds and layout", |p| {
            p["layout"] = "Tab leau".into()
        }),
        ("page, fonds and layout", |p| p["fonds"] = "../x".into()),
        ("params need", |p| {
            p["params"] = serde_json::json!({ "RECH_dep": " " })
        }),
    ];
    for (expected, change) in cases {
        let error = Ligeo
            .validate(&collection_with(change))
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected), "{expected}: {error}");
    }
    // A series searched by year alone needs no locality input or column.
    let by_year = collection_with(|p| {
        p["fields"].as_object_mut().unwrap().remove("locality");
        p["columns"].as_object_mut().unwrap().remove("locality");
    });
    assert_eq!(Ligeo.validate(&by_year), Ok(()));
}

/// The Gironde's search of a city whose registers are split by section.
const GIRONDE_SEARCH: &str = "/archive/resultats/etatcivil/n:629?REch_commune=Exampleville\
    &RECH_acte_NMD%5B%5D=S%C3%A9pulture%20ou%20d%C3%A9c%C3%A8s&RECH_images=1\
    &RECH_unitdate_debut=1893&RECH_unitdate_fin=1893";

#[test]
fn a_cited_call_number_narrows_the_search_to_its_register() {
    let fetch = Fixtures {
        by_call_number: Some(SECTION_ONE),
        ..Fixtures::new(SECTIONS)
    };
    let target = resolve(
        ArchiveRegistry::embedded(),
        "AD33 - Exampleville - 3e section - D - 1893 - 4 E 99993 - acte 520 - vue 72d/293",
        &fetch,
    )
    .unwrap();
    assert_eq!(viewed(&target), "vtaexample0083");
    // One search, the call number's: the city's whole search may outlast
    // the portal's own gateway.
    let searches: Vec<String> = fetch
        .requests()
        .into_iter()
        .filter(|url| url.contains("/resultats/"))
        .collect();
    assert_eq!(
        searches,
        [format!(
            "{GIRONDE_SEARCH}&RECH_cote=4%20E%2099993&type=etatcivil"
        )]
    );
}

#[test]
fn a_call_number_the_portal_writes_otherwise_falls_back_to_the_plain_search() {
    let fetch = Fixtures {
        by_call_number: Some(AIN_NONE),
        ..Fixtures::new(SECTIONS)
    };
    let target = resolve(
        ArchiveRegistry::embedded(),
        "AD33 - Exampleville - 3e section - D - 1893 - 4E99993 - vue 72",
        &fetch,
    )
    .unwrap();
    assert_eq!(viewed(&target), "vtaexample0083");
    let searches: Vec<String> = fetch
        .requests()
        .into_iter()
        .filter(|url| url.contains("/resultats/"))
        .collect();
    assert_eq!(
        searches,
        [
            format!("{GIRONDE_SEARCH}&RECH_cote=4E99993&type=etatcivil"),
            format!("{GIRONDE_SEARCH}&type=etatcivil"),
        ]
    );
}

#[test]
fn a_section_selects_its_register_whichever_way_it_is_written() {
    for parish in ["3e section", "3ème section", "section 3"] {
        let title = format!("AD33 - Exampleville - {parish} - D - 1893 - vue 72");
        assert_eq!(
            chosen(ArchiveRegistry::embedded(), &title, SECTIONS).as_deref(),
            Ok("vtaexample0083"),
            "{parish}"
        );
    }
    // Without its section, the city's registers of the year are several.
    let (target, _) = embedded(
        "AD33 - Exampleville - (aucun) - D - 1893 - vue 72",
        SECTIONS,
    );
    assert_eq!(matches(&target), Some(4));
}

/// The Seine-Saint-Denis settings, over a portal listing as `Exampleville`
/// the commune cited as `Exampleville-sous-Bois`: the cited name finds
/// nothing.
fn renamed_portal() -> Fixtures {
    let mut fetch = Fixtures::new(RENAMED);
    fetch.answers = vec![("rech_commune=Exampleville-sous-Bois&", AIN_NONE)];
    fetch
}

fn resolve_renamed(
    citation: &CitationParts,
    fetch: &Fixtures,
) -> Result<ArchiveTarget, ResolveError> {
    let registry = ArchiveRegistry::embedded();
    let (archive, collections) = registry.candidates(citation).expect("a catalogued act");
    block_on(Ligeo.resolve(archive, collections[0], citation, fetch))
}

/// A commune renamed since the citation, listed by the portal under the
/// cited name without its qualifier: one more search, for that name, whose
/// registers are taken on the citation's evidence — the cited call number
/// telling the register from that of another commune extending the name.
#[test]
fn a_commune_listed_under_a_shorter_name_is_searched_again() {
    let registry = ArchiveRegistry::embedded();
    let citation = registry
        .parse(
            "AD93 - Exampleville-sous-Bois - (aucun) - N - 1903 - EXV 1E39 - acte 10 - vue 4d/201",
        )
        .unwrap();
    let fetch = renamed_portal();
    let target = resolve_renamed(&citation, &fetch).unwrap();
    assert_eq!(viewed(&target), "vtaexample0122");
    let requests = fetch.requests();
    assert!(
        requests[0].contains("rech_commune=Exampleville-sous-Bois&"),
        "{requests:?}"
    );
    assert!(
        requests[1].contains("rech_commune=Exampleville&"),
        "{requests:?}"
    );
    // Two searches, nothing more: no manifest for a `portal` archive.
    assert_eq!(requests.len(), 2, "{requests:?}");

    // The image count alone tells the commune's register from the other
    // commune's no better than the year: the results of the second search.
    let citation = registry
        .parse("AD93 - Exampleville-sous-Bois - (aucun) - N - 1903 - acte 10 - vue 4d/201")
        .unwrap();
    let target = resolve_renamed(&citation, &renamed_portal());
    assert_eq!(matches(&target), Some(2));
    assert!(target.unwrap().url().contains("rech_commune=Exampleville&"));
    // Nothing but the year: either may be another commune; no register.
    let citation = registry
        .parse("AD93 - Exampleville-sous-Bois - (aucun) - N - 1903")
        .unwrap();
    let target = resolve_renamed(&citation, &renamed_portal());
    assert_eq!(matches(&target), Some(0));
}

/// A name the place dictionary knows for the cited locality is searched
/// when the cited one finds nothing, and its registers are the cited
/// locality's without further evidence.
#[test]
fn a_name_the_dictionary_knows_is_searched_when_the_cited_one_finds_nothing() {
    let registry = ArchiveRegistry::embedded();
    let mut citation = registry
        .parse("AD93 - Ancienville - (aucun) - N - 1903")
        .unwrap();
    citation.alternate_localities = vec!["Exampleville".to_owned()];
    let mut fetch = Fixtures::new(RENAMED);
    fetch.answers = vec![("rech_commune=Ancienville&", AIN_NONE)];
    let target = resolve_renamed(&citation, &fetch).unwrap();
    assert_eq!(viewed(&target), "vtaexample0122");
    assert!(fetch.requests()[1].contains("rech_commune=Exampleville&"));
}

/// A locality the answer names is searched once, its own name winning
/// over another commune's extending it.
#[test]
fn a_locality_the_answer_names_is_searched_once() {
    let registry = ArchiveRegistry::embedded();
    let citation = registry
        .parse("AD93 - Exampleville - (aucun) - N - 1903")
        .unwrap();
    let fetch = Fixtures::new(RENAMED);
    let target = resolve_renamed(&citation, &fetch).unwrap();
    assert_eq!(viewed(&target), "vtaexample0122");
    let searches = fetch
        .requests()
        .iter()
        .filter(|request| request.contains("/resultats/"))
        .count();
    assert_eq!(searches, 1);
}

const YEAR_TABLES: &str = include_str!("../../../fixtures/ligeo/year-tables.html");
const BUREAU: &str = include_str!("../../../fixtures/ligeo/bureau.html");

/// A fictitious archive whose civil status files births with baptisms and
/// deaths with burials under one act value each, and its decennial tables
/// in a collection of their own.
fn year_tables_registry() -> ArchiveRegistry {
    registry_with(
        serde_json::json!(["B", "M", "S", "N", "D", "TD"]),
        serde_json::json!({
            "origin": EXAMPLE,
            "search": "etatcivil",
            "node": 64,
            "fields": {
                "locality": "Rech_commune",
                "act": "Rech_typeacte[]",
                "year_from": "Rech_annee_debut",
                "year_to": "Rech_annee_fin"
            },
            "acts": {
                "B": "NB", "N": "NB", "M": "Mariage", "S": "SD", "D": "SD",
                "TD": { "Rech_collection[]": "table_decennale" }
            },
            "columns": {
                "locality": "Commune",
                "acts": ["Type de document", "Type d'acte"],
                "parish": "Paroisses, hôpitaux, municipalités",
                "period": "Date"
            }
        }),
    )
}

#[test]
fn a_year_s_table_bound_apart_is_no_register_of_its_acts() {
    let registry = year_tables_registry();
    for (title, register, filter) in [
        (
            "AD00 - Exampleville - (aucun) - N - 1850",
            "vtaexample0132",
            "Rech_typeacte%5B%5D=NB",
        ),
        (
            "AD00 - Exampleville - (aucun) - B - 1750",
            "vtaexample0134",
            "Rech_typeacte%5B%5D=NB",
        ),
        (
            "AD00 - Exampleville - SAINT-EXEMPLE - B - 1750",
            "vtaexample0134",
            "Rech_typeacte%5B%5D=NB",
        ),
        (
            "AD00 - Exampleville - (aucun) - TD - 1843-1852",
            "vtaexample0131",
            "Rech_collection%5B%5D=table_decennale",
        ),
    ] {
        let fetch = Fixtures::new(YEAR_TABLES);
        let target = resolve(&registry, title, &fetch).unwrap();
        assert_eq!(viewed(&target), register, "{title}");
        let requests = fetch.requests();
        assert!(requests[0].contains(filter), "{title}: {requests:?}");
    }
}

#[test]
fn a_shortened_locality_cell_is_read_whole_from_its_title() {
    let registry = registry_with(
        serde_json::json!(["TSA"]),
        serde_json::json!({
            "origin": EXAMPLE,
            "search": "enregistrement",
            "node": 33,
            "fields": {
                "locality": "Rech_commune",
                "year_from": "Rech_annee_debut",
                "year_to": "Rech_annee_fin"
            },
            "columns": {
                "locality": "Commune",
                "acts": "Typologie",
                "period": "Date"
            }
        }),
    );
    // A commune the cell shortens away is still one the office serves, and
    // the office's table of burial extracts is no succession table.
    for title in [
        "AD00 - Troisville - (aucun) - TSA - 1850",
        "AD00 - Exampleville - (aucun) - TSA - 1850",
    ] {
        let fetch = Fixtures::new(BUREAU);
        let target = resolve(&registry, title, &fetch).unwrap();
        assert_eq!(viewed(&target), "vtaexample0141", "{title}");
        assert_eq!(fetch.requests().len(), 1, "{title}");
    }
}

const PERSONS: &str = include_str!("../../../fixtures/ligeo/persons.html");
const PERSONS_NAMED: &str = include_str!("../../../fixtures/ligeo/persons-named.html");
const PERSONS_CLOSED: &str = include_str!("../../../fixtures/ligeo/persons-closed.html");

/// A fictitious index of persons searched by subdivision, class, matricule
/// and surname, its subdivisions a fixed list of checkboxes: the shape of
/// the Bouches-du-Rhône military registers.
fn persons_registry() -> ArchiveRegistry {
    registry_with(
        serde_json::json!(["RM"]),
        serde_json::json!({
            "origin": EXAMPLE,
            "transport": "browser",
            "search": "matricule",
            "node": 38,
            "fields": {
                "locality": "Rech_circonscription[]",
                "year_from": "Rech_classe_debut",
                "year_to": "Rech_classe_fin",
                "number": "Rech_matricule",
                "surname": "Rech_nom"
            },
            "localities": {
                "Subdivision de Exampleville": ["Exampleville"],
                "Subdivision de Exampleville – Autreville": ["Autreville"]
            },
            "columns": {
                "period": "Classe",
                "numbers": "Matricule",
                "person": "Nom, Prénom(s)"
            }
        }),
    )
}

/// The class 1872's first matricule, in the subdivision of Exampleville.
const FIRST_MATRICULE: &str = "AD00 - Exampleville - Registres matricules - 1872 - matricule 1";
/// Its search: the subdivision, the class and the matricule.
const FIRST_MATRICULE_SEARCH: &str = "/archive/resultats/matricule/n:38\
    ?Rech_circonscription%5B%5D=Subdivision%20de%20Exampleville\
    &Rech_classe_debut=1872&Rech_classe_fin=1872&Rech_matricule=1";

/// `title` cited for the person of `surname` and `given_names`.
fn cited_for(
    registry: &ArchiveRegistry,
    title: &str,
    surname: &str,
    given_names: Option<&str>,
) -> CitationParts {
    CitationParts {
        person: Some(CitedPerson {
            surname: surname.to_owned(),
            given_names: given_names.map(str::to_owned),
        }),
        ..registry.parse(title).expect("a normalized citation")
    }
}

fn resolve_parts(
    registry: &ArchiveRegistry,
    citation: &CitationParts,
    fetch: &Fixtures,
) -> Result<ArchiveTarget, ResolveError> {
    let (archive, collections) = registry.candidates(citation).expect("a catalogued act");
    block_on(Ligeo.resolve(archive, collections[0], citation, fetch))
}

/// The matricule a class's register and its volunteers' registers share
/// lists one person per register: the rows naming the cited person tell
/// them apart, without the name leaving the application.
#[test]
fn the_registers_sharing_a_matricule_are_told_apart_by_the_cited_person() {
    let registry = persons_registry();
    for (given, register) in [
        (Some("Louis Joseph"), "vtaexample0153"),
        (Some("Jean-Pierre"), "vtaexample0151"),
        (Some("jean"), "vtaexample0151"),
    ] {
        let citation = cited_for(&registry, FIRST_MATRICULE, "Nomexemple", given);
        let fetch = Fixtures::new(PERSONS);
        let target = resolve_parts(&registry, &citation, &fetch).unwrap();
        assert_eq!(viewed(&target), register, "{given:?}");
        assert_eq!(
            target.url(),
            format!("{EXAMPLE}/ark:/99999/{register}/daoloc/0/1")
        );
        assert_eq!(
            fetch.requests(),
            [format!("{FIRST_MATRICULE_SEARCH}&type=matricule")],
            "{given:?}"
        );
    }
    // Without a person, or the surname alone, the rows stay several.
    let citation = registry.parse(FIRST_MATRICULE).unwrap();
    let fetch = Fixtures::new(PERSONS);
    assert_eq!(
        matches(&resolve_parts(&registry, &citation, &fetch)),
        Some(4)
    );
    assert_eq!(fetch.requests().len(), 1);
}

/// Rows naming another person than the cited one: the search runs once
/// more with the cited surname, never the given names, which are compared
/// on the rows.
#[test]
fn the_surname_goes_to_the_portal_only_when_the_rows_leave_the_person_unknown() {
    let registry = persons_registry();
    let citation = cited_for(&registry, FIRST_MATRICULE, "Quatrenom", Some("Jacques"));
    let mut fetch = Fixtures::new(PERSONS);
    fetch.answers = vec![("Rech_nom=", PERSONS_NAMED)];
    let target = resolve_parts(&registry, &citation, &fetch).unwrap();
    assert_eq!(viewed(&target), "vtaexample0155");
    assert_eq!(
        fetch.requests(),
        [
            format!("{FIRST_MATRICULE_SEARCH}&type=matricule"),
            format!("{FIRST_MATRICULE_SEARCH}&Rech_nom=Quatrenom&type=matricule"),
        ]
    );
    assert!(
        fetch
            .requests()
            .iter()
            .all(|request| !request.contains("Jacques"))
    );

    // Two rows of the cited surname, and no given name to choose: the
    // surname's search lists them both.
    let citation = cited_for(&registry, FIRST_MATRICULE, "Nomexemple", None);
    let mut fetch = Fixtures::new(PERSONS);
    fetch.answers = vec![("Rech_nom=", PERSONS)];
    let target = resolve_parts(&registry, &citation, &fetch);
    assert_eq!(matches(&target), Some(2));
    assert_eq!(fetch.requests().len(), 2);
}

/// Without a matricule, a class lists every person of the subdivision:
/// the surname goes with the one search, and with the filtered search page.
#[test]
fn without_a_matricule_the_surname_goes_with_the_first_search() {
    let registry = persons_registry();
    let title = "AD00 - Exampleville - Registres matricules - 1872";
    let citation = cited_for(&registry, title, "Quatrenom", Some("Jacques"));
    let fetch = Fixtures::new(PERSONS_NAMED);
    let target = resolve_parts(&registry, &citation, &fetch).unwrap();
    assert_eq!(viewed(&target), "vtaexample0155");
    let search = "/archive/resultats/matricule/n:38\
        ?Rech_circonscription%5B%5D=Subdivision%20de%20Exampleville\
        &Rech_classe_debut=1872&Rech_classe_fin=1872&Rech_nom=Quatrenom&type=matricule";
    assert_eq!(fetch.requests(), [search]);

    let collection = &registry.archive("AD00").unwrap().collections[0];
    assert_eq!(
        Ligeo.results_url(collection, &citation),
        Some(format!("{EXAMPLE}{search}"))
    );
    // With a matricule, the filtered page has none: the reader sees the
    // matricule's few rows.
    let numbered = cited_for(&registry, FIRST_MATRICULE, "Quatrenom", Some("Jacques"));
    assert_eq!(
        Ligeo.results_url(collection, &numbered),
        Some(format!("{EXAMPLE}{FIRST_MATRICULE_SEARCH}&type=matricule"))
    );
    // A collection searched by name says so; another does not.
    assert!(Ligeo.searches_by_name(collection));
    assert!(!Ligeo.searches_by_name(&collection_with(|_| {})));
}

/// A recent class lists its persons without their sheets: the cited
/// person's row has no viewer, and another person's sheet is never opened
/// in its place.
#[test]
fn a_class_listed_without_its_sheets_opens_no_other_person_s() {
    let registry = persons_registry();
    let title = "AD00 - Exampleville - Registres matricules - 1930 - matricule 7";
    let citation = cited_for(&registry, title, "Nomexemple", Some("Jean"));
    let fetch = Fixtures::new(PERSONS_CLOSED);
    let target = resolve_parts(&registry, &citation, &fetch);
    assert_eq!(matches(&target), Some(0));
    // Rows without a sheet leave nothing for the surname to find.
    assert_eq!(fetch.requests().len(), 1);
}

/// A fixed list of subdivisions takes the value naming the cited one, and
/// a subdivision none names is not sent: every one is searched.
#[test]
fn a_fixed_list_of_subdivisions_is_sent_the_value_naming_the_cited_one() {
    let registry = persons_registry();
    let collection = &registry.archive("AD00").unwrap().collections[0];
    let url = |locality: &str| {
        let mut citation = registry.parse(FIRST_MATRICULE).unwrap();
        citation.locality = locality.to_owned();
        Ligeo.results_url(collection, &citation).unwrap()
    };
    let value = |value: &str| format!("Rech_circonscription%5B%5D={value}&");
    assert!(url("Autreville").contains(&value(
        "Subdivision%20de%20Exampleville%20%E2%80%93%20Autreville"
    )));
    assert!(url("subdivision de exampleville").contains(&value("Subdivision%20de%20Exampleville")));
    for unnamed in ["Troisville", ""] {
        assert!(!url(unnamed).contains("Rech_circonscription"), "{unnamed}");
    }
}

#[test]
fn reads_a_row_s_person_and_compares_it_with_the_cited_one() {
    let person = |surname: &str, given: Option<&str>| CitedPerson {
        surname: surname.to_owned(),
        given_names: given.map(str::to_owned),
    };
    assert_eq!(
        person_of("NOMEXEMPLE, Jean, Pierre"),
        Some(person("NOMEXEMPLE", Some("Jean Pierre")))
    );
    assert_eq!(person_of("NOMEXEMPLE"), Some(person("NOMEXEMPLE", None)));
    assert_eq!(person_of(" , Jean"), None);
    for (row, cited, same) in [
        (
            ("NOMEXEMPLE", Some("Jean Pierre")),
            ("Nomexemple", Some("Jean")),
            true,
        ),
        (
            ("NOMEXEMPLE", Some("Jean Pierre")),
            ("Nomexemple", Some("Pierre Jean")),
            true,
        ),
        (
            ("NOMEXEMPLE", Some("Jean Pierre")),
            ("Nomexemple", Some("Louis")),
            false,
        ),
        (("NOMEXEMPLE", None), ("Nomexemple", Some("Louis")), true),
        (("NOMEXEMPLE", Some("Jean")), ("Nomexemple", None), true),
        (
            ("EXEMPLE (de la)", Some("Jean")),
            ("de la Exemple", Some("Jean")),
            true,
        ),
        (
            ("NOMÉXEMPLE", Some("Jean-Baptiste")),
            ("Noméxemple", Some("Jean-Baptiste Paul")),
            true,
        ),
        (
            ("AUTRENOM", Some("Jean")),
            ("Nomexemple", Some("Jean")),
            false,
        ),
    ] {
        assert_eq!(
            is_person(&person(row.0, row.1), &person(cited.0, cited.1)),
            same,
            "{row:?} {cited:?}"
        );
    }
}

#[test]
fn validates_the_settings_of_an_index_searched_by_name() {
    let base = || persons_registry().archive("AD00").unwrap().collections[0].clone();
    assert_eq!(Ligeo.validate(&base()), Ok(()));
    let mut acts = base();
    acts.acts = vec![crate::Act::from_code("N").unwrap()];
    acts.portal["fields"]["act"] = "Rech_acte".into();
    acts.portal["acts"] = serde_json::json!({ "N": "Naissance" });
    let mut no_person = base();
    no_person.portal["columns"]
        .as_object_mut()
        .unwrap()
        .remove("person");
    let mut no_input = base();
    no_input.portal["fields"]
        .as_object_mut()
        .unwrap()
        .remove("locality");
    let mut blank = base();
    blank.portal["localities"]["Subdivision de Exampleville"] = serde_json::json!([" "]);
    for (collection, expected) in [
        (acts, "fields.surname serves a collection of series"),
        (no_person, "fields.surname serves a collection of series"),
        (no_input, "localities need fields.locality"),
        (blank, "localities need values and names"),
    ] {
        let error = Ligeo.validate(&collection).unwrap_err().to_string();
        assert!(error.contains(expected), "{expected}: {error}");
    }
}

const VOLUMES: &str = include_str!("../../../fixtures/ligeo/volumes.html");
const SUCCESSIONS: &str = include_str!("../../../fixtures/ligeo/successions.html");

/// The registers the live check's discovery lists for `act` over `search`.
fn discovered(
    registry: &ArchiveRegistry,
    act: &str,
    search: &'static str,
) -> Vec<crate::live::Register> {
    use crate::live::Probe;
    let collection = &registry.archive("AD00").unwrap().collections[0];
    let act = crate::Act::from_code(act).unwrap();
    block_on(Ligeo.registers(collection, "Exampleville", &act, &Fixtures::new(search))).unwrap()
}

/// A fictitious archive whose military registers describe each volume by
/// the numbers it spans: the shape of the Morbihan search.
fn volumes_registry() -> ArchiveRegistry {
    registry_with(
        serde_json::json!(["RM"]),
        serde_json::json!({
            "origin": EXAMPLE,
            "search": "recrutement",
            "node": 11,
            "fields": {
                "locality": "RECH_bureaurct[]",
                "year_from": "Rech_classe_debut",
                "year_to": "Rech_classe_fin"
            },
            "params": { "RECH_type[]": "registre" },
            "columns": {
                "locality": "Lieu / bureau de recrutement",
                "period": "Année de la classe",
                "numbers": "Description"
            }
        }),
    )
}

#[test]
fn a_volume_described_by_its_numbers_is_a_register_whatever_is_bound_with_it() {
    let registry = volumes_registry();
    let collection = &registry.archive("AD00").unwrap().collections[0];
    let settings = Settings::read(collection).unwrap();
    // `N°` is no birth, and a table or a list bound after the numbers does
    // not make the volume one; the class's own table is a table.
    let found = page::results(VOLUMES, &settings.columns).unwrap();
    let acts: Vec<Option<&str>> = found.rows.iter().map(|row| row.act.as_deref()).collect();
    assert_eq!(acts, [None, Some("TD"), None, None, None, Some("TD")]);
    let numbers: Vec<Option<(u32, u32)>> = found.rows.iter().map(|row| row.numbers).collect();
    assert_eq!(
        numbers,
        [
            Some((1, 500)),
            None,
            Some((1, 494)),
            Some((495, 990)),
            Some((991, 1486)),
            None
        ]
    );
    for (title, register) in [
        (
            "AD00 - Exampleville - Registres matricules - 1880 - matricule 600",
            "vtaexample0164",
        ),
        (
            "AD00 - Exampleville - Registres matricules - 1880 - matricule 12",
            "vtaexample0163",
        ),
        (
            "AD00 - Exampleville - Registres matricules - 1879 - matricule 12",
            "vtaexample0161",
        ),
    ] {
        assert_eq!(
            chosen(&registry, title, VOLUMES).as_deref(),
            Ok(register),
            "{title}"
        );
    }
    // The live check's discovery lists the volumes, not the tables.
    let registers = discovered(&registry, "RM", VOLUMES);
    let listed: Vec<Option<(u32, u32)>> =
        registers.iter().map(|register| register.numbers).collect();
    assert_eq!(
        listed,
        [
            Some((1, 500)),
            Some((1, 494)),
            Some((495, 990)),
            Some((991, 1486))
        ]
    );
}

#[test]
fn a_table_named_by_its_dates_alone_is_one_of_the_tables_of_successions() {
    let registry = registry_with(
        serde_json::json!(["TSA"]),
        serde_json::json!({
            "origin": EXAMPLE,
            "search": "sucession",
            "node": 219,
            "fields": {
                "locality": "rech_burea",
                "year_from": "RECH_unitdate_debut",
                "year_to": "RECH_unitdate_fin"
            },
            "columns": {
                "locality": "Bureau",
                "period": "Dates",
                "call_number": "Cote"
            }
        }),
    );
    for (title, register) in [
        (
            "AD00 - Exampleville - (aucun) - TSA - 1740",
            "vtaexample0171",
        ),
        (
            "AD00 - Exampleville - (aucun) - TSA - 1770 - 9 Q 902 - vue 5/57",
            "vtaexample0172",
        ),
    ] {
        assert_eq!(
            chosen(&registry, title, SUCCESSIONS).as_deref(),
            Ok(register),
            "{title}"
        );
    }
    let registers = discovered(&registry, "TSA", SUCCESSIONS);
    let calls: Vec<Option<&str>> = registers
        .iter()
        .map(|register| register.call_number.as_deref())
        .collect();
    assert_eq!(calls, [Some("9 Q 901"), Some("9 Q 902")]);
    // A table naming what it indexes stays a table of those acts.
    use crate::platform::select::names_a_table_alone;
    assert!(names_a_table_alone(
        "Tables du 1er janvier 1730 au 31 août 1768."
    ));
    for text in [
        "Table des extraits de sépulture",
        "Tables décennales",
        "Table des successions et absences",
        "N° 1-500, table alphabétique.",
    ] {
        assert!(!names_a_table_alone(text), "{text}");
    }
}

const SHARED_SUCCESSIONS: &str = include_str!("../../../fixtures/ligeo/shared-successions.html");

/// The Deux-Sèvres and Vienne portal lists a volume of its tables of
/// successions twice, row for row, and counts it twice: one register,
/// opened, not two matches, nor a page more than the answer shows.
#[test]
fn a_register_the_answer_lists_twice_is_one() {
    let registry = ArchiveRegistry::embedded();
    let collection = registry
        .archive("AD86")
        .unwrap()
        .collections
        .iter()
        .find(|collection| collection.id == "succession-tables")
        .unwrap();
    let settings = Settings::read(collection).unwrap();
    let found = page::results(SHARED_SUCCESSIONS, &settings.columns).unwrap();
    // The series headings, listed without a viewer link, are all kept.
    assert_eq!(found.rows.len(), 4);
    assert_eq!(found.total, Some(4));
    let (target, _) = embedded(
        "AD86 - Exampleville - (aucun) - TSA - 1731 - 9 C 999 - vue 17/34",
        SHARED_SUCCESSIONS,
    );
    assert_eq!(viewed(&target.unwrap()), "vtaexample0191");
    // The live check's discovery lists it once.
    use crate::live::Probe;
    let act = crate::Act::from_code("TSA").unwrap();
    let registers = block_on(Ligeo.registers(
        collection,
        "Exampleville",
        &act,
        &Fixtures::new(SHARED_SUCCESSIONS),
    ))
    .unwrap();
    let viewable: Vec<Option<&str>> = registers
        .iter()
        .filter(|register| register.address.is_some())
        .map(|register| register.call_number.as_deref())
        .collect();
    assert_eq!(viewable, [Some("9 C 999"), Some("9 C 998")]);
}

/// The search form of the Deux-Sèvres and Vienne portal's tables of
/// successions, whose bureaux a facet lists, both departments' together.
const SHARED_FORM: &str = r#"<form id="arc_form_rech" method="get"><input type="text" name="RECH_dep" /><input type="text" name="RECH_bureau" /><input type="text" name="RECH_type" /><input type="text" name="Rech_date_debut" /><input type="text" name="Rech_date_fin" /></form>
<script>new VT_Control("ArchivesRECHBureau",{"id":"ArchivesRECHBureau","event":"keydownac","url":"\/arcfacette.php?ind=x&fld=RECH_dep|RECH_bureau|RECH_type&idf=arc_form_rech&nav=1&limit=8&id=RECH_bureau&autoc=1","bcontinue":true});</script>"#;

/// A facet's answer listing `bureaux`.
fn bureau_facet(bureaux: &[&str]) -> String {
    let buttons: String = bureaux
        .iter()
        .map(|bureau| {
            format!(
                r#"<li><button class="facette-select facette-select-rech_bureau" value="{bureau}" type="button">{bureau}<span class="facette-select-nb"> (9)</span></button></li>"#
            )
        })
        .collect();
    format!(r#"<div id="facette_content_rech_bureau"><ul class="level_0">{buttons}</ul></div>"#)
}

/// The live check probes a bureau of the archive's own department: the
/// facet is sent the department the collection's `params` filter, then,
/// should that list nothing, asked without it.
#[test]
fn the_live_check_probes_a_bureau_of_the_archive_s_department() {
    use crate::live::Probe;
    let registry = ArchiveRegistry::embedded();
    let collection = registry
        .archive("AD79")
        .unwrap()
        .collections
        .iter()
        .find(|collection| collection.id == "succession-tables")
        .unwrap();
    // The other department's `Autreville-Saint-Exemple` sorts first.
    let mixed = bureau_facet(&["Saint-Exemple", "Autreville-Saint-Exemple"]).leak();
    let own = bureau_facet(&["Saint-Exemple"]).leak();
    let none = bureau_facet(&[]).leak();
    for (narrowed, probed) in [
        (&*own, "Saint-Exemple"),
        (&*none, "Autreville-Saint-Exemple"),
    ] {
        let mut fetch = Fixtures::new(SHARED_FORM);
        fetch.answers = vec![
            ("RECH_dep=Deux-S%C3%A8vres", narrowed),
            ("arcfacette", mixed),
            ("/recherche/", SHARED_FORM),
        ];
        let locality = block_on(Ligeo.search_page(collection, &fetch)).unwrap();
        assert_eq!(locality, probed);
        let facets: Vec<String> = fetch
            .requests()
            .into_iter()
            .filter(|url| url.contains("arcfacette"))
            .collect();
        assert!(
            facets[0].ends_with(
                "&RECH_bureau=Sai&RECH_dep=Deux-S%C3%A8vres&RECH_type=table%20de%20successions"
            ),
            "{facets:?}"
        );
    }
}

const CENSUSES: &str = include_str!("../../../fixtures/ligeo/censuses.html");

/// A census search whose links' titles repeat the year and the call number
/// a commune's lists share (`1841 9 M 999`): the `M` of the call number is
/// no marriage, and the year tells the lists apart.
#[test]
fn a_call_number_in_the_link_s_title_names_no_act() {
    let registry = registry_with(
        serde_json::json!(["RP"]),
        serde_json::json!({
            "origin": EXAMPLE,
            "search": "recensement",
            "node": 28,
            "fields": {
                "locality": "rech_commune",
                "year_from": "RECH_DATE_debut",
                "year_to": "RECH_DATE_fin"
            },
            "params": { "RECH_DAO": "1" },
            "columns": {
                "locality": "Commune",
                "period": "Date",
                "call_number": "Cote"
            }
        }),
    );
    let collection = &registry.archive("AD00").unwrap().collections[0];
    let settings = Settings::read(collection).unwrap();
    let found = page::results(CENSUSES, &settings.columns).unwrap();
    assert!(found.rows.iter().all(|row| row.act.is_none()));
    assert_eq!(
        chosen(
            &registry,
            "AD00 - Exampleville - (aucun) - RP - 1841 - 9 M 999 - vue 12/39",
            CENSUSES
        )
        .as_deref(),
        Ok("vtaexample0182")
    );
    // The live check's discovery lists every list, oldest first.
    let registers = discovered(&registry, "RP", CENSUSES);
    let periods: Vec<Option<&str>> = registers
        .iter()
        .map(|register| register.period.as_deref())
        .collect();
    assert_eq!(periods, [Some("1836"), Some("1841"), Some("1846")]);
}

#[test]
fn a_portal_archive_s_originals_are_read_from_the_register_s_manifest() {
    let registry = ArchiveRegistry::embedded();
    let title = "AD01 - Exampleville - (aucun) - N - 1880 - 9 E 99 - vue 5/6";
    let citation = registry.parse(title).expect("a normalized citation");
    let (archive, collections) = registry.candidates(&citation).expect("a catalogued act");
    let fetch = Fixtures::new(AIN_ONE);
    let mut target = block_on(Ligeo.resolve(archive, collections[0], &citation, &fetch)).unwrap();
    // A `portal` archive's resolution reads no manifest.
    assert!(
        !fetch
            .requests()
            .iter()
            .any(|url| url.ends_with("/manifest"))
    );
    block_on(Ligeo.originals(archive, collections[0], &citation, &mut target, &fetch)).unwrap();
    let ArchiveTarget::View { views, .. } = &target else {
        panic!("expected a view, got {target:?}");
    };
    let service = format!("{AIN}/iiif/EC/EX_0011/EX_0011_005.jpg");
    assert_eq!(
        views[0].original,
        Some(crate::OriginalImage::Iiif {
            url: format!("{service}/full/full/0/default.jpg"),
            service,
        })
    );
    assert_eq!(
        fetch.requests().last().map(String::as_str),
        Some("/ark:/99999/vtaexample0011/manifest")
    );
}
