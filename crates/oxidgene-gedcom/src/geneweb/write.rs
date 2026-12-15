//! OxidGene domain model → GeneWeb `.gw` export.
//!
//! The inverse of [`super::import_geneweb`]: a tree written here and read
//! back by it is the same tree, for everything a `.gw` file holds
//! (docs/ui-settings.md, Export; the round-trip tests below). The file is
//! UTF-8 and uses GeneWeb's extended syntax (`gwplus`), so that every event
//! keeps its date, place, cause, source, note and witnesses:
//!
//! - every event is written in a `pevt` (a person's) or `fevt` (a
//!   family's) block — never on the person's or the family's line, whose
//!   fields hold only four events and no witnesses;
//! - the person's line holds what has no event: the other names, the
//!   nicknames, the titles, the access, the occupations without anything
//!   else, and the person's own sources;
//! - a person is defined once: as a child in the family of their parents,
//!   else as a spouse in their first family, else in the header of their
//!   `pevt` block; everywhere else they are named by their key;
//! - a `rel` block holds a person's adoptive and foster parents (OxidGene's
//!   adopted and foster children), their godparents, recognising and
//!   candidate parents (the witnesses GeneWeb's relations import as), and
//!   their sex when no line of the file would say it.
//!
//! GeneWeb names a person by their key alone: surname, first name and
//! occurrence number. The caller gives each person's key ([`GwKey`]), so
//! that a person keeps the key a GeneWeb base or Geneanet knows them by;
//! the names written are the key's.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use uuid::Uuid;

use oxidgene_core::types::{
    Citation, Event, EventWitness, Family, FamilyChild, FamilySpouse, Note, Person, PersonName,
};
use oxidgene_core::{Calendar, ChildType, DateQualifier, EventType, NameType, Privacy, Sex};

use super::GwKey;
use crate::export::ExportRecords;

/// A `.gw` file written, with what it could not hold.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GenewebExport {
    /// The file, UTF-8.
    pub text: String,
    /// What the file leaves out, each kind once with its count.
    pub warnings: Vec<String>,
}

/// The surname and the first name a person's primary name is written with:
/// the surname with its particle, `?` for a part the name lacks, as GeneWeb
/// writes an unknown name.
#[must_use]
pub fn geneweb_name(primary: Option<&PersonName>) -> (String, String) {
    let part = |value: Option<String>| {
        value
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "?".to_owned())
    };
    (
        part(primary.and_then(PersonName::full_surname)),
        part(primary.and_then(|name| name.given_names.clone())),
    )
}

/// Writes `records` as a `.gw` file, each person under their key in `keys`.
/// A person without one is written under their primary name, occurrence 0.
#[must_use]
pub fn export_geneweb(records: &ExportRecords<'_>, keys: &HashMap<Uuid, GwKey>) -> GenewebExport {
    let tree = Tree::new(records, keys);
    let mut writer = Writer::new(&tree);
    writer.write_all();
    writer.finish()
}

// --- Indexes -------------------------------------------------------------

/// The records of a tree, indexed as the writer reads them.
struct Tree<'a> {
    persons: Vec<&'a Person>,
    /// The families, in the order the file writes them.
    families: Vec<&'a Family>,
    by_id: HashMap<Uuid, &'a Person>,
    keys: HashMap<Uuid, GwKey>,
    names: HashMap<Uuid, Vec<&'a PersonName>>,
    person_events: HashMap<Uuid, Vec<&'a Event>>,
    family_events: HashMap<Uuid, Vec<&'a Event>>,
    witnesses: HashMap<Uuid, Vec<&'a EventWitness>>,
    person_notes: HashMap<Uuid, Vec<&'a Note>>,
    event_notes: HashMap<Uuid, Vec<&'a Note>>,
    family_notes: HashMap<Uuid, Vec<&'a Note>>,
    person_citations: HashMap<Uuid, Vec<&'a Citation>>,
    event_citations: HashMap<Uuid, Vec<&'a Citation>>,
    family_citations: HashMap<Uuid, Vec<&'a Citation>>,
    sources: HashMap<Uuid, &'a str>,
    places: HashMap<Uuid, &'a str>,
    spouses: HashMap<Uuid, Vec<&'a FamilySpouse>>,
    children: HashMap<Uuid, Vec<&'a FamilyChild>>,
    /// The families each person is a child of.
    child_of: HashMap<Uuid, Vec<&'a FamilyChild>>,
    known: HashSet<Uuid>,
}

impl<'a> Tree<'a> {
    fn new(records: &'a ExportRecords<'a>, keys: &HashMap<Uuid, GwKey>) -> Self {
        let persons: Vec<&Person> = records.persons.iter().collect();
        let known = persons.iter().map(|p| p.id).collect();
        let by_id = persons.iter().map(|p| (p.id, *p)).collect();
        // A row's own record: an event's notes and sources are the event's,
        // not its person's or its family's.
        let own_family =
            |event: Option<Uuid>, family: Option<Uuid>| family.filter(|_| event.is_none());
        let own_person = |event: Option<Uuid>, family: Option<Uuid>, person: Option<Uuid>| {
            person.filter(|_| event.is_none() && family.is_none())
        };
        let mut tree = Self {
            persons,
            families: records.families.iter().collect(),
            by_id,
            keys: HashMap::new(),
            // The primary name first, then the others in their order.
            names: grouped(
                records.person_names,
                |n| Some(n.person_id),
                |n| (!n.is_primary, n.sort_order),
            ),
            person_events: grouped(
                records.events,
                |e| e.person_id.filter(|_| e.family_id.is_none()),
                |_| 0,
            ),
            family_events: grouped(records.events, |e| e.family_id, |_| 0),
            witnesses: grouped(
                records.event_witnesses,
                |w| Some(w.event_id),
                |w| w.sort_order,
            ),
            person_notes: grouped(
                records.notes,
                |n| own_person(n.event_id, n.family_id, n.person_id),
                |_| 0,
            ),
            event_notes: grouped(records.notes, |n| n.event_id, |_| 0),
            family_notes: grouped(
                records.notes,
                |n| own_family(n.event_id, n.family_id),
                |_| 0,
            ),
            person_citations: grouped(
                records.citations,
                |c| own_person(c.event_id, c.family_id, c.person_id),
                |_| 0,
            ),
            event_citations: grouped(records.citations, |c| c.event_id, |_| 0),
            family_citations: grouped(
                records.citations,
                |c| own_family(c.event_id, c.family_id),
                |_| 0,
            ),
            sources: records
                .sources
                .iter()
                .map(|s| (s.id, s.title.as_str()))
                .collect(),
            places: records
                .places
                .iter()
                .map(|p| (p.id, p.name.as_str()))
                .collect(),
            spouses: grouped(
                records.family_spouses,
                |s| Some(s.family_id),
                |s| (spouse_rank(s), s.sort_order),
            ),
            children: grouped(
                records.family_children,
                |c| Some(c.family_id),
                |c| c.sort_order,
            ),
            child_of: grouped(
                records.family_children,
                |c| Some(c.person_id),
                |c| c.family_id,
            ),
            known,
        };
        tree.keys = tree.keys_of(keys);
        tree.order();
        tree
    }

