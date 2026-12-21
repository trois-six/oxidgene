//! The adapter over anonymized answers shaped like those of the catalogued
//! portals (`fixtures/arkotheque/`, written by its `generate.py`), with the
//! catalogue's own settings of the collection each answer stands for.

use std::pin::pin;
use std::sync::Mutex;
use std::task::{Context, Poll, Waker};

use super::*;
use crate::Access;
use crate::citation::{Act, CitedPerson};
use crate::transport::{FetchError, PortalRequest};
use crate::{ArchiveRegistry, platform};

const AD44_ONE: &str = include_str!("../../../fixtures/arkotheque/ad44-one.json");
const AD44_SEVERAL: &str = include_str!("../../../fixtures/arkotheque/ad44-several.json");
const AD44_NONE: &str = include_str!("../../../fixtures/arkotheque/ad44-none.json");
const AD44_PERIODS: &str = include_str!("../../../fixtures/arkotheque/ad44-period-segments.json");
const AD44_VIEWER: &str = include_str!("../../../fixtures/arkotheque/ad44-viewer.json");
const AD44_ENGINE: &str = include_str!("../../../fixtures/arkotheque/ad44-engine.json");
const AD44_INFO: &str = include_str!("../../../fixtures/arkotheque/ad44-info.json");
const AD72_SEVERAL: &str = include_str!("../../../fixtures/arkotheque/ad72-several.json");
const AD72_TEXT_MATCH: &str = include_str!("../../../fixtures/arkotheque/ad72-text-match.json");
const AD72_AFTER_1902: &str = include_str!("../../../fixtures/arkotheque/ad72-after-1902.json");

const AD44_ORIGIN: &str = "https://archives-numerisees.loire-atlantique.fr";
const AD44_SEARCH_PAGE: &str =
    "https://archives-numerisees.loire-atlantique.fr/chercher/etat-civil-et-registres-paroissiaux";
const AD44_VIEWER_ADDRESS: &str = "/_recherche-api/visionneuse-infos/arko_default_6a6b4ac0309a5";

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

/// Answers each kind of request with its fixture, and records the requests.
struct Fixtures {
    search: &'static str,
    /// Searches answered otherwise, by a text their address holds.
    answers: Vec<(&'static str, &'static str)>,
    /// The search's next page, asked from a row other than the first.
    next: &'static str,
    /// The engine's bare answer, where a filter's values are read.
    engine: &'static str,
    viewer: &'static str,
    info: &'static str,
    /// The search page, which gives the resolved collection's engine its
    /// content components ([`search_page`]).
    page: Mutex<String>,
    requests: Mutex<Vec<String>>,
    /// The reads of the search page, apart from the requests.
    pages: Mutex<Vec<String>>,
}

/// The content identifier the search page gives the engine's filters.
const FILTER_CONTENT: &str = "4242";

/// A search page of `engine`, with a result and a filter component, as the
/// portals lay them out.
fn search_page(engine: &str) -> String {
    format!(
        "<html><body>\
         <div class=\"arko-recherche resultats_facettes\" data-moteur=\"{engine}\" \
         data-contenu=\"4241\" data-component=\"resultats\"></div>\
         <div class=\"arko-recherche filtres_facettes\" data-moteur=\"{engine}\" \
         data-contenu=\"{FILTER_CONTENT}\" data-component=\"filtres\"></div>\
         </body></html>"
    )
}

