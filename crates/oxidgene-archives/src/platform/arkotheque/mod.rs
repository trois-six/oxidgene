//! Arkothèque (1 égal 2), the publishing software of many French
//! departmental archives.
//!
//! Each collection is searched by one engine of the portal's request
//! interface, `/_recherche-api/moteur`, with the content identifiers its
//! search page gives the engine, read from that page first, and filtered by
//! the locality, the act category and the year where the engine has those
//! filters, some of whose values are first read from the engine's own
//! lists. The answer's result rows are selected down to one register
//! (`select`), whose viewer endpoint lists its images; the target is the
//! portal's record page opened on the cited image,
//! `<search_path>?detail=<record>#<viewer address>/<i>`, the viewer address
//! naming the image's file and `i` its zero-based position in that file. A portal that refuses those requests to a script (access
//! `page`) is searched by loading its search page with the filters in its
//! address, whose scripts render the same rows, and is never sent a request.
//! Archive Portals §4.3 specifies the settings and requests.

#[cfg(any(test, feature = "live"))]
mod live;
mod page;
mod settings;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use oxidgene_core::types::split_surname_particle;

use super::iiif::image_info;
use super::licence::{DeclaredLicence, LicenceSource};
use super::locality::{self, OtherNames};
use super::markup::{fold, letters};
use super::select::{
    Candidate, Selection, describe, listed_twice, narrow, of_cited_locality, period_ranges, select,
};
use super::view::{cited_views, view_target};
use super::{BoxFuture, Platform, PortalEndpoint, Query};
use crate::catalog::{Archive, CatalogError, Collection, Display};
use crate::citation::{CitationParts, CitedView};
use crate::transport::{FetchError, PortalFetch};
use crate::{ArchiveImage, ArchiveTarget, ArchiveView, OriginalImage, Renumbering, ResolveError};
use page::Register;
use settings::{Keys, Settings};

/// The rows one search asks for: the largest page the engines accept (25,
/// 50 or 100).
const RESULT_SIZE: &str = "100";

/// The search interface every Arkothèque portal exposes.
const SEARCH_PATH: &str = "/_recherche-api/moteur";

/// The page a browser transport loads before its requests: the lightest
/// page of the portal's origin that passes its bot-mitigation check. The
/// search page would fetch the engine's whole unfiltered list on load, which
/// the portal answers before the adapter's own search, in the same session:
/// on the Sarthe portal it delayed the search by up to 30 seconds.
const START_PATH: &str = "/robots.txt";

/// The Arkothèque adapter.
pub struct Arkotheque;

impl Platform for Arkotheque {
    fn id(&self) -> &'static str {
        "arkotheque"
    }

    /// Its engine's `GET`s are queries of a stateless JSON API (§4.3).
    fn stateless_gets(&self) -> bool {
        true
    }

    fn validate(&self, collection: &Collection) -> Result<(), CatalogError> {
        Settings::read(collection).map(drop)
    }

    fn endpoint(&self, collection: &Collection) -> Option<PortalEndpoint> {
        let settings = Settings::read(collection).ok()?;
        Some(PortalEndpoint {
            start: format!("{}{START_PATH}", settings.origin),
            origin: settings.origin,
            other_origins: Vec::new(),
            access: settings.transport,
            insecure_http: false,
        })
    }

    /// The search page with the filters a request can write without
    /// reading the engine's lists: a keyed filter is left out.
    fn reads_pages(&self) -> bool {
        true
    }

    fn results_url(&self, collection: &Collection, citation: &CitationParts) -> Option<String> {
        let settings = Settings::read(collection).ok()?;
        Some(settings.results_page(citation, &Keys::default()))
    }

    /// Tables split into ranges of surnames: the surname of the cited
    /// person, or of a cited couple's husband first, chooses the range,
    /// compared with the rows and never sent.
    fn searches_by_name(&self, collection: &Collection) -> bool {
        Settings::read(collection).is_ok_and(|settings| settings.reads_names())
    }

    fn resolve<'a>(
        &'a self,
        archive: &'a Archive,
        collection: &'a Collection,
        citation: &'a CitationParts,
        fetch: &'a dyn PortalFetch,
    ) -> BoxFuture<'a, Result<ArchiveTarget, ResolveError>> {
        Box::pin(resolve(archive, collection, citation, fetch))
    }
}

