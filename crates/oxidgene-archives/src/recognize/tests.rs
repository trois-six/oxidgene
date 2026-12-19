//! The recognizer over a corpus of fictitious citations written the ways
//! French genealogists write them: the classic description from the archive
//! down to the act, its short form, the normalized form, structured records
//! with the cited event, and portal addresses. Every locality, person and
//! call number is invented; the archives of the embedded catalogue are
//! public services, named as they are.

use std::cell::Cell;

use oxidgene_core::enums::{EventType, SpouseRole};
use oxidgene_core::types::FamilySpouse;

use super::*;
use crate::citation::{CitationGrammar, Side};
use crate::tests::Scripted;

/// A fictitious department with every kind of register, and a municipal
/// archive within it.
fn registry() -> ArchiveRegistry {
    let department = serde_json::json!({
        "id": "fr-ad99",
        "country": "FR",
        "level": "departmental",
        "name": "Archives départementales de l'Exampleshire",
        "jurisdiction": ["99"],
        "areas": ["Exampleshire", "Basse-Exampleshire"],
        "aliases": ["ADEX"],
        "citation_codes": ["AD99"],
        "website": "https://archives.example.org",
        "collections": [{
            "id": "parish-registers",
            "acts": ["B", "M", "S"],
            "period": [null, 1792],
            "platform": "scripted",
            "portal": { "outcome": "view" },
        }, {
            "id": "civil-status",
            "acts": ["N", "M", "D", "TD"],
            "period": [1793, null],
            "platform": "scripted",
            "portal": { "outcome": "view" },
        }, {
            "id": "series",
            "acts": ["RP", "RM", "CM", "TSA"],
            "platform": "scripted",
            "portal": { "outcome": "view" },
        }]
    })
    .to_string();
    let municipal = serde_json::json!({
        "id": "fr-am-exampleton",
        "country": "FR",
        "level": "municipal",
        "name": "Archives municipales d'Exampleton",
        "jurisdiction": ["99350"],
        "areas": ["Exampleton"],
        "citation_codes": ["AMEXT"],
        "website": "https://archives.exampleton.example",
        "collections": [{
            "id": "civil-status",
            "acts": ["N", "M", "D"],
            "platform": "scripted",
            "portal": { "outcome": "view" },
        }]
    })
    .to_string();
    ArchiveRegistry::new(
        &[("fr", department.as_str()), ("fr", municipal.as_str())],
        vec![Box::new(Scripted)],
    )
    .expect("a valid catalogue")
}

/// The parts a case expects, every one compared: an unnamed part is
/// expected absent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Parts {
    archive: String,
    act: Option<String>,
    locality: Option<String>,
    parish: Option<String>,
    year: Option<u16>,
    call_number: Option<String>,
    number: Option<u32>,
    /// `45`, `5d,6g`.
    views: Option<String>,
    view_count: Option<u16>,
    folio: Option<String>,
}

fn at(archive: &str) -> Parts {
    Parts {
        archive: archive.to_owned(),
        ..Parts::default()
    }
}

impl Parts {
    fn act(mut self, act: &str) -> Self {
        self.act = Some(act.to_owned());
        self
    }
    fn locality(mut self, locality: &str) -> Self {
        self.locality = Some(locality.to_owned());
        self
    }
    fn parish(mut self, parish: &str) -> Self {
        self.parish = Some(parish.to_owned());
        self
    }
    fn year(mut self, year: u16) -> Self {
        self.year = Some(year);
        self
    }
    fn call(mut self, call_number: &str) -> Self {
        self.call_number = Some(call_number.to_owned());
        self
    }
    fn number(mut self, number: u32) -> Self {
        self.number = Some(number);
        self
    }
    fn views(mut self, views: &str) -> Self {
        self.views = Some(views.to_owned());
        self
    }
    fn of(mut self, count: u16) -> Self {
        self.view_count = Some(count);
        self
    }
    fn folio(mut self, folio: &str) -> Self {
        self.folio = Some(folio.to_owned());
        self
    }

    fn from(recognition: &Recognition<'_>) -> Self {
        let found = &recognition.found;
        let views = (!found.views.is_empty()).then(|| {
            found
                .views
                .iter()
                .map(|view| {
                    let side = match view.side {
                        Some(Side::Right) => "d",
                        Some(Side::Left) => "g",
                        None => "",
                    };
                    format!("{}{side}", view.view)
                })
                .collect::<Vec<_>>()
                .join(",")
        });
        Self {
            archive: recognition.archive.id.clone(),
            act: found.act.as_ref().map(ToString::to_string),
            locality: found.locality.clone(),
            parish: found.parish.clone(),
            year: found.year,
            call_number: found
                .call_number
                .as_ref()
                .map(|call| call.as_str().to_owned()),
            number: found.number,
            views,
            view_count: found.view_count,
            folio: found.folio.clone(),
        }
    }
}

fn title(title: &str) -> CitationEvidence {
    CitationEvidence {
        title: title.to_owned(),
        ..CitationEvidence::default()
    }
}

fn recognized(registry: &ArchiveRegistry, evidence: &CitationEvidence) -> Parts {
    let recognition = registry
        .recognize(evidence, None, None)
        .unwrap_or_else(|error| panic!("{error:?}: {evidence:?}"));
    Parts::from(&recognition)
}

/// Runs a corpus of titles, returning how many cases it held.
fn corpus(registry: &ArchiveRegistry, cases: &[(&str, Parts)]) -> usize {
    for (text, expected) in cases {
        assert_eq!(&recognized(registry, &title(text)), expected, "{text}");
    }
    cases.len()
}

const AD99: &str = "fr-ad99";

#[test]
fn reads_the_classic_description_from_the_archive_to_the_act() {
    let cases = [
        (
            "AD99, état civil de Exampleville, naissances 1872, cote 4E 1234, vue 45/200, acte n° 312",
            at(AD99)
                .act("N")
                .locality("Exampleville")
                .year(1872)
                .call("4E 1234")
                .views("45")
                .of(200)
                .number(312),
        ),
        (
            "Archives départementales de l'Exampleshire, état civil de Exampleville, naissances 1872, \
             cote 4E 1234, vue 45/200, acte n° 312",
            at(AD99)
                .act("N")
                .locality("Exampleville")
                .year(1872)
                .call("4E 1234")
                .views("45")
                .of(200)
                .number(312),
        ),
        (
            "AD99, GG 45, BMS de Saint-Exemple 1745-1760, f° 23 v°, baptême du 12/03/1752",
            at(AD99)
                .act("B")
                .locality("Saint-Exemple")
                .year(1745)
                .call("GG 45")
                .folio("f° 23 v°"),
        ),
        (
            "Arch. dép. Exampleshire, état civil, Exampleville, décès 1901, vue 12",
            at(AD99)
                .act("D")
                .locality("Exampleville")
                .year(1901)
                .views("12"),
        ),
        (
            "AD 99, registres paroissiaux de Saint-Exemple, mariages 1750-1759, vue 102/180",
            at(AD99)
                .act("M")
                .locality("Saint-Exemple")
                .year(1750)
                .views("102")
                .of(180),
        ),
        (
            "Archives départementales de l'Exampleshire (AD99), 3 E 45/12, Exampleville, sépultures 1712, f° 4 r°",
            at(AD99)
                .act("S")
                .locality("Exampleville")
                .year(1712)
                .call("3 E 45/12")
                .folio("f° 4 r°"),
        ),
        (
            "A.D. 99 - Exampleville - mariage du 3 février 1823 - vue 7",
            at(AD99)
                .act("M")
                .locality("Exampleville")
                .year(1823)
                .views("7"),
        ),
        (
            "AD99, tables décennales de Exampleville 1873-1882, vue 5",
            at(AD99)
                .act("TD")
                .locality("Exampleville")
                .year(1873)
                .views("5"),
        ),
        (
            "AD99, Exampleville, publications de mariage 1850, vue 9",
            at(AD99)
                .act("P")
                .locality("Exampleville")
                .year(1850)
                .views("9"),
        ),
        (
            "Archives de l'Exampleshire, Exampleville, BMS 1700-1710, image 33",
            at(AD99)
                .act("BMS")
                .locality("Exampleville")
                .year(1700)
                .views("33"),
        ),
        (
            "AD99, état civil de Saint-Exemple-sur-Loire, naissances, 1880, acte 26, vue 5d/13",
            at(AD99)
                .act("N")
                .locality("Saint-Exemple-sur-Loire")
                .year(1880)
                .number(26)
                .views("5d")
                .of(13),
        ),
        (
            "AD99, NMD 1802-1812, Exampleville, vue 210",
            at(AD99)
                .act("NMD")
                .locality("Exampleville")
                .year(1802)
                .views("210"),
        ),
        (
            "AD99, état civil, Exampleville, naissances an XII, vue 14",
            at(AD99)
                .act("N")
                .locality("Exampleville")
                .year(1803)
                .views("14"),
        ),
        (
            "AD99, paroisse Saint-Exemple, Exampleville, baptêmes 1689, vue 3",
            at(AD99)
                .act("B")
                .locality("Exampleville")
                .parish("Saint-Exemple")
                .year(1689)
                .views("3"),
        ),
        (
            "AD99 ; Exampleville ; décès ; 1915 ; vue 88 sur 120",
            at(AD99)
                .act("D")
                .locality("Exampleville")
                .year(1915)
                .views("88")
                .of(120),
        ),
        (
            "Arch. dép. de l'Exampleshire, cote 2 E 1745, registre paroissial de Exampleville, 1745, p. 12",
            at(AD99)
                .locality("Exampleville")
                .year(1745)
                .call("2 E 1745")
                .folio("p. 12"),
        ),
        (
            "AD99. Naissance de Exampleville, 1854, n° 41, vue 12/48",
            at(AD99)
                .act("N")
                .locality("Exampleville")
                .year(1854)
                .number(41)
                .views("12")
                .of(48),
        ),
        (
            "Archives départementales de la Basse-Exampleshire, Exampleville, décès 1840",
            at(AD99).act("D").locality("Exampleville").year(1840),
        ),
        (
            "AD99, Exampleville, mariages 1793-1794, cote 4 E 12, vue 30",
            at(AD99)
                .act("M")
                .locality("Exampleville")
                .year(1793)
                .call("4 E 12")
                .views("30"),
        ),
        (
            "AD99, état civil de Exampleville, décès 1880 à 1889, vue 77",
            at(AD99)
                .act("D")
                .locality("Exampleville")
                .year(1880)
                .views("77"),
        ),
        (
            "AD99, Exampleville, naissances 1890 – 1899, vue 15",
            at(AD99)
                .act("N")
                .locality("Exampleville")
                .year(1890)
                .views("15"),
        ),
        (
            "Archives départementales de l'Exampleshire, registres d'état civil, commune de Exampleville, \
             décès, 1911, acte n°7",
            at(AD99)
                .act("D")
                .locality("Exampleville")
                .year(1911)
                .number(7),
        ),
        (
            "ADEX, Exampleville, baptêmes et sépultures 1701, vue 2",
            at(AD99)
                .act("BS")
                .locality("Exampleville")
                .year(1701)
                .views("2"),
        ),
        (
            "AD99, acte de naissance de Exampleville, 1er mars 1861, v. 52",
            at(AD99)
                .act("N")
                .locality("Exampleville")
                .year(1861)
                .views("52"),
        ),
        (
            "AD99 : état civil d'Exampleville (naissances, 1871-1880), vue 101 sur 412",
            at(AD99)
                .act("N")
                .locality("Exampleville")
                .year(1871)
                .views("101")
                .of(412),
        ),
        (
            "\"AD99\", \"Exampleville\", \"Décès\", \"1899\", \"Vue 12/80\"",
            at(AD99)
                .act("D")
                .locality("Exampleville")
                .year(1899)
                .views("12")
                .of(80),
        ),
        (
            "AD99, Exampleville, registres paroissiaux 1680-1700, sépulture du 4 juin 1690, vues 40-41/220",
            at(AD99)
                .act("S")
                .locality("Exampleville")
                .year(1680)
                .views("40,41")
                .of(220),
        ),
        (
            "Archives départementales de l'Exampleshire, Exampleville, mariages, 1820, 4 E 12/3, vue 6g",
            at(AD99)
                .act("M")
                .locality("Exampleville")
                .year(1820)
                .call("4 E 12/3")
                .views("6g"),
        ),
        (
            "AD99 | Exampleville | TD 1853-1862 | vue 4",
            at(AD99)
                .act("TD")
                .locality("Exampleville")
                .year(1853)
                .views("4"),
        ),
        (
            "AD99, Saint-Exemple-de-la-Forêt, décès 1871, n°3",
            at(AD99)
                .act("D")
                .locality("Saint-Exemple-de-la-Forêt")
                .year(1871)
                .number(3),
        ),
    ];
    assert_eq!(corpus(&registry(), &cases), 30);
}