impl Fixtures {
    fn new(search: &'static str) -> Self {
        Self {
            search,
            answers: Vec::new(),
            next: AD44_NONE,
            engine: AD44_ENGINE,
            viewer: AD44_VIEWER,
            info: AD44_INFO,
            page: Mutex::new(String::new()),
            requests: Mutex::new(Vec::new()),
            pages: Mutex::new(Vec::new()),
        }
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    fn pages(&self) -> Vec<String> {
        self.pages.lock().unwrap().clone()
    }
}

impl PortalFetch for Fixtures {
    fn request<'a>(
        &'a self,
        request: &'a PortalRequest,
    ) -> BoxFuture<'a, Result<String, FetchError>> {
        Box::pin(async move {
            let url = request.url.as_str();
            if !url.starts_with("/_recherche-") && !url.starts_with("/iiif/") {
                self.pages.lock().unwrap().push(request.url.clone());
                return Ok(self.page.lock().unwrap().clone());
            }
            self.requests.lock().unwrap().push(request.url.clone());
            let first_page = url.contains("--from=0&");
            let answer = self
                .answers
                .iter()
                .find(|(part, _)| url.contains(part))
                .map(|(_, answer)| *answer);
            let body = if let Some(answer) = answer {
                answer
            } else if url.starts_with("/_recherche-api/moteur?") && !url.contains("ficheFocus") {
                self.engine
            } else if url.starts_with("/_recherche-api/moteur?") && first_page {
                self.search
            } else if url.starts_with("/_recherche-api/moteur?") {
                self.next
            } else if url.starts_with("/_recherche-api/visionneuse-infos/") {
                self.viewer
            } else if (url.starts_with("/_recherche-images/") || url.starts_with("/iiif/2/"))
                && url.ends_with("/info.json")
            {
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
    let engine = Settings::read(collections[0]).unwrap().engine;
    *fetch.page.lock().unwrap() = search_page(&engine);
    block_on(Arkotheque.resolve(archive, collections[0], &citation, fetch))
}

fn embedded(title: &str, search: &'static str) -> (Result<ArchiveTarget, ResolveError>, Fixtures) {
    let fetch = Fixtures::new(search);
    let target = resolve(ArchiveRegistry::embedded(), title, &fetch);
    (target, fetch)
}

fn view_url(record: &str, file: u32, index: u16) -> String {
    format!(
        "{AD44_SEARCH_PAGE}?detail={record}#{AD44_VIEWER_ADDRESS}/{record}/arko_default_6a6b4d70c2bc6/image/{file}/{index}"
    )
}

fn opened_record(target: &ArchiveTarget) -> &str {
    let url = target.url();
    let start = url.find("detail=").expect("a record page") + "detail=".len();
    &url[start..start + url[start..].find('#').expect("a viewer fragment")]
}

#[test]
fn one_register_opens_on_the_cited_view() {
    let (target, fetch) = embedded(
        "AD44 - Exampleville - Saint-Exemple - B - 1660 - E dépôt 99 - acte 4 - vue 2g/3",
        AD44_ONE,
    );
    let record = "arko_fiche_0000000000a01";
    assert_eq!(
        target,
        Ok(ArchiveTarget::View {
            licence: None,
            url: view_url(record, 900001, 1),
            views: vec![ArchiveView {
                // The image path the viewer lists is an IIIF service.
                original: Some(OriginalImage::Iiif {
                    service: format!("{AD44_ORIGIN}/_recherche-images/show/100001/image/900001/1"),
                    url: format!(
                        "{AD44_ORIGIN}/_recherche-images/show/100001/image/900001/1/full/full/0/default.jpg"
                    ),
                }),
                view: 2,
                url: view_url(record, 900001, 1),
                ark: Some(format!(
                    "https://archives-numerisees.loire-atlantique.fr/ark:42067/{:032x}.fiche={record}.moteur=arko_default_6a6b4ac0309a5",
                    2
                )),
                image: None,
            }],
            view_count: Some(3),
            call_number: Some("E dépôt 99".to_owned()),
            attribution: None,
            renumbering: None,
        })
    );

    // The search, then the register's viewer: nothing more.
    let requests = fetch.requests();
    assert_eq!(requests.len(), 2);
    let search = &requests[0];
    assert!(search.starts_with("/_recherche-api/moteur?refUnique=arko_default_6a6b4ac0309a5&"));
    for expected in [
        "%5Bq%5D%5B%5D=Exampleville&",
        "%5Bq%5D%5B%5D=Bapt%C3%AAmes%5B%5Barko_fiche_6a6b3d70f2db3%5D%5D&",
        "%5Bq%5D%5B%5D=1660%7C1660&",
        "--resultSize=100&",
        &format!("--contenuIds%5B%5D={FILTER_CONTENT}&"),
        "--modeRestit=arko_default_6a6b4d95b8dc8",
    ] {
        assert!(search.contains(expected), "{expected} in {search}");
    }
    // The content identifiers come from the search page, read first.
    assert_eq!(
        fetch.pages(),
        ["/chercher/etat-civil-et-registres-paroissiaux"]
    );
    assert_eq!(search.matches("contenuIds").count(), 1, "{search}");
    // The portal learns the locality, act and year, never the rest.
    for private in ["acte", "Saint-Exemple", "d%C3%A9p%C3%B4t", "vue"] {
        assert!(!search.contains(private), "{private} in {search}");
    }
    assert_eq!(
        requests[1],
        format!("{AD44_VIEWER_ADDRESS}/{record}/arko_default_6a6b4d70c2bc6/image/900001")
    );
}

/// A regression (Maine-et-Loire): a register digitised in parts lists its
/// images from several files while its row's viewer address names the first
/// file only. The target named that file with the view's index in the whole
/// register, beyond the file's images, and the viewer opened the register
/// on its first image. Each view is addressed by its own file and position.
#[test]
fn a_register_of_several_files_opens_each_view_in_its_own_file() {
    let mut fetch = Fixtures::new(AD44_ONE);
    fetch.viewer = include_str!("../../../fixtures/arkotheque/ad44-viewer-files.json");
    let target = resolve(
        ArchiveRegistry::embedded(),
        "AD44 - Exampleville - Saint-Exemple - B - 1660 - E dépôt 99 - vue 3-5/6",
        &fetch,
    );
    let record = "arko_fiche_0000000000a01";
    let Ok(ArchiveTarget::View {
        url,
        views,
        view_count,
        ..
    }) = target
    else {
        panic!("expected a view, got {target:?}");
    };
    assert_eq!(view_count, Some(6));
    let opened: Vec<(u16, &str)> = views
        .iter()
        .map(|view| (view.view, view.url.as_str()))
        .collect();
    assert_eq!(
        opened,
        [
            (3, view_url(record, 900002, 0).as_str()),
            (4, view_url(record, 900003, 0).as_str()),
            (5, view_url(record, 900003, 1).as_str()),
        ]
    );
    assert_eq!(url, view_url(record, 900002, 0));
    // The register's own ARKs, counted across its files.
    assert!(
        views[2]
            .ark
            .as_deref()
            .is_some_and(|ark| ark.contains(&format!("/{:032x}.", 5)))
    );
}

const AD44_VIEWER_IIIF: &str = include_str!("../../../fixtures/arkotheque/ad44-viewer-iiif.json");

/// A regression (Cantal, Cher, Haute-Loire): the portals moved their images
/// to the platform's IIIF image server, whose paths (`/iiif/2/<identifier>`)
/// name neither the image's file nor its position, and every register was
/// read as listing no image. The file and the position are read from the
/// image's filing, each view still addressed in its own file.
#[test]
fn a_register_on_the_iiif_image_server_opens_each_view_in_its_own_file() {
    let mut fetch = Fixtures::new(AD44_ONE);
    fetch.viewer = AD44_VIEWER_IIIF;
    let target = resolve(
        ArchiveRegistry::embedded(),
        "AD44 - Exampleville - Saint-Exemple - B - 1660 - E dépôt 99 - vue 2-5/6",
        &fetch,
    );
    let record = "arko_fiche_0000000000a01";
    let Ok(ArchiveTarget::View {
        url,
        views,
        view_count,
        ..
    }) = target
    else {
        panic!("expected a view, got {target:?}");
    };
    assert_eq!(view_count, Some(6));
    let opened: Vec<(u16, &str)> = views
        .iter()
        .map(|view| (view.view, view.url.as_str()))
        .collect();
    assert_eq!(
        opened,
        [
            (2, view_url(record, 900001, 1).as_str()),
            (3, view_url(record, 900002, 0).as_str()),
            (4, view_url(record, 900003, 0).as_str()),
            (5, view_url(record, 900003, 1).as_str()),
        ]
    );
    assert_eq!(url, view_url(record, 900001, 1));
    assert!(
        views[3]
            .ark
            .as_deref()
            .is_some_and(|ark| ark.contains(&format!("/{:032x}.", 5)))
    );
}

/// An image the IIIF server names without its filing is still a view of
/// the register, addressed by the row's viewer address and its index.
#[test]
fn an_iiif_image_without_its_filing_is_addressed_by_its_index() {
    let answer = r#"{"medias": [{"sources": [{"src": "/iiif/2/v1.AAAA"}, {"src": "/iiif/2/v1.AAAB", "infosClasseur": {"idArkoFile": "a file"}, "infosSourcesComplementaire": null}]}]}"#;
    let sources = page::viewer_sources(answer, "https://archives.example.org")
        .unwrap()
        .sources;
    assert_eq!(sources.len(), 2);
    let viewer = format!(
        "{AD44_VIEWER_ADDRESS}/arko_fiche_0000000000a01/arko_default_6a6b4d70c2bc6/image/900001"
    );
    assert!(
        sources
            .iter()
            .all(|source| source.viewer_anchor(&viewer).is_none())
    );
}

/// A regression: a register bound with earlier years since the citation
/// was numbered (the citation's 4 images of 1662-1668 are the last of the
/// register's 6 of 1658-1668) opened on the cited number, an earlier year's
/// page. The view is moved by the images added before it, and the target
/// says that the numbering differs.
#[test]
fn a_register_bound_with_earlier_years_opens_on_the_estimated_view() {
    let mut fetch = Fixtures::new(AD44_ONE);
    fetch.viewer = include_str!("../../../fixtures/arkotheque/ad44-viewer-files.json");
    let target = resolve(
        ArchiveRegistry::embedded(),
        "AD44 - Exampleville - Saint-Exemple - B - 1662-1668 - E dépôt 99 - vue 2/4",
        &fetch,
    );
    let Ok(ArchiveTarget::View {
        url, renumbering, ..
    }) = target
    else {
        panic!("expected a view, got {target:?}");
    };
    assert_eq!(url, view_url("arko_fiche_0000000000a01", 900003, 0));
    assert_eq!(
        renumbering,
        Some(crate::Renumbering {
            cited_count: 4,
            shifted_by: 2
        })
    );
}

#[test]
fn several_registers_give_the_filtered_results_unless_the_citation_tells_them_apart() {
    let (target, fetch) = embedded("AD44 - Exampletown - (aucun) - B - 1700", AD44_SEVERAL);
    let Ok(ArchiveTarget::Results { url, matches, .. }) = target else {
        panic!("expected results, got {target:?}");
    };
    assert_eq!(matches, Some(4));
    assert!(url.starts_with(&format!(
        "{AD44_SEARCH_PAGE}?arko_default_6a6b4ac0309a5--ficheFocus=&"
    )));
    assert!(url.contains("%5Bq%5D%5B%5D=Exampletown&"));
    assert_eq!(fetch.requests().len(), 1);

    for (title, record) in [
        (
            "AD44 - Exampletown - Saint-Médard - B - 1700",
            "arko_fiche_0000000000a12",
        ),
        (
            "AD44 - Exampletown - (aucun) - B - 1700 - 9E109/84",
            "arko_fiche_0000000000a13",
        ),
        (
            "AD44 - Exampletown - (aucun) - B - 1700 - vue 3/48",
            "arko_fiche_0000000000a14",
        ),
    ] {
        let (target, _) = embedded(title, AD44_SEVERAL);
        assert_eq!(opened_record(&target.unwrap()), record, "{title}");
    }

    // A call number no row carries: not a guess among the others.
    let (target, _) = embedded(
        "AD44 - Exampletown - Saint-Médard - B - 1700 - 9 E 999 / 9",
        AD44_SEVERAL,
    );
    assert!(matches!(
        target,
        Ok(ArchiveTarget::Results {
            matches: Some(4),
            ..
        })
    ));
}

#[test]
fn no_register_gives_empty_results() {
    let (target, fetch) = embedded("AD44 - Exampleville - (aucun) - B - 1500", AD44_NONE);
    assert!(matches!(
        target,
        Ok(ArchiveTarget::Results {
            matches: Some(0),
            ..
        })
    ));
    assert_eq!(fetch.requests().len(), 1);
}

#[test]
fn a_changed_answer_is_reported_as_such() {
    let title = "AD44 - Exampleville - (aucun) - B - 1660";
    for search in [
        "<html>maintenance</html>",
        r#"{"resultats": {"total": 1, "results": [{"refUnique": "arko_fiche_x"}]}}"#,
        r#"{"resultats": {"total": 1, "results": [{"refUnique": "arko_fiche_x"}], "html": "<table></table>"}}"#,
    ] {
        let (target, _) = embedded(title, search);
        assert!(
            matches!(target, Err(ResolveError::UnexpectedResponse(_))),
            "{search}: {target:?}"
        );
    }

    // Rows whose cells were renamed match no locality: no register, not a
    // wrong one.
    let renamed: &'static str = AD44_ONE.replace("liaison_commune", "commune_liee").leak();
    let (target, _) = embedded(title, renamed);
    assert!(matches!(
        target,
        Ok(ArchiveTarget::Results {
            matches: Some(0),
            ..
        })
    ));

    let mut fetch = Fixtures::new(AD44_ONE);
    fetch.viewer = r#"{"medias": [{"sources": [{"src": "https://elsewhere.example.org/0"}]}]}"#;
    let target = resolve(ArchiveRegistry::embedded(), title, &fetch);
    assert!(matches!(target, Err(ResolveError::UnexpectedResponse(_))));
}

#[test]
fn the_locality_is_matched_on_the_row_not_on_the_engine_s_text_match() {
    // The engine also returns the localities whose name contains the
    // searched one; only `Bourg (Le)` rows are candidates, and the year in
    // Republican form picks the second.
    let (target, fetch) = embedded("AD72 - Le Bourg - (aucun) - N - an III", AD72_TEXT_MATCH);
    assert_eq!(opened_record(&target.unwrap()), "arko_fiche_0000000000b13");
    let search = &fetch.requests()[0];
    assert!(
        search.contains("%5Bq%5D%5B%5D=Bourg%20%28Le%29&"),
        "{search}"
    );
    // The Sarthe engines have no period filter.
    assert!(!search.contains("slider"), "{search}");

    let (target, _) = embedded("AD72 - Le Bourg - (aucun) - N - 1793", AD72_TEXT_MATCH);
    assert_eq!(opened_record(&target.unwrap()), "arko_fiche_0000000000b12");
    let (target, _) = embedded("AD72 - Le Bourg - (aucun) - N - acte 3", AD72_TEXT_MATCH);
    assert!(matches!(
        target,
        Ok(ArchiveTarget::Results {
            matches: Some(2),
            ..
        })
    ));
}

#[test]
fn a_period_of_several_segments_is_read_segment_by_segment() {
    // Both registers overlap 1650 for the engine; only the second covers it.
    let (target, _) = embedded("AD44 - Exampleville - (aucun) - S - 1650", AD44_PERIODS);
    assert_eq!(opened_record(&target.unwrap()), "arko_fiche_0000000000a22");
    let (target, _) = embedded("AD44 - Exampleville - (aucun) - S - 1660", AD44_PERIODS);
    assert_eq!(opened_record(&target.unwrap()), "arko_fiche_0000000000a21");
}

#[test]
fn registers_sharing_a_call_number_are_told_apart_by_period_and_image_count() {
    let (target, _) = embedded(
        "AD72 - Exampleville - (aucun) - B - 1700 - 1MI 999 R1",
        AD72_SEVERAL,
    );
    assert_eq!(opened_record(&target.unwrap()), "arko_fiche_0000000000b02");
    let (target, _) = embedded(
        "AD72 - Exampleville - (aucun) - BMS - acte 3 - vue 10/115",
        AD72_SEVERAL,
    );
    assert_eq!(opened_record(&target.unwrap()), "arko_fiche_0000000000b03");
    let (target, _) = embedded("AD72 - Exampleville - (aucun) - B - acte 3", AD72_SEVERAL);
    assert!(matches!(
        target,
        Ok(ArchiveTarget::Results {
            matches: Some(4),
            ..
        })
    ));
    // No row holds births: the act criterion is skipped rather than leaving
    // none, and the period finds the parish register of that year.
    let (target, _) = embedded("AD72 - Exampleville - (aucun) - N - 1700", AD72_SEVERAL);
    assert_eq!(opened_record(&target.unwrap()), "arko_fiche_0000000000b02");
}

#[test]
fn civil_status_after_1902_reads_its_period_from_the_act_cell() {
    let (target, fetch) = embedded("AD72 - Exampleville - (aucun) - N - 1915", AD72_AFTER_1902);
    assert_eq!(opened_record(&target.unwrap()), "arko_fiche_0000000000b22");
    assert!(fetch.requests()[0].contains("refUnique=arko_default_678f538cb2d58&"));
}

#[test]
fn a_view_beyond_the_register_opens_the_register() {
    let (target, _) = embedded(
        "AD44 - Exampleville - (aucun) - B - 1660 - vue 5/13",
        AD44_ONE,
    );
    let record = "arko_fiche_0000000000a01";
    assert_eq!(
        target,
        Ok(ArchiveTarget::View {
            licence: None,
            url: view_url(record, 900001, 0),
            views: Vec::new(),
            view_count: Some(3),
            call_number: Some("E dépôt 99".to_owned()),
            attribution: None,
            renumbering: None,
        })
    );
}

/// An archive shown in OxidGene's viewer, on an Arkothèque portal.
fn iiif_registry() -> ArchiveRegistry {
    let mut portal: serde_json::Value = serde_json::from_str(
        &serde_json::to_string(
            &ArchiveRegistry::embedded()
                .archive("AD44")
                .unwrap()
                .collections[0]
                .portal,
        )
        .unwrap(),
    )
    .unwrap();
    portal["origin"] = "https://archives.example.org".into();
    let document = serde_json::json!({
        "id": "fr-ad00",
        "country": "FR",
        "level": "departmental",
        "name": "Archives départementales d'Exemple",
        "citation_codes": ["AD00"],
        "website": "https://archives.example.org",
        "display": "iiif",
        "attribution": "Archives d'Exemple, {call_number}, vue {view}",
        "terms": "https://archives.example.org/conditions",
        "collections": [{
            "id": "registers",
            "acts": ["B", "N", "M", "S", "D"],
            "platform": "arkotheque",
            "portal": portal,
        }]
    })
    .to_string();
    ArchiveRegistry::new(&[("fr", document.as_str())], platform::builtin()).unwrap()
}

#[test]
fn an_iiif_archive_gets_its_images_from_the_portal_image_path() {
    let registry = iiif_registry();
    let fetch = Fixtures::new(AD44_ONE);
    let target = resolve(
        &registry,
        "AD00 - Exampleville - (aucun) - B - 1660 - vue 1d-2g/3",
        &fetch,
    )
    .unwrap();
    let ArchiveTarget::View {
        views, attribution, ..
    } = &target
    else {
        panic!("expected a view, got {target:?}");
    };
    assert_eq!(
        attribution.as_deref(),
        Some("Archives d'Exemple, E dépôt 99, vue 1-2")
    );
    let base = "https://archives.example.org/_recherche-images/show/100001/image/900001";
    for (index, view) in views.iter().enumerate() {
        assert_eq!(
            view.image,
            Some(ArchiveImage {
                picture: format!("{base}/{index}/full/!2048,2048/0/default.jpg"),
                thumbnail: format!("{base}/{index}/full/210,141/0/default.jpg"),
                width: 3352,
                height: 2248,
            })
        );
    }
    // The service's own `@id` and the files' paths name internal hosts.
    let serialized = serde_json::to_string(&target).unwrap();
    assert!(!serialized.contains("internal"), "{serialized}");

    let requests = fetch.requests();
    assert_eq!(requests.len(), 4);
    assert_eq!(
        requests[2],
        "/_recherche-images/show/100001/image/900001/0/info.json"
    );
    assert_eq!(
        requests[3],
        "/_recherche-images/show/100001/image/900001/1/info.json"
    );
}

#[test]
fn an_iiif_archive_gets_its_images_from_the_iiif_image_server_path() {
    let registry = iiif_registry();
    let mut fetch = Fixtures::new(AD44_ONE);
    fetch.viewer = AD44_VIEWER_IIIF;
    let target = resolve(
        &registry,
        "AD00 - Exampleville - (aucun) - B - 1660 - vue 3/6",
        &fetch,
    )
    .unwrap();
    let ArchiveTarget::View { views, .. } = &target else {
        panic!("expected a view, got {target:?}");
    };
    let path =
        "/iiif/2/v1.eyJ0eXBlIjoicmVjb3JkIiwiZmljaGUiOjEwMDAwMSwiaW1hZ2UiOjkwMDAwMiwicG9zIjowfQ";
    assert_eq!(
        views[0].image.as_ref().map(|image| image.picture.as_str()),
        Some(format!("https://archives.example.org{path}/full/!2048,2048/0/default.jpg").as_str())
    );
    assert_eq!(fetch.requests().last(), Some(&format!("{path}/info.json")));
}

#[test]
fn reads_the_endpoint_and_the_search_page_of_each_collection() {
    let registry = ArchiveRegistry::embedded();
    let ad44 = &registry.archive("AD44").unwrap().collections[0];
    let endpoint = Arkotheque.endpoint(ad44).unwrap();
    assert_eq!(
        endpoint.origin,
        "https://archives-numerisees.loire-atlantique.fr"
    );
    // The lightest page of the portal, which fetches nothing on load.
    assert_eq!(
        endpoint.start,
        "https://archives-numerisees.loire-atlantique.fr/robots.txt"
    );
    assert_eq!(endpoint.access, Access::Any);
    assert!(endpoint.other_origins.is_empty());

    let ad72 = registry.archive("AD72").unwrap();
    assert_eq!(ad72.collections.len(), 6);
    for collection in &ad72.collections {
        assert_eq!(
            Arkotheque.endpoint(collection).unwrap().access,
            Access::Browser
        );
    }
    let citation = registry
        .parse("AD72 - Le Bourg - (aucun) - D - 1910")
        .unwrap();
    let (_, collections) = registry.candidates(&citation).unwrap();
    assert_eq!(collections[0].id, "civil-status-after-1902");
    let url = Arkotheque.results_url(collections[0], &citation).unwrap();
    assert!(url.starts_with(
        "https://archives.sarthe.fr/archives-en-ligne/registres-detat-civil-posterieurs-a-1902?arko_default_678f538cb2d58--"
    ));
    assert!(url.contains("D%C3%A9c%C3%A8s%5B%5Barko_fiche_6304c294c39b0%5D%5D"));
    // The reader's page shows the portal's default 25 rows, which render
    // faster than the 100 the adapter reads.
    assert!(url.contains("--resultSize=25&"), "{url}");
}

fn collection_with(change: impl FnOnce(&mut serde_json::Value)) -> Collection {
    let mut collection = ArchiveRegistry::embedded()
        .archive("AD44")
        .unwrap()
        .collections[0]
        .clone();
    change(&mut collection.portal);
    collection
}

#[test]
fn validates_its_settings_against_the_collection() {
    assert_eq!(Arkotheque.validate(&collection_with(|_| {})), Ok(()));
    type Change = fn(&mut serde_json::Value);
    let cases: [(&str, Change); 10] = [
        ("unknown field", |p| p["row_label"] = "x".into()),
        ("https origin", |p| {
            p["origin"] = "http://archives.example.org".into()
        }),
        ("absolute path", |p| p["search_path"] = "chercher".into()),
        ("references", |p| p["engine"] = "arko default".into()),
        ("unknown field", |p| {
            p["content_ids"] = serde_json::json!(["1"])
        }),
        ("empty filter value", |p| p["acts"]["B"] = "".into()),
        (
            "only the period filter has an end",
            |p| {
                p["fields"]["locality"] =
                    serde_json::json!({"ref": "arko_default_1", "end": "arko_default_2"})
            },
        ),
        ("is no cell", |p| p["cells"]["locality"] = "#0".into()),
        ("no filter value for `D`", |p| {
            p["acts"].as_object_mut().unwrap().remove("D");
        }),
        ("not an act code", |p| {
            p["acts"]["X"] = "X[[arko_fiche_1]]".into()
        }),
    ];
    for (expected, change) in cases {
        let error = Arkotheque
            .validate(&collection_with(change))
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected), "{expected}: {error}");
    }
}

#[test]
fn an_engine_without_an_act_filter_searches_a_series_only() {
    let census = |change: fn(&mut serde_json::Value)| {
        let mut collection = collection_with(|portal| {
            portal["fields"].as_object_mut().unwrap().remove("act");
            portal.as_object_mut().unwrap().remove("acts");
            portal["cells"]["numbers"] = "matricules".into();
            change(portal);
        });
        collection.acts = vec![Act::Series(crate::Series::Census)];
        collection
    };
    let collection = census(|_| {});
    assert_eq!(Arkotheque.validate(&collection), Ok(()));
    // The search sends no act filter.
    let citation = ArchiveRegistry::embedded()
        .parse("AD44 - Exampleville - Recensement - 1872 - vue 3/40")
        .unwrap();
    let url = Arkotheque.results_url(&collection, &citation).unwrap();
    assert!(url.contains("Exampleville"), "{url}");
    assert!(!url.contains("select"), "{url}");

    let error = Arkotheque
        .validate(&census(|portal| {
            portal["acts"] = serde_json::json!({"RP": "Recensements[[arko_fiche_1]]"});
        }))
        .unwrap_err();
    assert!(
        error.to_string().contains("acts without fields.act"),
        "{error}"
    );
    // Kinds an engine cannot filter are told apart by the act cell.
    let mut registers = census(|_| {});
    registers.acts = vec![Act::from_code("B").unwrap(), Act::from_code("N").unwrap()];
    assert_eq!(Arkotheque.validate(&registers), Ok(()));
    let mut registers = census(|portal| {
        portal["cells"].as_object_mut().unwrap().remove("act");
    });
    registers.acts = vec![Act::from_code("B").unwrap(), Act::from_code("N").unwrap()];
    let error = Arkotheque.validate(&registers).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("several document kinds without an act filter need cells.act"),
        "{error}"
    );
    // With its act filter, a series needs its value like any act.
    let mut mixed = collection_with(|_| {});
    mixed.acts.push(Act::Series(crate::Series::Census));
    let error = Arkotheque.validate(&mixed).unwrap_err();
    assert!(
        error.to_string().contains("no filter value for `RP`"),
        "{error}"
    );
}