    /// Each person's key: the one given, else their primary name,
    /// occurrence 0.
    fn keys_of(&self, keys: &HashMap<Uuid, GwKey>) -> HashMap<Uuid, GwKey> {
        self.persons
            .iter()
            .map(|p| {
                let key = keys.get(&p.id).cloned().unwrap_or_else(|| {
                    let (surname, first_name) = geneweb_name(self.primary(p.id));
                    GwKey {
                        surname,
                        first_name,
                        occ: 0,
                    }
                });
                (p.id, key)
            })
            .collect()
    }

    /// Orders the persons by key and the families by their spouses' and
    /// children's, so that the file says a tree alike whatever order its
    /// rows came in.
    fn order(&mut self) {
        let label = |tree: &Self, person: Option<Uuid>| {
            person.map_or_else(String::new, |p| {
                let key = &tree.keys[&p];
                let name = tree
                    .primary(p)
                    .map(|n| format!("{:?}{:?}", n.given_names, n.full_surname()))
                    .unwrap_or_default();
                format!(
                    "{}\u{0}{}\u{0}{:010}\u{0}{name}",
                    key.surname, key.first_name, key.occ
                )
            })
        };
        let mut persons = std::mem::take(&mut self.persons);
        persons.sort_by_cached_key(|p| (label(self, Some(p.id)), p.id));
        self.persons = persons;
        let mut families = std::mem::take(&mut self.families);
        families.sort_by_cached_key(|f| {
            let (father, mother) = self.parents(f.id);
            let children: Vec<String> = self
                .children
                .get(&f.id)
                .into_iter()
                .flatten()
                .map(|c| label(self, Some(c.person_id)))
                .collect();
            (label(self, father), label(self, mother), children, f.id)
        });
        self.families = families;
    }

