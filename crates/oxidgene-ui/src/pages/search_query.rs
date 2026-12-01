//! The address of a search (`docs/ui-search-results.md` §2): what the
//! results page shows — the names searched, the filters, the order, the view
//! and the page — written in the query string of its route, so that a reload,
//! the history's Back and Forward, a bookmark and a pasted link all open the
//! same results.
//!
//! The query is compact and stable. A key is written only when it differs
//! from its default, in a fixed order; its value is the text typed or a
//! number; what the address names that the page does not know — an unknown
//! key, a malformed number, an order or a view of a later release — is
//! ignored, never an error page.
//!
//! | Key | Value | Default |
//! |---|---|---|
//! | `last`, `first` | the names searched | empty |
//! | `origin` | the view the search was launched from (`person`) | empty |
//! | `sex` | `m`, `f` or `u` | any |
//! | `born`, `died`, `when` | years, `1800..1850`, `1800..`, `..1850` | none |
//! | `job`, `place` | text | empty |
//! | `event` | an event type, `birth`, `marriage`… | any |
//! | `spouse_last`, `spouse_first`, `father_last`, `father_first`, `mother_last`, `mother_first` | text | empty |
//! | `media` | `1` | off |
//! | `tags` | tag ids, comma-separated | none |
//! | `sort` | `relevance`, `name-desc`, `birth`, `birth-desc` (`name` is the default) | `name` |
//! | `view` | `cards` | the list |
//! | `page` | a page number from 2 | 1 |

use std::fmt;

use oxidgene_core::{EventType, Sex};
use uuid::Uuid;

use oxidgene_contract::search::PersonSearchSort;

/// Results per page in the list view.
pub const RESULTS_PER_PAGE: usize = 25;
/// Card (grid) view shows fewer results per page — each cell embeds a
/// mini-pedigree, so a full list-sized page would overload the layout.
pub const GRID_RESULTS_PER_PAGE: usize = 20;
/// The last page the address can name: past it, the offset sent to the
/// server would not fit its 32 bits.
const LAST_PAGE: usize = 1_000_000;

// ── Enums ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortOrder {
    /// Server-side ranking: a name starting with what was typed comes first.
    Relevance,
    #[default]
    NameAZ,
    NameZA,
    BirthAsc,
    BirthDesc,
}