fn unexpected(detail: &str) -> ResolveError {
    ResolveError::UnexpectedResponse(format!("arkotheque: {detail}"))
}

/// The keyed filters' values, read from the engine's lists: `None` when the
/// cited locality is not among those the engine lists, such as an office
/// that never kept the series.
async fn keys(
    settings: &Settings,
    citation: &CitationParts,
    fetch: &dyn PortalFetch,
) -> Result<Option<Keys>, ResolveError> {
    if !settings.needs_keys(citation) {
        return Ok(Some(Keys::default()));
    }
    let engine = page::engine_answer(&fetch.get(&settings.engine_request()).await?)?;
    let listed = |filter: &settings::Filter| {
        engine
            .field(&filter.reference)
            .map(|_| engine.filter_values(&filter.reference))
            .ok_or_else(|| unexpected("the engine lacks a keyed filter"))
    };
    let mut keys = Keys::default();
    if let Some(filter) = settings.fields.locality.as_ref().filter(|f| f.keyed)
        && !citation.locality.is_empty()
    {
        let style = settings.locality_style;
        let wanted = fold(&style.cited(&citation.locality));
        let values = listed(filter)?;
        let named = |value: &&str| style.cited(page::without_key(value));
        let exact = values.iter().find(|value| fold(&named(value)) == wanted);
        // Failing the cited name, the one value naming the locality
        // otherwise, whose rows selection weighs on the citation's evidence.
        let others = OtherNames::new(citation, &[&citation.locality, &wanted]);
        let renamed = || match others.best(values.iter(), |value| named(value)).as_slice() {
            [only] => Some(*only),
            _ => None,
        };
        match exact.or_else(renamed) {
            Some(value) => keys.locality = Some((*value).to_owned()),
            None => return Ok(None),
        }
    }
    if let Some(filter) = settings.fields.period.as_ref().filter(|f| f.keyed)
        && let Some(year) = citation.year
    {
        match period_key(&listed(filter)?, year) {
            PeriodKey::Listed(value) => keys.period = Some(value.to_owned()),
            PeriodKey::Unlisted => {}
            PeriodKey::Between => return Ok(None),
        }
    }
    Ok(Some(keys))
}

/// What an engine's list of periods says of the cited year.
enum PeriodKey<'v> {
    /// The value naming the year alone, or else the one span of years
    /// holding it: the decade of decennial tables (`1860-1872`).
    Listed(&'v str),
    /// None names it: the period filter is left out, and the year to the
    /// rows' periods.
    Unlisted,
    /// The list holds spans of years, none of which holds the year: the
    /// engine has no register of it, such as the years between two tables.
    Between,
}

fn period_key<'v>(values: &[&'v str], year: u16) -> PeriodKey<'v> {
    let span = |value: &str| match period_ranges(page::without_key(value)).as_slice() {
        [(first, last)] => Some((*first, *last)),
        _ => None,
    };
    if let Some(alone) = values
        .iter()
        .find(|value| span(value) == Some((year, year)))
    {
        return PeriodKey::Listed(alone);
    }
    let spans: Vec<(&str, (u16, u16))> = values
        .iter()
        .filter_map(|value| Some((*value, span(value)?)))
        .filter(|(_, (first, last))| first < last)
        .collect();
    let holding: Vec<&str> = spans
        .iter()
        .filter(|(_, (first, last))| (*first..=*last).contains(&year))
        .map(|(value, _)| *value)
        .collect();
    match holding.as_slice() {
        [only] => PeriodKey::Listed(only),
        [] if !spans.is_empty() => PeriodKey::Between,
        _ => PeriodKey::Unlisted,
    }
}