    fn primary(&self, person: Uuid) -> Option<&'a PersonName> {
        self.names.get(&person).and_then(|n| n.first().copied())
    }

    fn sex(&self, person: Uuid) -> Sex {
        self.by_id.get(&person).map_or(Sex::Unknown, |p| p.sex)
    }

    fn is_anonymous(&self, person: Uuid) -> bool {
        self.keys
            .get(&person)
            .is_none_or(|k| k.surname == "?" || k.first_name == "?")
    }

    /// A family's two parents as GeneWeb writes them, father first.
    fn parents(&self, family: Uuid) -> (Option<Uuid>, Option<Uuid>) {
        let spouses = self.spouses.get(&family).map_or(&[][..], Vec::as_slice);
        let known: Vec<&FamilySpouse> = spouses
            .iter()
            .filter(|s| self.known.contains(&s.person_id))
            .copied()
            .collect();
        match known.as_slice() {
            [] => (None, None),
            // A spouse alone takes the slot of their role, a partner of
            // their sex.
            [alone] => {
                let mother = match alone.role {
                    oxidgene_core::SpouseRole::Wife => true,
                    oxidgene_core::SpouseRole::Husband => false,
                    oxidgene_core::SpouseRole::Partner => self.sex(alone.person_id) == Sex::Female,
                };
                if mother {
                    (None, Some(alone.person_id))
                } else {
                    (Some(alone.person_id), None)
                }
            }
            [father, mother, ..] => (Some(father.person_id), Some(mother.person_id)),
        }
    }

    /// The sources of a record as GeneWeb's one source string: each
    /// citation's source, with its page, joined by `; `.
    fn source_text(&self, citations: Option<&Vec<&Citation>>) -> String {
        let mut parts: Vec<String> = Vec::new();
        for citation in citations.into_iter().flatten() {
            let Some(title) = self.sources.get(&citation.source_id) else {
                continue;
            };
            let mut text = title.trim().to_owned();
            if let Some(page) = citation.page.as_deref().map(str::trim)
                && !page.is_empty()
            {
                text = if text.is_empty() {
                    page.to_owned()
                } else {
                    format!("{text}, {page}")
                };
            }
            if !text.is_empty() && !parts.contains(&text) {
                parts.push(text);
            }
        }
        parts.join("; ")
    }

    /// The notes of a record joined as one text, a blank line between two.
    fn note_text(notes: Option<&Vec<&Note>>) -> String {
        notes
            .into_iter()
            .flatten()
            .map(|n| n.text.trim())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

/// The rows of `rows` by the record `of` names, each record's in the order
/// `order` sorts them, else as given.
fn grouped<T, K: Ord>(
    rows: &[T],
    of: impl Fn(&T) -> Option<Uuid>,
    order: impl Fn(&T) -> K,
) -> HashMap<Uuid, Vec<&T>> {
    let mut out: HashMap<Uuid, Vec<&T>> = HashMap::new();
    for row in rows {
        if let Some(record) = of(row) {
            out.entry(record).or_default().push(row);
        }
    }
    for list in out.values_mut() {
        list.sort_by_key(|row| order(row));
    }
    out
}

/// The order spouses take their slots in: a husband first, a wife second.
fn spouse_rank(spouse: &FamilySpouse) -> u8 {
    match spouse.role {
        oxidgene_core::SpouseRole::Husband => 0,
        oxidgene_core::SpouseRole::Partner => 1,
        oxidgene_core::SpouseRole::Wife => 2,
    }
}

// --- Vocabulary ----------------------------------------------------------

/// OxidGene's individual event types GeneWeb has a tag for, as an import of
/// a `.gw` file reads them (`geneweb`'s `PersonEventName`).
const PERSON_TAGS: &[(EventType, &str)] = &[
    (EventType::Birth, "#birt"),
    (EventType::Baptism, "#bapt"),
    (EventType::Death, "#deat"),
    (EventType::Burial, "#buri"),
    (EventType::Cremation, "#crem"),
    (EventType::Accomplishment, "#acco"),
    (EventType::Acquisition, "#acqu"),
    (EventType::Membership, "#adhe"),
    (EventType::Award, "#awar"),
    (EventType::LdsBaptism, "#bapl"),
    (EventType::BarBatMitzvah, "#barm"),
    (EventType::BasMitzvah, "#basm"),
    (EventType::Blessing, "#bles"),
    (EventType::Census, "#cens"),
    (EventType::ChangeName, "#chgn"),
    (EventType::Circumcision, "#circ"),
    (EventType::Confirmation, "#conf"),
    (EventType::LdsConfirmation, "#conl"),
    (EventType::Degree, "#degr"),
    (EventType::MilitaryDischarge, "#demm"),
    (EventType::Distinction, "#dist"),
    (EventType::LdsDotation, "#dotl"),
    (EventType::Education, "#educ"),
    (EventType::Election, "#elec"),
    (EventType::Emigration, "#emig"),
    (EventType::Endowment, "#endl"),
    (EventType::Excommunication, "#exco"),
    (EventType::FirstCommunion, "#fcom"),
    (EventType::FamilyLinkLds, "#flkl"),
    (EventType::Funeral, "#fune"),
    (EventType::Graduation, "#grad"),
    (EventType::Hospitalization, "#hosp"),
    (EventType::Illness, "#illn"),
    (EventType::Immigration, "#immi"),
    (EventType::PassengerList, "#lpas"),
    (EventType::MilitaryDistinction, "#mdis"),
    (EventType::MilitaryMobilization, "#mobm"),
    (EventType::MilitaryPromotion, "#mpro"),
    (EventType::MilitaryService, "#mser"),
    (EventType::Naturalization, "#natu"),
    (EventType::Occupation, "#occu"),
    (EventType::Ordination, "#ordn"),
    (EventType::Property, "#prop"),
    (EventType::Residence, "#resi"),
    (EventType::Retirement, "#reti"),
    (EventType::SealingChild, "#slgc"),
    (EventType::SealingParent, "#slgp"),
    (EventType::SealingSpouse, "#slgs"),
    (EventType::PropertySale, "#vteb"),
    (EventType::Will, "#will"),
];

/// OxidGene's family event types GeneWeb has a tag for (`FamilyEventName`).
const FAMILY_TAGS: &[(EventType, &str)] = &[
    (EventType::Marriage, "#marr"),
    (EventType::NoMarriage, "#nmar"),
    (EventType::NoMention, "#nmen"),
    (EventType::Engagement, "#enga"),
    (EventType::Divorce, "#div"),
    (EventType::Separation, "#sep"),
    (EventType::Annulment, "#anul"),
    (EventType::MarriageBann, "#marb"),
    (EventType::MarriageContract, "#marc"),
    (EventType::MarriageLicense, "#marl"),
    (EventType::CivilUnion, "#pacs"),
    (EventType::Residence, "#resi"),
];

/// The tag an event type GeneWeb has no tag for travels under: GEDCOM's
/// own, lower case (`#prob`), which GeneWeb keeps as a tag of its own and an
/// import reads back as the type.
const CUSTOM_TAGS: &[(EventType, &str)] = &[
    (EventType::Adoption, "adop"),
    (EventType::Christening, "chr"),
    (EventType::AdultChristening, "chra"),
    (EventType::Probate, "prob"),
    (EventType::CasteName, "cast"),
    (EventType::PhysicalDescription, "dscr"),
    (EventType::NationalId, "idno"),
    (EventType::NationalOrigin, "nati"),
    (EventType::ChildrenCount, "nchi"),
    (EventType::MarriagesCount, "nmr"),
    (EventType::Religion, "reli"),
    (EventType::SocialSecurityNumber, "ssn"),
    (EventType::NobilityTitle, "titl"),
    (EventType::Fact, "fact"),
    (EventType::MarriageSettlement, "mars"),
    (EventType::DivorceFiled, "divf"),
    (EventType::LdsInitiatory, "inil"),
];

/// The tag an event is written with in a `pevt` (`family` false) or `fevt`
/// block.
fn event_tag(event: &Event, family: bool) -> String {
    let own = if family { FAMILY_TAGS } else { PERSON_TAGS };
    if let Some((_, tag)) = own.iter().find(|(t, _)| *t == event.event_type) {
        return (*tag).to_owned();
    }
    let name = CUSTOM_TAGS
        .iter()
        .find(|(t, _)| *t == event.event_type)
        .map(|(_, name)| (*name).to_owned())
        .or_else(|| {
            (event.event_type == EventType::Other)
                .then(|| event.description.clone())
                .flatten()
                .map(|d| d.trim().to_owned())
                .filter(|d| !d.is_empty())
        })
        .unwrap_or_else(|| event.event_type.to_string());
    format!("#{}", value_token(&name))
}

/// The relations an import gives a witness of each GeneWeb part, the first
/// being the one written; `None` is a plain witness.
const WITNESS_KINDS: &[(Option<&str>, &[&str])] = &[
    (None, &["witness", "witn"]),
    (Some("#godp"), &["godp", "godparent", "godf", "godm"]),
    (Some("#offi"), &["civil officer"]),
    (Some("#reli"), &["religious officer"]),
    (Some("#info"), &["informant"]),
    (Some("#atte"), &["attending"]),
    (Some("#ment"), &["mentioned"]),
    (Some("#othe"), &["other"]),
];

/// The part tag of a witness's relation; `#othe` for one GeneWeb has no part
/// for.
fn witness_kind(relation: Option<&str>) -> Option<&'static str> {
    let relation = relation
        .map(|r| r.trim().to_lowercase())
        .filter(|r| !r.is_empty())?;
    WITNESS_KINDS
        .iter()
        .find(|(_, names)| names.contains(&relation.as_str()))
        .map_or(Some("#othe"), |(tag, _)| *tag)
}