#[test]
fn reads_the_short_form() {
    let cases = [
        (
            "AD99, 4E 1234, v. 45, n° 312",
            at(AD99).call("4E 1234").views("45").number(312),
        ),
        (
            "AD99, 4E 1234, v. 45/200",
            at(AD99).call("4E 1234").views("45").of(200),
        ),
        (
            "AD99, 1 Mi 456, vue 12",
            at(AD99).call("1 Mi 456").views("12"),
        ),
        ("AD99 4E1234 v.45", at(AD99).views("45")),
        (
            "AD99, Exampleville, N 1877, v. 5",
            at(AD99)
                .act("N")
                .locality("Exampleville")
                .year(1877)
                .views("5"),
        ),
        (
            "AD99, Exampleville, B 1702",
            at(AD99).act("B").locality("Exampleville").year(1702),
        ),
        (
            "AD99, Exampleville, BMS 1650-1699",
            at(AD99).act("BMS").locality("Exampleville").year(1650),
        ),
        (
            "AD99, Exampleville, D 1880, n° 4",
            at(AD99)
                .act("D")
                .locality("Exampleville")
                .year(1880)
                .number(4),
        ),
        (
            "AD99, Exampleville, 1872",
            at(AD99).locality("Exampleville").year(1872),
        ),
        ("AD99, f° 12 r°", at(AD99).folio("f° 12 r°")),
        (
            "AD99, 3E73/14, 579/833",
            at(AD99).call("3E73/14").views("579").of(833),
        ),
        (
            "AD99, Exampleville, naiss. 1888, v. 7",
            at(AD99)
                .act("N")
                .locality("Exampleville")
                .year(1888)
                .views("7"),
        ),
        (
            "AD99, Exampleville, sép. 1730",
            at(AD99).act("S").locality("Exampleville").year(1730),
        ),
        (
            "AD99, Exampleville, bapt. 1730, fol. 3",
            at(AD99)
                .act("B")
                .locality("Exampleville")
                .year(1730)
                .folio("fol. 3"),
        ),
    ];
    assert_eq!(corpus(&registry(), &cases), 14);
}

#[test]
fn reads_series_in_words() {
    let cases = [
        (
            "AD99, 6M 123, recensement de Exampleville 1896, vue 34, ménage n° 56",
            at(AD99)
                .act("RP")
                .locality("Exampleville")
                .year(1896)
                .call("6M 123")
                .views("34"),
        ),
        (
            "AD99, 1R 456, classe 1905, bureau de Exampleville, matricule n° 789",
            at(AD99)
                .act("RM")
                .locality("Exampleville")
                .year(1905)
                .call("1R 456")
                .number(789),
        ),
        (
            "AD99, recensement de population, Exampleville, 1906, vue 23",
            at(AD99)
                .act("RP")
                .locality("Exampleville")
                .year(1906)
                .views("23"),
        ),
        (
            "AD99, liste nominative de Exampleville, 1872, maison n° 12",
            at(AD99).act("RP").locality("Exampleville").year(1872),
        ),
        (
            "AD99, registres matricules, classe 1912, bureau de Exampleville, matricule 1234, vue 400/800",
            at(AD99)
                .act("RM")
                .locality("Exampleville")
                .year(1912)
                .number(1234)
                .views("400")
                .of(800),
        ),
        (
            "AD99, 1 R 1201, registre matricule, classe 1890",
            at(AD99).act("RM").year(1890).call("1 R 1201"),
        ),
        (
            "AD99, tables des successions et absences, bureau de Exampleville, 1850-1860, vue 13/159",
            at(AD99)
                .act("TSA")
                .locality("Exampleville")
                .year(1850)
                .views("13")
                .of(159),
        ),
        (
            "AD99, tirage au sort, classe 1855, Exampleville",
            at(AD99).act("CM").locality("Exampleville").year(1855),
        ),
        (
            "AD99, conscrits de l'an XIII, Exampleville",
            at(AD99).act("CM").locality("Exampleville").year(1804),
        ),
        (
            "Archives départementales de l'Exampleshire, dénombrement de Exampleville, 1836, vue 8",
            at(AD99)
                .act("RP")
                .locality("Exampleville")
                .year(1836)
                .views("8"),
        ),
    ];
    assert_eq!(corpus(&registry(), &cases), 10);
}

/// The normalized titles the strict grammar reads, with their pages.
const NORMALIZED: &[(&str, Option<&str>)] = &[
    (
        "AD99 - Exampleville - (aucun) - N - 1877 - 3E1/2 - acte 26 - vue 5d/13",
        None,
    ),
    (
        "AD99 - Example - Part - Saint-Example - B - 1791 - 3E1/2 - acte 4 - vue 3g/12",
        None,
    ),
    (
        "AD99 - Exampleville - (aucun) - N - 1877 - 3E1/2",
        Some("acte 26 - vue 5d/13"),
    ),
    ("AD99 - Exampleville - (aucun) - TD - 1803", None),
    ("AD99 - Exampleville - (aucun) - D - an XII", None),
    (
        "AD99 - Exampleville - (aucun) - M - 1850 - vue 4-6/13",
        None,
    ),
    ("AD99 - Exampleville - (aucun) - NPMD - 1877", None),
    (
        "AD99 - Exampleville - Recensement - 1872 - 6 M 999 - vue 12g/40",
        None,
    ),
    (
        "AD99 - Exampleville - Registres matricules - 1898 - 1 R 9999 - 348 - 579/833",
        None,
    ),
    (
        "AD99 - Registres matricules des classes 1859 à 1940 - 1871 - 1 R 9999 - vue 181/196",
        None,
    ),
    (
        "AD99 - Exampleville - Tables des successions et absences - 1897-1898 - Q_NUM_EXA_50 - vue 13/159",
        None,
    ),
    ("AD99 - Exampleville - Conscrits militaires - 1897", None),
];

#[test]
fn reads_the_normalized_form_exactly_as_the_strict_grammar() {
    let registry = registry();
    for (text, page) in NORMALIZED {
        let evidence = CitationEvidence {
            page: page.map(str::to_owned),
            ..title(text)
        };
        let recognition = registry.recognize(&evidence, None, None).expect(text);
        let strict = CitationParts::parse(&cited_text(text, *page), &CitationGrammar::default())
            .expect("a normalized citation");
        assert_eq!(recognition.citation(), Some(strict), "{text}");
        assert_eq!(recognition.signal(Part::Archive), Some(Signal::Normalized));
        assert_eq!(
            recognition.signal(Part::Act),
            Some(Signal::Normalized),
            "{text}"
        );
    }
    // An archive the catalogue does not list, and a table no collection
    // holds.
    for text in [
        "AD67 - Exampleville - (aucun) - N - 1877",
        "AD99 - Exampleville - (aucun) - TB - 1750",
    ] {
        assert_eq!(
            registry.recognize(&title(text), None, None),
            Err(Unrecognized::NoAdapter),
            "{text}"
        );
    }
}

fn birth(year: u16, place: &str) -> CitedEvent {
    CitedEvent {
        date: None,
        event_type: EventType::Birth,
        year: Some(year),
        place: Some(place.to_owned()),
        agency: None,
    }
}

fn held(name: &str, call_number: Option<&str>) -> HeldAt {
    HeldAt {
        name: name.to_owned(),
        call_number: call_number.map(str::to_owned),
        website: None,
    }
}