#[test]
fn writes_the_locality_in_the_portal_style() {
    let settings = Settings::read(
        &ArchiveRegistry::embedded()
            .archive("AD72")
            .unwrap()
            .collections[0],
    )
    .unwrap();
    for (written, expected) in [
        ("Le Bourg", "Bourg (Le)"),
        ("La Ville-Example", "Ville-Example (La)"),
        ("Les Examples", "Examples (Les)"),
        ("L'Exemple", "Exemple (L')"),
        ("Bourg (Le)", "Bourg (Le)"),
        ("Exampleville", "Exampleville"),
        ("Lens-Example", "Lens-Example"),
    ] {
        let citation = CitationParts::parse(
            &format!("AD72 - {written} - (aucun) - N - 1850"),
            &crate::CitationGrammar::default(),
        )
        .unwrap();
        assert_eq!(settings.locality(&citation), expected, "{written}");
    }
}

#[test]
fn reads_a_locality_of_the_portal_back_as_cited() {
    // The catalogue's styles; the reading itself is `LocalityStyle`'s.
    let registry = ArchiveRegistry::embedded();
    let suffixed = Settings::read(&registry.archive("AD72").unwrap().collections[0]).unwrap();
    assert_eq!(suffixed.locality_style.cited("Bourg (Le)"), "Le Bourg");
    let plain = Settings::read(&registry.archive("AD44").unwrap().collections[0]).unwrap();
    assert_eq!(plain.locality_style.cited("Bourg (Le)"), "Bourg (Le)");
}

