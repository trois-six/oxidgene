//! Reading the request interface's answers: the search's result rows, the
//! engine's lists of filter values, and the viewer's image list; and the
//! same rows as a search page's scripts render them, for a portal read by
//! its pages.
//!
//! The search answer lists its registers twice: `resultats.results` gives
//! each one's record reference and title, and `resultats.html` renders the
//! same registers, in the same order, as table rows whose cells carry the
//! locality, parish, acts, period and call number — in `data-champ` spans,
//! or as a cell's bare text — and whose viewer button carries the viewer
//! address and the image count. The rows are read with the shared markup
//! scans.

use serde::Deserialize;
use serde_json::{Map, Value};

use super::settings::{CellList, Cells, is_reference};
use crate::ResolveError;
use crate::citation::Act;
use crate::platform::markup;
use crate::platform::select::{Candidate, number_range};

/// What the adapter keeps of a register to open it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Register {
    /// The record reference, `arko_fiche_…`; empty for a rendered row
    /// without images, whose record the page does not name.
    pub(super) record: String,
    /// `/_recherche-api/visionneuse-infos/…`, when the register has images.
    pub(super) viewer: Option<String>,
    /// Every locality the row names, the first being the candidate's: a
    /// register of several communes or parishes is each one's.
    pub(super) localities: Vec<String>,
    /// The record's title, when the answer carries it: a rendered page does
    /// not.
    pub(super) title: Option<String>,
    /// The first and the last surname of a table split into ranges of
    /// surnames, where the `names` cells show them.
    pub(super) names: Option<(String, String)>,
}

/// Where a row shows one of its parts: a cell setting.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub(super) enum Cell {
    /// The `data-champ` spans of that name.
    Champ(String),
    /// The text of the row's n-th cell, one-based (`#3`), for a part shown
    /// without a name.
    Column(usize),
    /// The record's title, `resultats.results[].intitule` (`#title`).
    Title,
    /// Nowhere (`#none`): for a call number the rows do not show, where
    /// the title holds something else.
    Nowhere,
}

/// The widest table a portal renders.
const MAX_COLUMN: usize = 30;

impl TryFrom<String> for Cell {
    type Error = String;

    fn try_from(setting: String) -> Result<Self, Self::Error> {
        let column = setting
            .strip_prefix('#')
            .and_then(|number| number.parse().ok())
            .filter(|number| (1..=MAX_COLUMN).contains(number));
        match (setting.as_str(), column) {
            ("#title", _) => Ok(Self::Title),
            ("#none", _) => Ok(Self::Nowhere),
            (_, Some(column)) => Ok(Self::Column(column)),
            (name, None) if is_reference(name) => Ok(Self::Champ(setting)),
            _ => Err(format!(
                "`{setting}` is no cell: a data-champ name, `#<column>`, `#title` or `#none`"
            )),
        }
    }
}

fn unexpected(detail: &str) -> ResolveError {
    ResolveError::UnexpectedResponse(format!("arkotheque: {detail}"))
}

#[derive(Deserialize)]
struct SearchAnswer {
    resultats: Resultats,
}

#[derive(Deserialize)]
struct Resultats {
    results: Vec<ResultEntry>,
    html: String,
    /// Every row the search matched, across its pages.
    #[serde(default)]
    total: Option<usize>,
}

#[derive(Deserialize)]
struct ResultEntry {
    #[serde(rename = "refUnique")]
    record: String,
    #[serde(default)]
    intitule: Option<String>,
}

/// One rendered row and its record's title.
struct Row<'h> {
    html: &'h str,
    title: Option<String>,
    champs: Vec<(String, String)>,
}