#[test]
fn reads_structured_records_and_the_cited_event() {
    let registry = registry();
    let event = |event_type, year, place: &str| CitedEvent {
        date: None,
        event_type,
        year,
        place: Some(place.to_owned()),
        agency: None,
    };
    let cases = [
        // The register as the source, the archive and its call number on
        // the repository, the act and view in the page, the rest on the
        // event.
        (
            CitationEvidence {
                page: Some("vue 45, acte 312".to_owned()),
                repositories: vec![held(
                    "Archives départementales de l'Exampleshire",
                    Some("4 E 1234"),
                )],
                event: Some(birth(1872, "Exampleville, Exampleshire, France")),
                ..title("Registres paroissiaux et d'état civil")
            },
            at(AD99)
                .act("N")
                .locality("Exampleville")
                .year(1872)
                .call("4 E 1234")
                .views("45")
                .number(312),
        ),
        (
            CitationEvidence {
                page: Some("f° 23".to_owned()),
                repositories: vec![held("AD99", None)],
                event: Some(event(EventType::Death, Some(1885), "Exampleville")),
                ..title("État civil de Exampleville")
            },
            at(AD99)
                .act("D")
                .locality("Exampleville")
                .year(1885)
                .folio("f° 23"),
        ),
        // A birth in a parish register is a baptism; a death before civil
        // registration a burial.
        (
            CitationEvidence {
                event: Some(birth(1752, "Exampleville, Exampleshire")),
                ..title("AD99, registres paroissiaux de Exampleville, 1750-1760, vue 12")
            },
            at(AD99)
                .act("B")
                .locality("Exampleville")
                .year(1750)
                .views("12"),
        ),
        (
            CitationEvidence {
                repositories: vec![held("Archives de l'Exampleshire", None)],
                event: Some(event(EventType::Death, Some(1760), "Exampleville")),
                ..title("Registres")
            },
            at(AD99).act("S").locality("Exampleville").year(1760),
        ),
        // A GEDCOM-shaped source: the locality in the title, the period and
        // view in the page.
        (
            CitationEvidence {
                page: Some("1801-1802, vue 210/350".to_owned()),
                repositories: vec![held(
                    "Archives départementales de l'Exampleshire",
                    Some("3 E 12/4"),
                )],
                event: Some(event(
                    EventType::Marriage,
                    Some(1801),
                    "Exampleville, Exampleshire",
                )),
                ..title("Exampleville, Registres paroissiaux et d'état civil")
            },
            at(AD99)
                .act("M")
                .locality("Exampleville")
                .year(1801)
                .call("3 E 12/4")
                .views("210")
                .of(350),
        ),
        // A source held at an archive, cited for an event its registers
        // record.
        (
            CitationEvidence {
                repositories: vec![held("AD99", None)],
                event: Some(birth(1890, "Exampleville")),
                ..title("Notes de famille")
            },
            at(AD99).act("N").locality("Exampleville").year(1890),
        ),
        // The call number of the archive's link, not another repository's.
        (
            CitationEvidence {
                repositories: vec![
                    held("Société généalogique d'Exemple", Some("BIB-12")),
                    held("AD99", Some("4 E 9")),
                ],
                event: Some(birth(1890, "Exampleville")),
                ..title("État civil")
            },
            at(AD99)
                .act("N")
                .locality("Exampleville")
                .year(1890)
                .call("4 E 9"),
        ),
        // The parish from the event's agency.
        (
            CitationEvidence {
                event: Some(CitedEvent {
                    agency: Some("Paroisse Saint-Exemple".to_owned()),
                    ..event(EventType::Baptism, Some(1700), "Exampleville, Exampleshire")
                }),
                repositories: vec![held("AD99", None)],
                ..title("Registres paroissiaux")
            },
            at(AD99)
                .act("B")
                .locality("Exampleville")
                .parish("Saint-Exemple")
                .year(1700),
        ),
        // The archive from a repository's website.
        (
            CitationEvidence {
                repositories: vec![HeldAt {
                    website: Some("https://archives.example.org/".to_owned()),
                    ..held("Archives", None)
                }],
                event: Some(birth(1880, "Exampleville")),
                ..title("État civil")
            },
            at(AD99).act("N").locality("Exampleville").year(1880),
        ),
        // A municipal archive serves its commune.
        (
            CitationEvidence {
                page: Some("vue 3".to_owned()),
                ..title("Archives municipales d'Exampleton, naissances 1890")
            },
            at("fr-am-exampleton")
                .act("N")
                .locality("Exampleton")
                .year(1890)
                .views("3"),
        ),
        (
            CitationEvidence {
                event: Some(birth(1890, "Exampleton, 99350")),
                ..title("AMEXT, état civil, acte n° 12")
            },
            at("fr-am-exampleton")
                .act("N")
                .locality("Exampleton")
                .year(1890)
                .number(12),
        ),
    ];
    for (evidence, expected) in &cases {
        assert_eq!(&recognized(&registry, evidence), expected, "{evidence:?}");
    }
    assert_eq!(cases.len(), 11);
}

#[test]
fn each_part_keeps_its_signal() {
    let registry = registry();
    let evidence = CitationEvidence {
        page: Some("vue 45, acte 312".to_owned()),
        repositories: vec![held(
            "Archives départementales de l'Exampleshire",
            Some("4 E 1234"),
        )],
        event: Some(birth(1872, "Exampleville, Exampleshire, France")),
        ..title("Registres paroissiaux et d'état civil")
    };
    let recognition = registry.recognize(&evidence, None, None).unwrap();
    for (part, signal) in [
        (Part::Archive, Signal::Record),
        (Part::CallNumber, Signal::Record),
        (Part::Views, Signal::Words),
        (Part::Number, Signal::Words),
        (Part::Act, Signal::Event),
        (Part::Year, Signal::Event),
        (Part::Locality, Signal::Event),
    ] {
        assert_eq!(recognition.signal(part), Some(signal), "{part:?}");
    }
    assert_eq!(recognition.signal(Part::Folio), None);
    assert!(recognition.citation().is_some());
    assert!(recognition.missing().is_empty());

    // The words win over the event for what they say.
    let evidence = CitationEvidence {
        event: Some(birth(1752, "Le Bourg, Exampleville")),
        ..title("AD99, BMS de Saint-Exemple 1745-1760, baptême du 12/03/1752")
    };
    let recognition = registry.recognize(&evidence, None, None).unwrap();
    assert_eq!(recognition.found.locality.as_deref(), Some("Saint-Exemple"));
    assert_eq!(recognition.signal(Part::Locality), Some(Signal::Words));
    assert_eq!(recognition.found.year, Some(1745));
    assert_eq!(recognition.found.period.as_deref(), Some("1745-1760"));
}

#[test]
fn a_portal_address_is_opened_as_it_is() {
    let registry = registry();
    let cases = [
        (
            CitationEvidence {
                page: Some("https://archives.example.org/ark:/99999/a011234/v0045".to_owned()),
                ..title("Acte de naissance")
            },
            Some("https://archives.example.org/ark:/99999/a011234/v0045"),
        ),
        (
            CitationEvidence {
                urls: vec!["https://archives.example.org/viewer?id=12&view=4".to_owned()],
                ..title("Naissance")
            },
            Some("https://archives.example.org/viewer?id=12&view=4"),
        ),
        (
            title("Voir https://archives.example.org/ark:/99999/a2 (vue 4)."),
            Some("https://archives.example.org/ark:/99999/a2"),
        ),
        // The home page names the archive, not a register.
        (
            CitationEvidence {
                page: Some("https://archives.example.org/".to_owned()),
                ..title("État civil de Exampleville, naissances 1872")
            },
            None,
        ),
        // The address wins over the normalized form, whose parts remain.
        (
            CitationEvidence {
                text: Some("Lien : https://archives.example.org/ark:/99999/a3".to_owned()),
                ..title("AD99 - Exampleville - (aucun) - N - 1877 - vue 5/13")
            },
            Some("https://archives.example.org/ark:/99999/a3"),
        ),
        (
            title("https://archives.exampleton.example/registre/12"),
            Some("https://archives.exampleton.example/registre/12"),
        ),
    ];
    for (evidence, address) in &cases {
        let recognition = registry
            .recognize(evidence, None, None)
            .unwrap_or_else(|error| panic!("{error:?}: {evidence:?}"));
        assert_eq!(recognition.address.as_deref(), *address, "{evidence:?}");
        assert_eq!(recognition.signal(Part::Archive), Some(Signal::Address));
    }
    let recognition = registry.recognize(&cases[4].0, None, None).unwrap();
    assert_eq!(recognition.found.locality.as_deref(), Some("Exampleville"));
    assert_eq!(recognition.signal(Part::Locality), Some(Signal::Normalized));
    let recognition = registry.recognize(&cases[5].0, None, None).unwrap();
    assert_eq!(recognition.archive.id, "fr-am-exampleton");

    // An address of no catalogued portal names no archive.
    assert_eq!(
        registry.recognize(&title("https://www.example.com/registre/12"), None, None),
        Err(Unrecognized::NotACitation)
    );
}

#[test]
fn refuses_what_names_no_catalogued_register() {
    let registry = registry();
    for (evidence, outcome) in [
        (title("Fictitious register"), Unrecognized::NotACitation),
        (
            title("Le Petit Exemple, journal, 1890"),
            Unrecognized::NotACitation,
        ),
        (title("Recensement 1896, vue 4"), Unrecognized::NotACitation),
        (
            title("Archives départementales de l'Imaginaire, état civil de Exampleville"),
            Unrecognized::NoAdapter,
        ),
        (
            title("AD67, état civil de Exampleville, naissances 1872"),
            Unrecognized::NoAdapter,
        ),
        (
            title("AD99, table des baptêmes de Exampleville 1750"),
            Unrecognized::NoAdapter,
        ),
        // A repository of the archive, but nothing cites a register.
        (
            CitationEvidence {
                repositories: vec![held("AD99", None)],
                event: Some(CitedEvent {
                    date: None,
                    event_type: EventType::Occupation,
                    year: Some(1890),
                    place: Some("Exampleville".to_owned()),
                    agency: None,
                }),
                ..title("Notes de famille")
            },
            Unrecognized::NotACitation,
        ),
        // A place in the archive's area, but nothing cites a register.
        (
            CitationEvidence {
                event: Some(CitedEvent {
                    date: None,
                    event_type: EventType::Occupation,
                    year: None,
                    place: Some("Exampleville, Exampleshire".to_owned()),
                    agency: None,
                }),
                ..title("Annuaire du commerce")
            },
            Unrecognized::NotACitation,
        ),
    ] {
        assert_eq!(
            registry.recognize(&evidence, None, None),
            Err(outcome),
            "{evidence:?}"
        );
    }

    // A transcription's names are the act's people, not the register's
    // locality.
    let evidence = CitationEvidence {
        text: Some("Jean Exemple, fils de Pierre Exemple et de Marie Exemple".to_owned()),
        ..title("AD99, naissances 1872")
    };
    let recognition = registry.recognize(&evidence, None, None).unwrap();
    assert_eq!(recognition.found.locality, None);
    assert_eq!(recognition.missing(), [Part::Locality]);
}