/// The rows of a table split into ranges of surnames whose range holds the
/// surname of the first person the citation names that any range holds
/// ([`CitationParts::named`]): a couple's husband before his wife, whose
/// marriage a table may list under his surname alone, then the cited
/// person. A surname is compared with its particle (`de la Exemple`) and
/// without it, its letters folded (case, accents, spaces and punctuation
/// ignored), a surname equal to a bound being in both ranges that share it.
/// Every row when the citation names no one, the rows show no ranges, or
/// none holds a surname — the tree and the table spelling it otherwise.
fn of_person(rows: &[Candidate<Register>], citation: &CitationParts) -> Vec<Candidate<Register>> {
    citation
        .named()
        .map(|person| {
            let (_, root) = split_surname_particle(&person.surname);
            let mut keys = vec![letters(&person.surname), letters(&root)];
            keys.dedup();
            keys.retain(|key| !key.is_empty());
            rows.iter()
                .filter(|row| keys.iter().any(|key| holds_surname(&row.payload, key)))
                .cloned()
                .collect::<Vec<_>>()
        })
        .find(|named| !named.is_empty())
        .unwrap_or_else(|| rows.to_vec())
}

/// Reads into `settings` the content identifiers the collection's search
/// page gives its engine, which every request to the engine carries. A
/// portal read by its pages needs none: its page's script sends them.
async fn read_contents(
    settings: &mut Settings,
    fetch: &dyn PortalFetch,
) -> Result<(), ResolveError> {
    if !settings.reads_pages() {
        let page = fetch.get(&settings.search_path).await?;
        settings.contents = page::content_ids(&page, &settings.engine)?;
    }
    Ok(())
}

/// The collection's settings, with the content identifiers its search page
/// gives the engine.
async fn read_settings(
    collection: &Collection,
    fetch: &dyn PortalFetch,
) -> Result<Settings, ResolveError> {
    let mut settings = Settings::read(collection).map_err(|_| ResolveError::NoAdapter)?;
    read_contents(&mut settings, fetch).await?;
    Ok(settings)
}

/// The answer of a search with `filters`: the engine's, or for a portal
/// read by its pages, the search page filtered the same way as its scripts
/// render it.
async fn search_answer(
    settings: &Settings,
    filters: &Query,
    fetch: &dyn PortalFetch,
) -> Result<String, FetchError> {
    if settings.reads_pages() {
        let path = settings.page_request(filters);
        fetch.page(&path, page::RENDERED_RESULTS).await
    } else {
        fetch.get(&settings.search_request(filters)).await
    }
}

/// The registers of a search answer, read for selection — each row's
/// locality as a citation writes it, and its acts as codes where the
/// search could not single out the cited act — and the count of all the
/// search matched.
fn rows(
    settings: &Settings,
    answer: &str,
    citation: &CitationParts,
) -> Result<(Vec<Candidate<Register>>, usize), ResolveError> {
    let reads_acts = settings.reads_acts(&citation.act);
    let (mut rows, total) = if settings.reads_pages() {
        page::rendered_rows(answer, &settings.cells)?
    } else {
        page::search_rows(answer, &settings.cells)?
    };
    let style = settings.locality_style;
    let wanted: Vec<String> = settings
        .localities(citation)
        .iter()
        .map(|locality| fold(&style.cited(locality)))
        .collect();
    for row in &mut rows {
        // A row naming several localities is the cited one's when one of
        // them is.
        if let Some(named) = row
            .payload
            .localities
            .iter()
            .find(|locality| wanted.contains(&fold(&style.cited(locality))))
        {
            row.locality = Some(named.clone());
        }
        if row.parish.is_none() {
            row.parish = row
                .locality
                .as_deref()
                .and_then(|locality| style.parish(locality));
        }
        row.locality = row.locality.take().map(|locality| style.cited(&locality));
        if reads_acts {
            row.act = row
                .act
                .take()
                .map(|text| page::act_code(&text).unwrap_or(text));
        }
    }
    Ok((rows, total))
}