impl Row<'_> {
    /// Every text the cell shows, in order.
    fn texts(&self, cell: &Cell) -> Vec<String> {
        let texts: Vec<String> = match cell {
            Cell::Champ(name) => self
                .champs
                .iter()
                .filter(|(champ, _)| champ == name)
                .map(|(_, text)| text.clone())
                .collect(),
            Cell::Column(column) => markup::split_after(self.html, "<td")
                .get(column - 1)
                .map(|cell| {
                    let content = cell.split_once('>').map_or("", |(_, content)| content);
                    markup::strip_tags(content.split("</td>").next().unwrap_or_default())
                })
                .into_iter()
                .collect(),
            Cell::Title => self.title.iter().cloned().collect(),
            Cell::Nowhere => Vec::new(),
        };
        texts
            .into_iter()
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty())
            .collect()
    }

    /// The first text of a cell.
    fn first(&self, cell: Option<&Cell>) -> Option<String> {
        self.texts(cell?).into_iter().next()
    }
}

/// The registers of a search answer and the count of all it matched, their
/// parts read from the cells
/// `cells` names, as the portal wrote them; the act joins every text of its
/// cell.
pub(super) fn search_rows(
    answer: &str,
    cells: &Cells,
) -> Result<(Vec<Candidate<Register>>, usize), ResolveError> {
    let answer: SearchAnswer = serde_json::from_str(answer).map_err(|_| {
        markup::unreadable(
            answer,
            "arkotheque: the search answer lacks resultats.results or html".to_owned(),
        )
    })?;
    let rendered = markup::split_after(&answer.resultats.html, "<tr class=\"resultat_container");
    if rendered.len() != answer.resultats.results.len() {
        return Err(unexpected("the rendered rows do not match the results"));
    }
    let total = answer
        .resultats
        .total
        .unwrap_or(answer.resultats.results.len());
    let rows = answer
        .resultats
        .results
        .into_iter()
        .zip(rendered)
        .map(|(entry, html)| candidate(html, entry.intitule, Some(entry.record), cells))
        .collect();
    Ok((rows, total))
}

/// What a rendered search page shows once its scripts have rendered the
/// results: the results table, or the notice that nothing matched
/// (`<div class="alerte"><p>Aucun résultat</p></div>`).
pub(super) const RENDERED_RESULTS: &str = "[data-component=\"resultats\"] table.tableau_resultat_facettes, \
     [data-component=\"resultats\"] .alerte";

/// The registers of a search page as its scripts rendered them, and the
/// count of all it matched: the same rows as an answer's `resultats.html`,
/// in the results table, with the count in the heading above it
/// (`aria-label="1 234 résultats"`). The page has no record titles: each
/// record reference is read from the row's viewer address.
pub(super) fn rendered_rows(
    page: &str,
    cells: &Cells,
) -> Result<(Vec<Candidate<Register>>, usize), ResolveError> {
    let Some((_, table)) = page.split_once("<table class=\"tableau_resultat_facettes") else {
        // Nothing matched: the results component holds the notice instead.
        let nothing =
            page.split_once("data-component=\"resultats\"")
                .is_some_and(|(_, results)| {
                    let results = results.split("data-component=").next().unwrap_or(results);
                    results.contains("class=\"alerte\"")
                });
        if nothing {
            return Ok((Vec::new(), 0));
        }
        return Err(markup::unreadable(
            page,
            "arkotheque: the rendered page lacks the results table".to_owned(),
        ));
    };
    let table = table.split("</table>").next().unwrap_or(table);
    let rows: Vec<_> = markup::split_after(table, "<tr class=\"resultat_container")
        .into_iter()
        .map(|html| candidate(html, None, None, cells))
        .collect();
    let total = page
        .split("class=\"nombre_resultat_facettes\"")
        .nth(1)
        .and_then(|heading| markup::attribute(heading, "aria-label"))
        .and_then(|label| {
            let digits: String = label
                .split(|c: char| c.is_alphabetic())
                .next()
                .unwrap_or_default()
                .chars()
                .filter(char::is_ascii_digit)
                .collect();
            digits.parse().ok()
        })
        .unwrap_or(rows.len());
    Ok((rows, total))
}

