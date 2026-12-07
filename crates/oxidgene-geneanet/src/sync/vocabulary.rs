//! What OxidGene and GeneWeb call alike, both ways: event types, dates,
//! witness parts (docs/geneanet-sync.md §7.3).
//!
//! The pairs are those of an import of a `.gw` file, so that a tree
//! imported from Geneanet projects onto the same canonical record as the
//! remote one. Each mapping has its inverse here, for the synchronisation's
//! writes to OxidGene: a record written from the canonical form projects
//! back onto it.

use oxidgene_core::enums::{Calendar as LocalCalendar, DateQualifier, EventType};

use super::canonical::{GwDate, GwDmy, GwEventName};
use super::proto::write::{Calendar, FeventName, PeventName, Precision, WitnessType};

/// OxidGene's individual event types GeneWeb has a type of its own for.
const PERSON_EVENTS: &[(EventType, PeventName)] = &[
    (EventType::Birth, PeventName::EpersBirth),
    (EventType::Baptism, PeventName::EpersBaptism),
    (EventType::Death, PeventName::EpersDeath),
    (EventType::Burial, PeventName::EpersBurial),
    (EventType::Cremation, PeventName::EpersCremation),
    (EventType::Accomplishment, PeventName::EpersAccomplishment),
    (EventType::Acquisition, PeventName::EpersAcquisition),
    (EventType::Membership, PeventName::EpersAdhesion),
    (EventType::LdsBaptism, PeventName::EpersBaptismlds),
    (EventType::BarBatMitzvah, PeventName::EpersBarmitzvah),
    (EventType::BasMitzvah, PeventName::EpersBatmitzvah),
    (EventType::Blessing, PeventName::EpersBenediction),
    (EventType::ChangeName, PeventName::EpersChangename),
    (EventType::Circumcision, PeventName::EpersCircumcision),
    (EventType::Confirmation, PeventName::EpersConfirmation),
    (EventType::LdsConfirmation, PeventName::EpersConfirmationlds),
    (EventType::Award, PeventName::EpersDecoration),
    (
        EventType::MilitaryDischarge,
        PeventName::EpersDemobilisationmilitaire,
    ),
    (EventType::Degree, PeventName::EpersDiploma),
    (EventType::Distinction, PeventName::EpersDistinction),
    (EventType::Endowment, PeventName::EpersDotation),
    (EventType::LdsDotation, PeventName::EpersDotationlds),
    (EventType::Education, PeventName::EpersEducation),
    (EventType::Election, PeventName::EpersElection),
    (EventType::Emigration, PeventName::EpersEmigration),
    (EventType::Excommunication, PeventName::EpersExcommunication),
    (EventType::FamilyLinkLds, PeventName::EpersFamilylinklds),
    (EventType::FirstCommunion, PeventName::EpersFirstcommunion),
    (EventType::Funeral, PeventName::EpersFuneral),
    (EventType::Graduation, PeventName::EpersGraduate),
    (EventType::Hospitalization, PeventName::EpersHospitalisation),
    (EventType::Illness, PeventName::EpersIllness),
    (EventType::Immigration, PeventName::EpersImmigration),
    (EventType::PassengerList, PeventName::EpersListepassenger),
    (
        EventType::MilitaryDistinction,
        PeventName::EpersMilitarydistinction,
    ),
    (
        EventType::MilitaryPromotion,
        PeventName::EpersMilitarypromotion,
    ),
    (EventType::MilitaryService, PeventName::EpersMilitaryservice),
    (
        EventType::MilitaryMobilization,
        PeventName::EpersMobilisationmilitaire,
    ),
    (EventType::Naturalization, PeventName::EpersNaturalisation),
    (EventType::Occupation, PeventName::EpersOccupation),
    (EventType::Ordination, PeventName::EpersOrdination),
    (EventType::Property, PeventName::EpersProperty),
    (EventType::Census, PeventName::EpersRecensement),
    (EventType::Residence, PeventName::EpersResidence),
    (EventType::Retirement, PeventName::EpersRetired),
    (EventType::SealingChild, PeventName::EpersScellentchildlds),
    (EventType::SealingParent, PeventName::EpersScellentparentlds),
    (EventType::SealingSpouse, PeventName::EpersScellentspouselds),
    (EventType::PropertySale, PeventName::EpersVentebien),
    (EventType::Will, PeventName::EpersWill),
    (EventType::Adoption, PeventName::EpersAdoption),
];