/// The rows of a search no register of which matched that an unresolved
/// result describes at most.
const LISTED_UNMATCHED: usize = 10;

/// The pages a search reads at most: a cited call number missing from the
/// first page of a populated locality is looked for on the next ones.
const MAX_PAGES: usize = 3;

/// The registers the search lists for the citation: its first page, and
/// while the cited call number is on none read so far, the next pages, up
/// to `pages` in all.
async fn search(
    settings: &Settings,
    citation: &CitationParts,
    keys: &Keys,
    pages: usize,
    fetch: &dyn PortalFetch,
) -> Result<Vec<Candidate<Register>>, ResolveError> {
    let mut found = Vec::new();
    for _ in 0..pages {
        let filters = settings.page_filters(citation, keys, RESULT_SIZE, found.len());
        let answer = search_answer(settings, &filters, fetch).await?;
        let (rows, total) = rows(settings, &answer, citation)?;
        let last = rows.is_empty() || found.len() + rows.len() >= total;
        found.extend(rows);
        let cited = citation.call_number.as_ref();
        let carried = cited.is_none_or(|cited| {
            found.iter().any(|row| {
                row.call_number
                    .as_deref()
                    .is_some_and(|written| cited.matches(written))
            })
        });
        if last || carried {
            break;
        }
    }
    Ok(found)
}

async fn resolve(
    archive: &Archive,
    collection: &Collection,
    citation: &CitationParts,
    fetch: &dyn PortalFetch,
) -> Result<ArchiveTarget, ResolveError> {
    let settings = read_settings(collection, fetch).await?;
    let Some(keys) = keys(&settings, citation, fetch).await? else {
        return Ok(ArchiveTarget::Results {
            url: settings.results_page(citation, &Keys::default()),
            matches: Some(0),
            candidates: Vec::new(),
        });
    };
    let results = |matches| ArchiveTarget::Results {
        url: settings.results_page(citation, &keys),
        matches: Some(matches),
        candidates: Vec::new(),
    };

    let rows = search(&settings, citation, &keys, MAX_PAGES, fetch).await?;
    let localities = settings.localities(citation);
    let localities: Vec<&str> = localities.iter().map(String::as_str).collect();
    // A locality the portal lists under another name: one more search, of
    // one page, for that name (Archive Portals §4.3, step 2).
    let names = search_again(&settings, citation, &rows, &localities);
    let again = first_found(&settings, citation, names, &keys, fetch).await?;
    let rows = of_person(
        match &again {
            Some((_, rows)) => rows,
            None => &rows,
        },
        citation,
    );
    let rows = &rows;
    let results = |matches| match &again {
        Some((url, _)) => ArchiveTarget::Results {
            url: url.clone(),
            matches: Some(matches),
            candidates: Vec::new(),
        },
        None => results(matches),
    };
    let chosen;
    let (row, split) = match select(rows, citation, &localities) {
        Selection::One(row) => (row, None),
        Selection::Many(matches) => {
            match one_of_many(&settings, citation, &keys, rows, &localities, fetch).await? {
                Some((row, part)) => {
                    chosen = row;
                    (&chosen, part)
                }
                None => return Ok(listing(results(matches), rows, citation, &localities)),
            }
        }
    };
    let cited_count = citation.view_count;
    let citation = split.as_ref().map_or(citation, |part| &part.citation);
    let record = &row.payload.record;
    // A register listed without images cannot be opened on a view.
    let Some(viewer) = row.payload.viewer.as_deref() else {
        return Ok(results(1));
    };
    // A portal read by its pages refuses the viewer's image list to a
    // script, which would cost the next pages too: the row's count stands
    // for it, a row without one leaving the viewer to bound the view, and
    // the views go without their ARKs. Its archives are `portal`.
    let (sources, image_count, declared) = if settings.reads_pages() {
        (Vec::new(), row.images.map_or(usize::MAX, usize::from), None)
    } else {
        let images = page::viewer_sources(&fetch.get(viewer).await?, &settings.origin)?;
        let count = images.sources.len();
        (images.sources, count, images.licence)
    };

    // The viewer's address of image `index` (zero-based): the image's own
    // file and position where the image list names them, the row's viewer
    // address and the index otherwise.
    let anchor = |index: u16| {
        sources
            .get(usize::from(index))
            .and_then(|source| source.viewer_anchor(viewer))
            .unwrap_or_else(|| format!("{viewer}/{index}"))
    };

    let cited = cited_views(citation, image_count, row.period.as_deref());
    let views = archive_views(
        archive,
        &settings,
        &cited,
        &sources,
        |view| settings.view_url(record, &anchor(view - 1)),
        fetch,
    )
    .await?;
    let declared =
        declared.and_then(|text| DeclaredLicence::declared(LicenceSource::ViewerAnswer, &text));
    let target = view_target(
        archive,
        citation,
        row.call_number.as_deref(),
        image_count,
        settings.view_url(record, &anchor(0)),
        views,
    )
    .declaring(declared);
    Ok(renumbered(target, split.as_ref(), cited_count))
}

