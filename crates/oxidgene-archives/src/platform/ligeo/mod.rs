//! Ligeo Diffusion (Boscop), the publishing software of many French
//! departmental archives.
//!
//! Each collection is one search of the portal ("recherche"), named in the
//! path and placed in the menu by a node number, or the search within one
//! finding aid. Its form is a plain `GET` whose results are server-rendered
//! HTML, a table or a list of notices whose columns or labels differ from
//! portal to portal and are read by their text. The cited register is
//! selected among the rows (`select`), after each row's places are matched
//! with the cited locality and parish; its viewer address is
//! `/ark:/<naan>/<id>/<tag>/<group>/<view>`, and for a `display: "iiif"`
//! archive its IIIF Presentation 2 manifest gives the image count and sizes.
//! An index of persons whose settings name a surname input is searched by
//! the cited person's surname where the other parts leave several persons.
//! Archive Portals §4.5 specifies the requests.

#[cfg(any(test, feature = "live"))]
mod live;
mod page;
mod place;
mod settings;
#[cfg(test)]
mod tests;

use super::iiif::{PICTURE_BOUND, THUMBNAIL_MIN_WIDTH, image_info};
use super::locality::{self, OtherNames};
use super::markup::fold;
use super::select::{Candidate, Selection, describe, parish_key, select};
use super::view::{cited_views, view_target};
use super::{BoxFuture, Platform, PortalEndpoint};
use crate::catalog::{Archive, CatalogError, Collection, Display};
use crate::citation::{Act, CitationParts, CitedPerson, Series};
use crate::transport::PortalFetch;
use crate::{ArchiveImage, ArchiveTarget, ArchiveView, OriginalImage, ResolveError};
use page::Row;
use settings::Settings;
#[cfg(test)]
use settings::{Columns, Names};

/// The Ligeo adapter.
pub struct Ligeo;

impl Platform for Ligeo {
    fn id(&self) -> &'static str {
        "ligeo"
    }

    fn validate(&self, collection: &Collection) -> Result<(), CatalogError> {
        Settings::read(collection).map(drop)
    }

    fn endpoint(&self, collection: &Collection) -> Option<PortalEndpoint> {
        let settings = Settings::read(collection).ok()?;
        Some(PortalEndpoint {
            start: settings.search_page(),
            origin: settings.origin,
            other_origins: Vec::new(),
            access: settings.transport,
            insecure_http: false,
        })
    }

    fn results_url(&self, collection: &Collection, citation: &CitationParts) -> Option<String> {
        let settings = Settings::read(collection).ok()?;
        let named = settings.names_first(citation);
        let path = settings.results_path(&settings.filters(citation, named, false));
        Some(format!("{}{path}", settings.origin))
    }

    fn searches_by_name(&self, collection: &Collection) -> bool {
        Settings::read(collection).is_ok_and(|settings| settings.fields.surname.is_some())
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

    /// A `display: "portal"` archive's resolution reads no manifest: the
    /// register's, which its viewer loads, names each canvas's image
    /// service. One request per register.
    fn originals<'a>(
        &'a self,
        _archive: &'a Archive,
        collection: &'a Collection,
        _citation: &'a CitationParts,
        target: &'a mut ArchiveTarget,
        fetch: &'a dyn PortalFetch,
    ) -> BoxFuture<'a, Result<(), ResolveError>> {
        Box::pin(originals(collection, target, fetch))
    }
}

/// The originals of the views of `target` the resolution left without one,
/// from the register's manifest, read once.
async fn originals(
    collection: &Collection,
    target: &mut ArchiveTarget,
    fetch: &dyn PortalFetch,
) -> Result<(), ResolveError> {
    let settings = Settings::read(collection)
        .map_err(|_| ResolveError::UnexpectedResponse("ligeo: unusable settings".to_owned()))?;
    let ArchiveTarget::View { views, .. } = target else {
        return Ok(());
    };
    let mut canvases: Option<Vec<page::Canvas>> = None;
    for view in views.iter_mut().filter(|view| view.original.is_none()) {
        if canvases.is_none() {
            let register = view
                .url
                .strip_prefix(settings.origin.as_str())
                // `<register's viewer>/<view>`.
                .and_then(|path| path.rsplit_once('/'))
                .and_then(|(viewer, _)| page::Register::parse(viewer))
                .ok_or_else(|| {
                    ResolveError::UnexpectedResponse(
                        "ligeo: a view's address names no register".to_owned(),
                    )
                })?;
            canvases = Some(page::manifest(&fetch.get(&register.manifest()).await?)?);
        }
        let canvas = canvases
            .as_deref()
            .and_then(|canvases| canvases.get(usize::from(view.view) - 1))
            .ok_or_else(|| {
                ResolveError::UnexpectedResponse(
                    "ligeo: the manifest lists fewer images than the cited view".to_owned(),
                )
            })?;
        view.original = original(&settings, canvas);
    }
    Ok(())
}