/// OxidGene's family event types GeneWeb has a type of its own for.
const FAMILY_EVENTS: &[(EventType, FeventName)] = &[
    (EventType::Marriage, FeventName::EfamMarriage),
    (EventType::NoMarriage, FeventName::EfamNoMarriage),
    (EventType::NoMention, FeventName::EfamNoMention),
    (EventType::Engagement, FeventName::EfamEngage),
    (EventType::Divorce, FeventName::EfamDivorce),
    (EventType::Separation, FeventName::EfamSeparated),
    (EventType::Annulment, FeventName::EfamAnnulation),
    (EventType::MarriageBann, FeventName::EfamMarriageBann),
    (
        EventType::MarriageContract,
        FeventName::EfamMarriageContract,
    ),
    (EventType::MarriageLicense, FeventName::EfamMarriageLicense),
    (EventType::CivilUnion, FeventName::EfamPacs),
    (EventType::Residence, FeventName::EfamResidence),
];

/// The custom name an OxidGene event type travels under where GeneWeb has
/// no type for it, and comes back from.
const CUSTOM_NAMES: &[(EventType, &str)] = &[
    (EventType::Christening, "Christening"),
    (EventType::AdultChristening, "Adult christening"),
    (EventType::Probate, "Probate"),
    (EventType::CasteName, "Caste"),
    (EventType::PhysicalDescription, "Physical description"),
    (EventType::NationalId, "National identity number"),
    (EventType::NationalOrigin, "Nationality"),
    (EventType::ChildrenCount, "Number of children"),
    (EventType::MarriagesCount, "Number of marriages"),
    (EventType::Religion, "Religion"),
    (EventType::SocialSecurityNumber, "Social security number"),
    (EventType::NobilityTitle, "Title"),
    (EventType::Fact, "Fact"),
    (EventType::MarriageSettlement, "Marriage settlement"),
    (EventType::DivorceFiled, "Divorce filed"),
    (EventType::LdsInitiatory, "LDS initiatory"),
    (EventType::Marriage, "Marriage"),
    (EventType::Divorce, "Divorce"),
    (EventType::Annulment, "Annulment"),
    (EventType::Engagement, "Engagement"),
    (EventType::MarriageBann, "Marriage banns"),
    (EventType::MarriageContract, "Marriage contract"),
    (EventType::MarriageLicense, "Marriage licence"),
    (EventType::CivilUnion, "Civil union"),
    (EventType::Separation, "Separation"),
    (EventType::NoMarriage, "No marriage"),
    (EventType::NoMention, "No mention"),
];

/// The canonical type of an OxidGene event, held by a person (`family`
/// false) or a family. A type GeneWeb has no type for on that side travels
/// as a custom one, under a fixed English name (`Probate`) or, for an
/// individual type on a family and a family type on a person, the type's
/// own name; `Other` under its description.
pub fn event_name(event_type: EventType, description: Option<&str>, family: bool) -> GwEventName {
    let own = if family {
        FAMILY_EVENTS
            .iter()
            .find(|(local, _)| *local == event_type)
            .map(|(_, remote)| GwEventName::Family(*remote))
    } else {
        PERSON_EVENTS
            .iter()
            .find(|(local, _)| *local == event_type)
            .map(|(_, remote)| GwEventName::Person(*remote))
    };
    own.unwrap_or_else(|| GwEventName::Custom(custom_name(event_type, description)))
}

/// The custom name of a type: [`CUSTOM_NAMES`]'s, an `Other` event's
/// description, else the type's own name (an individual type on a family,
/// a family type on a person).
fn custom_name(event_type: EventType, description: Option<&str>) -> String {
    if let Some((_, name)) = CUSTOM_NAMES.iter().find(|(local, _)| *local == event_type) {
        return (*name).to_owned();
    }
    let own = || event_type.to_string();
    if event_type == EventType::Other {
        super::canonical::clean(description).unwrap_or_else(own)
    } else {
        own()
    }
}