/// The views of a part are not the microfilm's numbers: the reader is told
/// the numbering changed.
fn renumbered(
    mut target: ArchiveTarget,
    part: Option<&MicrofilmPart>,
    cited_count: Option<u16>,
) -> ArchiveTarget {
    if let (Some(part), Some(cited_count), ArchiveTarget::View { renumbering, .. }) =
        (part, cited_count, &mut target)
    {
        *renumbering = Some(Renumbering {
            cited_count,
            shifted_by: part.offset,
        });
    }
    target
}

/// The register among several rows a citation selected, if one stands for
/// them: a register the portal lists twice, alike in every part it shows
/// (Loire-Atlantique's `3 E 56 / 1` of one year, twice), either row; or the
/// part of a microfilm the portal now serves in parts, found among the rows
/// of a search over the whole cited period, with the citation as that part
/// numbers its views.
async fn one_of_many(
    settings: &Settings,
    citation: &CitationParts,
    keys: &Keys,
    rows: &[Candidate<Register>],
    localities: &[&str],
    fetch: &dyn PortalFetch,
) -> Result<Option<(Candidate<Register>, Option<MicrofilmPart>)>, ResolveError> {
    let kept = narrow(rows, citation, localities);
    let twice = listed_twice(&kept, |register| {
        (
            register.viewer.is_some(),
            register.localities.clone(),
            register.title.clone(),
            register.names.clone(),
        )
    });
    if let Some(row) = twice.or_else(|| own_commune(&kept)) {
        return Ok(Some((row.clone(), None)));
    }
    let Some(wide) = settings.spanning(citation) else {
        return Ok(None);
    };
    let spanned = search(&wide, citation, keys, MAX_PAGES, fetch).await?;
    Ok(microfilm_part(&spanned, citation, localities).map(|(row, part)| (row.clone(), Some(part))))
}

/// The commune's own register among rows the citation cannot tell apart,
/// the others being those of communes merged into it: a row naming, besides
/// its commune, a former commune of it, written `Ost (Ayzac-Ost)`, is that
/// former commune's register (Hautes-Pyrénées' `2 E 3/80`, one call number
/// for the registers of Ayzac-Ost and of Ost). The one row naming none is
/// the commune's own, which a citation naming the commune alone means;
/// `None` unless exactly one row names none and every other names one.
fn own_commune<'c>(kept: &[&'c Candidate<Register>]) -> Option<&'c Candidate<Register>> {
    let merged = |row: &Candidate<Register>| {
        let commune = row.locality.as_deref().map(fold).unwrap_or_default();
        row.payload.localities.iter().any(|name| {
            former_commune_of(name).is_some_and(|of| !commune.is_empty() && fold(of) == commune)
        })
    };
    let (own, others): (Vec<&Candidate<Register>>, Vec<&Candidate<Register>>) =
        kept.iter().copied().partition(|row| !merged(row));
    match (own.as_slice(), others.is_empty()) {
        ([only], false) => Some(*only),
        _ => None,
    }
}