/// A relation GeneWeb keeps in a person's `rel` block, which an import makes
/// a witness of the person's baptism, birth or first event: the relation's
/// keyword, and whether the witness is its father figure (`None`: by sex).
fn relation_of(relation: Option<&str>) -> Option<(&'static str, Option<bool>)> {
    match relation?.trim().to_lowercase().as_str() {
        "godf" => Some(("godp", Some(true))),
        "godm" => Some(("godp", Some(false))),
        "recognising parent" => Some(("reco", None)),
        "candidate parent" => Some(("cand", None)),
        _ => None,
    }
}

// --- Dates ----------------------------------------------------------------

/// The month words of a calendar, as dates are stored (GEDCOM 5.5.1's).
fn months(calendar: Calendar) -> &'static [&'static str] {
    const GREGORIAN: &[&str] = &[
        "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
    ];
    const FRENCH: &[&str] = &[
        "VEND", "BRUM", "FRIM", "NIVO", "PLUV", "VENT", "GERM", "FLOR", "PRAI", "MESS", "THER",
        "FRUC", "COMP",
    ];
    const HEBREW: &[&str] = &[
        "TSH", "CSH", "KSL", "TVT", "SHV", "ADR", "ADS", "NSN", "IYR", "SVN", "TMZ", "AAV", "ELL",
    ];
    match calendar {
        Calendar::FrenchRepublican => FRENCH,
        Calendar::Hebrew => HEBREW,
        Calendar::Gregorian | Calendar::Julian => GREGORIAN,
    }
}

/// A stored bare date, `[[day] month] year [B.C.]`, as GeneWeb writes one:
/// `d/m/y`, `m/y` or `y`; `None` when it is no such date.
fn dmy(value: &str, calendar: Calendar) -> Option<String> {
    let upper = value.trim().to_ascii_uppercase();
    let (body, negative) = match upper
        .strip_suffix("B.C.")
        .or_else(|| upper.strip_suffix("BCE"))
    {
        Some(body) => (body.trim_end(), true),
        None => (upper.as_str(), false),
    };
    let words: Vec<&str> = body.split_whitespace().collect();
    let (year, rest) = words.split_last()?;
    let year: i32 = year.parse().ok().filter(|y| *y != 0)?;
    let year = if negative { -year } else { year };
    let month_of = |word: &str| {
        months(calendar)
            .iter()
            .position(|m| *m == word)
            .map(|index| index + 1)
    };
    Some(match rest {
        [] => year.to_string(),
        [month] => format!("{}/{year}", month_of(month)?),
        [day, month] => {
            let day: u8 = day.parse().ok().filter(|d| (1..=31).contains(d))?;
            format!("{day}/{}/{year}", month_of(month)?)
        }
        _ => return None,
    })
}

/// An event's date as a `.gw` token, `None` for no date.
///
/// GeneWeb's precisions are read back by an import as GEDCOM's (`~` as
/// `ABT`, `?` as `EST`): a calculated date is written about, a date perhaps
/// or estimated as GeneWeb's `?`. A range `or` comes back a range
/// `between`. A value that is no date of its calendar is a date in words.
fn date_token(event: &Event) -> Option<String> {
    let value = event
        .date_value
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())?;
    if event.date_qualifier == DateQualifier::FromAge {
        return None;
    }
    let calendar = event.calendar;
    let Some(first) = dmy(value, calendar) else {
        let text = value
            .strip_prefix('(')
            .and_then(|inner| inner.strip_suffix(')'))
            .unwrap_or(value)
            .trim();
        return (!text.is_empty()).then(|| format!("0({})", value_token(text)));
    };
    let prefix = match event.date_qualifier {
        DateQualifier::About | DateQualifier::Calculated => "~",
        DateQualifier::Estimated | DateQualifier::Perhaps => "?",
        DateQualifier::Before => "<",
        DateQualifier::After => ">",
        DateQualifier::Exact
        | DateQualifier::Or
        | DateQualifier::Between
        | DateQualifier::FromAge => "",
    };
    let range = match event.date_qualifier {
        DateQualifier::Or | DateQualifier::Between => event
            .date_value2
            .as_deref()
            .and_then(|second| dmy(second, calendar))
            .map(|second| {
                let joint = if event.date_qualifier == DateQualifier::Or {
                    "|"
                } else {
                    ".."
                };
                format!("{joint}{second}")
            })
            .unwrap_or_default(),
        _ => String::new(),
    };
    let suffix = match calendar {
        Calendar::Gregorian => "",
        Calendar::Julian => "J",
        Calendar::FrenchRepublican => "F",
        Calendar::Hebrew => "H",
    };
    Some(format!("{prefix}{first}{range}{suffix}"))
}

// --- Tokens ---------------------------------------------------------------

/// A value as one token of a `.gw` line: a space written `_`, an underscore
/// and a backslash escaped.
fn value_token(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '_' => out.push_str("\\_"),
            ' ' | '\t' | '\n' | '\r' => out.push('_'),
            other => out.push(other),
        }
    }
    out
}

/// Whether GeneWeb reads a token starting with this byte as a name.
fn starts_name(token: &str) -> bool {
    matches!(
        token.as_bytes().first(),
        Some(b) if b.is_ascii_alphanumeric() || matches!(b, 0xC0..=0xDD | 0xE0..=0xFF | b'?')
    )
}

/// A name as a token GeneWeb reads as one: escaped, and led by a space
/// (`_`), which the reader strips, when it does not start as a name does.
/// `child` for the surname of a child's line, which a digit or a `?` would
/// make a date or the father's.
fn name_token(name: &str, child: bool) -> String {
    let token = value_token(name);
    let lead = !starts_name(&token)
        || (child && name != "?" && token.starts_with(|c: char| c.is_ascii_digit() || c == '?'));
    if lead { format!("_{token}") } else { token }
}