/// A view's whole image: its canvas's image service, an IIIF Image API 2
/// service on the portal's origin, at its full size.
fn original(settings: &Settings, canvas: &page::Canvas) -> Option<OriginalImage> {
    let service = canvas
        .service
        .as_deref()
        .and_then(|service| settings.on_origin(service, "/iiif/"))?;
    Some(OriginalImage::Iiif {
        url: format!("{service}/full/full/0/default.jpg"),
        service,
    })
}

/// The rows of an answer the citation does not settle that are described
/// for its reader, the first ones of the page (Archive Portals §4.3).
const LISTED: usize = 10;

async fn resolve(
    archive: &Archive,
    collection: &Collection,
    citation: &CitationParts,
    fetch: &dyn PortalFetch,
) -> Result<ArchiveTarget, ResolveError> {
    let settings = Settings::read(collection).map_err(|_| ResolveError::NoAdapter)?;
    let (path, found) = search(&settings, citation, fetch).await?;
    let results = |matches| ArchiveTarget::Results {
        url: format!("{}{path}", settings.origin),
        matches: Some(matches),
        candidates: found
            .rows
            .iter()
            .take(LISTED)
            .map(|row| describe(row, citation, None))
            .collect(),
    };

    // More answers than rows: the portal paginates, and the cited register
    // may be on a page not read.
    if paginated(&found) {
        return Ok(results(found.total.unwrap_or_default()));
    }
    let row = match choose(&found.rows, citation, &settings) {
        Selection::One(row) => row,
        Selection::Many(matches) => return Ok(results(matches)),
    };
    let Some(register) = &row.payload.register else {
        return Ok(results(1));
    };

    let mut canvases = Vec::new();
    let image_count = match archive.display {
        Display::Iiif => {
            canvases = page::manifest(&fetch.get(&register.manifest()).await?)?;
            canvases.len()
        }
        // Without a manifest the count is the row's; a row that shows none
        // leaves the portal's viewer to bound the view.
        Display::Portal => row.images.map_or(usize::MAX, usize::from),
    };

    let cited = cited_views(citation, image_count, row.period.as_deref());
    let mut views = Vec::with_capacity(cited.len());
    for view in cited {
        let canvas = canvases.get(usize::from(view.view) - 1);
        views.push(ArchiveView {
            view: view.view,
            url: settings.view_url(register, view.view),
            ark: canvas
                .and_then(|canvas| canvas.ark.as_deref())
                .and_then(|ark| settings.on_origin(ark, "/ark:/")),
            image: match canvas {
                Some(canvas) => Some(image(&settings, canvas, fetch).await?),
                None => None,
            },
            original: canvas.and_then(|canvas| original(&settings, canvas)),
        });
    }
    Ok(view_target(
        archive,
        citation,
        row.call_number.as_deref(),
        image_count,
        settings.view_url(register, 1),
        views,
    ))
}

/// The search's path and answer. A cited call number the portal writes
/// otherwise finds nothing: the search by the other parts then runs, once.
/// A portal listing the cited locality under another name finds no register
/// of it: the search for that name then runs, once. More registers than the
/// page shows, on a form that takes a parish, are searched once more with
/// the cited parish, whose registers are kept unless there are none. An
/// index of persons whose rows the other parts leave several, or more than
/// a page, is searched once more with the cited person's surname, unless it
/// went with the first search (Archive Portals §4.5, step 1).
async fn search(
    settings: &Settings,
    citation: &CitationParts,
    fetch: &dyn PortalFetch,
) -> Result<(String, page::Found), ResolveError> {
    let named = settings.names_first(citation);
    let mut parish = false;
    let (mut path, mut found) = run(settings, citation, named, parish, fetch).await?;
    let mut searched = citation.clone();
    if lacks_call_number(&found, citation, settings) {
        searched.call_number = None;
        (path, found) = run(settings, &searched, named, parish, fetch).await?;
    }
    (path, found) = any_act(settings, &searched, named, (path, found), fetch).await?;
    if let Some(locality) = search_again(&found, citation, settings) {
        let renamed = CitationParts {
            locality,
            ..searched.clone()
        };
        let (again, answer) = run(settings, &renamed, named, parish, fetch).await?;
        if !answer.rows.is_empty() {
            (path, found, searched) = (again, answer, renamed);
        }
    }
    if wants_parish(&found, &searched, settings) {
        let (again, answer) = run(settings, &searched, named, true, fetch).await?;
        if !answer.rows.is_empty() {
            (path, found, parish) = (again, answer, true);
        }
    }
    if !wants_surname(named, &found, &searched, citation, settings) {
        return Ok((path, found));
    }
    let (again, answer) = run(settings, &searched, true, parish, fetch).await?;
    Ok(if answer.rows.is_empty() {
        (path, found)
    } else {
        (again, answer)
    })
}