// The shapes of the other portals' engines, over the catalogue's settings
// of the collection each fixture names (`generate.py`).

const AD08_MATRICULES: &str = include_str!("../../../fixtures/arkotheque/ad08-matricules.json");
const AD10_TITLES: &str = include_str!("../../../fixtures/arkotheque/ad10-titles.json");
const AD15_QUALIFIED: &str = include_str!("../../../fixtures/arkotheque/ad15-qualified.json");
const AD24_CENSUS: &str = include_str!("../../../fixtures/arkotheque/ad24-census.json");
const AD24_CENSUS_ENGINE: &str =
    include_str!("../../../fixtures/arkotheque/ad24-census-engine.json");
const AD36_SHARED_ACTS: &str = include_str!("../../../fixtures/arkotheque/ad36-shared-acts.json");
const AD65_CODES: &str = include_str!("../../../fixtures/arkotheque/ad65-codes.json");
const AD65_DUPLICATE: &str = include_str!("../../../fixtures/arkotheque/ad65-duplicate.json");
const AD72_CENSUS: &str = include_str!("../../../fixtures/arkotheque/ad72-census.json");
const AD72_PAGE_1: &str = include_str!("../../../fixtures/arkotheque/ad72-page-1.json");
const AD72_PAGE_2: &str = include_str!("../../../fixtures/arkotheque/ad72-page-2.json");

/// The record a fixture names by its number.
fn fixture_record(number: u32) -> String {
    format!("arko_fiche_{number:013x}")
}

#[test]
fn a_filter_value_shared_by_two_kinds_is_told_apart_by_the_act_cells() {
    // `Baptêmes / Naissances` finds both kinds; one span per kind says
    // which register holds births.
    let (target, fetch) = embedded("AD36 - Exampleville - (aucun) - N - 1795", AD36_SHARED_ACTS);
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0xd02));
    let search = &fetch.requests()[0];
    assert!(
        search.contains("%5Bq%5D%5B%5D=Bapt%C3%AAmes%20%2F%20Naissances&"),
        "{search}"
    );
    let (target, _) = embedded("AD36 - Exampleville - (aucun) - B - 1795", AD36_SHARED_ACTS);
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0xd01));
}

#[test]
fn a_qualified_locality_is_its_commune_and_never_one_of_its_hamlets() {
    let (target, fetch) = embedded("AD15 - Exampleville - (aucun) - B - 1750", AD15_QUALIFIED);
    let target = target.unwrap();
    assert_eq!(opened_record(&target), fixture_record(0xe01));
    // The call number is the named cell's: the title holds the period.
    let ArchiveTarget::View { call_number, .. } = &target else {
        panic!("expected a view, got {target:?}");
    };
    assert_eq!(call_number.as_deref(), Some("9 Mi 99/2"));
    // The locality is searched by its name alone.
    assert!(fetch.requests()[0].contains("%5Bq%5D%5B%5D=Exampleville&"));
    // The births of the commune, read from the acts of a bare cell.
    let (target, _) = embedded("AD15 - Exampleville - (aucun) - N - 1850", AD15_QUALIFIED);
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0xe03));
    // The hamlet is not the commune it names: its call number is on none of
    // the commune's rows.
    let (target, _) = embedded(
        "AD15 - Exampleville - (aucun) - B - 1785 - 9 Mi 98/5",
        AD15_QUALIFIED,
    );
    assert!(matches!(
        target,
        Ok(ArchiveTarget::Results {
            matches: Some(2),
            ..
        })
    ));
}

#[test]
fn a_qualified_locality_with_its_article_after_a_comma_is_the_cited_one() {
    // The Cantal portal writes `Mas-Exemple, La (Cantal, France)` for a
    // commune cited `La Mas-Exemple`: the search finds the row, which is
    // the cited locality's.
    let (target, fetch) = embedded("AD15 - La Mas-Exemple - (aucun) - B - 1770", AD15_QUALIFIED);
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0xe04));
    assert!(fetch.requests()[0].contains("%5Bq%5D%5B%5D=La%20Mas-Exemple&"));
}

#[test]
fn a_parish_table_is_searched_by_its_own_act_value() {
    // The Loire-Atlantique engine lists the tables of baptisms, marriages
    // and burials of a parish under their own act values.
    for (code, value) in [
        (
            "TB",
            "Tables%20des%20bapt%C3%AAmes%5B%5Barko_fiche_6a6b3d7109417%5D%5D",
        ),
        (
            "TM",
            "Tables%20des%20mariages%5B%5Barko_fiche_6a6b3d710af8d%5D%5D",
        ),
        (
            "TS",
            "Tables%20des%20s%C3%A9pultures%5B%5Barko_fiche_6a6b3d710be4a%5D%5D",
        ),
    ] {
        let (_, fetch) = embedded(
            &format!("AD44 - Exampleville - Saint-Exemple - {code} - 1700-1709 - vue 12/345"),
            AD44_NONE,
        );
        let search = fetch
            .requests()
            .into_iter()
            .find(|request| request.starts_with("/_recherche-api/moteur?"))
            .expect("a search");
        assert!(
            search.contains(&format!("%5Bq%5D%5B%5D={value}&")),
            "{search}"
        );
    }
}

#[test]
fn several_values_of_one_kind_are_searched_together() {
    let registry = ArchiveRegistry::embedded();
    let citation = registry
        .parse("AD44 - Exampleville - Liste du contingent - 1870 - vue 3/40")
        .unwrap();
    assert_eq!(citation.act, Act::Series(crate::Series::ConscriptionList));
    let (_, collections) = registry.candidates(&citation).unwrap();
    let url = Arkotheque.results_url(collections[0], &citation).unwrap();
    for expected in [
        "%5Bop%5D=OR&",
        "%5Bq%5D%5B%5D=Liste%20d%C3%A9partementale%20du%20contingent&",
        "%5Bq%5D%5B%5D=Liste%20de%20la%20garde%20nationale%20mobile&",
        // The class is typed, the bureau chosen.
        "%5Bq%5D%5B%5D=1870&",
        "%5Bextras%5D%5Bmode%5D=autocomplete&",
        "%5Bextras%5D%5Bmode%5D=select&",
    ] {
        assert!(url.contains(expected), "{expected} in {url}");
    }
}

#[test]
fn matricules_shown_in_two_cells_single_out_a_volume() {
    let title = "AD08 - Exampleville - Registres matricules - 1900 - matricule 150 - vue 3/150";
    let (target, fetch) = embedded(title, AD08_MATRICULES);
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0xf02));
    // The engine has no locality filter: the bureau is read from the rows.
    let search = &fetch.requests()[0];
    assert!(!search.contains("Exampleville"), "{search}");
    assert!(search.contains("%5Bq%5D%5B%5D=1900%7C1900&"), "{search}");
}

#[test]
fn a_title_holds_the_call_number_before_the_locality_or_the_period() {
    let (target, _) = embedded(
        "AD10 - Le Bourg - (aucun) - N - 1850 - 9E99901",
        AD10_TITLES,
    );
    let target = target.unwrap();
    assert_eq!(opened_record(&target), fixture_record(0xa01));
    let ArchiveTarget::View { call_number, .. } = &target else {
        panic!("expected a view, got {target:?}");
    };
    assert_eq!(call_number.as_deref(), Some("9E99901"));

    // A row naming several localities is each one's; the kinds are codes,
    // and the period is searched by its first and last year.
    let (target, fetch) = embedded(
        "AD65 - Exampleville - (aucun) - M - an XI - 9 E 9/5",
        AD65_CODES,
    );
    let target = target.unwrap();
    assert_eq!(opened_record(&target), fixture_record(0xb02));
    let ArchiveTarget::View { call_number, .. } = &target else {
        panic!("expected a view, got {target:?}");
    };
    assert_eq!(call_number.as_deref(), Some("9 E 9/5"));
    let search = &fetch.requests()[0];
    for end in ["arko_default_63692b66ded44", "arko_default_63bd8f04715bc"] {
        assert!(
            search.contains(&format!("%5B{end}%5D%5Bq%5D%5B%5D=1802&")),
            "{end} in {search}"
        );
    }
}