/// The commune a former commune's name places it in: `Ayzac-Ost` for
/// `Ost (Ayzac-Ost)`.
fn former_commune_of(name: &str) -> Option<&str> {
    let (former, of) = name.trim().strip_suffix(')')?.rsplit_once('(')?;
    (!former.trim().is_empty() && !of.trim().is_empty()).then(|| of.trim())
}

/// The first of the `names` whose search, of one page, lists rows: its
/// results page and rows ([`search_renamed`]).
async fn first_found(
    settings: &Settings,
    citation: &CitationParts,
    names: Vec<String>,
    keys: &Keys,
    fetch: &dyn PortalFetch,
) -> Result<Option<(String, Vec<Candidate<Register>>)>, ResolveError> {
    for name in names {
        if let Some(found) = search_renamed(settings, citation, name, keys, fetch).await? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// One search, of one page, of the citation with its locality `renamed`:
/// its results page and rows, unless it lists none.
async fn search_renamed(
    settings: &Settings,
    citation: &CitationParts,
    renamed: String,
    keys: &Keys,
    fetch: &dyn PortalFetch,
) -> Result<Option<(String, Vec<Candidate<Register>>)>, ResolveError> {
    let renamed = CitationParts {
        locality: renamed,
        ..citation.clone()
    };
    let rows = search(settings, &renamed, keys, 1, fetch).await?;
    Ok((!rows.is_empty()).then(|| (settings.results_page(&renamed, keys), rows)))
}

/// The views of the `cited` images, each at the viewer address `url` gives
/// its number: with its image on an IIIF archive, its ARK and its original
/// where the image list (`sources`) names them.
async fn archive_views(
    archive: &Archive,
    settings: &Settings,
    cited: &[CitedView],
    sources: &[page::Source],
    url: impl Fn(u16) -> String,
    fetch: &dyn PortalFetch,
) -> Result<Vec<ArchiveView>, ResolveError> {
    let mut views = Vec::with_capacity(cited.len());
    for view in cited {
        let source = sources.get(usize::from(view.view) - 1);
        let image = match (archive.display, source) {
            (Display::Iiif, Some(source)) => Some(image(settings, source, fetch).await?),
            (Display::Iiif, None) => return Err(unexpected("no image list for an iiif archive")),
            (Display::Portal, _) => None,
        };
        views.push(ArchiveView {
            view: view.view,
            url: url(view.view),
            ark: source
                .and_then(|source| source.ark.as_ref())
                .map(|ark| format!("{}{ark}", settings.origin)),
            image,
            original: source.map(|source| original(settings, source)),
        });
    }
    Ok(views)
}

/// The part of a microfilm the cited views fall in, with the citation as
/// that part numbers them.
struct MicrofilmPart {
    citation: CitationParts,
    /// The images of the microfilm before the part.
    offset: u16,
}

/// A cited microfilm the portal now serves as consecutive parts of one
/// digitisation, numbered within it (`4E 1995 5Mi 335 TER [1112990/1]`,
/// `4E 1996 5Mi 335 TER [1112990/2]`): the parts whose images, in order,
/// count the cited view count exactly and whose periods meet the cited one,
/// carrying the cited call number where the citation gives one. Exactly one
/// run of parts must so add up; the cited views are then counted within it,
/// and the part holding the first is opened on them. Rows of other
/// localities, and parts that are not numbered, never take part.
fn microfilm_part<'r>(
    rows: &'r [Candidate<Register>],
    citation: &CitationParts,
    localities: &[&str],
) -> Option<(&'r Candidate<Register>, MicrofilmPart)> {
    let count = citation.view_count?;
    let first = citation.views.first()?.view;
    let cited = period_ranges(citation.period.as_deref()?);
    let digitisations = numbered_parts(rows, citation, localities, &cited);
    let runs = runs_counting(&digitisations, count);
    let [run] = runs.as_slice() else {
        return None;
    };
    part_holding(run, citation, first)
}

/// The rows of the cited locality that are numbered parts of a
/// digitisation, with images, a viewer and a period meeting the `cited`
/// one, carrying the cited call number where the citation gives one; by
/// digitisation, then part number.
fn numbered_parts<'r>(
    rows: &'r [Candidate<Register>],
    citation: &CitationParts,
    localities: &[&str],
    cited: &[(u16, u16)],
) -> BTreeMap<&'r str, BTreeMap<u32, &'r Candidate<Register>>> {
    let meets = |row: &Candidate<Register>| {
        row.period.as_deref().is_some_and(|period| {
            period_ranges(period).iter().any(|span| {
                cited
                    .iter()
                    .any(|cited| span.0 <= cited.1 && cited.0 <= span.1)
            })
        })
    };
    let carries = |row: &Candidate<Register>| {
        citation.call_number.as_ref().is_none_or(|cited| {
            row.call_number
                .as_deref()
                .is_some_and(|written| cited.matches(written))
        })
    };
    let mut digitisations: BTreeMap<&str, BTreeMap<u32, &Candidate<Register>>> = BTreeMap::new();
    for row in of_cited_locality(rows, citation, localities) {
        let Some((digitisation, part)) = row.call_number.as_deref().and_then(numbered_part) else {
            continue;
        };
        if row.images.is_some() && row.payload.viewer.is_some() && meets(row) && carries(row) {
            digitisations
                .entry(digitisation)
                .or_default()
                .entry(part)
                .or_insert(row);
        }
    }
    digitisations
}