/// One search of `citation`, with the cited person's surname when `named`
/// and the cited parish when `parish`.
async fn run(
    settings: &Settings,
    citation: &CitationParts,
    named: bool,
    parish: bool,
    fetch: &dyn PortalFetch,
) -> Result<(String, page::Found), ResolveError> {
    let path = settings.results_path(&settings.filters(citation, named, parish));
    let found = page::results(&fetch.get(&path).await?, &settings.columns)?;
    Ok((path, found))
}

/// The rows of the search without its act filter, when those found show
/// call numbers but not the cited one and they carry it: a portal may file a register
/// under no kind of act (the Val-d'Oise's `E-DEPOT 6 E2`, which a search
/// for baptisms leaves out); else the search `found`.
async fn any_act(
    settings: &Settings,
    citation: &CitationParts,
    named: bool,
    found: (String, page::Found),
    fetch: &dyn PortalFetch,
) -> Result<(String, page::Found), ResolveError> {
    let (Some(act), Some(cited)) = (&settings.fields.act, &citation.call_number) else {
        return Ok(found);
    };
    let carries = |answer: &page::Found| {
        answer.rows.iter().any(|row| {
            row.call_number
                .as_deref()
                .is_some_and(|written| cited.matches(written))
        })
    };
    // A portal showing no call number cannot carry the cited one.
    let shown = found.1.rows.iter().any(|row| row.call_number.is_some());
    if !shown || carries(&found.1) {
        return Ok(found);
    }
    let mut query = settings.filters(citation, named, false);
    query.without(act);
    let path = settings.results_path(&query);
    let answer = page::results(&fetch.get(&path).await?, &settings.columns)?;
    Ok(if carries(&answer) {
        (path, answer)
    } else {
        found
    })
}

/// Whether nothing answered a cited call number the form takes: the portal
/// may write it otherwise, and the other parts are searched without it.
fn lacks_call_number(found: &page::Found, citation: &CitationParts, settings: &Settings) -> bool {
    found.rows.is_empty() && settings.fields.call_number.is_some() && citation.call_number.is_some()
}

/// Whether more registers than the page shows are searched once more with
/// the cited parish, on a form that takes one.
fn wants_parish(found: &page::Found, searched: &CitationParts, settings: &Settings) -> bool {
    paginated(found) && settings.fields.parish.is_some() && searched.parish.is_some()
}

/// Whether an index of persons is searched once more with the cited
/// person's surname: not done yet, and the answer leaves several rows.
fn wants_surname(
    named: bool,
    found: &page::Found,
    searched: &CitationParts,
    citation: &CitationParts,
    settings: &Settings,
) -> bool {
    !named && settings.names(searched) && !singles_out(found, citation, settings)
}

/// Whether the portal counts more answers than the page shows.
fn paginated(found: &page::Found) -> bool {
    found.total.is_some_and(|total| total > found.rows.len())
}

/// Whether an answer leaves nothing a surname could narrow: all on its
/// page, with one row at most, none to open, or one chosen.
fn singles_out(found: &page::Found, citation: &CitationParts, settings: &Settings) -> bool {
    !paginated(found)
        && (found.rows.len() <= 1
            || !found.rows.iter().any(|row| row.payload.register.is_some())
            || matches!(choose(&found.rows, citation, settings), Selection::One(_)))
}

/// The person a row of an index names: `SURNAME, Given, Given`, or the
/// surname alone.
pub(super) fn person_of(text: &str) -> Option<CitedPerson> {
    let (surname, given) = text.split_once(',').unwrap_or((text, ""));
    let surname = surname.trim();
    let given: Vec<&str> = given
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    (!surname.is_empty()).then(|| CitedPerson {
        surname: surname.to_owned(),
        given_names: (!given.is_empty()).then(|| given.join(" ")),
    })
}