#[test]
fn a_register_held_twice_is_left_unresolved_with_its_candidates_described() {
    // Two rows carry the cited call number, kind and year: only their image
    // counts differ, which the citation does not give. The result lists both,
    // with what each shows and how it fares against the citation.
    let (target, _) = embedded(
        "AD65 - Exampleville - (aucun) - N - 1802 - 9 E 9/7",
        AD65_DUPLICATE,
    );
    let Ok(ArchiveTarget::Results {
        matches,
        candidates,
        ..
    }) = target
    else {
        panic!("expected results, got {target:?}");
    };
    assert_eq!(matches, Some(2));
    assert_eq!(candidates.len(), 2);
    assert_eq!(
        candidates.iter().map(|row| row.images).collect::<Vec<_>>(),
        [Some(8), Some(9)]
    );
    let first = &candidates[0];
    assert_eq!(first.call_number.as_deref(), Some("9 E 9/7"));
    assert_eq!(first.title.as_deref(), Some("9 E 9/7 1802 - 1803"));
    assert_eq!(first.period.as_deref(), Some("1802 - 1803"));
    assert_eq!(first.act.as_deref(), Some("N"));
    let verdicts: Vec<(&str, Option<bool>)> = first
        .agreement
        .iter()
        .map(|part| (part.part, part.agrees))
        .collect();
    assert_eq!(
        verdicts,
        [
            ("call number", Some(true)),
            ("act", Some(true)),
            ("parish", None),
            ("year", Some(true)),
            ("period", Some(true)),
            ("number", None),
            ("images", None),
        ]
    );
    assert_eq!(first.agreement, candidates[1].agreement);

    // The cited image count tells them apart again.
    let (target, _) = embedded(
        "AD65 - Exampleville - (aucun) - N - 1802 - 9 E 9/7 - vue 2/9",
        AD65_DUPLICATE,
    );
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0xb12));
}

#[test]
fn a_census_of_several_lists_a_year_is_told_apart_by_call_number_and_images() {
    let title = "AD72 - Exampleville - Recensement - 1931 (A-H, collection communale) - 9 Mi 9999_ 19 - vue 490d/662";
    let (target, _) = embedded(title, AD72_CENSUS);
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0xc01));
    let (target, _) = embedded(
        "AD72 - Exampleville - Recensement - 1931 - vue 12/540",
        AD72_CENSUS,
    );
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0xc02));
    // Two lists of that year have as many images: the citation needs its
    // call number.
    let (target, _) = embedded(
        "AD72 - Exampleville - Recensement - 1931 - vue 490/662",
        AD72_CENSUS,
    );
    assert!(matches!(
        target,
        Ok(ArchiveTarget::Results {
            matches: Some(2),
            ..
        })
    ));
}

#[test]
fn a_cited_call_number_missing_from_the_first_page_is_looked_for_on_the_next() {
    // A populated locality without a period filter: 3 rows of 5 on the
    // first page, the cited register on the second.
    let title =
        "AD72 - Le Bourg - (aucun) - M - 1880-1882 - 9Mi 999_374-376 - acte 238 - vue 289d/564";
    let mut fetch = Fixtures::new(AD72_PAGE_1);
    fetch.next = AD72_PAGE_2;
    let target = resolve(ArchiveRegistry::embedded(), title, &fetch).unwrap();
    assert_eq!(opened_record(&target), fixture_record(0x2000));
    let requests = fetch.requests();
    assert_eq!(requests.len(), 3, "{requests:?}");
    assert!(requests[0].contains("--from=0&"));
    assert!(requests[1].contains("--from=3&"));
    assert!(requests[2].starts_with("/_recherche-api/visionneuse-infos/"));

    // One microfilm of the cited range is that register too.
    let fetch = Fixtures {
        next: AD72_PAGE_2,
        ..Fixtures::new(AD72_PAGE_1)
    };
    let target = resolve(
        ArchiveRegistry::embedded(),
        "AD72 - Le Bourg - (aucun) - M - 1881 - 9Mi 999_375",
        &fetch,
    );
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0x2000));

    // A citation without a call number reads the first page only.
    let fetch = Fixtures {
        next: AD72_PAGE_2,
        ..Fixtures::new(AD72_PAGE_1)
    };
    let target = resolve(
        ArchiveRegistry::embedded(),
        "AD72 - Le Bourg - (aucun) - M - 1881",
        &fetch,
    );
    assert!(target.is_ok());
    let searches = fetch
        .requests()
        .iter()
        .filter(|request| request.starts_with("/_recherche-api/moteur?"))
        .count();
    assert_eq!(searches, 1);
}

#[test]
fn a_keyed_value_is_read_from_the_engine_lists_first() {
    let mut fetch = Fixtures::new(AD24_CENSUS);
    fetch.engine = AD24_CENSUS_ENGINE;
    let target = resolve(
        ArchiveRegistry::embedded(),
        "AD24 - Exampleville - Recensement - 1836 - vue 3/3",
        &fetch,
    );
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0x3001));
    let requests = fetch.requests();
    assert!(!requests[0].contains("ficheFocus"), "{}", requests[0]);
    assert!(
        requests[1]
            .contains("%5Bq%5D%5B%5D=1836%20%5B%5B0000000000000000000000000000000000001836%5D%5D&"),
        "{}",
        requests[1]
    );
    // A register its row shows without an image count opens all the same.
    let mut fetch = Fixtures::new(AD24_CENSUS);
    fetch.engine = AD24_CENSUS_ENGINE;
    let target = resolve(
        ArchiveRegistry::embedded(),
        "AD24 - Exampleville - Recensement - 1841 - vue 3/3",
        &fetch,
    );
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0x3002));
}

#[test]
fn reads_act_words_cells_and_titles() {
    for (text, code) in [
        ("Baptêmes, Mariages, Sépultures", Some("BMS")),
        ("1850 (naissances)", Some("N")),
        ("Sépultures puis décès", Some("SD")),
        ("Publications de mariages", Some("MP")),
        (
            "Tables décennales des naissances, mariages, décès",
            Some("TD"),
        ),
        ("Table alphabétique", None),
        ("Liste nominative", None),
        // The document type before the acts: a table of them.
        (
            "Table alphabétique, Naissances, mariages, décès.",
            Some("TNMD"),
        ),
        ("Registre d'actes, Décès.", Some("D")),
        // A register with its table bound in names the table after.
        ("Naissances, Table alphabétique", None),
    ] {
        assert_eq!(page::act_code(text).as_deref(), code, "{text}");
    }
    for (setting, cell) in [
        ("cote", Some(page::Cell::Champ("cote".to_owned()))),
        ("#3", Some(page::Cell::Column(3))),
        ("#title", Some(page::Cell::Title)),
        ("#none", Some(page::Cell::Nowhere)),
        ("#0", None),
        ("bad cell", None),
    ] {
        assert_eq!(
            page::Cell::try_from(setting.to_owned()).ok(),
            cell,
            "{setting}"
        );
    }
}

#[test]
fn reads_the_licence_or_attribution_the_viewer_declares() {
    let declared = |licence: &str| {
        let answer = format!(
            r#"{{"medias": [{{"licence": {licence}, "sources": [{{"src": "/iiif/2/v1.AAAA"}}]}}]}}"#
        );
        page::viewer_sources(&answer, "https://archives.example.org")
            .unwrap()
            .licence
            .as_deref()
            .and_then(|text| DeclaredLicence::declared(LicenceSource::ViewerAnswer, text))
            .map(|declared| declared.kind)
    };
    assert_eq!(declared("null"), None);
    assert_eq!(declared("false"), None);
    assert_eq!(declared(r#""""#), None);
    assert_eq!(
        declared(r#""© Archives départementales d'Exemple""#),
        Some(crate::LicenceKind::Attribution)
    );
    assert_eq!(
        declared(r#""Toute réutilisation commerciale est soumise à une licence""#),
        Some(crate::LicenceKind::Licence)
    );
}

#[test]
fn reads_image_paths_written_on_the_portal_host() {
    let answer = r#"{"medias": [{"sources": [{"src": "https://www.archives.example.org/_recherche-images/show/1/image/2/0"}]}]}"#;
    let sources = page::viewer_sources(answer, "https://archives.example.org")
        .unwrap()
        .sources;
    assert_eq!(sources[0].src, "/_recherche-images/show/1/image/2/0");
    let elsewhere = r#"{"medias": [{"sources": [{"src": "https://elsewhere.example.org/_recherche-images/show/1/image/2/0"}]}]}"#;
    assert!(page::viewer_sources(elsewhere, "https://archives.example.org").is_err());
}

const AD40_RENDERED: &str = include_str!("../../../fixtures/arkotheque/ad40-rendered.html");
const AD40_RENDERED_NONE: &str =
    include_str!("../../../fixtures/arkotheque/ad40-rendered-none.html");
const AD40_SEARCH_PAGE: &str =
    "https://archives.landes.fr/faire-une-recherche/archives-numerisees/etat-civil";

/// A portal read by its pages: each page load is answered with `page` and
/// recorded, and so is a script's request, which the portal would refuse.
struct Pages {
    page: String,
    loads: Mutex<Vec<(String, String)>>,
    requests: Mutex<Vec<String>>,
}

impl Pages {
    fn new(page: &str) -> Self {
        Self {
            page: page.to_owned(),
            loads: Mutex::new(Vec::new()),
            requests: Mutex::new(Vec::new()),
        }
    }

    fn loads(&self) -> Vec<(String, String)> {
        self.loads.lock().unwrap().clone()
    }
}

impl PortalFetch for Pages {
    fn request<'a>(
        &'a self,
        request: &'a PortalRequest,
    ) -> BoxFuture<'a, Result<String, FetchError>> {
        self.requests.lock().unwrap().push(request.url.clone());
        Box::pin(async { Err(FetchError::NotAllowed) })
    }

    fn page<'a>(
        &'a self,
        path_and_query: &'a str,
        ready: &'a str,
    ) -> BoxFuture<'a, Result<String, FetchError>> {
        self.loads
            .lock()
            .unwrap()
            .push((path_and_query.to_owned(), ready.to_owned()));
        Box::pin(async { Ok(self.page.clone()) })
    }
}

/// Resolves `title` in the Landes registers, read by their pages.
fn resolve_pages(title: &str, pages: &Pages) -> Result<ArchiveTarget, ResolveError> {
    let registry = ArchiveRegistry::embedded();
    let citation = registry.parse(title).expect("a normalized citation");
    let (archive, collections) = registry.candidates(&citation).expect("a catalogued act");
    block_on(Arkotheque.resolve(archive, collections[0], &citation, pages))
}