impl SortOrder {
    /// Every order, with the label key the sort menu shows it under.
    pub const ALL: [(SortOrder, &'static str); 5] = [
        (SortOrder::Relevance, "search.sort_relevance"),
        (SortOrder::NameAZ, "search.sort_name_az"),
        (SortOrder::NameZA, "search.sort_name_za"),
        (SortOrder::BirthAsc, "search.sort_birth_asc"),
        (SortOrder::BirthDesc, "search.sort_birth_desc"),
    ];

    /// The order a menu value names, by name A–Z when it names none.
    pub fn parse(value: &str) -> Self {
        Self::ALL
            .iter()
            .map(|(order, _)| *order)
            .find(|order| format!("{order:?}") == value)
            .unwrap_or_default()
    }

    pub fn server_sort(self) -> PersonSearchSort {
        match self {
            SortOrder::Relevance => PersonSearchSort::Relevance,
            SortOrder::NameAZ => PersonSearchSort::NameAsc,
            SortOrder::NameZA => PersonSearchSort::NameDesc,
            SortOrder::BirthAsc => PersonSearchSort::BirthAsc,
            SortOrder::BirthDesc => PersonSearchSort::BirthDesc,
        }
    }

    /// The order's name in the address.
    fn name(self) -> &'static str {
        match self {
            SortOrder::Relevance => "relevance",
            SortOrder::NameAZ => "name",
            SortOrder::NameZA => "name-desc",
            SortOrder::BirthAsc => "birth",
            SortOrder::BirthDesc => "birth-desc",
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .map(|(order, _)| *order)
            .find(|order| order.name() == name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GenderFilter {
    #[default]
    All,
    Male,
    Female,
    Unknown,
}

impl GenderFilter {
    /// Every choice, with the label key its button shows.
    pub const ALL: [(GenderFilter, &'static str); 4] = [
        (GenderFilter::All, "search.all"),
        (GenderFilter::Male, "search.male"),
        (GenderFilter::Female, "search.female"),
        (GenderFilter::Unknown, "search.unknown"),
    ];

    pub fn sex(self) -> Option<Sex> {
        match self {
            GenderFilter::All => None,
            GenderFilter::Male => Some(Sex::Male),
            GenderFilter::Female => Some(Sex::Female),
            GenderFilter::Unknown => Some(Sex::Unknown),
        }
    }

    pub fn label_key(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(filter, _)| *filter == self)
            .map_or("search.all", |(_, key)| key)
    }

    fn letter(self) -> Option<&'static str> {
        match self {
            GenderFilter::All => None,
            GenderFilter::Male => Some("m"),
            GenderFilter::Female => Some("f"),
            GenderFilter::Unknown => Some("u"),
        }
    }

    fn lettered(letter: &str) -> Option<Self> {
        match letter {
            "m" => Some(GenderFilter::Male),
            "f" => Some(GenderFilter::Female),
            "u" => Some(GenderFilter::Unknown),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewMode {
    #[default]
    List,
    Card,
}

impl ViewMode {
    pub fn per_page(self) -> usize {
        match self {
            ViewMode::List => RESULTS_PER_PAGE,
            ViewMode::Card => GRID_RESULTS_PER_PAGE,
        }
    }
}

/// The event types the event filter offers, by menu value.
pub const FILTER_EVENT_TYPES: [(&str, EventType); 8] = [
    ("birth", EventType::Birth),
    ("death", EventType::Death),
    ("baptism", EventType::Baptism),
    ("burial", EventType::Burial),
    ("marriage", EventType::Marriage),
    ("residence", EventType::Residence),
    ("occupation", EventType::Occupation),
    ("census", EventType::Census),
];

pub fn parse_event_type(value: &str) -> Option<EventType> {
    FILTER_EVENT_TYPES
        .iter()
        .find(|(name, _)| *name == value)
        .map(|(_, event_type)| *event_type)
}

fn event_type_name(event_type: EventType) -> Option<&'static str> {
    FILTER_EVENT_TYPES
        .iter()
        .find(|(_, candidate)| *candidate == event_type)
        .map(|(name, _)| *name)
}

// ── The query ────────────────────────────────────────────────────────────

/// A range of years, either end optional.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Years {
    pub from: Option<i32>,
    pub to: Option<i32>,
}

impl Years {
    fn is_empty(self) -> bool {
        self.from.is_none() && self.to.is_none()
    }

    /// `1800..1850`, `1800..` or `..1850`.
    fn written(self) -> String {
        let end = |year: Option<i32>| year.map(|year| year.to_string()).unwrap_or_default();
        format!("{}..{}", end(self.from), end(self.to))
    }

    /// A range written as [`Years::written`] does, or one year for both
    /// ends; empty when it reads as neither.
    fn read(text: &str) -> Self {
        let year = |text: &str| text.trim().parse::<i32>().ok();
        match text.split_once("..") {
            Some((from, to)) => Self {
                from: year(from),
                to: year(to),
            },
            None => Self {
                from: year(text),
                to: year(text),
            },
        }
    }
}

/// A surname and given names searched for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Names {
    pub last: String,
    pub first: String,
}

/// What a search is, as its address says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Criteria {
    pub last: String,
    pub first: String,
    /// Which view the search was launched from — see
    /// [`Route::SearchResults`](crate::router::Route::SearchResults).
    pub origin: String,
    pub gender: GenderFilter,
    pub born: Years,
    pub died: Years,
    pub occupation: String,
    pub place: String,
    pub event: Option<EventType>,
    pub event_years: Years,
    pub spouse: Names,
    pub father: Names,
    pub mother: Names,
    pub has_media: bool,
    pub tags: Vec<Uuid>,
    pub sort: SortOrder,
    pub view: ViewMode,
    pub page: usize,
}

impl Default for Criteria {
    fn default() -> Self {
        Self {
            last: String::new(),
            first: String::new(),
            origin: String::new(),
            gender: GenderFilter::default(),
            born: Years::default(),
            died: Years::default(),
            occupation: String::new(),
            place: String::new(),
            event: None,
            event_years: Years::default(),
            spouse: Names::default(),
            father: Names::default(),
            mother: Names::default(),
            has_media: false,
            tags: Vec::new(),
            sort: SortOrder::default(),
            view: ViewMode::default(),
            page: 1,
        }
    }
}

impl Criteria {
    /// A search for these names, from the view `origin` names.
    pub fn names(last: &str, first: &str, origin: &str) -> Self {
        Self {
            last: last.to_owned(),
            first: first.to_owned(),
            origin: origin.to_owned(),
            ..Self::default()
        }
    }

    /// The keys that differ from their default, in the address's order.
    fn pairs(&self) -> Vec<(&'static str, String)> {
        let mut pairs = Pairs::default();
        pairs.text("last", &self.last);
        pairs.text("first", &self.first);
        pairs.text("origin", &self.origin);
        pairs.some("sex", self.gender.letter().map(str::to_owned));
        pairs.years("born", self.born);
        pairs.years("died", self.died);
        pairs.text("job", &self.occupation);
        pairs.text("place", &self.place);
        pairs.some(
            "event",
            self.event.and_then(event_type_name).map(str::to_owned),
        );
        pairs.years("when", self.event_years);
        for (keys, names) in [
            (["spouse_last", "spouse_first"], &self.spouse),
            (["father_last", "father_first"], &self.father),
            (["mother_last", "mother_first"], &self.mother),
        ] {
            pairs.text(keys[0], &names.last);
            pairs.text(keys[1], &names.first);
        }
        pairs.some("media", self.has_media.then(|| "1".to_owned()));
        let ids: Vec<String> = self.tags.iter().map(Uuid::to_string).collect();
        pairs.some("tags", (!ids.is_empty()).then(|| ids.join(",")));
        pairs.some(
            "sort",
            (self.sort != SortOrder::default()).then(|| self.sort.name().to_owned()),
        );
        pairs.some(
            "view",
            (self.view == ViewMode::Card).then(|| "cards".to_owned()),
        );
        pairs.some("page", (self.page > 1).then(|| self.page.to_string()));
        pairs.0
    }

    /// Takes one `key=value` of an address, a key and a value it knows;
    /// anything else is left aside.
    fn take(&mut self, key: &str, value: &str) {
        match key {
            "last" => self.last = value.to_owned(),
            "first" => self.first = value.to_owned(),
            "origin" => self.origin = value.to_owned(),
            "sex" => self.gender = GenderFilter::lettered(value).unwrap_or_default(),
            "born" => self.born = Years::read(value),
            "died" => self.died = Years::read(value),
            "job" => self.occupation = value.to_owned(),
            "place" => self.place = value.to_owned(),
            "event" => self.event = parse_event_type(value),
            "when" => self.event_years = Years::read(value),
            "spouse_last" => self.spouse.last = value.to_owned(),
            "spouse_first" => self.spouse.first = value.to_owned(),
            "father_last" => self.father.last = value.to_owned(),
            "father_first" => self.father.first = value.to_owned(),
            "mother_last" => self.mother.last = value.to_owned(),
            "mother_first" => self.mother.first = value.to_owned(),
            "media" => self.has_media = value == "1",
            "tags" => {
                self.tags.clear();
                for id in value.split(',').filter_map(|id| Uuid::parse_str(id).ok()) {
                    if !self.tags.contains(&id) {
                        self.tags.push(id);
                    }
                }
            }
            "sort" => self.sort = SortOrder::named(value).unwrap_or_default(),
            "view" => {
                self.view = if value == "cards" {
                    ViewMode::Card
                } else {
                    ViewMode::List
                };
            }
            "page" => {
                self.page = value
                    .parse::<usize>()
                    .ok()
                    .filter(|page| *page >= 1)
                    .map_or(1, |page| page.min(LAST_PAGE));
            }
            _ => {}
        }
    }
}

/// The pairs of a query being written, the defaults left out.
#[derive(Default)]
struct Pairs(Vec<(&'static str, String)>);

impl Pairs {
    fn some(&mut self, key: &'static str, value: Option<String>) {
        self.0.extend(value.map(|value| (key, value)));
    }

    fn text(&mut self, key: &'static str, value: &str) {
        self.some(key, (!value.is_empty()).then(|| value.to_owned()));
    }

    fn years(&mut self, key: &'static str, years: Years) {
        self.some(key, (!years.is_empty()).then(|| years.written()));
    }
}

/// What the router asks of a query: the text after the `?`.
///
/// The router writes it as it is (it escapes a space and a few characters
/// more, never a `%`) and, on the way back, decodes the whole string before
/// handing it over, whatever the `&` and `=` of a value then become. A value
/// is therefore percent-encoded here, and each `%` of the result once more,
/// which the router's decoding takes off.
impl fmt::Display for Criteria {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text: Vec<String> = self
            .pairs()
            .iter()
            .map(|(key, value)| format!("{key}={}", encode(value)))
            .collect();
        f.write_str(&text.join("&").replace('%', "%25"))
    }
}

impl From<&str> for Criteria {
    fn from(query: &str) -> Self {
        let mut found = Self::default();
        for pair in query.split('&') {
            if let Some((key, value)) = pair.split_once('=') {
                found.take(key, &decode(value));
            }
        }
        found
    }
}

/// `value` with what would end a pair or a query written as `%xx`.
fn encode(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '%' | '&' | '=' | '+' | '#' => {
                text.push_str(&format!("%{:02X}", u32::from(character)));
            }
            character if character.is_control() => {
                let mut bytes = [0; 4];
                for byte in character.encode_utf8(&mut bytes).bytes() {
                    text.push_str(&format!("%{byte:02X}"));
                }
            }
            character => text.push(character),
        }
    }
    text
}

/// `value` with each `%xx` taken for its byte; one that is not is kept as
/// it is.
fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = |offset: usize| {
            bytes
                .get(index + offset)
                .and_then(|byte| char::from(*byte).to_digit(16))
        };
        match (bytes[index], hex(1), hex(2)) {
            (b'%', Some(high), Some(low)) => {
                decoded.push((high * 16 + low) as u8);
                index += 3;
            }
            (byte, ..) => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// A search as a route holds it: the [`Criteria`] behind one pointer, for a
/// route variant to stay as small as the others.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchQuery(Box<Criteria>);

impl SearchQuery {
    /// A search for these names, from the view `origin` names.
    pub fn names(last: &str, first: &str, origin: &str) -> Self {
        Criteria::names(last, first, origin).into()
    }
}

impl From<Criteria> for SearchQuery {
    fn from(criteria: Criteria) -> Self {
        Self(Box::new(criteria))
    }
}

impl std::ops::Deref for SearchQuery {
    type Target = Criteria;

    fn deref(&self) -> &Criteria {
        &self.0
    }
}

impl fmt::Display for SearchQuery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&*self.0, f)
    }
}