/// Whether a row's person is the cited one, case, accents and punctuation
/// aside: every word of the cited surname is one of the row's surname (a
/// particle written after it, `EXEMPLE (de la)`), and the first cited given
/// name is among the row's, where both give them.
fn is_person(row: &CitedPerson, cited: &CitedPerson) -> bool {
    let words =
        |text: &str| -> Vec<String> { fold(text).split_whitespace().map(str::to_owned).collect() };
    let within = |part: &str, whole: &str| {
        let (part, whole) = (words(part), words(whole));
        !part.is_empty() && part.iter().all(|word| whole.contains(word))
    };
    let first_given = cited
        .given_names
        .as_deref()
        .and_then(|given| given.split_whitespace().next());
    within(&cited.surname, &row.surname)
        && match (first_given, row.given_names.as_deref()) {
            (Some(first), Some(given)) => within(first, given),
            _ => true,
        }
}

/// The rows of the cited person, when some name them; otherwise every row,
/// the tree and the register spelling a name differently. Rows that name no
/// person, or a citation without one, keep them all.
fn of_person<'r>(
    rows: &'r [Candidate<Row>],
    person: Option<&CitedPerson>,
) -> Vec<&'r Candidate<Row>> {
    let all: Vec<&Candidate<Row>> = rows.iter().collect();
    let Some(person) = person else {
        return all;
    };
    let named: Vec<&Candidate<Row>> = rows
        .iter()
        .filter(|row| {
            row.payload
                .person
                .as_deref()
                .and_then(person_of)
                .is_some_and(|named| is_person(&named, person))
        })
        .collect();
    if named.is_empty() { all } else { named }
}

/// The name the collection is searched for once more when its answer for
/// the cited locality holds no register of it: a portal that lists the
/// commune under another name — a name the place dictionary knows for it,
/// or the cited name without its qualifier (`Exampleville` for
/// `Exampleville-sous-Bois`), whose substring match finds every name
/// extending it. `None` when the answer names the cited locality, runs past
/// its page, or the collection searches by no locality.
fn search_again(
    found: &page::Found,
    citation: &CitationParts,
    settings: &Settings,
) -> Option<String> {
    if settings.fields.locality.is_none()
        || !settings.columns.locate()
        || found.total.is_some_and(|total| total > found.rows.len())
    {
        return None;
    }
    let wanted = fold(&citation.locality);
    let others = OtherNames::new(citation, &[&wanted]);
    let named = found.rows.iter().any(|row| {
        row.payload
            .places
            .iter()
            .any(|place| place.as_locality(&wanted).is_some() || others.is_known(&place.name))
    });
    if named || !matches!(choose(&found.rows, citation, settings), Selection::Many(0)) {
        return None;
    }
    locality::search_again(citation)
}

/// The act of a row as a citation of `act` reads it: a table named alone,
/// of no kind (`Tables du 1er janvier 1730 au 31 août 1768`), that a search
/// of the tables of successions lists is one of them; any other act as read.
fn act_as_cited(row: &Candidate<Row>, act: &Act) -> Option<String> {
    match act {
        Act::Series(Series::SuccessionTables) if row.payload.bare_table => Some(act.to_string()),
        _ => row.act.clone(),
    }
}

/// A row as the citation reads it: its act as [`act_as_cited`] reads it;
/// when one of its places is the cited locality, or lies within it, the
/// row's locality is the cited one, with the place within it as its parish;
/// failing that, when one of its places names the cited locality under
/// another name ([`OtherNames`]), the row's locality is that place's name,
/// which selection weighs. When one of the parishes it names is the cited
/// parish, its parish is the cited one.
fn as_cited(
    row: &Candidate<Row>,
    act: &Act,
    wanted: &str,
    others: &OtherNames,
    parish: Option<&str>,
) -> Candidate<()> {
    let mut read = Candidate {
        locality: row.locality.clone(),
        call_number: row.call_number.clone(),
        act: act_as_cited(row, act),
        parish: row.parish.clone(),
        period: row.period.clone(),
        images: row.images,
        numbers: row.numbers,
        payload: (),
    };
    let places = &row.payload.places;
    if let Some(within) = places.iter().find_map(|place| place.as_locality(wanted)) {
        read.locality = Some(wanted.to_owned());
        read.parish = read.parish.or(within);
    } else if !wanted.is_empty()
        && let Some(place) = others.best(places, |place| place.name.clone()).first()
    {
        read.locality = Some(place.name.clone());
    }
    if let Some(parish) = parish {
        let named = row
            .payload
            .parishes
            .iter()
            .chain(places.iter().filter_map(|place| place.parish.as_ref()))
            .chain(places.iter().map(|place| &place.name))
            .any(|name| parish_key(name) == parish);
        if named {
            read.parish = Some(parish.to_owned());
        }
    }
    read
}