/// The runs of consecutive parts of one digitisation whose images, in
/// order, count `count` exactly.
fn runs_counting<'r>(
    digitisations: &BTreeMap<&str, BTreeMap<u32, &'r Candidate<Register>>>,
    count: u16,
) -> Vec<Vec<(u32, &'r Candidate<Register>)>> {
    let mut runs = Vec::new();
    for parts in digitisations.values() {
        let parts: Vec<(u32, &Candidate<Register>)> =
            parts.iter().map(|(part, row)| (*part, *row)).collect();
        for start in 0..parts.len() {
            let mut total: u32 = 0;
            for end in start..parts.len() {
                if end > start && parts[end].0 != parts[end - 1].0 + 1 {
                    break;
                }
                total += u32::from(parts[end].1.images.unwrap_or_default());
                if total == u32::from(count) {
                    runs.push(parts[start..=end].to_vec());
                }
                if total >= u32::from(count) {
                    break;
                }
            }
        }
    }
    runs
}

/// The part of `run` holding the `first` cited view, with the citation as
/// that part numbers its views.
fn part_holding<'r>(
    run: &[(u32, &'r Candidate<Register>)],
    citation: &CitationParts,
    first: u16,
) -> Option<(&'r Candidate<Register>, MicrofilmPart)> {
    let mut offset: u16 = 0;
    for &(_, row) in run {
        let images = row.images.unwrap_or_default();
        if first <= offset + images {
            let views = citation
                .views
                .iter()
                .filter(|view| view.view > offset && view.view <= offset + images)
                .map(|view| CitedView {
                    view: view.view - offset,
                    side: view.side,
                })
                .collect();
            let citation = CitationParts {
                views,
                view_count: Some(images),
                ..citation.clone()
            };
            return Some((row, MicrofilmPart { citation, offset }));
        }
        offset += images;
    }
    None
}

/// The digitisation and part number a call number ends with, in brackets:
/// `1112990` and `2` for `4E 1996 5Mi 335 TER [1112990/2]`.
fn numbered_part(call_number: &str) -> Option<(&str, u32)> {
    let inside = call_number
        .trim_end()
        .strip_suffix(']')?
        .rsplit_once('[')?
        .1;
    let (digitisation, part) = inside.split_once('/')?;
    let digitisation = digitisation.trim();
    (!digitisation.is_empty() && digitisation.bytes().all(|byte| byte.is_ascii_digit()))
        .then_some(())?;
    Some((digitisation, part.trim().parse().ok()?))
}

/// A `Results` target with the registers it left described (§5.2): those the
/// citation could not tell apart, or, where none matched, the rows the
/// search listed first, so the reader sees what the portal holds instead.
fn listing(
    mut target: ArchiveTarget,
    rows: &[Candidate<Register>],
    citation: &CitationParts,
    localities: &[&str],
) -> ArchiveTarget {
    if let ArchiveTarget::Results { candidates, .. } = &mut target {
        let kept = narrow(rows, citation, localities);
        let shown: Vec<&Candidate<Register>> = if kept.is_empty() {
            rows.iter().take(LISTED_UNMATCHED).collect()
        } else {
            kept
        };
        *candidates = shown
            .into_iter()
            .map(|row| describe(row, citation, title(&row.payload)))
            .collect();
    }
    target
}

/// Whether a register's range of surnames holds the surname of `key`, its
/// folded letters: from its first surname to its last, both included.
fn holds_surname(register: &Register, key: &[char]) -> bool {
    register.names.as_ref().is_some_and(|(first, last)| {
        letters(first).as_slice() <= key && key <= letters(last).as_slice()
    })
}

/// A register's title for the reader choosing among several: the record's,
/// followed by the range of surnames of a table split by them
/// (`V99E 999, Exemple – Sample`).
fn title(register: &Register) -> Option<String> {
    let Some((first, last)) = &register.names else {
        return register.title.clone();
    };
    let range = format!("{first} – {last}");
    Some(match &register.title {
        Some(title) => format!("{title}, {range}"),
        None => range,
    })
}

/// A view's whole image: the image path the viewer lists is an IIIF Image
/// API 2 service on the portal's origin, on the platform's own route or its
/// image server, whose `full/full` is the image at its full size.
fn original(settings: &Settings, source: &page::Source) -> OriginalImage {
    let service = format!("{}{}", settings.origin, source.src);
    OriginalImage::Iiif {
        url: format!("{service}/full/full/0/default.jpg"),
        service,
    }
}

/// The name the collection is searched for once more when the rows found
/// for the cited locality hold no register of it and name it nowhere: a
/// name the place dictionary knows for it, or the cited name without its
/// qualifier, whose text match finds every name extending it
/// ([`locality::search_again`]), then, for a parish cited with two
/// communes, the second one (`Artigues` for `Sère-ez-Angles et Artigues`,
/// the first having been renamed since): the names to search in turn, until
/// one finds rows. None for a collection whose rows show no locality or
/// whose locality filter takes listed values.
fn search_again(
    settings: &Settings,
    citation: &CitationParts,
    rows: &[Candidate<Register>],
    localities: &[&str],
) -> Vec<String> {
    let text = settings
        .fields
        .locality
        .as_ref()
        .is_some_and(|filter| !filter.keyed);
    if !text || localities.is_empty() || citation.locality.is_empty() {
        return Vec::new();
    }
    let wanted: Vec<String> = localities.iter().map(|locality| fold(locality)).collect();
    let others = OtherNames::new(citation, localities);
    let named = rows.iter().any(|row| {
        row.locality
            .as_deref()
            .is_some_and(|locality| wanted.contains(&fold(locality)) || others.is_known(locality))
    });
    if named || !matches!(select(rows, citation, localities), Selection::Many(0)) {
        return Vec::new();
    }
    let second = locality::two_communes(&citation.locality).map(|(_, second)| second.to_owned());
    let mut names: Vec<String> = locality::search_again(citation).into_iter().collect();
    names.extend(second.filter(|second| !names.contains(second)));
    names
}

/// The image of one view, for a `display: "iiif"` archive: its size from the
/// service's `info.json`, and addresses built on the portal's own image path
/// rather than on the service's `@id`, which names an internal host.
async fn image(
    settings: &Settings,
    source: &page::Source,
    fetch: &dyn PortalFetch,
) -> Result<ArchiveImage, ResolveError> {
    let info = image_info(&fetch.get(&format!("{}/info.json", source.src)).await?)?;
    Ok(info.image(&format!("{}{}", settings.origin, source.src)))
}