#[test]
fn a_kind_of_document_nobody_holds_is_no_link() {
    let registry = registry();
    for text in [
        "AD99 - Exampleville - Registres d’écrou des condamnés 27 octobre 1853-14 juin 1855 - 2Y2 26 - vue 165g/226",
        "AD99, Exampleville, Registre d'entrées de l'hôpital, 1880, vue 12",
        "AD99, Exampleville, Minutes notariales 1750-1760, vue 3",
        "AD99, Exampleville, Matrice cadastrale, vue 8",
        "AD99, Hypothèques, Exampleville, 1820",
        "AD99, Exampleville, Répertoire des actes, 1810",
        "AD99, Exampleville, registres d'écrou, vue 4",
        // A notary's deed, whatever act it records.
        "AD99 - Exampleville - Contrat de Mariage - 1726-1727 - 3 E 999/64 - vue 255/591",
    ] {
        // The event's kind never stands in for the unknown one.
        let evidence = CitationEvidence {
            event: Some(birth(1853, "Exampleville")),
            ..title(text)
        };
        assert_eq!(
            registry.recognize(&evidence, None, None),
            Err(Unrecognized::NoAdapter),
            "{text}"
        );
    }
    // The reader's own kind overrides the words.
    let supplied = SuppliedParts {
        act: Some(Act::from_code("N").unwrap()),
        ..SuppliedParts::default()
    };
    assert!(
        registry
            .recognize(
                &title("AD99, Exampleville, Matrice cadastrale"),
                Some(&supplied),
                None
            )
            .is_ok()
    );
}

#[test]
fn free_fields_and_known_kinds_are_not_refused() {
    let registry = registry();
    for text in [
        "AD99, Canton est, collection communale, vue 4",
        "AD99, Exampleville, registre, 1872, vue 4",
        "AD99, Exampleville, registre des naissances 1872, vue 4",
        "AD99, registre de l'état civil de Exampleville, 1872",
        "AD99, registres de Exampleville, 1872",
        "AD99, 4E 1234, v. 45, n° 312",
    ] {
        assert!(
            registry.recognize(&title(text), None, None).is_ok(),
            "{text}"
        );
    }
    // Archive known, act missing: still the dialog's case.
    let recognition = registry
        .recognize(&title("AD99, Exampleville, Canton est, vue 4"), None, None)
        .unwrap();
    assert_eq!(recognition.missing(), [Part::Act]);
}

#[test]
fn an_incomplete_citation_says_what_is_missing() {
    let registry = registry();
    let recognition = registry
        .recognize(&title("AD99, 4E 1234, v. 45, n° 312"), None, None)
        .unwrap();
    assert_eq!(recognition.missing(), [Part::Act, Part::Locality]);
    assert_eq!(recognition.citation(), None);

    // A series needs no locality.
    let recognition = registry
        .recognize(&title("AD99, registre matricule, classe 1890"), None, None)
        .unwrap();
    assert!(recognition.missing().is_empty());
    assert_eq!(recognition.citation().unwrap().locality, "");
}

#[test]
fn the_reader_completes_a_citation_and_may_keep_what_they_wrote() {
    let registry = registry();
    let evidence = CitationEvidence {
        page: Some("v. 45, n° 312".to_owned()),
        ..title("AD99, 4E 1234")
    };
    let supplied = SuppliedParts {
        locality: Some(" Exampleville ".to_owned()),
        act: Act::from_code("N"),
        year: Some(1872),
        view: None,
    };
    let archive = &registry.archives()[0];
    assert_eq!(supplied.validate(archive), Ok(()));
    let recognition = registry
        .recognize(&evidence, Some(&supplied), None)
        .unwrap();
    assert_eq!(
        Parts::from(&recognition),
        at(AD99)
            .act("N")
            .locality("Exampleville")
            .year(1872)
            .call("4E 1234")
            .views("45")
            .number(312)
    );
    assert_eq!(recognition.signal(Part::Locality), Some(Signal::Reader));
    assert_eq!(recognition.signal(Part::Views), Some(Signal::Words));

    // Written into the page, the parts are read back without the reader.
    let written = recognition
        .written(&registry, "fr")
        .expect("parts to write");
    assert_eq!(written, "Exampleville, naissance 1872");
    let kept = CitationEvidence {
        page: Some(format!("v. 45, n° 312, {written}")),
        ..evidence.clone()
    };
    let again = registry.recognize(&kept, None, None).unwrap();
    assert_eq!(again.citation(), recognition.citation());

    // A view the reader names replaces the cited ones, keeping the count
    // and the side the citation gives it.
    let evidence = title("AD99, Exampleville, naissances 1872, vue 45d/200");
    let supplied = SuppliedParts {
        view: Some(45),
        ..SuppliedParts::default()
    };
    let recognition = registry
        .recognize(&evidence, Some(&supplied), None)
        .unwrap();
    assert_eq!(
        recognition.found.views,
        [CitedView {
            view: 45,
            side: Some(Side::Right)
        }]
    );
    assert_eq!(recognition.found.view_count, Some(200));
    let supplied = SuppliedParts {
        view: Some(46),
        ..SuppliedParts::default()
    };
    let recognition = registry
        .recognize(&evidence, Some(&supplied), None)
        .unwrap();
    assert_eq!(
        recognition.found.views,
        [CitedView {
            view: 46,
            side: None
        }]
    );
    assert_eq!(
        recognition.written(&registry, "fr").as_deref(),
        Some("vue 46")
    );

    // What a reader may not supply.
    for invalid in [
        SuppliedParts {
            locality: Some("  ".to_owned()),
            ..SuppliedParts::default()
        },
        SuppliedParts {
            locality: Some("x".repeat(201)),
            ..SuppliedParts::default()
        },
        SuppliedParts {
            act: Act::from_code("TB"),
            ..SuppliedParts::default()
        },
        SuppliedParts {
            year: Some(900),
            ..SuppliedParts::default()
        },
        SuppliedParts {
            view: Some(0),
            ..SuppliedParts::default()
        },
    ] {
        assert!(invalid.validate(archive).is_err(), "{invalid:?}");
    }
}

/// A place dictionary knowing a few fictitious places, counting its
/// lookups.
struct Places {
    lookups: Cell<usize>,
}

impl PlaceLookup for Places {
    fn areas(&self, names: &[String]) -> Vec<Vec<String>> {
        self.lookups.set(self.lookups.get() + 1);
        names
            .iter()
            .map(|name| match name.as_str() {
                "Exampleville" | "Exampleton" => {
                    vec!["Exampleshire".to_owned(), "Example Region".to_owned()]
                }
                "Saint-Exemple" => vec!["Othershire".to_owned()],
                _ => Vec::new(),
            })
            .collect()
    }

    /// `Ancienville` of the Exampleshire is today's `Exampleville`.
    fn other_names(&self, name: &str, areas: &[String]) -> Vec<String> {
        let within = areas.iter().any(|area| area == "Exampleshire");
        match name {
            "Ancienville" if within => vec!["Exampleville".to_owned()],
            _ => Vec::new(),
        }
    }
}

/// The other names the dictionary knows for the locality, within the
/// archive's areas, ride with the parts to resolve; without the
/// dictionary there are none.
#[test]
fn the_place_dictionary_gives_the_other_names_of_the_locality() {
    let registry = registry();
    let places = Places {
        lookups: Cell::new(0),
    };
    // A citation without the parish field, read from its words.
    let evidence = title("AD99 - Ancienville - N - 1903 - EXV 1E39 - acte 10 - vue 4d/201");
    let recognition = registry.recognize(&evidence, None, Some(&places)).unwrap();
    assert_eq!(
        Parts::from(&recognition),
        at(AD99)
            .act("N")
            .locality("Ancienville")
            .year(1903)
            .call("EXV 1E39")
            .number(10)
            .views("4d")
            .of(201)
    );
    assert_eq!(recognition.alternate_localities, ["Exampleville"]);
    let citation = recognition.citation().unwrap();
    assert_eq!(citation.locality, "Ancienville");
    assert_eq!(citation.alternate_localities, ["Exampleville"]);
    let recognition = registry.recognize(&evidence, None, None).unwrap();
    assert!(
        recognition
            .citation()
            .unwrap()
            .alternate_localities
            .is_empty()
    );
    // A locality the dictionary knows nothing else of.
    let evidence = title("AD99 - Exampleville - N - 1903 - vue 4d/201");
    let recognition = registry.recognize(&evidence, None, Some(&places)).unwrap();
    assert!(recognition.alternate_localities.is_empty());
}

#[test]
fn the_place_dictionary_tells_the_locality_from_a_parish_or_a_hamlet() {
    let registry = registry();
    let places = Places {
        lookups: Cell::new(0),
    };
    // Two names in the words: the one the dictionary knows in the
    // archive's area is the locality, the other the parish.
    let evidence = title("AD99, Saint-Exemple, Exampleville, BMS 1745-1760, vue 12");
    let recognition = registry.recognize(&evidence, None, Some(&places)).unwrap();
    assert_eq!(recognition.found.locality.as_deref(), Some("Exampleville"));
    assert_eq!(recognition.found.parish.as_deref(), Some("Saint-Exemple"));
    assert_eq!(recognition.signal(Part::Locality), Some(Signal::Words));
    assert!(recognition.confirmed_locality);
    assert_eq!(places.lookups.get(), 1);
    // Without the dictionary, the first.
    let recognition = registry.recognize(&evidence, None, None).unwrap();
    assert_eq!(recognition.found.locality.as_deref(), Some("Saint-Exemple"));
    assert!(!recognition.confirmed_locality);
}