/// The type a custom name names, if it is one of [`custom_name`]'s.
fn named_type(custom: &str) -> Option<EventType> {
    let custom = custom.trim();
    CUSTOM_NAMES
        .iter()
        .find(|(_, known)| known.eq_ignore_ascii_case(custom))
        .map(|(local, _)| *local)
        .or_else(|| serde_json::from_value(serde_json::Value::from(custom)).ok())
}

/// The OxidGene type of a canonical event, and the description a custom
/// one keeps: the inverse of [`event_name`].
pub fn event_type(name: &GwEventName) -> (EventType, Option<String>) {
    match name {
        GwEventName::Person(remote) => PERSON_EVENTS
            .iter()
            .find(|(_, known)| known == remote)
            .map_or((EventType::Other, None), |(local, _)| (*local, None)),
        GwEventName::Family(remote) => FAMILY_EVENTS
            .iter()
            .find(|(_, known)| known == remote)
            .map_or((EventType::Other, None), |(local, _)| (*local, None)),
        GwEventName::Custom(custom) => match named_type(custom) {
            Some(EventType::Other) | None => (EventType::Other, Some(custom.clone())),
            Some(local) => (local, None),
        },
    }
}

/// The relations an import writes for each witness part, the first being
/// the one written back.
const WITNESS_RELATIONS: &[(WitnessType, &[&str])] = &[
    (WitnessType::Witness, &["Witness", "WITN"]),
    (
        WitnessType::WitnessGodparent,
        &["GODP", "Godparent", "GODF", "GODM"],
    ),
    (WitnessType::WitnessCivilofficer, &["Civil officer"]),
    (WitnessType::WitnessReligiousofficer, &["Religious officer"]),
    (WitnessType::WitnessInformant, &["Informant"]),
    (WitnessType::WitnessAttending, &["Attending"]),
    (WitnessType::WitnessMentioned, &["Mentioned"]),
    (WitnessType::WitnessOther, &["Other"]),
];

/// The witness part of an OxidGene witness's relation: a plain witness when
/// it has none, `other` for a relation GeneWeb has no part for.
pub fn witness_type(relation: Option<&str>) -> WitnessType {
    let Some(relation) = relation.map(str::trim).filter(|r| !r.is_empty()) else {
        return WitnessType::Witness;
    };
    WITNESS_RELATIONS
        .iter()
        .find(|(_, names)| names.iter().any(|n| n.eq_ignore_ascii_case(relation)))
        .map_or(WitnessType::WitnessOther, |(kind, _)| *kind)
}

/// The relation OxidGene records for a witness part.
pub fn witness_relation(kind: WitnessType) -> &'static str {
    WITNESS_RELATIONS
        .iter()
        .find(|(known, _)| *known == kind)
        .map_or("Witness", |(_, names)| names[0])
}

/// An OxidGene event's date columns, as [`GwDate`] has them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DateColumns {
    /// `calendar`.
    pub calendar: LocalCalendar,
    /// `date_qualifier`.
    pub qualifier: DateQualifier,
    /// `date_value`: the bare date in GEDCOM 5.5.1's words, or a date in
    /// words between parentheses.
    pub value: Option<String>,
    /// `date_value2`.
    pub value2: Option<String>,
}

/// The canonical date of OxidGene's date columns; `None` for no date, and
/// for an age without a date (`from age`).
///
/// GeneWeb has no calculated or estimated date: both read as `about`. A
/// value that is no date of the calendar is a date in words.
pub fn date(columns: &DateColumns) -> Option<GwDate> {
    let value = columns
        .value
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())?;
    let precision = match columns.qualifier {
        DateQualifier::Exact => Precision::Sure,
        DateQualifier::About | DateQualifier::Calculated | DateQualifier::Estimated => {
            Precision::About
        }
        DateQualifier::Perhaps => Precision::Maybe,
        DateQualifier::Before => Precision::Before,
        DateQualifier::After => Precision::After,
        DateQualifier::Or => Precision::Oryear,
        DateQualifier::Between => Precision::Yearint,
        DateQualifier::FromAge => return None,
    };
    let calendar = match columns.calendar {
        LocalCalendar::Gregorian => Calendar::Gregorian,
        LocalCalendar::Julian => Calendar::Julian,
        LocalCalendar::Hebrew => Calendar::Hebrew,
        LocalCalendar::FrenchRepublican => Calendar::French,
    };
    let Some(dmy) = parse_dmy(value, calendar) else {
        return Some(GwDate::Text(phrase(value)));
    };
    let dmy2 = if matches!(precision, Precision::Oryear | Precision::Yearint) {
        let second = columns.value2.as_deref().map(str::trim).unwrap_or_default();
        Some(parse_dmy(second, calendar).unwrap_or(GwDmy {
            day: 0,
            month: 0,
            year: 0,
        }))
    } else {
        None
    };
    Some(GwDate::Dmy {
        calendar,
        precision,
        dmy,
        dmy2,
    })
}