/// A first name and occurrence as GeneWeb writes them: `Jean.2`, the
/// occurrence written whenever the name itself ends as one would.
fn first_name_token(key: &GwKey) -> String {
    let mut token = name_token(&key.first_name, false);
    let ends_as_occurrence = key
        .first_name
        .rsplit_once('.')
        .is_some_and(|(_, tail)| !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()));
    if key.first_name != "?" && (key.occ != 0 || ends_as_occurrence) {
        let _ = write!(token, ".{}", key.occ);
    }
    token
}

// --- Writer -----------------------------------------------------------------

/// Where a person is defined.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Site {
    /// On their child's line of a family.
    Child(Uuid),
    /// On their parent's slot of a family: the father's when `true`.
    Parent(Uuid, bool),
    /// In the header of their `pevt` block.
    Events,
}

/// What the file could not hold, by kind.
#[derive(Default)]
struct Losses(Vec<(&'static str, usize)>);

impl Losses {
    fn add(&mut self, what: &'static str) {
        match self.0.iter_mut().find(|(w, _)| *w == what) {
            Some((_, count)) => *count += 1,
            None => self.0.push((what, 1)),
        }
    }
}

struct Writer<'t, 'a> {
    tree: &'t Tree<'a>,
    out: String,
    losses: Losses,
    /// The families written as `fam` blocks, in file order.
    families: Vec<&'a Family>,
    sites: HashMap<Uuid, Site>,
    /// The persons defined so far.
    defined: HashSet<Uuid>,
    /// The person events a `rel` block or the person's line says, which no
    /// `pevt` repeats.
    implied_events: HashSet<Uuid>,
}

impl<'t, 'a> Writer<'t, 'a> {
    fn new(tree: &'t Tree<'a>) -> Self {
        let mut writer = Self {
            tree,
            out: String::new(),
            losses: Losses::default(),
            families: Vec::new(),
            sites: HashMap::new(),
            defined: HashSet::new(),
            implied_events: HashSet::new(),
        };
        writer.plan();
        writer
    }

    /// Chooses the families written and where each person is defined.
    fn plan(&mut self) {
        let tree = self.tree;
        for family in &tree.families {
            if self.writes_family(family) {
                self.families.push(family);
            }
        }
        for family in &self.families {
            for child in tree.children.get(&family.id).into_iter().flatten() {
                if is_born_child(child) && tree.known.contains(&child.person_id) {
                    self.sites
                        .entry(child.person_id)
                        .or_insert(Site::Child(family.id));
                }
            }
        }
        for family in &self.families {
            let (father, mother) = tree.parents(family.id);
            for (person, is_father) in [(father, true), (mother, false)] {
                if let Some(person) = person {
                    self.sites
                        .entry(person)
                        .or_insert(Site::Parent(family.id, is_father));
                }
            }
        }
        let mut keys: HashMap<(String, String, u32), Uuid> = HashMap::new();
        for person in &tree.persons {
            self.sites.entry(person.id).or_insert(Site::Events);
            if !tree.is_anonymous(person.id) {
                let key = &tree.keys[&person.id];
                let folded = (
                    key.surname.to_lowercase(),
                    key.first_name.to_lowercase(),
                    key.occ,
                );
                if keys.insert(folded, person.id).is_some() {
                    self.losses
                        .add("persons sharing another's key, merged into one by GeneWeb");
                }
            }
        }
    }

    /// Whether a family is written as a `fam` block: unless all it holds is
    /// adopted or foster children, which their `rel` blocks say.
    fn writes_family(&mut self, family: &Family) -> bool {
        let tree = self.tree;
        let children = tree.children.get(&family.id).map_or(&[][..], Vec::as_slice);
        let (father, mother) = tree.parents(family.id);
        if father.is_none() && mother.is_none() {
            self.losses.add("families without a spouse");
            return false;
        }
        let implied = !children.is_empty()
            && children.iter().all(|c| !is_born_child(c))
            && !tree.family_events.contains_key(&family.id)
            && !tree.family_notes.contains_key(&family.id)
            && !tree.family_citations.contains_key(&family.id);
        !implied
    }

    fn write_all(&mut self) {
        self.out.push_str("encoding: utf-8\ngwplus\n\n");
        self.write_relations();
        let families = self.families.clone();
        for family in families {
            self.write_family(family);
        }
        let persons = self.tree.persons.clone();
        for person in &persons {
            self.write_person_events(person.id);
        }
        for person in &persons {
            self.write_person_notes(person.id);
        }
    }

    fn finish(self) -> GenewebExport {
        GenewebExport {
            text: self.out,
            warnings: self
                .losses
                .0
                .into_iter()
                .map(|(what, count)| format!("GeneWeb export: {count} {what}"))
                .collect(),
        }
    }

    /// A person named by their key.
    fn reference(&self, person: Uuid) -> String {
        let key = &self.tree.keys[&person];
        if self.tree.is_anonymous(person) {
            return "? ?".to_owned();
        }
        format!(
            "{} {}",
            name_token(&key.surname, false),
            first_name_token(key)
        )
    }

    // --- Person line --------------------------------------------------------

    /// What a person's line holds besides their name, in GeneWeb's order.
    fn attributes(&mut self, person: Uuid) -> String {
        let tree = self.tree;
        let names = self.other_names(person);
        let mut line = String::new();
        for alias in &names.first_names {
            let _ = write!(line, " {{{}}}", value_token(alias));
        }
        for (tag, list) in [
            ("#salias", &names.surnames),
            ("#nick", &names.nicknames),
            ("#alias", &names.aliases),
        ] {
            for value in list {
                let _ = write!(line, " {tag} {}", value_token(value));
            }
        }
        for title in self.titles(person) {
            let _ = write!(line, " {title}");
        }
        match tree.by_id.get(&person).map(|p| p.privacy) {
            Some(Privacy::Private) => line.push_str(" #apriv"),
            Some(Privacy::Public) => line.push_str(" #apubl"),
            _ => {}
        }
        let occupations = self.occupations(person);
        if !occupations.is_empty() {
            let _ = write!(line, " #occu {}", value_token(&occupations));
        }
        let sources = tree.source_text(tree.person_citations.get(&person));
        if !sources.is_empty() {
            let _ = write!(line, " #src {}", value_token(&sources));
        }
        line
    }

    /// A person's names but the primary, as GeneWeb's lists of them: a name
    /// with the primary given names is a surname alias, one with the primary
    /// surname a first-name alias, any other a whole-name alias; a nickname
    /// is a nickname whatever name holds it.
    fn other_names(&mut self, person: Uuid) -> OtherNames {
        let names = self.tree.names.get(&person).map_or(&[][..], Vec::as_slice);
        let primary = names.first().copied();
        let (primary_surname, primary_given) = geneweb_name(primary);
        let mut out = OtherNames::default();
        if let Some(nickname) = primary.and_then(|n| n.nickname.as_deref()) {
            add(&mut out.nicknames, nickname.trim());
        }
        if primary.is_some_and(|n| n.prefix.is_some() || n.suffix.is_some()) {
            self.losses.add("name prefixes or suffixes");
        }
        for name in names.iter().skip(1) {
            if let Some(nickname) = name.nickname.as_deref() {
                add(&mut out.nicknames, nickname.trim());
            }
            if name.name_type == NameType::Byname {
                continue;
            }
            let given = name
                .given_names
                .as_deref()
                .map(str::trim)
                .unwrap_or_default();
            let surname = name.full_surname().unwrap_or_default();
            let surname = surname.trim();
            let same_given = given.is_empty() || given == primary_given;
            let same_surname = surname.is_empty() || surname == primary_surname;
            match (same_given, same_surname) {
                (true, true) => {}
                (true, false) => add(&mut out.surnames, surname),
                (false, true) => add(&mut out.first_names, given),
                (false, false) => add(&mut out.aliases, &format!("{given} {surname}")),
            }
            if name.name_type != NameType::AlsoKnownAs {
                self.losses.add("name types (GeneWeb has none)");
            }
            if name.prefix.is_some() || name.suffix.is_some() {
                self.losses.add("name prefixes or suffixes");
            }
        }
        out
    }

    /// The titles of a person as GeneWeb writes them,
    /// `[holder:title:place:start:end:nth]`: their title events, whose
    /// description an import writes `title, place, nth`.
    fn titles(&mut self, person: Uuid) -> Vec<String> {
        let tree = self.tree;
        let mut out = Vec::new();
        for event in tree.person_events.get(&person).into_iter().flatten() {
            if event.event_type != EventType::NobilityTitle {
                continue;
            }
            let Some(description) = event
                .description
                .as_deref()
                .map(str::trim)
                .filter(|d| !d.is_empty())
            else {
                continue;
            };
            let mut parts: Vec<&str> = description.split(", ").collect();
            let nth = match parts.last().map(|p| p.trim().parse::<i32>()) {
                Some(Ok(nth)) if parts.len() > 1 => {
                    parts.pop();
                    nth.to_string()
                }
                _ => String::new(),
            };
            let ident = parts.first().copied().unwrap_or_default();
            let place = parts.get(1..).map(|p| p.join(", ")).unwrap_or_default();
            let date = |value: Option<&str>| {
                value
                    .and_then(|v| dmy(v, event.calendar))
                    .unwrap_or_default()
            };
            let (start, end) = match event.date_qualifier {
                DateQualifier::Between => (
                    date(event.date_value.as_deref()),
                    date(event.date_value2.as_deref()),
                ),
                DateQualifier::Before => (String::new(), date(event.date_value.as_deref())),
                _ => (date(event.date_value.as_deref()), String::new()),
            };
            let holder = Tree::note_text(tree.event_notes.get(&event.id));
            if event.place_id.is_some()
                || tree.event_citations.contains_key(&event.id)
                || tree.witnesses.contains_key(&event.id)
            {
                self.losses
                    .add("places, sources or witnesses of titles (a title holds none)");
            }
            let fields = [holder.as_str(), ident, &place, &start, &end, &nth]
                .map(title_field)
                .join(":");
            out.push(value_token(&format!("[{fields}]")));
            self.implied_events.insert(event.id);
        }
        out
    }

    /// The occupations a person's line holds, joined as an import splits
    /// them: those with a description and nothing else.
    fn occupations(&mut self, person: Uuid) -> String {
        let tree = self.tree;
        let mut out: Vec<String> = Vec::new();
        for event in tree.person_events.get(&person).into_iter().flatten() {
            let bare = event.event_type == EventType::Occupation
                && event.date_value.is_none()
                && event.place_id.is_none()
                && event.cause.is_none()
                && !tree.event_notes.contains_key(&event.id)
                && !tree.event_citations.contains_key(&event.id)
                && !tree.witnesses.contains_key(&event.id);
            let Some(description) = event
                .description
                .as_deref()
                .map(str::trim)
                .filter(|d| !d.is_empty() && bare)
            else {
                continue;
            };
            out.push(description.to_owned());
            self.implied_events.insert(event.id);
        }
        oxidgene_core::occupation::join(&out).unwrap_or_default()
    }

    // --- Relations ------------------------------------------------------------

    /// The `rel` blocks, before every other: a person's adoptive and foster
    /// parents, godparents, recognising and candidate parents, and their sex
    /// when no line of the file would say it.
    fn write_relations(&mut self) {
        let tree = self.tree;
        let mut slots: HashMap<Uuid, Vec<bool>> = HashMap::new();
        for family in &self.families {
            let (father, mother) = tree.parents(family.id);
            for (person, is_father) in [(father, true), (mother, false)] {
                if let Some(person) = person {
                    slots.entry(person).or_default().push(is_father);
                }
            }
        }
        for person in &tree.persons {
            let mut lines = self.parent_relations(person.id);
            lines.append(&mut self.witness_relations(person.id));
            let sex = self.unsaid_sex(person, slots.get(&person.id));
            if lines.is_empty() && sex.is_none() {
                continue;
            }
            if tree.is_anonymous(person.id) {
                self.losses
                    .add("relations or sexes of persons without a name");
                continue;
            }
            let mut header = format!("rel {}", self.reference(person.id));
            if let Some(sex) = sex {
                let _ = write!(header, " {sex}");
            }
            let _ = writeln!(self.out, "{header}\nbeg");
            for line in lines {
                let _ = writeln!(self.out, "{line}");
            }
            self.out.push_str("end\n\n");
        }
    }

    /// A person's adoptive and foster parents: the spouses of the families
    /// they are an adopted or foster child of. The adoption event naming
    /// such a family is the relation's, and no `pevt` repeats it.
    fn parent_relations(&mut self, person: Uuid) -> Vec<String> {
        let tree = self.tree;
        let mut lines = Vec::new();
        for child in tree.child_of.get(&person).into_iter().flatten() {
            let keyword = match child.child_type {
                ChildType::Adopted => "adop",
                ChildType::Foster => "fost",
                ChildType::Step => {
                    self.losses.add("step children (GeneWeb has none)");
                    continue;
                }
                ChildType::Biological | ChildType::Unknown => continue,
            };
            let Some(line) = self.relation_line(keyword, tree.parents(child.family_id)) else {
                continue;
            };
            lines.push(line);
            let adoptions = tree
                .person_events
                .get(&person)
                .into_iter()
                .flatten()
                .filter(|e| {
                    e.event_type == EventType::Adoption
                        && e.related_family_id == Some(child.family_id)
                });
            self.implied_events.extend(adoptions.map(|e| e.id));
        }
        lines
    }

    /// The godparents, recognising and candidate parents of a person: the
    /// witnesses of their events an import makes of GeneWeb's relations.
    fn witness_relations(&mut self, person: Uuid) -> Vec<String> {
        let tree = self.tree;
        let mut lines = Vec::new();
        let witnesses = tree
            .person_events
            .get(&person)
            .into_iter()
            .flatten()
            .flat_map(|event| tree.witnesses.get(&event.id).into_iter().flatten())
            .filter(|w| tree.known.contains(&w.person_id));
        for witness in witnesses {
            let Some((keyword, father)) = relation_of(witness.relation.as_deref()) else {
                continue;
            };
            let father = father.unwrap_or(tree.sex(witness.person_id) == Sex::Male);
            let pair = if father {
                (Some(witness.person_id), None)
            } else {
                (None, Some(witness.person_id))
            };
            lines.extend(self.relation_line(keyword, pair));
        }
        lines
    }

    /// One relation of a `rel` block, `None` when a parent cannot be named.
    fn relation_line(
        &mut self,
        keyword: &str,
        pair: (Option<Uuid>, Option<Uuid>),
    ) -> Option<String> {
        let tree = self.tree;
        let named = |person: Option<Uuid>| person.filter(|p| !tree.is_anonymous(*p));
        let line = match (named(pair.0), named(pair.1)) {
            (Some(father), Some(mother)) => format!(
                "- {keyword}: {} + {}",
                self.reference(father),
                self.reference(mother)
            ),
            (Some(father), None) => format!("- {keyword} fath: {}", self.reference(father)),
            (None, Some(mother)) => format!("- {keyword} moth: {}", self.reference(mother)),
            (None, None) => {
                self.losses.add("relations to persons without a name");
                return None;
            }
        };
        Some(line)
    }

    /// The sex marker of a person's `rel` block, when no line of the file
    /// says their sex: a person in no family, or in a parent's slot that
    /// says the other sex. GeneWeb keeps the first sex it reads.
    fn unsaid_sex(&mut self, person: &Person, slots: Option<&Vec<bool>>) -> Option<&'static str> {
        let marker = match person.sex {
            Sex::Male => "#m",
            Sex::Female => "#f",
            Sex::Unknown => {
                if slots.is_some_and(|s| !s.is_empty()) {
                    self.losses
                        .add("spouses of unknown sex, written of their slot's sex");
                }
                return None;
            }
        };
        let isolated = self.sites.get(&person.id) == Some(&Site::Events);
        let contradicted = slots.is_some_and(|slots| {
            slots
                .iter()
                .any(|is_father| *is_father != (person.sex == Sex::Male))
        });
        (isolated || contradicted).then_some(marker)
    }

    // --- Families -------------------------------------------------------------

    fn write_family(&mut self, family: &'a Family) {
        let tree = self.tree;
        let (father, mother) = tree.parents(family.id);
        if tree.spouses.get(&family.id).is_some_and(|s| s.len() > 2) {
            self.losses.add("spouses beyond a family's two");
        }
        if father.is_none() || mother.is_none() {
            self.losses
                .add("families with one spouse, the other written unknown");
        }
        let father = self.parent(father, family.id, true);
        let mother = self.parent(mother, family.id, false);
        let _ = writeln!(self.out, "fam {father} + {mother}");

        let sources = tree.source_text(tree.family_citations.get(&family.id));
        if !sources.is_empty() {
            let _ = writeln!(self.out, "src {}", value_token(&sources));
        }
        let comment = Tree::note_text(tree.family_notes.get(&family.id));
        for line in comment.lines() {
            let _ = writeln!(self.out, "comm {line}");
        }
        if let Some(events) = tree.family_events.get(&family.id) {
            self.out.push_str("fevt\n");
            for event in events {
                self.write_event(event, true);
            }
            self.out.push_str("end fevt\n");
        }
        let children: Vec<&FamilyChild> = tree
            .children
            .get(&family.id)
            .into_iter()
            .flatten()
            .filter(|c| is_born_child(c) && tree.known.contains(&c.person_id))
            .copied()
            .collect();
        if !children.is_empty() {
            self.out.push_str("beg\n");
            for child in children {
                let line = self.child_line(child.person_id, family.id);
                let _ = writeln!(self.out, "{line}");
            }
            self.out.push_str("end\n");
        }
        self.out.push('\n');
    }

    /// A parent of a `fam` line: defined when the family is where they are,
    /// named otherwise; `? ?` for none.
    fn parent(&mut self, person: Option<Uuid>, family: Uuid, is_father: bool) -> String {
        let Some(person) = person else {
            return "? ?".to_owned();
        };
        let reference = self.reference(person);
        if self.sites.get(&person) == Some(&Site::Parent(family, is_father))
            && self.defined.insert(person)
        {
            let attributes = self.attributes(person);
            return format!("{reference}{attributes}");
        }
        reference
    }

    /// A child's line: `- [m|f] First[.occ] Surname`, with the rest of the
    /// person's line where they are defined.
    fn child_line(&mut self, person: Uuid, family: Uuid) -> String {
        let tree = self.tree;
        let key = tree.keys[&person].clone();
        let mut line = String::from("-");
        match tree.sex(person) {
            Sex::Male => line.push_str(" m"),
            Sex::Female => line.push_str(" f"),
            Sex::Unknown => {}
        }
        let first = if tree.is_anonymous(person) {
            "?".to_owned()
        } else {
            first_name_token(&key)
        };
        // A first name a sex marker would be read as.
        let first = if tree.sex(person) == Sex::Unknown && matches!(first.as_str(), "h" | "m" | "f")
        {
            format!("_{first}")
        } else {
            first
        };
        let surname = if tree.is_anonymous(person) {
            "?".to_owned()
        } else {
            name_token(&key.surname, true)
        };
        let _ = write!(line, " {first} {surname}");
        if self.sites.get(&person) == Some(&Site::Child(family)) && self.defined.insert(person) {
            let attributes = self.attributes(person);
            line.push_str(&attributes);
        }
        line
    }

    // --- Events -----------------------------------------------------------------

    /// A person's `pevt` block: their events, and their definition when no
    /// family defines them.
    fn write_person_events(&mut self, person: Uuid) {
        let tree = self.tree;
        let events: Vec<&Event> = tree
            .person_events
            .get(&person)
            .into_iter()
            .flatten()
            .filter(|e| !self.implied_events.contains(&e.id))
            .copied()
            .collect();
        let defines = self.sites.get(&person) == Some(&Site::Events) && self.defined.insert(person);
        if events.is_empty() && !defines {
            return;
        }
        if tree.is_anonymous(person) && !defines {
            self.losses
                .add("events of persons without a name defined in a family");
            return;
        }
        let mut header = format!("pevt {}", self.reference(person));
        if defines {
            let attributes = self.attributes(person);
            header.push_str(&attributes);
        }
        let _ = writeln!(self.out, "{header}");
        for event in events {
            self.write_event(event, false);
        }
        self.out.push_str("end pevt\n\n");
    }

    /// One event of a `pevt` or `fevt` block, its witnesses and its note.
    fn write_event(&mut self, event: &Event, family: bool) {
        let tree = self.tree;
        let line = self.event_line(event, family);
        let _ = writeln!(self.out, "{line}");
        if event.description.is_some() && event.event_type != EventType::Other {
            self.losses
                .add("event descriptions (a GeneWeb event has none)");
        }
        if event.age.is_some() || !event.spouse_ages.is_empty() {
            self.losses.add("ages at events");
        }
        for witness in tree.witnesses.get(&event.id).into_iter().flatten() {
            // A relation of the person's `rel` block, on a person's event.
            let related = !family && relation_of(witness.relation.as_deref()).is_some();
            if related || !tree.known.contains(&witness.person_id) {
                continue;
            }
            if let Some(line) = self.witness_line(witness) {
                let _ = writeln!(self.out, "{line}");
            }
        }
        let note = Tree::note_text(tree.event_notes.get(&event.id));
        for text in note.lines() {
            let _ = writeln!(self.out, "note {text}");
        }
    }

    /// An event's line: its tag, date, place, cause and sources.
    fn event_line(&mut self, event: &Event, family: bool) -> String {
        let tree = self.tree;
        let mut line = event_tag(event, family);
        match date_token(event) {
            Some(date) => {
                let _ = write!(line, " {date}");
            }
            None if event.date_value.is_some() => self.losses.add("dates GeneWeb cannot write"),
            None => {}
        }
        let place = event.place_id.and_then(|id| tree.places.get(&id)).copied();
        let cause = event.cause.as_deref();
        let sources = tree.source_text(tree.event_citations.get(&event.id));
        for (tag, value) in [("#p", place), ("#c", cause), ("#s", Some(sources.as_str()))] {
            if let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) {
                let _ = write!(line, " {tag} {}", value_token(value));
            }
        }
        line
    }

    /// A witness's line, `None` for a witness without a name, whom no line
    /// can name.
    fn witness_line(&mut self, witness: &EventWitness) -> Option<String> {
        if self.tree.is_anonymous(witness.person_id) {
            self.losses.add("witnesses without a name");
            return None;
        }
        let mut line = String::from("wit");
        match self.tree.sex(witness.person_id) {
            Sex::Male => line.push_str(" m:"),
            Sex::Female => line.push_str(" f:"),
            Sex::Unknown => {}
        }
        if let Some(kind) = witness_kind(witness.relation.as_deref()) {
            let _ = write!(line, " {kind}");
        }
        let _ = write!(line, " {}", self.reference(witness.person_id));
        Some(line)
    }

    // --- Notes ------------------------------------------------------------------

    /// A person's `notes` block.
    fn write_person_notes(&mut self, person: Uuid) {
        let tree = self.tree;
        let text = Tree::note_text(tree.person_notes.get(&person));
        if text.is_empty() {
            return;
        }
        if tree.is_anonymous(person) {
            self.losses.add("notes of persons without a name");
            return;
        }
        let reference = self.reference(person);
        let _ = writeln!(self.out, "notes {reference}\nbeg");
        for line in text.lines() {
            // The one line the block would end on.
            if line == "end notes" {
                let _ = writeln!(self.out, " {line}");
            } else {
                let _ = writeln!(self.out, "{line}");
            }
        }
        self.out.push_str("end notes\n\n");
    }
}

/// A person's names but the primary, as GeneWeb lists them.
#[derive(Default)]
struct OtherNames {
    first_names: Vec<String>,
    surnames: Vec<String>,
    nicknames: Vec<String>,
    aliases: Vec<String>,
}

/// Adds `value` to `list` unless it is empty or there already.
fn add(list: &mut Vec<String>, value: &str) {
    if !value.is_empty() && !list.iter().any(|v| v == value) {
        list.push(value.to_owned());
    }
}

/// A child a `fam` block lists: one born to the family, or whose link is not
/// said; an adopted or foster child is their `rel` block's.
fn is_born_child(child: &FamilyChild) -> bool {
    matches!(child.child_type, ChildType::Biological | ChildType::Unknown)
}

/// A field of a title, its `:` and `\` escaped.
fn title_field(value: &str) -> String {
    value.replace('\\', "\\\\").replace(':', "\\:")
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;