#[test]
fn the_place_dictionary_reads_the_events_place_only_when_the_words_name_no_locality() {
    let registry = registry();
    let places = Places {
        lookups: Cell::new(0),
    };
    // No locality in the words: the event's place, its hamlet set aside.
    let evidence = CitationEvidence {
        event: Some(birth(1752, "Le Bourg, Exampleville, Exampleshire")),
        ..title("AD99, BMS 1745-1760, vue 12")
    };
    let recognition = registry.recognize(&evidence, None, Some(&places)).unwrap();
    assert_eq!(recognition.found.locality.as_deref(), Some("Exampleville"));
    assert_eq!(recognition.signal(Part::Locality), Some(Signal::Event));
    assert!(recognition.confirmed_locality);
    assert_eq!(places.lookups.get(), 1);
    let recognition = registry.recognize(&evidence, None, None).unwrap();
    assert_eq!(recognition.found.locality.as_deref(), Some("Le Bourg"));

    // The words' locality stands, whatever the event's place: a single
    // candidate is not looked up.
    let evidence = CitationEvidence {
        event: Some(birth(1752, "Exampleville, Exampleshire")),
        ..title("AD99, BMS de Saint-Exemple 1745-1760")
    };
    let recognition = registry.recognize(&evidence, None, Some(&places)).unwrap();
    assert_eq!(recognition.found.locality.as_deref(), Some("Saint-Exemple"));
    assert_eq!(recognition.signal(Part::Locality), Some(Signal::Words));
    assert_eq!(places.lookups.get(), 1);
}

fn death(year: u16, place: &str) -> CitedEvent {
    CitedEvent {
        date: None,
        event_type: EventType::Death,
        year: Some(year),
        place: Some(place.to_owned()),
        agency: None,
    }
}

/// A death cited from a register its text designates elsewhere than where
/// the death happened: the text's archive, locality, kinds and year stand,
/// and an archive the catalogue does not list leaves the citation without a
/// link — the event's place never designates another.
#[test]
fn an_archive_designated_in_the_text_wins_over_the_cited_event() {
    let registry = registry();
    let places = Places {
        lookups: Cell::new(0),
    };
    // The death happened in AD99's area.
    let elsewhere = death(1911, "Le Bourg, Exampleton, Exampleshire");
    let with = |text: &str| CitationEvidence {
        event: Some(elsewhere.clone()),
        ..title(text)
    };
    for evidence in [
        with("AD98 - Exampleville-sur-Example - NMD - 1911 - 2 E 9999 - acte 38 - vue 11g/52"),
        with("AD98 - Exampleville - (aucun) - NMD - 1911 - 2 E 9999 - acte 38 - vue 11g/52"),
        with("Archives départementales de l'Imaginaire, Exampleville, décès 1911"),
        CitationEvidence {
            repositories: vec![held(
                "Archives départementales de l'Imaginaire",
                Some("2 E 9999"),
            )],
            ..with("Registres d'état civil")
        },
        // Nothing designates an archive: the event's place does not either.
        with("Registres d'état civil, vue 11"),
        with("NMD 1911, acte 38"),
    ] {
        let expected = if evidence.title.starts_with("Registres d'état civil, vue")
            || evidence.title.starts_with("NMD")
        {
            Unrecognized::NotACitation
        } else {
            Unrecognized::NoAdapter
        };
        for lookup in [None, Some(&places as &dyn PlaceLookup)] {
            assert_eq!(
                registry.recognize(&evidence, None, lookup),
                Err(expected),
                "{evidence:?}"
            );
        }
    }

    // The same citation of a catalogued archive: the death narrows the
    // combined register to its deaths, and nothing else of the event wins.
    let evidence =
        with("AD99 - Exampleville-sur-Example - NMD - 1911 - 2 E 9999 - acte 38 - vue 11g/52");
    for lookup in [None, Some(&places as &dyn PlaceLookup)] {
        let recognition = registry.recognize(&evidence, None, lookup).unwrap();
        assert_eq!(
            Parts::from(&recognition),
            at(AD99)
                .act("D")
                .locality("Exampleville-sur-Example")
                .year(1911)
                .call("2 E 9999")
                .number(38)
                .views("11g")
                .of(52)
        );
        // The normalized form without its parish field.
        for part in [Part::Archive, Part::Locality, Part::Act, Part::Year] {
            assert_eq!(
                recognition.signal(part),
                Some(Signal::Normalized),
                "{part:?}"
            );
        }
    }
    // The event narrows a combined register to one of its own kinds only.
    for (event_type, act) in [
        (EventType::Birth, "N"),
        (EventType::Marriage, "M"),
        (EventType::Burial, "D"),
        (EventType::Occupation, "NMD"),
        (EventType::Baptism, "NMD"),
    ] {
        let evidence = CitationEvidence {
            event: Some(CitedEvent {
                event_type,
                ..elsewhere.clone()
            }),
            ..title("AD99, Exampleville, NMD 1911, vue 11")
        };
        let recognition = registry.recognize(&evidence, None, None).unwrap();
        assert_eq!(
            recognition.found.act.map(|act| act.to_string()).as_deref(),
            Some(act),
            "{event_type:?}"
        );
    }

    // With the embedded catalogue too: an uncatalogued department's code
    // never becomes the department where the death happened.
    let evidence = CitationEvidence {
        event: Some(death(
            1911,
            "Exampleton, 72181, Sarthe, Pays de la Loire, France",
        )),
        ..title("AD98 - Exampleville - NMD - 1911 - 2 E 9999 - acte 38 - vue 11g/52")
    };
    assert_eq!(
        ArchiveRegistry::embedded().recognize(&evidence, None, None),
        Err(Unrecognized::NoAdapter)
    );
}

#[test]
fn archives_of_the_embedded_catalogue_are_named_as_genealogists_write_them() {
    let registry = ArchiveRegistry::embedded();
    let cases = [
        (
            "Archives départementales de la Sarthe, état civil de Exampleville, naissances 1872, vue 45",
            at("fr-ad72")
                .act("N")
                .locality("Exampleville")
                .year(1872)
                .views("45"),
        ),
        (
            "AD 72, Exampleville, décès 1901",
            at("fr-ad72").act("D").locality("Exampleville").year(1901),
        ),
        (
            "AD72, Exampleville, BMS 1750",
            at("fr-ad72").act("BMS").locality("Exampleville").year(1750),
        ),
        (
            "ADLA, Exampleville, baptêmes 1702",
            at("fr-ad44").act("B").locality("Exampleville").year(1702),
        ),
        (
            "Archives départementales de la Loire-Inférieure, Exampleville, mariages 1850",
            at("fr-ad44").act("M").locality("Exampleville").year(1850),
        ),
        (
            "Arch. dép. Côte-d'Or, Exampleville, BMS 1750",
            at("fr-ad21").act("BMS").locality("Exampleville").year(1750),
        ),
        (
            "Archives d'Indre-et-Loire, Exampleville, sépultures 1720",
            at("fr-ad37").act("S").locality("Exampleville").year(1720),
        ),
        (
            "Arch. dép. du Pas-de-Calais, Exampleville, tables décennales 1883-1892",
            at("fr-ad62").act("TD").locality("Exampleville").year(1883),
        ),
        (
            "AD 37, Exampleville, naissances 1890",
            at("fr-ad37").act("N").locality("Exampleville").year(1890),
        ),
        (
            "Archives départementales de l'Ain, Exampleville, décès 1875",
            at("fr-ad01").act("D").locality("Exampleville").year(1875),
        ),
    ];
    assert_eq!(corpus(registry, &cases), 10);

    assert_eq!(
        registry.recognize(
            &title("AD98, état civil de Exampleville, naissances 1872"),
            None,
            None
        ),
        Err(Unrecognized::NoAdapter)
    );
    let evidence = CitationEvidence {
        event: Some(CitedEvent {
            date: None,
            event_type: EventType::Baptism,
            year: Some(1702),
            place: Some("Exampleville, 72181, Sarthe, Pays de la Loire, France".to_owned()),
            agency: None,
        }),
        ..title("Registres paroissiaux")
    };
    // The event's place designates no archive…
    assert_eq!(
        registry.recognize(&evidence, None, None),
        Err(Unrecognized::NotACitation)
    );
    // …but completes a citation that names one.
    let evidence = CitationEvidence {
        repositories: vec![held("Archives départementales de la Sarthe", None)],
        ..evidence
    };
    assert_eq!(
        recognized(registry, &evidence),
        at("fr-ad72").act("B").locality("Exampleville").year(1702)
    );
    let recognition = registry
        .recognize(
            &title("https://archives.sarthe.fr/archives-en-ligne/ark:/99999/a0000"),
            None,
            None,
        )
        .unwrap();
    assert_eq!(recognition.archive.id, "fr-ad72");
    assert!(recognition.address.is_some());
}