/// The row of the cited register, among those with a viewer link: a
/// register listed without one is not digitised. An index's rows of the
/// cited person come first ([`of_person`]). Rows are compared as the
/// citation reads them ([`as_cited`]); a collection whose rows show no
/// locality, a series searched by year alone, keeps every row whatever the
/// cited locality. The call number only breaks a tie: the portals show none
/// (Ain shows an internal reference), or one shared by the registers of
/// every locality or of several acts (Ardèche), so a cited call number a
/// row does not carry must not discard it.
fn choose<'r>(
    rows: &'r [Candidate<Row>],
    citation: &CitationParts,
    settings: &Settings,
) -> Selection<'r, Row> {
    let wanted = if settings.fields.locality.is_some() && settings.columns.locate() {
        fold(&citation.locality)
    } else {
        String::new()
    };
    let parish = citation.parish.as_deref().map(parish_key);
    // The cited person's rows first: another person's sheet is never opened
    // in place of theirs, which may have no viewer link.
    let viewable: Vec<&Candidate<Row>> = of_person(rows, citation.person.as_ref())
        .into_iter()
        .filter(|row| row.payload.register.is_some())
        .collect();
    let mut cited = citation.clone();
    cited.locality.clone_from(&wanted);
    cited.parish.clone_from(&parish);
    let localities = [wanted.as_str()];
    let others = OtherNames::new(&cited, &localities);
    let read: Vec<Candidate<()>> = viewable
        .iter()
        .map(|row| as_cited(row, &citation.act, &wanted, &others, parish.as_deref()))
        .collect();
    let index = |chosen: &Candidate<()>| {
        read.iter()
            .position(|candidate| std::ptr::eq(candidate, chosen))
            .map(|at| viewable[at])
    };

    let mut without = cited.clone();
    without.call_number = None;
    // A renamed commune's register is kept on the cited call number too
    // (`select`), which the first selection ignores: none kept, the call
    // number may keep it.
    let selection = match select(&read, &without, &localities) {
        Selection::Many(count) if count != 1 && cited.call_number.is_some() => {
            match select(&read, &cited, &localities) {
                Selection::One(one) => Selection::One(one),
                Selection::Many(again) => Selection::Many(if count == 0 { again } else { count }),
            }
        }
        other => other,
    };
    match selection {
        Selection::One(one) => index(one).map_or(Selection::Many(1), Selection::One),
        Selection::Many(count) => Selection::Many(count),
    }
}

/// The image of one view, on the portal's own origin: the level 1 service's
/// whole image bounded to the screen, and a tile. The size is the service's
/// own, from its `info.json`: the manifest's canvases declare another size
/// and other proportions than the image the service serves.
async fn image(
    settings: &Settings,
    canvas: &page::Canvas,
    fetch: &dyn PortalFetch,
) -> Result<ArchiveImage, ResolveError> {
    let base = canvas
        .service
        .as_deref()
        .and_then(|service| settings.on_origin(service, "/iiif/"))
        .ok_or_else(|| {
            ResolveError::UnexpectedResponse("ligeo: a canvas lacks its image service".to_owned())
        })?;
    let path = &base[settings.origin.len()..];
    let info = image_info(&fetch.get(&format!("{path}/info.json")).await?)?;
    let (width, height) = (info.width, info.height);
    let picture = if width.max(height) > PICTURE_BOUND {
        // Level 1 sizes by width or height alone, not by a bounding box.
        if width >= height {
            format!("{PICTURE_BOUND},")
        } else {
            format!(",{PICTURE_BOUND}")
        }
    } else {
        "full".to_owned()
    };
    Ok(ArchiveImage {
        picture: format!("{base}/full/{picture}/0/default.jpg"),
        thumbnail: format!("{base}/full/{THUMBNAIL_MIN_WIDTH},/0/default.jpg"),
        width,
        height,
    })
}