fn landes_view_url(record: &str, file: u32, index: u16) -> String {
    format!(
        "{AD40_SEARCH_PAGE}?detail={record}#/_recherche-api/visionneuse-infos/arko_default_62a88e82782fb/{record}/arko_default_0000000004001/image/{file}/{index}"
    )
}

#[test]
fn a_portal_read_by_its_pages_is_searched_by_loading_its_search_page() {
    let registry = ArchiveRegistry::embedded();
    let landes = &registry.archive("AD40").unwrap().collections[0];
    let endpoint = Arkotheque.endpoint(landes).unwrap();
    assert_eq!(endpoint.access, Access::Page);
    assert_eq!(endpoint.start, "https://archives.landes.fr/robots.txt");

    let pages = Pages::new(AD40_RENDERED);
    let target = resolve_pages(
        "AD40 - Exampleville - (aucun) - N - 1850 - vue 12/296",
        &pages,
    );
    // The locality's text match also lists Exampleville-lès-Bois; the
    // period then singles out the register, counted by its row, since the
    // portal refuses the viewer's image list to a script.
    let record = "arko_fiche_0000000004002";
    let url = landes_view_url(record, 994002, 11);
    assert_eq!(
        target,
        Ok(ArchiveTarget::View {
            licence: None,
            url: url.clone(),
            views: vec![ArchiveView {
                original: None,
                view: 12,
                url,
                ark: None,
                image: None,
            }],
            view_count: Some(296),
            call_number: Some("9 E 99/2".to_owned()),
            attribution: None,
            renumbering: None,
        })
    );
    assert!(pages.requests.lock().unwrap().is_empty());
    let loads = pages.loads();
    assert_eq!(loads.len(), 1);
    let (path, ready) = &loads[0];
    assert!(
        path.starts_with(
            "/faire-une-recherche/archives-numerisees/etat-civil?arko_default_62a88e82782fb--ficheFocus="
        ),
        "{path}"
    );
    assert!(path.contains("=Exampleville&"), "{path}");
    assert!(path.contains("=1850%7C1850&"), "{path}");
    assert_eq!(ready, page::RENDERED_RESULTS);

    // A view beyond the row's count opens the register on its first view.
    let target = resolve_pages(
        "AD40 - Exampleville - (aucun) - N - 1850 - vue 400/400",
        &pages,
    );
    let Ok(ArchiveTarget::View { url, views, .. }) = target else {
        panic!("a view target: {target:?}");
    };
    assert!(views.is_empty());
    assert_eq!(url, landes_view_url(record, 994002, 0));
}

#[test]
fn a_rendered_page_without_rows_or_kept_by_an_anti_bot_page() {
    let target = resolve_pages(
        "AD40 - Exampleville - (aucun) - N - 1650",
        &Pages::new(AD40_RENDERED_NONE),
    );
    let Ok(ArchiveTarget::Results { url, matches, .. }) = target else {
        panic!("results: {target:?}");
    };
    assert_eq!(matches, Some(0));
    assert!(url.starts_with(AD40_SEARCH_PAGE), "{url}");

    let blocked = "<html><head><title>Attention Required! | Cloudflare</title></head>\
        <body><div id=\"cf-error-details\">Sorry, you have been blocked</div></body></html>";
    assert_eq!(
        resolve_pages(
            "AD40 - Exampleville - (aucun) - N - 1850",
            &Pages::new(blocked)
        ),
        Err(ResolveError::Challenged)
    );
    assert!(matches!(
        resolve_pages(
            "AD40 - Exampleville - (aucun) - N - 1850",
            &Pages::new("<html><body>Maintenance</body></html>")
        ),
        Err(ResolveError::UnexpectedResponse(_))
    ));
}

#[test]
fn a_portal_read_by_its_pages_reads_every_part_from_a_cell() {
    let paged = |change: fn(&mut serde_json::Value)| {
        collection_with(|portal| {
            portal["transport"] = "page".into();
            portal["cells"]["call_number"] = "cote".into();
            change(portal);
        })
    };
    assert_eq!(Arkotheque.validate(&paged(|_| {})), Ok(()));
    type Change = fn(&mut serde_json::Value);
    let cases: [(&str, Change); 3] = [
        (
            "no keyed filter",
            |p| {
                p["fields"]["locality"] =
                    serde_json::json!({"ref": "arko_default_6a3b8762b0f5a", "keyed": true})
            },
        ),
        ("call number in a cell", |p| {
            p["cells"].as_object_mut().unwrap().remove("call_number");
        }),
        ("no #title", |p| p["cells"]["parish"] = "#title".into()),
    ];
    for (expected, change) in cases {
        let error = Arkotheque.validate(&paged(change)).unwrap_err().to_string();
        assert!(error.contains(expected), "{expected}: {error}");
    }
}

#[test]
fn the_live_probe_reads_a_portal_by_its_rendered_pages() {
    use crate::live::{Outcome, Probe, Step};

    let registry = ArchiveRegistry::embedded();
    let landes = &registry.archive("AD40").unwrap().collections[0];
    let pages = Pages::new(AD40_RENDERED);
    // The first locality the unfiltered page's rows name.
    assert_eq!(
        block_on(Arkotheque.search_page(landes, &pages)).as_deref(),
        Ok("Exampleville")
    );
    let (path, _) = &pages.loads()[0];
    assert!(path.contains("--resultSize=25&"), "{path}");
    assert!(!path.contains("groupes%5D%5B0"), "{path}");

    let act = Act::from_code("N").unwrap();
    let registers = block_on(Arkotheque.registers(landes, "Exampleville", &act, &pages)).unwrap();
    assert_eq!(registers.len(), 3);
    // Counted by their rows: the viewer's list is not to be asked for.
    assert_eq!(registers[1].images, Some(296));
    assert_eq!(registers[1].call_number.as_deref(), Some("9 E 99/2"));
    assert!(pages.requests.lock().unwrap().is_empty());

    let without_act_filter = AD40_RENDERED.replace("aria-filtre-arko_default_62a88ef500cdf", "");
    let failure =
        block_on(Arkotheque.search_page(landes, &Pages::new(&without_act_filter))).unwrap_err();
    assert_eq!(
        (failure.step, failure.outcome),
        (Step::SearchPage, Outcome::Drift)
    );
    assert!(failure.received.contains("act filter"), "{failure:?}");
}

#[test]
fn only_an_adapter_that_reads_pages_takes_a_portal_read_by_its_pages() {
    let document = |platform: &str, portal: serde_json::Value| {
        serde_json::json!({
            "id": "fr-ad00", "country": "FR", "level": "departmental",
            "name": "Archives of Example", "citation_codes": ["AD00"],
            "website": "https://archives.example.org",
            "collections": [{"id": "registers", "acts": ["N"], "platform": platform, "portal": portal}]
        })
        .to_string()
    };
    let landes = &ArchiveRegistry::embedded()
        .archive("AD40")
        .unwrap()
        .collections[0];
    let arkotheque = document("arkotheque", landes.portal.clone());
    assert!(ArchiveRegistry::new(&[("fr", arkotheque.as_str())], platform::builtin()).is_ok());
    let ligeo = document(
        "ligeo",
        serde_json::json!({
            "origin": "https://archives.example.org", "transport": "page",
            "search": "etatcivil", "node": 1,
            "fields": {"locality": "RECH_commune", "act": "RECH_acte"},
            "acts": {"N": "naissance"}
        }),
    );
    let Err(error) = ArchiveRegistry::new(&[("fr", ligeo.as_str())], platform::builtin()) else {
        panic!("a refused collection");
    };
    let error = error.to_string();
    assert!(error.contains("searches no portal by its pages"), "{error}");
}

const AD75_CEMETERY: &str = include_str!("../../../fixtures/arkotheque/ad75-cemetery.json");
const AD75_CEMETERY_VIEWER: &str =
    include_str!("../../../fixtures/arkotheque/ad75-cemetery-viewer.json");

/// Resolves a citation of the Paris cemeteries' burial registers over the
/// anonymized parts of two registers of one cemetery.
fn cemetery(title: &str) -> (Result<ArchiveTarget, ResolveError>, Fixtures) {
    let fetch = Fixtures {
        viewer: AD75_CEMETERY_VIEWER,
        ..Fixtures::new(AD75_CEMETERY)
    };
    let target = resolve(ArchiveRegistry::embedded(), title, &fetch);
    (target, fetch)
}

#[test]
fn a_burial_opens_in_the_part_of_its_register_holding_its_entry() {
    let (target, fetch) =
        cemetery("AD75 - Exampleville - C - 1918 - XXX_RJ19181918_01 - ordre 981 - vue 20/31");
    let target = target.unwrap();
    assert_eq!(opened_record(&target), fixture_record(0x7504));
    let ArchiveTarget::View {
        views,
        view_count,
        call_number,
        ..
    } = &target
    else {
        panic!("expected a view, got {target:?}");
    };
    assert_eq!(views.len(), 1);
    assert!(
        views[0].url.ends_with("/image/975004/19"),
        "{}",
        views[0].url
    );
    assert_eq!(*view_count, Some(31));
    assert_eq!(call_number.as_deref(), Some("XXX_RJ19181918_01"));
    // The cemetery chosen in its list, the year on the slider.
    let search = &fetch.requests()[0];
    for expected in [
        "%5Bq%5D%5B%5D=Exampleville&",
        "%5Bextras%5D%5Bmode%5D=select&",
        "%5Bq%5D%5B%5D=1918%7C1918&",
    ] {
        assert!(search.contains(expected), "{expected} in {search}");
    }
}