/// A French register cited in every interface language: the embedded
/// vocabularies are read together, whatever the archive's country.
#[test]
fn reads_a_citation_written_in_every_interface_language() {
    let registry = registry();
    let civil = |views: &str| {
        at(AD99)
            .act("N")
            .locality("Exampleville")
            .year(1872)
            .views(views)
            .number(312)
    };
    let cases = [
        (
            "AD99, civil registration of Exampleville, births 1872, image 45 of 200, entry 312",
            civil("45").of(200),
        ),
        (
            "AD99, Standesamt Exampleville, Geburten 1872, Bild 45 von 200, Nr. 312",
            civil("45").of(200),
        ),
        (
            "AD99, registro civil de Exampleville, nacimientos 1872, imagen 45, número 312",
            civil("45"),
        ),
        (
            "AD99, stato civile di Exampleville, atti di nascita 1872, immagine 45, n. 312",
            civil("45"),
        ),
        (
            "AD99, burgerlijke stand van Exampleville, geboorten 1872, scan 45 van 200, aktenummer 312",
            civil("45").of(200),
        ),
        (
            "AD99, akta stanu cywilnego w Exampleville, urodzenia 1872, skan 45 z 200, nr 312",
            civil("45").of(200),
        ),
        (
            "AD99, registo civil de Exampleville, nascimentos 1872, imagem 45, número 312",
            civil("45"),
        ),
        (
            "Departmental Archives of Exampleshire, Exampleville parish register, burials 1750, image 12, folio 4",
            at(AD99)
                .act("S")
                .locality("Exampleville")
                .year(1750)
                .views("12")
                .folio("folio 4"),
        ),
        (
            "AD99, Kirchenbuch Exampleville, Taufen 1750, Bild 12",
            at(AD99)
                .act("B")
                .locality("Exampleville")
                .year(1750)
                .views("12"),
        ),
        (
            "AD99, Exampleville, matrimonios 1750, imagen 12",
            at(AD99)
                .act("M")
                .locality("Exampleville")
                .year(1750)
                .views("12"),
        ),
        (
            "AD99, Exampleville, decessi 1880, immagine 7",
            at(AD99)
                .act("D")
                .locality("Exampleville")
                .year(1880)
                .views("7"),
        ),
        (
            "AD99, DTB Exampleville, begrafenissen 1750, scan 12",
            at(AD99)
                .act("S")
                .locality("Exampleville")
                .year(1750)
                .views("12"),
        ),
        (
            "AD99, księgi metrykalne Exampleville, chrzty 1750, skan 12",
            at(AD99)
                .act("B")
                .locality("Exampleville")
                .year(1750)
                .views("12"),
        ),
        (
            "AD99, Exampleville, recenseamento 1906, imagem 3",
            at(AD99)
                .act("RP")
                .locality("Exampleville")
                .year(1906)
                .views("3"),
        ),
    ];
    assert_eq!(corpus(&registry, &cases), 14);
}

/// The parts the reader supplies are written in the interface language, a
/// word that language lacks in the archive country's, and are read back.
#[test]
fn the_reader_s_parts_are_written_in_their_language() {
    let registry = registry();
    let evidence = CitationEvidence {
        page: Some("v. 45, n° 312".to_owned()),
        ..title("AD99, 4E 1234")
    };
    let supplied = SuppliedParts {
        locality: Some("Exampleville".to_owned()),
        act: Act::from_code("N"),
        year: Some(1872),
        view: Some(46),
    };
    let recognition = registry
        .recognize(&evidence, Some(&supplied), None)
        .unwrap();
    for (language, expected) in [
        ("en", "Exampleville, birth 1872, image 46"),
        ("en-GB", "Exampleville, birth 1872, image 46"),
        ("de", "Exampleville, Geburt 1872, Bild 46"),
        ("es", "Exampleville, nacimiento 1872, imagen 46"),
        ("it", "Exampleville, nascita 1872, immagine 46"),
        ("nl", "Exampleville, geboorte 1872, scan 46"),
        ("pl", "Exampleville, urodzenie 1872, skan 46"),
        ("pt-BR", "Exampleville, nascimento 1872, imagem 46"),
        ("fr", "Exampleville, naissance 1872, vue 46"),
        // A language without a vocabulary, a custom desktop locale:
        // the archive's country's.
        ("br", "Exampleville, naissance 1872, vue 46"),
    ] {
        let written = recognition
            .written(&registry, language)
            .unwrap_or_else(|| panic!("{language}: parts to write"));
        assert_eq!(written, expected, "{language}");
        let kept = CitationEvidence {
            page: Some(format!("n° 312, {written}")),
            ..evidence.clone()
        };
        let again = registry.recognize(&kept, None, None).unwrap();
        assert_eq!(again.citation(), recognition.citation(), "{language}");
    }

    // A word the reader's language lacks is the archive country's.
    let partial =
        Vocabulary::parse(r#"{"language": "xx", "acts": {"N": ["birth"]}}"#).expect("a vocabulary");
    let mixed = self::registry().with_vocabularies(
        crate::vocabulary::embedded()
            .into_iter()
            .filter(|vocabulary| vocabulary.language() == "fr")
            .chain([partial])
            .collect(),
    );
    let recognition = mixed.recognize(&evidence, Some(&supplied), None).unwrap();
    assert_eq!(
        recognition.written(&mixed, "xx").as_deref(),
        Some("Exampleville, birth 1872, vue 46")
    );
}

/// A language other than French, added as data: a test-only vocabulary and
/// a fictitious archive of a fictitious country.
#[test]
fn a_second_language_is_data() {
    let vocabulary = Vocabulary::parse(
        r#"{
            "language": "xx",
            "countries": ["ZZ"],
            "archives": { "regional": ["state archive"] },
            "acts": { "B": ["baptism"], "M": ["marriage"], "S": ["burial"] },
            "registers": { "parish": ["parish register"] },
            "views": ["image", "frame"],
            "view_counts": ["of"],
            "numbers": ["entry", "no."],
            "pages": ["p."],
            "places": ["of", "in"],
            "particles": ["upon", "on"],
            "ranges": ["to"]
        }"#,
    )
    .expect("a vocabulary");
    let archive = serde_json::json!({
        "id": "zz-sa-north",
        "country": "ZZ",
        "level": "regional",
        "name": "North Example State Archive",
        "areas": ["Northshire"],
        "citation_codes": ["NSA"],
        "website": "https://archive.north.example",
        "collections": [{
            "id": "parish-registers",
            "acts": ["B", "M", "S"],
            "platform": "scripted",
            "portal": { "outcome": "view" },
        }]
    })
    .to_string();
    let registry = ArchiveRegistry::new(&[("zz", archive.as_str())], vec![Box::new(Scripted)])
        .unwrap()
        .with_vocabularies(vec![vocabulary]);
    let cases = [
        (
            "State Archive of Northshire, Examplebury parish register, baptisms 1750 to 1760, image 45 of 200, entry 12",
            at("zz-sa-north")
                .act("B")
                .locality("Examplebury")
                .year(1750)
                .views("45")
                .of(200)
                .number(12),
        ),
        (
            "NSA; marriages in Newton-upon-Example, 1801; p. 4",
            at("zz-sa-north")
                .act("M")
                .locality("Newton-upon-Example")
                .year(1801)
                .folio("p. 4"),
        ),
    ];
    assert_eq!(corpus(&registry, &cases), 2);
    // French words mean nothing to it.
    let recognition = registry
        .recognize(&title("NSA, naissances 1872, vue 4"), None, None)
        .unwrap();
    assert_eq!(recognition.found.act, None);
    assert!(recognition.found.views.is_empty());
}

#[test]
fn reads_an_approximate_period_s_years() {
    let cases = [
        (
            "AD99 - Exampleville - TD - env 1792-1952 - 9NUM/8E99 - vue 5d/353",
            at(AD99)
                .act("TD")
                .locality("Exampleville")
                .year(1792)
                .call("9NUM/8E99")
                .views("5d")
                .of(353),
        ),
        (
            "AD99, Exampleville, BMS env. 1702, v. 5",
            at(AD99)
                .act("BMS")
                .locality("Exampleville")
                .year(1702)
                .views("5"),
        ),
        (
            "AD99, Exampleville, BMS Vers 1702",
            at(AD99).act("BMS").locality("Exampleville").year(1702),
        ),
        (
            "AD99, Exampleville, N ca 1880",
            at(AD99).act("N").locality("Exampleville").year(1880),
        ),
        (
            "AD99, Exampleville, N ~1880",
            at(AD99).act("N").locality("Exampleville").year(1880),
        ),
        // The word without a period is a name: a commune called so.
        (
            "AD99, Vers, BMS 1702",
            at(AD99).act("BMS").locality("Vers").year(1702),
        ),
    ];
    assert_eq!(corpus(&registry(), &cases), 6);
}

#[test]
fn reads_a_period_written_in_several_segments_or_ending_in_a_republican_year() {
    let registry = registry();
    for (text, parts, period) in [
        // The segments after the period that hold a period alone continue it.
        (
            "AD99 - Exampleville - Registres paroissiaux (Avant 1793) - Registre de mariages 1600 ; 1685-1775 - 3 E 999/4/1 - vue 65d/140",
            at(AD99)
                .act("M")
                .locality("Exampleville")
                .year(1600)
                .call("3 E 999/4/1")
                .views("65d")
                .of(140),
            "1600, 1685-1775",
        ),
        (
            "AD99, Exampleville, publications de mariages 1793-an III, an VII-1807, vue 19",
            at(AD99)
                .act("P")
                .locality("Exampleville")
                .year(1793)
                .views("19"),
            "1793-an III, an VII-1807",
        ),
        // A year glued to the Republican year's word, in any case.
        (
            "AD99 - Exampleville - Etat civil - Registre de décès 1793-An IV - 4 E 999/6 - vue 10g/28",
            at(AD99)
                .act("D")
                .locality("Exampleville")
                .year(1793)
                .call("4 E 999/6")
                .views("10g")
                .of(28),
            "1793-An IV",
        ),
        // A lone year after the register's period is its too, but a year
        // after a view is not.
        (
            "AD99, Exampleville, naissances 1872 ; 1875, vue 45",
            at(AD99)
                .act("N")
                .locality("Exampleville")
                .year(1872)
                .views("45"),
            "1872, 1875",
        ),
        (
            "AD99, Exampleville, naissances 1872, vue 45, 1873",
            at(AD99)
                .act("N")
                .locality("Exampleville")
                .year(1872)
                .views("45"),
            "1872",
        ),
    ] {
        let recognition = registry.recognize(&title(text), None, None).unwrap();
        assert_eq!(Parts::from(&recognition), parts, "{text}");
        assert_eq!(recognition.found.period.as_deref(), Some(period), "{text}");
    }
}

#[test]
fn reads_a_section_of_a_city_s_registers_as_its_parish() {
    let cases = [
        (
            "AD99 - Exampleville - D - 1893 - 3e section - 4 E 99993 - acte 520 - vue 72d/293",
            at(AD99)
                .act("D")
                .locality("Exampleville")
                .parish("3e section")
                .year(1893)
                .call("4 E 99993")
                .number(520)
                .views("72d")
                .of(293),
        ),
        (
            "AD99, Exampleville, D 1893, section 2, v. 7",
            at(AD99)
                .act("D")
                .locality("Exampleville")
                .parish("section 2")
                .year(1893)
                .views("7"),
        ),
        (
            "AD99, Exampleville, N 1893, 1re section",
            at(AD99)
                .act("N")
                .locality("Exampleville")
                .parish("1re section")
                .year(1893),
        ),
    ];
    assert_eq!(corpus(&registry(), &cases), 3);
}