/// One rendered row, read through the `cells` settings; its record is the
/// answer's, or else the one its viewer address names
/// (`/_recherche-api/visionneuse-infos/<engine>/<record>/…`), empty for a
/// row without images.
fn candidate(
    html: &str,
    title: Option<String>,
    record: Option<String>,
    cells: &Cells,
) -> Candidate<Register> {
    let html = html.split("</tr>").next().unwrap_or(html);
    let row = Row {
        html,
        title: title.clone(),
        champs: markup::labelled_texts(html, "data-champ"),
    };
    let period = row.first(cells.period.as_ref());
    let localities = cells
        .locality
        .as_ref()
        .map(|cell| row.texts(cell))
        .unwrap_or_default();
    let locality = localities.first().cloned();
    let act = cells
        .act
        .as_ref()
        .map(|CellList(cells)| {
            let texts: Vec<String> = cells.iter().flat_map(|cell| row.texts(cell)).collect();
            texts.join(", ")
        })
        .filter(|text| !text.is_empty());
    let viewer = markup::attribute(html, "data-visionneuse-url")
        .filter(|address| address.starts_with("/_recherche-api/visionneuse-infos/"));
    let record = record
        .or_else(|| {
            let record = viewer.as_deref()?.split('/').nth(4)?;
            is_reference(record).then(|| record.to_owned())
        })
        .unwrap_or_default();
    Candidate {
        call_number: match &cells.call_number {
            Some(cell) => row.first(Some(cell)),
            None => row.first(Some(&Cell::Title)).and_then(|title| {
                call_number_in_title(&title, locality.as_deref(), period.as_deref())
            }),
        },
        locality,
        act,
        parish: row.first(cells.parish.as_ref()),
        period,
        images: markup::text_after(html, "class=\"nombre_images\">")
            .and_then(|text| markup::first_number(&text)),
        numbers: cells
            .numbers
            .as_ref()
            .and_then(|cells| numbers(&row, cells)),
        payload: Register {
            record,
            localities,
            viewer,
            title,
            names: cells.names.as_ref().and_then(|CellList(cells)| {
                let [first, last] = cells.as_slice() else {
                    return None;
                };
                Some((row.first(Some(first))?, row.first(Some(last))?))
            }),
        },
    }
}

/// The call number in a record's title, which some portals follow with the
/// row's locality or the start of it (`9 E 99 Exampleville`), or with its
/// period (`9 E 99 1798 - 1800`); `None` for a title that is the locality
/// alone.
fn call_number_in_title(
    title: &str,
    locality: Option<&str>,
    period: Option<&str>,
) -> Option<String> {
    let title = title.trim();
    if locality == Some(title) {
        return None;
    }
    let tail_at = title.match_indices(' ').map(|(at, _)| at).find(|at| {
        let rest = title[at + 1..].trim();
        let names_locality = rest.chars().any(char::is_alphabetic)
            && locality.is_some_and(|name| name.starts_with(rest));
        names_locality
            || period.is_some_and(|period| same_text(rest, period))
            || is_year_range(rest)
    });
    let call_number = &title[..tail_at.unwrap_or(title.len())];
    Some(call_number.trim_end().to_owned()).filter(|text| !text.is_empty())
}

/// Whether two texts are the same but for their spaces.
fn same_text(one: &str, other: &str) -> bool {
    one.split_whitespace().eq(other.split_whitespace())
        || one.replace(' ', "") == other.replace(' ', "")
}