#[test]
fn a_register_over_two_years_is_searched_over_both() {
    // No year in the citation: its call number's period is searched, and
    // the entry number picks the part, each part being dated by its start.
    let (target, fetch) =
        cemetery("AD75 - Exampleville - C - XXX_RJ19171918_04 - ordre 1000 - vue 9/31");
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0x7501));
    let search = &fetch.requests()[0];
    assert!(search.contains("%5Bq%5D%5B%5D=1917%7C1918&"), "{search}");
    // A cited year after the part's start.
    let (target, _) =
        cemetery("AD75 - Exampleville - C - 1918 - XXX_RJ19171918_04 - ordre 300 - vue 5/31");
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0x7500));
    // Without the call number, the entry numbers of both registers match.
    let (target, _) = cemetery("AD75 - Exampleville - C - 1918 - ordre 981 - vue 20/31");
    assert!(matches!(
        target,
        Ok(ArchiveTarget::Results {
            matches: Some(2),
            ..
        })
    ));
}

const AD75_TABLES: &str = include_str!("../../../fixtures/arkotheque/ad75-tables.json");
const AD75_TABLES_VIEWER: &str =
    include_str!("../../../fixtures/arkotheque/ad75-tables-viewer.json");
const AD75_TABLES_ENGINE: &str =
    include_str!("../../../fixtures/arkotheque/ad75-tables-engine.json");

/// Resolves a citation of the Paris decennial tables, about a person of
/// `surname` when given, over the anonymized ranges of one table.
fn tables(title: &str, surname: Option<&str>) -> (Result<ArchiveTarget, ResolveError>, Fixtures) {
    tables_of(title, surname, &[])
}

/// A person of `surname`, as a citation names them.
fn named(surname: &str) -> CitedPerson {
    CitedPerson {
        surname: surname.to_owned(),
        given_names: Some("Jean".to_owned()),
    }
}

/// [`tables`], the citation naming also a couple of the partners'
/// `couple` surnames, the husband first.
fn tables_of(
    title: &str,
    surname: Option<&str>,
    couple: &[&str],
) -> (Result<ArchiveTarget, ResolveError>, Fixtures) {
    let fetch = Fixtures {
        viewer: AD75_TABLES_VIEWER,
        engine: AD75_TABLES_ENGINE,
        ..Fixtures::new(AD75_TABLES)
    };
    let registry = ArchiveRegistry::embedded();
    let mut citation = registry.parse(title).expect("a normalized citation");
    citation.person = surname.map(named);
    citation.couple = couple.iter().copied().map(named).collect();
    let (archive, collections) = registry.candidates(&citation).expect("a catalogued act");
    *fetch.page.lock().unwrap() = search_page(&Settings::read(collections[0]).unwrap().engine);
    let target = block_on(Arkotheque.resolve(archive, collections[0], &citation, &fetch));
    (target, fetch)
}

/// The search the resolution sent, after the engine's lists.
fn table_search(fetch: &Fixtures) -> String {
    fetch
        .requests()
        .into_iter()
        .find(|request| request.contains("ficheFocus"))
        .expect("a search")
}

fn results_count(target: &Result<ArchiveTarget, ResolveError>) -> Option<usize> {
    match target {
        Ok(ArchiveTarget::Results { matches, .. }) => *matches,
        other => panic!("expected the results, got {other:?}"),
    }
}

#[test]
fn a_table_opens_on_the_range_of_the_cited_surname() {
    let (target, fetch) = tables(
        "AD75 - Paris 10e - TD - 1923-1932 - M - vue 5/21",
        Some("Cexemple"),
    );
    let target = target.unwrap();
    assert_eq!(opened_record(&target), fixture_record(0x7511));
    let ArchiveTarget::View { views, .. } = &target else {
        panic!("expected a view, got {target:?}");
    };
    assert!(
        views[0].url.ends_with("/image/975101/4"),
        "{}",
        views[0].url
    );
    // The arrondissement, the kind and the decade are sent, the decade
    // read from the engine's list; never the surname.
    let search = table_search(&fetch);
    for expected in [
        "%5Bq%5D%5B%5D=10&",
        "%5Bq%5D%5B%5D=Mariages&",
        "%5Bq%5D%5B%5D=1923-1932&",
    ] {
        assert!(search.contains(expected), "{expected} in {search}");
    }
    for request in fetch.requests() {
        assert!(!request.to_lowercase().contains("cexemple"), "{request}");
    }
    assert!(!target.url().to_lowercase().contains("cexemple"));
}

#[test]
fn a_surname_is_compared_without_its_case_accents_or_particle() {
    // `Ménexemple` bounds the range, cited without its accent.
    let (target, _) = tables(
        "AD75 - Paris 10e - TDM - 1923 - vue 5/20",
        Some("MENEXEMPLIER"),
    );
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0x7517));
    // A particle the table files the name without; with it, the name falls
    // between two ranges, where the table lists none.
    let (target, _) = tables(
        "AD75 - Paris 10e - TDM - 1923 - vue 5/21",
        Some("de Hexemple"),
    );
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0x7515));
    // A particle that may be filed either way: both ranges are offered.
    let (target, _) = tables("AD75 - Paris 10e - TDM - 1923", Some("de Yexemplon"));
    assert_eq!(results_count(&target), Some(2));
}

#[test]
fn a_surname_on_a_bound_leaves_the_ranges_sharing_it() {
    // On the bound of two ranges: both may list it.
    let (target, _) = tables(
        "AD75 - Paris 10e - TDM - 1923 - vue 5/21",
        Some("Brexemple"),
    );
    let Ok(ArchiveTarget::Results {
        matches,
        candidates,
        ..
    }) = &target
    else {
        panic!("expected the results, got {target:?}");
    };
    assert_eq!(*matches, Some(2));
    assert_eq!(
        candidates[0].title.as_deref(),
        Some("V99E 1, Aabel – Brexemple")
    );
    // A surname spanning three ranges, the cited count choosing one.
    let (target, _) = tables("AD75 - Paris 10e - TDM - 1923", Some("Exemple"));
    assert_eq!(results_count(&target), Some(3));
    let (target, _) = tables("AD75 - Paris 10e - TDM - 1923 - vue 5/8", Some("Exemple"));
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0x7514));
}

#[test]
fn a_table_without_the_cited_surname_is_never_guessed() {
    // No person: the ranges of the table, unless the citation's own parts
    // single one out.
    let (target, _) = tables("AD75 - Paris 10e - TDM - 1923 - V99E 2 - vue 5/21", None);
    assert_eq!(results_count(&target), Some(3));
    let (target, _) = tables("AD75 - Paris 10e - TDM - 1923 - V99E 2 - vue 5/20", None);
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0x7517));
    // A surname no range holds.
    let (target, _) = tables("AD75 - Paris 10e - TDM - 1923", Some("Dbexemple"));
    assert_eq!(results_count(&target), Some(9));
}

#[test]
fn a_marriage_s_table_opens_on_the_husband_s_range_first() {
    // The husband's range, never sent, though the wife's is another.
    let (target, fetch) = tables_of(
        "AD75 - Paris 10e - TDM - 1923 - vue 5/21",
        None,
        &["Cexemple", "Hexemple"],
    );
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0x7511));
    for request in fetch.requests() {
        let request = request.to_lowercase();
        assert!(
            !request.contains("cexemple") && !request.contains("hexemple"),
            "{request}"
        );
    }
    // A husband no range holds: the wife's range.
    let (target, _) = tables_of(
        "AD75 - Paris 10e - TDM - 1923 - vue 5/21",
        None,
        &["Dbexemple", "Hexemple"],
    );
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0x7515));
    // Neither partner held, nor the cited person: every range stays.
    let (target, _) = tables_of(
        "AD75 - Paris 10e - TDM - 1923",
        Some("Dbexemple"),
        &["Dbexemple"],
    );
    assert_eq!(results_count(&target), Some(9));
}

#[test]
fn a_decade_is_read_from_the_engine_s_list() {
    // The first decade, longer than the others.
    let (_, fetch) = tables("AD75 - Paris 10e - TDM - 1865", Some("Cexemple"));
    let search = table_search(&fetch);
    assert!(search.contains("%5Bq%5D%5B%5D=1860-1872&"), "{search}");
    // Between two decades of tables, the engine has none: no search.
    let (target, fetch) = tables("AD75 - Paris 10e - TDM - 1940", Some("Cexemple"));
    assert_eq!(results_count(&target), Some(0));
    assert!(
        fetch
            .requests()
            .iter()
            .all(|request| !request.contains("ficheFocus"))
    );
}

#[test]
fn tables_of_every_kind_are_searched_together() {
    // A citation naming no kind searches the three, and the surname
    // chooses the range among those of every kind found.
    let (target, fetch) = tables("AD75 - Paris 10e - TD - 1923 - vue 5/21", Some("Cexemple"));
    assert_eq!(opened_record(&target.unwrap()), fixture_record(0x7511));
    let search = table_search(&fetch);
    for expected in [
        "%5Bop%5D=OR&",
        "%5Bq%5D%5B%5D=Naissances&",
        "%5Bq%5D%5B%5D=Mariages&",
        "%5Bq%5D%5B%5D=D%C3%A9c%C3%A8s&",
    ] {
        assert!(search.contains(expected), "{expected} in {search}");
    }
}

#[test]
fn only_two_cells_bound_a_range_of_surnames() {
    let registry = ArchiveRegistry::embedded();
    let paris = registry.archive("AD75").unwrap();
    let mut collection = paris
        .collections
        .iter()
        .find(|collection| collection.id == "tables")
        .unwrap()
        .clone();
    assert!(Arkotheque.searches_by_name(&collection));
    collection.portal["cells"]["names"] = serde_json::json!(["tranche_debut"]);
    assert!(Settings::read(&collection).is_err());
}