/// The Paris archives: civil status by arrondissement and the cemeteries'
/// burial registers, the archive's catalogue entry naming its districts,
/// the cemeteries' other names and the call numbers' periods.
const AD75: &str = "fr-ad75";

#[test]
fn reads_an_arrondissement_however_it_is_written() {
    let registry = ArchiveRegistry::embedded();
    let birth = |locality: &str| at(AD75).act("N").locality(locality).year(1917);
    let cases = [
        (
            "AD75 - Paris 11e - N - 1917 - 11N 999 - acte 1894 - vue 11d/31",
            birth("Paris 11e")
                .call("11N 999")
                .number(1894)
                .views("11d")
                .of(31),
        ),
        (
            "AD75 - Paris 12e - D - 1918 - 12D 999 - acte 4343 - vue 3d/31",
            at(AD75)
                .act("D")
                .locality("Paris 12e")
                .year(1918)
                .call("12D 999")
                .number(4343)
                .views("3d")
                .of(31),
        ),
        ("AD75 - Paris 11ème - N - 1917", birth("Paris 11e")),
        ("AD75 - Paris 11eme - N - 1917", birth("Paris 11e")),
        ("AD75 - Paris 11è - N - 1917", birth("Paris 11e")),
        ("AD75 - Paris XIe - N - 1917", birth("Paris 11e")),
        ("AD75 - Paris XI - N - 1917", birth("Paris 11e")),
        ("AD75 - Paris 1er - N - 1917", birth("Paris 1er")),
        ("AD75 - Paris Ier - N - 1917", birth("Paris 1er")),
        ("AD75 - Paris (11e) - N - 1917", birth("Paris 11e")),
        ("AD75 - Paris-11 - N - 1917", birth("Paris 11e")),
        ("AD75 - 11e arrondissement - N - 1917", birth("Paris 11e")),
        (
            "AD75 - Paris 20e arrondissement - N - 1917",
            birth("Paris 20e"),
        ),
        // The words, in any order.
        (
            "AD75, Paris 11e, naissances 1917, acte 1894, vue 11",
            birth("Paris 11e").number(1894).views("11"),
        ),
        (
            "AD75, Paris (XIe), naissances 1917, vue 11",
            birth("Paris 11e").views("11"),
        ),
        (
            "AD75, naissances du 11e arrondissement de Paris, 1917, vue 11",
            birth("Paris 11e").views("11"),
        ),
        (
            "AD75, état civil de Paris XIe, naissances 1917, vue 11",
            birth("Paris 11e").views("11"),
        ),
        (
            "Archives de Paris, Paris-11, naissances 1917, vue 11",
            birth("Paris 11e").views("11"),
        ),
    ];
    assert_eq!(corpus(registry, &cases), 18);

    // A day of the month after the city is no district, nor is a number
    // beyond the city's districts.
    for text in [
        "AD75, Paris 12 mars 1917, naissances, vue 11",
        "AD75, Paris 21e, naissances 1917, vue 11",
    ] {
        let recognition = registry.recognize(&title(text), None, None).unwrap();
        assert_eq!(recognition.found.locality, None, "{text}");
    }
}

#[test]
fn reads_the_decennial_tables_of_one_kind() {
    let registry = ArchiveRegistry::embedded();
    let table = |act: &str| at(AD75).act(act).locality("Paris 10e").year(1923);
    let cases = [
        // The kind after the decade, or within the code.
        (
            "AD75 - Paris 10e - TD - 1923-1932 - M - V99E 999 - vue 5/21",
            table("TDM").call("V99E 999").views("5").of(21),
        ),
        (
            "AD75 - Paris 10e - TDN - 1923-1932 - vue 5/21",
            table("TDN").views("5").of(21),
        ),
        // No kind: the tables of every kind.
        ("AD75 - Paris 10e - TD - 1923-1932", table("TD")),
        // The words: the tables, then the kind they index.
        (
            "AD75, Paris 10e, tables décennales des mariages 1923-1932, vue 5",
            table("TDM").views("5"),
        ),
        (
            "Archives de Paris, Paris Xe, table décennale, décès, 1923-1932, V99E 999, vue 5/21",
            table("TDD").call("V99E 999").views("5").of(21),
        ),
        (
            "AD75, tables décennales des naissances du 10e arrondissement de Paris, 1923-1932",
            table("TDN"),
        ),
    ];
    assert_eq!(corpus(registry, &cases), 6);

    // The cited event gives the kind the citation leaves out.
    let marriage = CitationEvidence {
        event: Some(CitedEvent {
            date: None,
            event_type: EventType::Marriage,
            year: Some(1925),
            place: Some("Paris".to_owned()),
            agency: None,
        }),
        ..title("AD75 - Paris 10e - TD - 1923-1932 - vue 5/21")
    };
    assert_eq!(
        recognized(registry, &marriage),
        table("TDM").views("5").of(21)
    );
    let words = CitationEvidence {
        event: Some(CitedEvent {
            date: None,
            event_type: EventType::Death,
            year: Some(1925),
            place: Some("Paris".to_owned()),
            agency: None,
        }),
        ..title("AD75, Paris 10e, tables décennales 1923-1932, vue 5")
    };
    assert_eq!(recognized(registry, &words), table("TDD").views("5"));
}

#[test]
fn an_archive_filing_its_tables_together_reads_their_kind_as_its_tables() {
    let cases = [
        (
            "AD99 - Exampleville - TD - 1853-1862 - M - vue 4",
            at(AD99)
                .act("TD")
                .locality("Exampleville")
                .year(1853)
                .views("4"),
        ),
        (
            "AD99, tables décennales des mariages de Exampleville 1853-1862, vue 4",
            at(AD99)
                .act("TD")
                .locality("Exampleville")
                .year(1853)
                .views("4"),
        ),
    ];
    assert_eq!(corpus(&registry(), &cases), 2);
}

#[test]
fn reads_a_cemetery_burial_register() {
    let registry = ArchiveRegistry::embedded();
    let register = |locality: &str, year: u16| at(AD75).act("RI").locality(locality).year(year);
    let cases = [
        // `C`, the archive's letter for its cemeteries, and the year from
        // the call number when the citation writes none.
        (
            "AD75 - Exampleville - C - XXX_RJ19041904_01 - ordre 945 - vue 18/31",
            register("Exampleville", 1904)
                .call("XXX_RJ19041904_01")
                .number(945)
                .views("18")
                .of(31),
        ),
        (
            "AD75 - Exampleville - C - 1918 - XXX_RJ19181918_03 - ordre 981 - vue 20/31",
            register("Exampleville", 1918)
                .call("XXX_RJ19181918_03")
                .number(981)
                .views("20")
                .of(31),
        ),
        (
            "AD75 - Exampleville - Registres journaliers d'inhumation - 1918 - XXX_RJ19181918_03 - n° d'ordre 981 - vue 20/31",
            register("Exampleville", 1918)
                .call("XXX_RJ19181918_03")
                .number(981)
                .views("20")
                .of(31),
        ),
        (
            "AD75 - Cimetière parisien de Exampleville - XXX_RJ19171918_04 - ordre 981 - vue 20/31",
            register("Exampleville", 1917)
                .call("XXX_RJ19171918_04")
                .number(981)
                .views("20")
                .of(31),
        ),
        // The cemetery's other name: the portal's.
        (
            "AD75 - Ivry-sur-Seine - inhumation - 1918 - XXX_RJ19181918_03 - ordre 981",
            register("Ivry", 1918).call("XXX_RJ19181918_03").number(981),
        ),
        // The words.
        (
            "AD75, cimetière parisien d'Exampleville, registre journalier d'inhumation, XXX_RJ19171918_04, n° d'ordre 981, vue 20/31",
            register("Exampleville", 1917)
                .call("XXX_RJ19171918_04")
                .number(981)
                .views("20")
                .of(31),
        ),
        // A burial beside a cemetery is its register where the archive
        // keeps no parish register.
        (
            "AD75, cimetière de Exampleville, inhumations 1918, ordre 981, vue 20",
            register("Exampleville", 1918).number(981).views("20"),
        ),
    ];
    assert_eq!(corpus(registry, &cases), 7);
    let recognition = registry
        .recognize(
            &title("AD75 - Exampleville - C - XXX_RJ19171918_04 - ordre 981"),
            None,
            None,
        )
        .unwrap();
    assert_eq!(recognition.found.period.as_deref(), Some("1917-1918"));
    assert_eq!(recognition.signal(Part::Year), Some(Signal::Normalized));
    let recognition = registry
        .recognize(
            &title("AD75, Exampleville, cimetière, XXX_RJ19041904_01, ordre 945"),
            None,
            None,
        )
        .unwrap();
    assert_eq!(recognition.found.year, Some(1904));
    assert_eq!(recognition.signal(Part::Year), Some(Signal::Words));
}

/// The owner's shapes, with invented call numbers and entry numbers: a
/// cemetery of the Paris archives cited with the letter `C`, with or
/// without the year field, and arrondissements cited as `Paris 11e`,
/// `Paris 12e`. Each is a complete citation, resolved in the collection its
/// document kind names, whose search page filters by the locality as the
/// portal writes it.
#[test]
fn the_paris_cemeteries_and_arrondissements_are_links() {
    let registry = ArchiveRegistry::embedded();
    for (text, collection, locality, year, written) in [
        (
            "AD75 - Pantin - C - 1918 - PAN_RJ19181918_09 - ordre 999 - vue 20/31",
            "cemetery-registers",
            "Pantin",
            1918,
            "Pantin",
        ),
        (
            "AD75 - Ivry - C - IVR_RJ19041904_09 - ordre 999 - vue 18/31",
            "cemetery-registers",
            "Ivry",
            1904,
            "Ivry",
        ),
        (
            "AD75 - Ivry-sur-Seine - C - 1904 - IVR_RJ19041904_09 - ordre 999",
            "cemetery-registers",
            "Ivry",
            1904,
            "Ivry",
        ),
        (
            "AD75 - Paris 11e - N - 1917 - 11N 999 - acte 999 - vue 11d/31",
            "civil-status-from-1860",
            "Paris 11e",
            1917,
            "11",
        ),
        (
            "AD75 - Paris 12e - D - 1918 - 12D 999 - acte 999 - vue 3d/31",
            "civil-status-from-1860",
            "Paris 12e",
            1918,
            "12",
        ),
    ] {
        let recognition = registry
            .recognize(&title(text), None, None)
            .unwrap_or_else(|error| panic!("{error:?}: {text}"));
        assert!(recognition.missing().is_empty(), "{text}");
        let citation = recognition.citation().expect("a complete citation");
        assert_eq!(citation.locality, locality, "{text}");
        assert_eq!(citation.year, Some(year), "{text}");
        assert_eq!(citation.number, Some(999), "{text}");
        let (_, collections) = registry.candidates(&citation).expect("a collection");
        assert_eq!(collections[0].id, collection, "{text}");
        let target = registry.offline_target(&citation).unwrap();
        assert!(
            target.url().contains(&format!("%5Bq%5D%5B%5D={written}&")),
            "{written} in {}",
            target.url()
        );
    }
}