/// A date in words without the parentheses GEDCOM puts around one.
fn phrase(value: &str) -> String {
    value
        .strip_prefix('(')
        .and_then(|inner| inner.strip_suffix(')'))
        .unwrap_or(value)
        .trim()
        .to_owned()
}

/// OxidGene's date columns of a canonical date: the inverse of [`date`].
/// `None` for an Islamic date, which OxidGene has no calendar for.
pub fn date_columns(date: &GwDate) -> Option<DateColumns> {
    let GwDate::Dmy {
        calendar,
        precision,
        dmy,
        dmy2,
    } = date
    else {
        let GwDate::Text(text) = date else {
            return None;
        };
        return Some(DateColumns {
            value: Some(format!("({text})")),
            ..DateColumns::default()
        });
    };
    let local_calendar = match calendar {
        Calendar::Gregorian => LocalCalendar::Gregorian,
        Calendar::Julian => LocalCalendar::Julian,
        Calendar::Hebrew => LocalCalendar::Hebrew,
        Calendar::French => LocalCalendar::FrenchRepublican,
        Calendar::Islamic => return None,
    };
    let qualifier = match precision {
        Precision::Sure => DateQualifier::Exact,
        Precision::About => DateQualifier::About,
        Precision::Maybe => DateQualifier::Perhaps,
        Precision::Before => DateQualifier::Before,
        Precision::After => DateQualifier::After,
        Precision::Oryear => DateQualifier::Or,
        Precision::Yearint => DateQualifier::Between,
    };
    Some(DateColumns {
        calendar: local_calendar,
        qualifier,
        value: Some(write_dmy(*dmy, *calendar)),
        value2: dmy2.map(|second| write_dmy(second, *calendar)),
    })
}

/// GEDCOM 5.5.1's month words of a calendar, January (or its first month)
/// first.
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
        Calendar::French => FRENCH,
        Calendar::Hebrew => HEBREW,
        Calendar::Gregorian | Calendar::Julian | Calendar::Islamic => GREGORIAN,
    }
}

/// Reads a bare GEDCOM date, `[[day] month] year [B.C.]`; `None` when it is
/// not one.
fn parse_dmy(value: &str, calendar: Calendar) -> Option<GwDmy> {
    let upper = value.to_ascii_uppercase();
    let (body, negative) = match upper.strip_suffix("B.C.").or(upper.strip_suffix("BCE")) {
        Some(body) => (body.trim_end(), true),
        None => (upper.as_str(), false),
    };
    let words: Vec<&str> = body.split_whitespace().collect();
    let (year, rest) = words.split_last()?;
    let year: i32 = year.parse().ok()?;
    let month_of = |word: &str| {
        months(calendar)
            .iter()
            .position(|m| *m == word)
            .and_then(|index| u8::try_from(index + 1).ok())
    };
    let (day, month) = match rest {
        [] => (0, 0),
        [month] => (0, month_of(month)?),
        [day, month] => (
            day.parse().ok().filter(|d| (1..=31).contains(d))?,
            month_of(month)?,
        ),
        _ => return None,
    };
    Some(GwDmy {
        day,
        month,
        year: if negative { -year } else { year },
    })
}

/// Writes a date as a bare GEDCOM date of its calendar.
fn write_dmy(dmy: GwDmy, calendar: Calendar) -> String {
    let mut words = Vec::new();
    let month = usize::from(dmy.month)
        .checked_sub(1)
        .and_then(|index| months(calendar).get(index));
    if let Some(month) = month {
        if dmy.day != 0 {
            words.push(dmy.day.to_string());
        }
        words.push((*month).to_owned());
    }
    if dmy.year < 0 {
        words.push(format!("{} B.C.", -dmy.year));
    } else {
        words.push(dmy.year.to_string());
    }
    words.join(" ")
}