#[test]
fn only_a_slider_spans_the_cited_period() {
    let registry = ArchiveRegistry::embedded();
    let paris = registry.archive("AD75").unwrap();
    let mut collection = paris
        .collections
        .iter()
        .find(|collection| collection.id == "cemetery-registers")
        .unwrap()
        .clone();
    assert!(Settings::read(&collection).is_ok());
    collection.portal["fields"]["period"]["mode"] = "input".into();
    assert!(Settings::read(&collection).is_err());
    collection.portal["fields"]["period"]["mode"] = "slider".into();
    collection.portal["fields"]["locality"]["span"] = true.into();
    assert!(Settings::read(&collection).is_err());
}
/// A commune the portal lists under the cited name without its qualifier:
/// the cited name finds nothing, and one more search, of one page, for the
/// shortened name finds the register, taken on its cited image count.
#[test]
fn a_commune_listed_under_a_shorter_name_is_searched_again() {
    let title = "AD44 - Exampleville-sous-Bois - Saint-Exemple - B - 1660 - acte 4 - vue 2g/46";
    let mut fetch = Fixtures::new(AD44_ONE);
    fetch.answers = vec![("Exampleville-sous-Bois", AD44_NONE)];
    let target = resolve(ArchiveRegistry::embedded(), title, &fetch).unwrap();
    assert_eq!(opened_record(&target), "arko_fiche_0000000000a01");
    let searches: Vec<String> = fetch
        .requests()
        .into_iter()
        .filter(|request| request.starts_with("/_recherche-api/moteur?"))
        .collect();
    assert_eq!(searches.len(), 2, "{searches:?}");
    assert!(searches[0].contains("Exampleville-sous-Bois"));
    assert!(!searches[1].contains("sous-Bois"));

    // Without the call number nor the image count, the year alone does not
    // make the shortened name's register the cited one: its results.
    let title = "AD44 - Exampleville-sous-Bois - Saint-Exemple - B - 1660";
    let mut fetch = Fixtures::new(AD44_ONE);
    fetch.answers = vec![("Exampleville-sous-Bois", AD44_NONE)];
    match resolve(ArchiveRegistry::embedded(), title, &fetch) {
        Ok(ArchiveTarget::Results { url, matches, .. }) => {
            assert_eq!(matches, Some(0));
            assert!(!url.contains("sous-Bois"), "{url}");
        }
        other => panic!("expected results, got {other:?}"),
    }
}

/// The content identifiers are read as the page's script reads them: the
/// engine's filter components, failing any its result components; another
/// engine's are not the collection's.
#[test]
fn the_search_page_gives_the_engine_its_contents() {
    let page = include_str!("../../../fixtures/arkotheque/ad44-search-page.html");
    let engine = "arko_default_6a6b4ac0309a5";
    assert_eq!(
        page::content_ids(page, engine),
        Ok(vec!["1290186".to_owned()])
    );
    let results_only = page.replace("data-component=\"filtres\"", "data-component=\"autre\"");
    assert_eq!(
        page::content_ids(&results_only, engine),
        Ok(vec!["1290185".to_owned()])
    );
    let other = page.replace(engine, "arko_default_000000000009");
    assert!(matches!(
        page::content_ids(&other, engine),
        Err(ResolveError::UnexpectedResponse(_))
    ));
}

/// The search page's address carries no content identifier: its script
/// sends those of its markup, whatever the address says.
#[test]
fn the_results_page_names_no_content() {
    let registry = ArchiveRegistry::embedded();
    let citation = registry
        .parse("AD44 - Exampletown - (aucun) - B - 1700")
        .unwrap();
    let (_, collections) = registry.candidates(&citation).unwrap();
    let url = Arkotheque.results_url(collections[0], &citation).unwrap();
    assert!(!url.contains("contenuIds"), "{url}");
}

/// A numbered part of a digitisation, as the Yvelines' rows show it.
fn part(call_number: &str, period: &str, images: u16) -> Candidate<Register> {
    Candidate {
        locality: Some("Exampleville".to_owned()),
        call_number: Some(call_number.to_owned()),
        act: Some("BMS".to_owned()),
        parish: None,
        period: Some(period.to_owned()),
        images: Some(images),
        numbers: None,
        payload: Register {
            record: format!("arko_fiche_{images}"),
            viewer: Some(format!("/_recherche-api/visionneuse-infos/{images}")),
            localities: vec!["Exampleville".to_owned()],
            title: None,
            names: None,
        },
    }
}

fn microfilm_cited(title: &str) -> CitationParts {
    CitationParts::parse(title, &crate::citation::CitationGrammar::default()).unwrap()
}

/// A microfilm since served as the parts of one digitisation: its views
/// are counted across the parts adding up to its image count.
#[test]
fn a_microfilm_served_in_parts_opens_the_part_holding_the_cited_view() {
    let rows = [
        part("4E 901 5Mi 99 TER [123456/1]", "1717 - 1744", 245),
        part("4E 902 5Mi 99 TER [123456/2]", "1745 - 1765", 149),
        part("4E 902 5Mi 99 TER [123456/3]", "1745 - 1765", 114),
        part("4E 903 5Mi 99 TER [123456/4]", "1766 - 1792", 316),
    ];
    let localities = ["Exampleville"];
    let citation =
        microfilm_cited("AB78 - Exampleville - (aucun) - B - 1717-1757 - 5MI99TER - vue 300g/394");
    let (row, part) = microfilm_part(&rows, &citation, &localities).expect("a part");
    assert_eq!(row.images, Some(149));
    assert_eq!(part.offset, 245);
    assert_eq!(part.citation.views[0].view, 55);
    assert_eq!(part.citation.view_count, Some(149));

    // The second microfilm of the reel: the third and fourth parts.
    let citation =
        microfilm_cited("AB78 - Exampleville - (aucun) - B - 1757-1792 - 5MI99TER - vue 120d/430");
    let (row, part) = microfilm_part(&rows, &citation, &localities).expect("a part");
    assert_eq!(row.images, Some(316));
    assert_eq!(part.citation.views[0].view, 6);

    // No run of parts adds up to the cited count: nothing is guessed.
    let citation =
        microfilm_cited("AB78 - Exampleville - (aucun) - B - 1717-1757 - 5MI99TER - vue 300g/400");
    assert!(microfilm_part(&rows, &citation, &localities).is_none());
    // Another call number than the parts': none of them.
    let citation =
        microfilm_cited("AB78 - Exampleville - (aucun) - B - 1717-1757 - 5MI98 - vue 300g/394");
    assert!(microfilm_part(&rows, &citation, &localities).is_none());
}

#[test]
fn reads_the_digitisation_and_part_a_call_number_ends_with() {
    assert_eq!(
        numbered_part("4E 902 5Mi 99 TER [123456/2]"),
        Some(("123456", 2))
    );
    assert_eq!(numbered_part("4E 4607 [Extrait]"), None);
    assert_eq!(numbered_part("4E 902"), None);
}

/// A call number holding the registers of a commune and of a former
/// commune merged into it, listed as two rows: the commune's own is the one
/// naming no former commune.
#[test]
fn the_commune_s_own_register_wins_over_a_merged_commune_s() {
    let own = part("2 E 9/99", "1818", 3);
    let mut merged = part("2 E 9/99", "1818", 3);
    merged.payload.record = "arko_fiche_merged".to_owned();
    merged
        .payload
        .localities
        .push("Hameau (Exampleville)".to_owned());
    let rows = [merged.clone(), own.clone()];
    let kept: Vec<&Candidate<Register>> = rows.iter().collect();
    assert_eq!(
        own_commune(&kept).map(|row| row.payload.record.as_str()),
        Some(own.payload.record.as_str())
    );
    // Two rows of the commune alone, or a former commune of another one:
    // nothing is guessed.
    let rows = [own.clone(), own.clone()];
    let kept: Vec<&Candidate<Register>> = rows.iter().collect();
    assert!(own_commune(&kept).is_none());
    let mut elsewhere = merged;
    elsewhere.payload.localities[1] = "Hameau (Otherville)".to_owned();
    let rows = [elsewhere, own];
    let kept: Vec<&Candidate<Register>> = rows.iter().collect();
    assert!(own_commune(&kept).is_none());
    assert_eq!(former_commune_of("Ost (Ayzac-Ost)"), Some("Ayzac-Ost"));
    assert_eq!(former_commune_of("Exampleville"), None);
}

/// A row whose document type cell, read before its acts, names a table is
/// a table: a register citation of one of its kinds keeps the register.
#[test]
fn a_document_type_naming_a_table_rules_the_row_out_for_a_register() {
    let row = |document: &str, acts: &str| {
        format!(
            "<tr class=\"resultat_container\"><td><span data-champ=\"type_documents\">{document}</span></td>\
             <td><span data-champ=\"intitule\">{acts}</span></td></tr>"
        )
    };
    let answer = serde_json::json!({
        "resultats": {
            "results": [{ "refUnique": "arko_fiche_1" }, { "refUnique": "arko_fiche_2" }],
            "html": format!(
                "{}{}",
                row("Table alphabétique", "Naissances, mariages, décès."),
                row("Registre d'actes", "Décès."),
            ),
            "total": 2,
        }
    })
    .to_string();
    let cells: settings::Cells =
        serde_json::from_value(serde_json::json!({ "act": ["type_documents", "intitule"] }))
            .unwrap();
    let (rows, total) = page::search_rows(&answer, &cells).unwrap();
    assert_eq!(total, 2);
    let codes: Vec<Option<String>> = rows
        .iter()
        .map(|row| row.act.as_deref().and_then(page::act_code))
        .collect();
    assert_eq!(codes, [Some("TNMD".to_owned()), Some("D".to_owned())]);
    let cited = Act::Register(vec![crate::ActKind::Death]);
    let kept: Vec<bool> = codes
        .iter()
        .map(|code| platform::select::holds_act(code.as_deref(), &cited))
        .collect();
    assert_eq!(kept, [false, true]);
}

/// A microfilm of several registers, cited by each one's acts and period
/// as the portal's row lists them (`BMS+Tables 1770-1779, BMS 1780-1792`):
/// its call number and image count single it out.
#[test]
fn a_register_cited_by_its_composite_period_is_found() {
    let answer: &'static str = Box::leak(
        AD72_SEVERAL
            .replace("BMS 1765-1792", "BMS+Tables 1770-1779, BMS 1780-1792")
            .into_boxed_str(),
    );
    for title in [
        "AD72 - Exampleville - BMS+Tables - 1770-1779 - BMS - 1780-1792 - 1MI 999 R1 - vue 66g/113",
        "AD72 - Exampleville - BMS+Tables - 1770-1779 - BMS - 1780-1792 - 1 MI 999 R1 - vue 66g/113",
    ] {
        let (target, _) = embedded(title, answer);
        assert_eq!(
            opened_record(&target.unwrap()),
            "arko_fiche_0000000000b04",
            "{title}"
        );
    }
}