#[test]
fn a_call_number_shaped_like_an_archive_code_is_no_second_archive() {
    // The first field names the archive by its citation code; a later field
    // made of letters and digits is a call number, even when its letters are
    // an archive abbreviation (`AC` communal, `AM` municipal) of the
    // vocabulary.
    let registry = registry();
    let cases = [
        (
            "AD99 - Exampleville - B - 1643-1648 - AC262 - vue 41d/51",
            at(AD99)
                .act("B")
                .locality("Exampleville")
                .year(1643)
                .call("AC262")
                .views("41d")
                .of(51),
        ),
        (
            "AD99 - Exampleville - B - 1643-1648 - AM12 - vue 41d/51",
            at(AD99)
                .act("B")
                .locality("Exampleville")
                .year(1643)
                .call("AM12")
                .views("41d")
                .of(51),
        ),
        (
            "AD99 - Exampleville - B - 1643-1648 - E dépôt 12 - vue 41d/51",
            at(AD99)
                .act("B")
                .locality("Exampleville")
                .year(1643)
                .call("E dépôt 12")
                .views("41d")
                .of(51),
        ),
        (
            "AD99 - Exampleville - B - 1643-1648 - GG 3 - vue 41d/51",
            at(AD99)
                .act("B")
                .locality("Exampleville")
                .year(1643)
                .call("GG 3")
                .views("41d")
                .of(51),
        ),
    ];
    assert_eq!(corpus(&registry, &cases), 4);
}

#[test]
fn rp_in_the_act_position_is_the_census_series() {
    // `RP` is both a word for the parish registers and the census series
    // code. As the act of the normalized form the series code wins; the
    // registers written out stay the parish registers.
    let registry = registry();
    let cases = [
        (
            "AD99 - Exampleville - RP - 1872",
            at(AD99).act("RP").locality("Exampleville").year(1872),
        ),
        (
            "AD99, Exampleville, RP 1872",
            at(AD99).act("RP").locality("Exampleville").year(1872),
        ),
    ];
    assert_eq!(corpus(&registry, &cases), 2);
    let parish = recognized(
        &registry,
        &title("AD99, registres paroissiaux de Exampleville, 1702"),
    );
    assert_eq!(parish.archive, AD99);
    assert_ne!(parish.act.as_deref(), Some("RP"));
}

#[test]
fn a_later_code_of_the_same_kind_still_designates_another_archive() {
    let registry = registry();
    let evidence = title("AD99 - Exampleville - B - 1643-1648 - AD98 - vue 41d/51");
    assert_eq!(
        registry.recognize(&evidence, None, None),
        Err(Unrecognized::NoAdapter)
    );
}

/// A name of a fictitious person, read as the tree stores it.
fn person_name(
    given: Option<&str>,
    prefix: Option<&str>,
    surname: Option<&str>,
    primary: bool,
) -> PersonName {
    serde_json::from_value(serde_json::json!({
        "id": "00000000-0000-7000-8000-000000000001",
        "person_id": "00000000-0000-7000-8000-000000000002",
        "name_type": "birth",
        "given_names": given,
        "surname": surname,
        "surname_prefix": prefix,
        "prefix": null,
        "suffix": null,
        "nickname": null,
        "is_primary": primary,
        "sort_order": 0,
        "created_at": "2026-01-01T00:00:00Z",
        "updated_at": "2026-01-01T00:00:00Z"
    }))
    .expect("a person name")
}

/// The cited person rides with the parts, by their primary name, and
/// never changes what is recognized.
#[test]
fn the_cited_person_rides_with_the_parts_by_their_primary_name() {
    let registry = registry();
    let names = [
        person_name(Some("Paul"), None, Some("Autrenom"), false),
        person_name(Some(" Jean Pierre "), Some("de la"), Some("Exemple"), true),
    ];
    let evidence = title("AD99 - Exampleville - Registres matricules - 1890 - matricule 12")
        .with_person(&names);
    let citation = registry
        .recognize(&evidence, None, None)
        .unwrap()
        .citation()
        .unwrap();
    assert_eq!(
        citation.person,
        Some(CitedPerson {
            surname: "de la Exemple".to_owned(),
            given_names: Some("Jean Pierre".to_owned()),
        })
    );
    let unnamed = title("AD99 - Exampleville - Registres matricules - 1890 - matricule 12");
    let without = registry
        .recognize(&unnamed, None, None)
        .unwrap()
        .citation()
        .unwrap();
    assert_eq!(
        CitationParts {
            person: None,
            ..citation
        },
        without
    );

    // A name without a surname gives a portal nothing to search by.
    let evidence = unnamed.with_person(&[person_name(Some("Jean"), None, None, true)]);
    assert_eq!(evidence.person, None);
    assert_eq!(title("AD99").with_person(&[]).person, None);
}

/// The partners of a cited family ride with the parts, the husband first,
/// then a partner of no stated role, then the wife; one without a surname
/// is left out.
#[test]
fn a_cited_couple_rides_with_the_parts_husband_first() {
    let person = |n: u8| format!("00000000-0000-7000-8000-0000000000{n:02}");
    let name_of = |id: u8, surname: Option<&str>| {
        let mut name = serde_json::to_value(person_name(Some("Jean"), None, surname, true))
            .expect("a person name");
        name["person_id"] = person(id).into();
        serde_json::from_value::<PersonName>(name).expect("a person name")
    };
    let names = [
        name_of(1, Some("Femmexemple")),
        name_of(2, Some("Mariexemple")),
        name_of(3, Some("Autrexemple")),
        name_of(4, None),
    ];
    let spouse = |id: u8, role: SpouseRole, sort_order: i32| -> FamilySpouse {
        serde_json::from_value(serde_json::json!({
            "id": "00000000-0000-7000-8000-000000000099",
            "family_id": "00000000-0000-7000-8000-000000000098",
            "person_id": person(id),
            "role": role,
            "sort_order": sort_order
        }))
        .expect("a family spouse")
    };
    let spouses = [
        spouse(1, SpouseRole::Wife, 0),
        spouse(4, SpouseRole::Husband, 0),
        spouse(3, SpouseRole::Partner, 2),
        spouse(2, SpouseRole::Husband, 1),
    ];
    let evidence = title("AD99 - Exampleville - Registres matricules - 1890 - matricule 12")
        .with_couple(&spouses, &names);
    let citation = registry()
        .recognize(&evidence, None, None)
        .unwrap()
        .citation()
        .unwrap();
    let surnames: Vec<&str> = citation
        .couple
        .iter()
        .map(|partner| partner.surname.as_str())
        .collect();
    assert_eq!(surnames, ["Mariexemple", "Autrexemple", "Femmexemple"]);
    assert_eq!(citation.person, None);
    let named: Vec<&str> = citation
        .named()
        .map(|named| named.surname.as_str())
        .collect();
    assert_eq!(named, surnames);
}

#[test]
fn every_call_number_of_a_free_text_is_kept_worded_ones_too() {
    // A microfilm's call number, then the portal's own, written in words.
    let registry = registry();
    let found = recognized(
        &registry,
        &title(
            "AD99 - Exampleville - D - (22 septembre 1793-19 janvier 1794) - 5 MI 9999 - collection communale 3007 - vue 293g/323",
        ),
    );
    assert_eq!(
        found.call_number.as_deref(),
        Some("5 MI 9999 - collection communale 3007")
    );
    assert_eq!(found.view_count, Some(323));
}

#[test]
fn an_event_dated_to_the_day_gives_its_day() {
    use oxidgene_core::enums::DateQualifier;
    let day = |written: &str, qualifier, sorted: &str| {
        CitedEvent::exact_day(Some(written), qualifier, Some(sorted))
    };
    assert_eq!(
        day("27 AUG 1912", DateQualifier::Exact, "1912-08-27"),
        Some((1912, 8, 27))
    );
    // A month or a year alone, or an approximate day: none.
    assert_eq!(day("AUG 1912", DateQualifier::Exact, "1912-08-01"), None);
    assert_eq!(day("1912", DateQualifier::Exact, "1912-01-01"), None);
    assert_eq!(day("27 AUG 1912", DateQualifier::About, "1912-08-27"), None);
}

/// A military register named by its bureau and matricule ranges before its
/// class: the ranges are numbers, the class its year.
#[test]
fn a_register_s_matricule_ranges_are_not_its_class() {
    let registry = registry();
    for (text, class, call_number, number) in [
        (
            "AD99 - Registres matricules - Bureau de Exampleville n° 1 à 1586, 3055-3183 - 1870 - 1 R 999 - matricule 1268 - vue 319/436",
            1870,
            "1 R 999",
            1268,
        ),
        (
            "AD99 - Registres matricules - Bureau de Exampleville n° 501 à 1000 - 1874 - 1 R 998 - matricule 911 - vue 414/503",
            1874,
            "1 R 998",
            911,
        ),
    ] {
        let recognition = registry.recognize(&title(text), None, None).expect(text);
        let citation = recognition.citation().expect(text);
        assert_eq!(citation.year, Some(class), "{text}");
        assert_eq!(
            citation.period.as_deref(),
            Some(class.to_string().as_str()),
            "{text}"
        );
        assert_eq!(
            citation.call_number.as_ref().map(|call| call.as_str()),
            Some(call_number),
            "{text}"
        );
        assert_eq!(citation.number, Some(number), "{text}");
    }
}