impl From<&str> for SearchQuery {
    fn from(query: &str) -> Self {
        Criteria::from(query).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A query as the page reads it back: written by the router, whose
    /// parsing then decodes the whole string once.
    fn through_the_router(query: &Criteria) -> Criteria {
        Criteria::from(decode(&query.to_string()).as_str())
    }

    fn everything() -> Criteria {
        Criteria {
            last: "Doe".into(),
            first: "Ann Marie".into(),
            origin: "person".into(),
            gender: GenderFilter::Female,
            born: Years {
                from: Some(1800),
                to: Some(1850),
            },
            died: Years {
                from: Some(1900),
                to: None,
            },
            occupation: "baker".into(),
            place: "Example Town".into(),
            event: Some(EventType::Marriage),
            event_years: Years {
                from: None,
                to: Some(1820),
            },
            spouse: Names {
                last: "Roe".into(),
                first: "Sam".into(),
            },
            father: Names {
                last: "Doe".into(),
                first: String::new(),
            },
            mother: Names {
                last: String::new(),
                first: "Eve".into(),
            },
            has_media: true,
            tags: vec![
                Uuid::from_u128(0x0195_c0de_0000_7000_8000_0000_0000_0001),
                Uuid::from_u128(0x0195_c0de_0000_7000_8000_0000_0000_0002),
            ],
            sort: SortOrder::BirthDesc,
            view: ViewMode::Card,
            page: 3,
        }
    }

    #[test]
    fn a_default_query_writes_nothing() {
        assert_eq!(Criteria::default().to_string(), "");
        assert_eq!(Criteria::from(""), Criteria::default());
    }

    #[test]
    fn the_address_every_link_and_the_topbar_build_still_opens_the_search() {
        let query = Criteria::from("last=Doe&first=Ann&origin=person");
        assert_eq!(query, Criteria::names("Doe", "Ann", "person"));
        assert_eq!(query.to_string(), "last=Doe&first=Ann&origin=person");
    }

    #[test]
    fn every_filter_survives_the_router() {
        let query = everything();
        assert_eq!(through_the_router(&query), query);
        // Each alone, so that no key stands for another.
        let mut alone = 0;
        for (key, value) in query.pairs() {
            let mut one = Criteria::default();
            one.take(key, &value);
            assert_ne!(one, Criteria::default(), "{key}");
            assert_eq!(through_the_router(&one), one, "{key}");
            alone += 1;
        }
        assert_eq!(alone, 19);
    }

    #[test]
    fn defaults_are_left_out_and_the_order_is_fixed() {
        let query = Criteria {
            last: "Doe".into(),
            page: 2,
            sort: SortOrder::Relevance,
            gender: GenderFilter::Male,
            ..Criteria::default()
        };
        assert_eq!(query.to_string(), "last=Doe&sex=m&sort=relevance&page=2");
        // The first page and the list are the defaults.
        let query = Criteria::from("page=1&view=list&sort=name&sex=");
        assert_eq!(query, Criteria::default());
    }

    #[test]
    fn what_cannot_be_read_is_ignored() {
        let query = Criteria::from(
            "unknown=1&sort=sideways&view=3d&page=abc&sex=x&born=soon..late&when=&event=party\
             &tags=nope,,0195c0de-0000-7000-8000-000000000001,0195c0de-0000-7000-8000-000000000001\
             &media=yes&=&&last&%zz=1&page=-4&last=Doe",
        );
        assert_eq!(
            query,
            Criteria {
                last: "Doe".into(),
                tags: vec![Uuid::from_u128(0x0195_c0de_0000_7000_8000_0000_0000_0001)],
                ..Criteria::default()
            }
        );
        assert_eq!(Criteria::from("page=0").page, 1);
        assert_eq!(Criteria::from("page=99999999999999999999999").page, 1);
        assert_eq!(Criteria::from("page=5000000").page, LAST_PAGE);
    }

    #[test]
    fn years_are_numbers_in_a_range_or_alone() {
        assert_eq!(Years::read("1800..1850").written(), "1800..1850");
        assert_eq!(Years::read("1800..").written(), "1800..");
        assert_eq!(Years::read("..1850").written(), "..1850");
        assert_eq!(Years::read("1850").written(), "1850..1850");
        assert_eq!(Years::read("-500..-400").from, Some(-500));
        assert!(Years::read("a..b").is_empty());
        assert!(Years::read("").is_empty());
    }

    #[test]
    fn text_with_the_characters_of_an_address_is_kept_whole() {
        for text in [
            "A&B",
            "x=y",
            "50%",
            "100%25",
            "a+b",
            "#tag",
            "é ü ß",
            "tab\there",
            "%zz",
        ] {
            let query = Criteria::names(text, text, "");
            assert_eq!(through_the_router(&query), query, "{text:?}");
        }
    }
}