/// `1798 - 1800`: two years and a dash, nothing else.
fn is_year_range(text: &str) -> bool {
    let year = |part: &str| {
        let part = part.trim();
        part.len() == 4 && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    text.split_once('-')
        .is_some_and(|(first, last)| year(first) && year(last))
}

/// The numbers a register spans: in one cell (`1 à 500`), or the last
/// number of each of two (`… (acte n° 4024)`, `… (acte n° 4081)`).
fn numbers(row: &Row<'_>, CellList(cells): &CellList) -> Option<(u32, u32)> {
    let texts: Vec<String> = cells
        .iter()
        .filter_map(|cell| row.first(Some(cell)))
        .collect();
    match texts.as_slice() {
        [one] => number_range(one, false),
        [first, last] => {
            let last_number = |text: &str| {
                text.rsplit(|c: char| !c.is_ascii_digit())
                    .find(|digits| !digits.is_empty())
                    .and_then(|digits| digits.parse::<u32>().ok())
            };
            last_number(first)
                .zip(last_number(last))
                .filter(|(first, last)| first <= last)
        }
        _ => None,
    }
}

/// The folded word stems of the act kinds, with their letters.
const ACT_STEMS: [(&str, char); 6] = [
    ("bapt", 'B'),
    ("naiss", 'N'),
    ("mariag", 'M'),
    ("sepult", 'S'),
    ("deces", 'D'),
    ("publication", 'P'),
];

/// The code of the acts a cell names in French words — `BMS` for
/// `Baptêmes, Mariages, Sépultures`, `N` for `1850 (naissances)`, `TD` for
/// `Tables décennales des naissances, mariages, décès`, and for a table
/// named first, the document type before the acts, `T` and the kinds it
/// indexes (`TNMD` for `Table alphabétique, Naissances, mariages, décès`): a
/// table, which no register citation takes — or `None` when it names none,
/// or another table.
pub(super) fn act_code(text: &str) -> Option<String> {
    let folded = markup::fold(text);
    let words: Vec<&str> = folded.split(' ').filter(|word| !word.is_empty()).collect();
    let has = |stem: &str| words.iter().any(|word| word.starts_with(stem));
    let kinds: String = ACT_STEMS
        .iter()
        .filter(|(stem, _)| has(stem))
        .map(|(_, letter)| *letter)
        .collect();
    if has("table") {
        if has("decenn") {
            return Some("TD".to_owned());
        }
        let first = words.first().is_some_and(|word| word.starts_with("table"));
        let code = format!("T{kinds}");
        return (first && !kinds.is_empty() && Act::from_code(&code).is_some()).then_some(code);
    }
    (!kinds.is_empty()).then_some(kinds)
}

/// The engine's bare answer: its filters, display modes and, per indexed
/// field, the values a filter lists.
#[derive(Deserialize)]
pub(super) struct EngineAnswer {
    pub(super) filtres: Vec<EngineFilter>,
    /// The display modes, which only the live checks compare.
    #[cfg(any(test, feature = "live"))]
    pub(super) restits: Vec<Restit>,
    resultats: Aggregated,
}

#[derive(Deserialize)]
pub(super) struct EngineFilter {
    #[serde(rename = "refUnique")]
    pub(super) reference: String,
    #[serde(default)]
    properties: Vec<Property>,
}

#[derive(Deserialize)]
struct Property {
    #[serde(rename = "fieldName")]
    field: String,
}

#[cfg(any(test, feature = "live"))]
#[derive(Deserialize)]
pub(super) struct Restit {
    #[serde(rename = "refUnique")]
    pub(super) reference: String,
}

#[derive(Deserialize)]
struct Aggregated {
    #[serde(default)]
    aggregations: Vec<Map<String, Value>>,
}

/// Reads the engine's bare answer.
pub(super) fn engine_answer(answer: &str) -> Result<EngineAnswer, ResolveError> {
    serde_json::from_str(answer).map_err(|_| {
        markup::unreadable(
            answer,
            "arkotheque: the engine answer lacks filtres, restits or resultats".to_owned(),
        )
    })
}

impl EngineAnswer {
    /// The indexed field of a filter, when the engine has the filter.
    pub(super) fn field(&self, reference: &str) -> Option<&str> {
        self.filtres
            .iter()
            .find(|filter| filter.reference == reference)
            .map(|filter| {
                filter
                    .properties
                    .first()
                    .map_or("", |property| property.field.as_str())
            })
    }

    /// The values a field's filter lists, the most frequent first, with
    /// their record keys where the field has them. The engines nest the
    /// buckets under `<field>_terms` or directly under the field.
    pub(super) fn values(&self, field: &str) -> Vec<&str> {
        self.counted_values(field)
            .into_iter()
            .map(|(value, _)| value)
            .collect()
    }

    /// The values a field's filter lists with the number of records each
    /// names, the most frequent first.
    pub(super) fn counted_values(&self, field: &str) -> Vec<(&str, u64)> {
        self.resultats
            .aggregations
            .iter()
            .find_map(|aggregation| aggregation.get(field))
            .map(|aggregation| {
                aggregation
                    .get(format!("{field}_terms"))
                    .unwrap_or(aggregation)
            })
            .and_then(|terms| terms["buckets"].as_array())
            .map(|buckets| {
                buckets
                    .iter()
                    .filter_map(|bucket| {
                        let count = bucket["doc_count"].as_u64().unwrap_or_default();
                        Some((bucket["key"].as_str()?, count))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The values of a filter, by its reference.
    pub(super) fn filter_values(&self, reference: &str) -> Vec<&str> {
        self.field(reference)
            .map(|field| self.values(field))
            .unwrap_or_default()
    }
}

/// A filter value without its record key: `Exampleville` for
/// `Exampleville[[arko_fiche_…]]`.
/// The content identifiers the search page gives `engine`, read as the
/// page's own script reads them: the `data-contenu` of the engine's filter
/// components (`data-component="filtres"`), failing any those of its result
/// components. A page naming none is a page the adapter cannot read.
pub(super) fn content_ids(page: &str, engine: &str) -> Result<Vec<String>, ResolveError> {
    let components: Vec<(String, String)> = page
        .split('<')
        .filter_map(|tag| {
            let tag = &tag[..tag.find('>')?];
            (markup::attribute(tag, "data-moteur")? == engine).then_some(())?;
            let id = markup::attribute(tag, "data-contenu")?;
            let numeric = !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit());
            numeric.then_some((markup::attribute(tag, "data-component")?, id))
        })
        .collect();
    let of = |kind: &str| -> Vec<String> {
        components
            .iter()
            .filter(|(component, _)| component == kind)
            .map(|(_, id)| id.clone())
            .collect()
    };
    let ids = Some(of("filtres"))
        .filter(|ids| !ids.is_empty())
        .unwrap_or_else(|| of("resultats"));
    if ids.is_empty() {
        return Err(markup::unreadable(
            page,
            "arkotheque: the search page names no content of the engine".to_owned(),
        ));
    }
    Ok(ids)
}

pub(super) fn without_key(value: &str) -> &str {
    value
        .split_once("[[")
        .map_or(value, |(name, _)| name)
        .trim()
}

/// One image of a register, as the viewer endpoint lists it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "RawSource")]
pub(super) struct Source {
    /// The image's IIIF base on the portal's origin:
    /// `/_recherche-images/show/<record number>/image/<file>/<position>`,
    /// or an opaque `/iiif/2/<identifier>` on the portals of the platform's
    /// IIIF image server.
    pub(super) src: String,
    /// `/ark:<naan>/<name>…`, the image's persistent address.
    pub(super) ark: Option<String>,
    /// The image's file, `infosClasseur.idArkoFile`.
    file: Option<u64>,
    /// The image's zero-based position within its file,
    /// `infosSourcesComplementaire.positionImage`.
    position: Option<u64>,
}

/// A source as the answer writes it. Where the image is filed and its
/// details are read as any value, of which only the file and the position
/// are kept: a shape they do not expect leaves the image without them
/// rather than the register without images.
#[derive(Deserialize)]
struct RawSource {
    src: String,
    #[serde(rename = "ARKLink", default)]
    ark: Option<String>,
    #[serde(rename = "infosClasseur", default)]
    filing: Value,
    #[serde(rename = "infosSourcesComplementaire", default)]
    details: Value,
}

impl From<RawSource> for Source {
    fn from(raw: RawSource) -> Self {
        Self {
            src: raw.src,
            ark: raw.ark,
            file: raw.filing.get("idArkoFile").and_then(Value::as_u64),
            position: raw.details.get("positionImage").and_then(Value::as_u64),
        }
    }
}

impl Source {
    /// The viewer's address of this image: the register's `viewer` address
    /// naming the image's own file, then the image's position within that
    /// file. Both are read from the end of an image path of the
    /// `/_recherche-images/show/<record number>/image/<file>/<position>`
    /// shape, and otherwise, the path being an opaque IIIF identifier, from
    /// the image's `infosClasseur.idArkoFile` and
    /// `infosSourcesComplementaire.positionImage`.
    ///
    /// A register's images may lie in several files, a register digitised
    /// in parts (Maine-et-Loire), while its row's viewer address names its
    /// first file only; the viewer opens a position beyond that file's
    /// images on the register's first image. `None` when the viewer address
    /// lacks that shape or the image names no file and position.
    pub(super) fn viewer_anchor(&self, viewer: &str) -> Option<String> {
        let (register, _) = viewer.rsplit_once("/image/")?;
        let (file, position) = self.file_and_position()?;
        Some(format!("{register}/image/{file}/{position}"))
    }

    fn file_and_position(&self) -> Option<(String, String)> {
        let number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        if let Some((_, end)) = self.src.rsplit_once("/image/") {
            let (file, position) = end.split_once('/')?;
            return (number(file) && number(position))
                .then(|| (file.to_owned(), position.to_owned()));
        }
        Some((self.file?.to_string(), self.position?.to_string()))
    }
}

#[derive(Deserialize)]
struct ViewerAnswer {
    medias: Vec<Media>,
}

#[derive(Deserialize)]
struct Media {
    sources: Vec<Source>,
    /// The viewer's « licence clic »: a text, or `null` or `false` for none.
    #[serde(default)]
    licence: Value,
}

/// A register's images, as the viewer endpoint lists them, and the licence
/// or attribution it declares for them (`medias[0].licence`).
pub(super) struct ViewerImages {
    pub(super) sources: Vec<Source>,
    pub(super) licence: Option<String>,
}

/// The prefixes of an image path: the platform's own image route, and its
/// IIIF image server's, which names each image by an opaque identifier.
const IMAGE_PATHS: [&str; 2] = ["/_recherche-images/", "/iiif/2/"];

/// The images of a register, in order, their paths on the portal's
/// `origin`, which some portals write in full. Nothing else of the answer is
/// read: its other fields name internal hosts and files.
pub(super) fn viewer_sources(answer: &str, origin: &str) -> Result<ViewerImages, ResolveError> {
    let answer: ViewerAnswer = serde_json::from_str(answer).map_err(|_| {
        markup::unreadable(
            answer,
            "arkotheque: the viewer answer lacks medias[].sources".to_owned(),
        )
    })?;
    let (mut sources, licence) = answer
        .medias
        .into_iter()
        .next()
        .map(|media| (media.sources, media.licence))
        .unwrap_or_default();
    let licence = licence.as_str().map(str::to_owned);
    for source in &mut sources {
        if let Some(path) = super::super::path_on(&source.src, origin) {
            source.src = path.to_owned();
        }
    }
    if sources.is_empty()
        || !sources.iter().all(|source| {
            IMAGE_PATHS
                .iter()
                .any(|prefix| source.src.starts_with(prefix))
                && !source.src.contains(['?', '#'])
        })
    {
        return Err(unexpected("the viewer answer lists no image path"));
    }
    for source in &mut sources {
        source.ark = source
            .ark
            .take()
            .filter(|ark| ark.starts_with("/ark:") && !ark.contains(['?', '#', ' ']));
    }
    Ok(ViewerImages { sources, licence })
}
