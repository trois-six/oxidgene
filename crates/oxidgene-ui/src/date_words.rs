//! Dates written out in words, in every interface language and in Latin, and
//! written dates read back into numbers (`docs/ui-tools.md` §8).
//!
//! Interface-language patterns and vocabularies come from locale JSON.
//! Latin remains historical domain logic, independent of the UI language.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};

use oxidgene_core::calendar::days_in_month;
use oxidgene_core::enums::Calendar;
use oxidgene_core::search::fold_words;

use crate::i18n::Language;

/// The latest year written out: Roman numerals stop at 3999.
pub const MAX_YEAR: i32 = 3999;

/// A date to write, or read back: a year, and a month (1 to 12) and a day
/// when known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ymd {
    pub year: i32,
    pub month: Option<u8>,
    pub day: Option<u8>,
}

/// How a date is written: every part in words, or the day and year in
/// figures around the month's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Long,
    Short,
}

/// When the year begins: on 1 January; on 25 March as in the Annunciation
/// style many registers kept, where a date from 1 January to 24 March still
/// bears the previous year's number; on 25 December, the Nativity style,
/// where the last days of December bear the next year's; or at Easter, the
/// French style before 1564, where the days before Easter bear the previous
/// year's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YearStart {
    January,
    Annunciation,
    Christmas,
    Easter,
}

impl Ymd {
    /// The year as a register kept in `start` numbered it, the date being in
    /// `calendar` (whose Easter the Easter style reads). A date whose month
    /// or day is unknown where the year turns keeps its number.
    pub fn in_style(self, start: YearStart, calendar: Calendar) -> Self {
        let shift = match start {
            YearStart::January => 0,
            YearStart::Annunciation => -i32::from(self.before(3, 25)),
            YearStart::Christmas => {
                i32::from(self.month == Some(12) && self.day.is_some_and(|d| d >= 25))
            }
            YearStart::Easter => easter(calendar, self.year)
                .map_or(0, |(month, day)| -i32::from(self.before(month, day))),
        };
        let year = self.year + shift;
        if year >= 1 {
            Self { year, ..self }
        } else {
            self
        }
    }

    /// Whether the date comes wholly before `day` of `month` of its year.
    fn before(self, month: u8, day: u8) -> bool {
        match (self.month, self.day) {
            (Some(m), _) if m < month => true,
            (Some(m), Some(d)) => m == month && d < day,
            _ => false,
        }
    }

    fn writable(self) -> bool {
        (1..=MAX_YEAR).contains(&self.year)
            && self.month.is_none_or(|m| (1..=12).contains(&m))
            && self.day.is_none_or(|d| (1..=31).contains(&d))
            && (self.day.is_none() || self.month.is_some())
    }
}

/// How the dates are written beyond their form.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Style<'a> {
    /// The year in two styles, "1649/50", for a date whose year style
    /// numbers it otherwise than 1 January does (double dating).
    pub double: Option<&'a str>,
    /// Latin's classical subtractive ordinals: *duodevicesimo* (18th),
    /// *undetricesimo* (29th), rather than *decimo octavo*, *vicesimo nono*.
    pub classical: bool,
}

/// A year in two styles: the year as the style numbers it, then as from 1
/// January, by the digits that differ from the hundreds on ("1649/50",
/// "1699/1700", "1650/49" in the Nativity style).
pub fn double_year(styled: i32, january: i32) -> String {
    if styled / 100 == january / 100 {
        format!("{styled}/{:02}", january.rem_euclid(100))
    } else {
        format!("{styled}/{january}")
    }
}

/// The month and day of Easter of `year` in `calendar`: by the Julian
/// computus in the Julian calendar; by the Gregorian one in the Gregorian
/// calendar from 1583, and before, when the Church still kept the Julian
/// computus, by that one carried into the Gregorian calendar. `None` for
/// another calendar.
pub fn easter(calendar: Calendar, year: i32) -> Option<(u8, u8)> {
    match calendar {
        Calendar::Julian => Some(julian_easter(year)),
        Calendar::Gregorian if year >= 1583 => Some(gregorian_easter(year)),
        Calendar::Gregorian => {
            let (month, day) = julian_easter(year);
            let jdn = oxidgene_core::calendar::to_jdn(Calendar::Julian, year, month, day)?;
            let (_, month, day) = oxidgene_core::calendar::from_jdn(Calendar::Gregorian, jdn)?;
            Some((month, day))
        }
        _ => None,
    }
}

/// Easter by the Julian computus (Meeus), in the Julian calendar.
fn julian_easter(year: i32) -> (u8, u8) {
    let (a, b, c) = (year.rem_euclid(4), year.rem_euclid(7), year.rem_euclid(19));
    let d = (19 * c + 15) % 30;
    let e = (2 * a + 4 * b - d + 34).rem_euclid(7);
    let f = d + e + 114;
    ((f / 31) as u8, (f % 31 + 1) as u8)
}

/// Easter by the Gregorian computus (the anonymous algorithm of 1876).
fn gregorian_easter(year: i32) -> (u8, u8) {
    let a = year % 19;
    let (b, c) = (year / 100, year % 100);
    let (d, e) = (b / 4, b % 4);
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let (i, k) = (c / 4, c % 4);
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let n = h + l - 7 * m + 114;
    ((n / 31) as u8, (n % 31 + 1) as u8)
}

// ── Month names ──────────────────────────────────────────────────────────

const MONTHS_LA: [&str; 12] = [
    "Januarius",
    "Februarius",
    "Martius",
    "Aprilis",
    "Maius",
    "Junius",
    "Julius",
    "Augustus",
    "September",
    "October",
    "November",
    "December",
];
/// The genitive: "mensis Februarii", "Nonas Februarii".
const MONTHS_LA_GENITIVE: [&str; 12] = [
    "Januarii",
    "Februarii",
    "Martii",
    "Aprilis",
    "Maii",
    "Junii",
    "Julii",
    "Augusti",
    "Septembris",
    "Octobris",
    "Novembris",
    "Decembris",
];
/// Read only: the classical forms agreeing with Kalendas, Nonas, Idus
/// (accusative) and Kalendis, Nonis, Idibus (ablative).
const MONTHS_LA_OTHER: [[&str; 2]; 12] = [
    ["januarias", "januariis"],
    ["februarias", "februariis"],
    ["martias", "martiis"],
    ["apriles", "aprilibus"],
    ["maias", "maiis"],
    ["junias", "juniis"],
    ["julias", "juliis"],
    ["augustas", "augustis"],
    ["septembres", "septembribus"],
    ["octobres", "octobribus"],
    ["novembres", "novembribus"],
    ["decembres", "decembribus"],
];
/// Read only: GEDCOM's month abbreviations.
const MONTHS_GEDCOM: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

const LA_DAYS: [&str; 20] = [
    "",
    "prima",
    "secunda",
    "tertia",
    "quarta",
    "quinta",
    "sexta",
    "septima",
    "octava",
    "nona",
    "decima",
    "undecima",
    "duodecima",
    "decima tertia",
    "decima quarta",
    "decima quinta",
    "decima sexta",
    "decima septima",
    "decima octava",
    "decima nona",
];
const LA_ORDINALS: [&str; 20] = [
    "",
    "primo",
    "secundo",
    "tertio",
    "quarto",
    "quinto",
    "sexto",
    "septimo",
    "octavo",
    "nono",
    "decimo",
    "undecimo",
    "duodecimo",
    "decimo tertio",
    "decimo quarto",
    "decimo quinto",
    "decimo sexto",
    "decimo septimo",
    "decimo octavo",
    "decimo nono",
];
const LA_TENS_ORDINALS: [&str; 10] = [
    "",
    "decimo",
    "vicesimo",
    "tricesimo",
    "quadragesimo",
    "quinquagesimo",
    "sexagesimo",
    "septuagesimo",
    "octogesimo",
    "nonagesimo",
];
const LA_HUNDREDS_ORDINALS: [&str; 10] = [
    "",
    "centesimo",
    "ducentesimo",
    "trecentesimo",
    "quadringentesimo",
    "quingentesimo",
    "sexcentesimo",
    "septingentesimo",
    "octingentesimo",
    "nongentesimo",
];
const LA_THOUSANDS_ORDINALS: [&str; 4] = ["", "millesimo", "bis millesimo", "ter millesimo"];

/// The prefixes of the classical subtractive ordinals: two, one less than
/// the next ten.
const LA_SUBTRACTIVE: [(&str, u32); 2] = [("duode", 2), ("unde", 1)];

/// The next ten's ordinal stem for a subtractive ordinal: *vicesim-* for 18
/// and 19, … *centesim-* for 98 and 99.
fn la_next_ten_stem(n: u32) -> &'static str {
    match n / 10 + 1 {
        10 => "centesimo",
        next => LA_TENS_ORDINALS[next as usize],
    }
}

fn la_ordinal_below_100(n: u32, feminine: bool, classical: bool) -> String {
    let flip = |word: &str| {
        if feminine {
            word.split(' ')
                .map(|w| format!("{}a", &w[..w.len() - 1]))
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            word.to_string()
        }
    };
    let subtractive = LA_SUBTRACTIVE
        .iter()
        .find(|(_, less)| n >= 18 && (n + less).is_multiple_of(10))
        .filter(|_| classical);
    if let Some((prefix, _)) = subtractive {
        return flip(&format!("{prefix}{}", la_next_ten_stem(n)));
    }
    match n {
        0..20 => flip(LA_ORDINALS[n as usize]),
        _ if n.is_multiple_of(10) => flip(LA_TENS_ORDINALS[(n / 10) as usize]),
        _ => flip(&format!(
            "{} {}",
            LA_TENS_ORDINALS[(n / 10) as usize],
            LA_ORDINALS[(n % 10) as usize]
        )),
    }
}

/// A year as a masculine ordinal in the ablative, after "anno": every part
/// is an ordinal ("millesimo sexcentesimo quinquagesimo"), the last two
/// digits subtractive in the `classical` forms ("undequinquagesimo").
fn la_year(n: u32, classical: bool) -> String {
    let (thousands, hundreds, rest) = (n / 1000, n / 100 % 10, n % 100);
    let mut parts = Vec::new();
    if thousands > 0 {
        parts.push(LA_THOUSANDS_ORDINALS[thousands as usize].to_string());
    }
    if hundreds > 0 {
        parts.push(LA_HUNDREDS_ORDINALS[hundreds as usize].to_string());
    }
    if rest > 0 {
        parts.push(la_ordinal_below_100(rest, false, classical));
    }
    parts.join(" ")
}

fn la_day(n: u32, classical: bool) -> String {
    if n < 18 || (n < 20 && !classical) {
        LA_DAYS[n as usize].to_string()
    } else {
        la_ordinal_below_100(n, true, classical)
    }
}

/// A number in Roman numerals, from 1 to 3999.
pub fn roman(mut n: u32) -> String {
    const NUMERALS: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for (value, numeral) in NUMERALS {
        while n >= value {
            out.push_str(numeral);
            n -= value;
        }
    }
    out
}

/// The value of Roman numerals written the canonical way, else `None`.
fn from_roman(text: &str) -> Option<u32> {
    let upper = text.to_ascii_uppercase();
    let digit = |c| match c {
        'I' => Some(1),
        'V' => Some(5),
        'X' => Some(10),
        'L' => Some(50),
        'C' => Some(100),
        'D' => Some(500),
        'M' => Some(1000),
        _ => None,
    };
    let values: Option<Vec<u32>> = upper.chars().map(digit).collect();
    let values = values?;
    let mut total = 0;
    for (i, v) in values.iter().enumerate() {
        match values.get(i + 1) {
            Some(next) if next > v => total -= *v as i64,
            _ => total += *v as i64,
        }
    }
    let total = u32::try_from(total)
        .ok()
        .filter(|n| (1..=MAX_YEAR as u32).contains(n))?;
    (roman(total) == upper).then_some(total)
}

/// The Nones of a month: the 7th in March, May, July and October, else the
/// 5th. The Ides fall eight days later.
fn nones(month: u8) -> u8 {
    if matches!(month, 3 | 5 | 7 | 10) {
        7
    } else {
        5
    }
}

/// A day in the Roman reckoning, counted inclusively to the next Kalends,
/// Nones or Ides: "ante diem IV Nonas Februarii" for 2 February. In a leap
/// February the 24th is the doubled sixth day before the Kalends of March.
pub fn latin_roman_reckoning(calendar: Calendar, date: Ymd) -> Option<String> {
    let (month, day) = (date.month?, date.day?);
    if !date.writable() {
        return None;
    }
    let genitive = |m: u8| MONTHS_LA_GENITIVE[usize::from(m - 1)];
    let before = |count: u32, what: &str, m: u8| {
        if count == 2 {
            format!("pridie {what} {}", genitive(m))
        } else {
            format!("ante diem {} {what} {}", roman(count), genitive(m))
        }
    };
    let (n, i) = (nones(month), nones(month) + 8);
    Some(match day {
        1 => format!("Kalendis {}", genitive(month)),
        d if d < n => before(u32::from(n - d + 1), "Nonas", month),
        d if d == n => format!("Nonis {}", genitive(month)),
        d if d < i => before(u32::from(i - d + 1), "Idus", month),
        d if d == i => format!("Idibus {}", genitive(month)),
        d => {
            let next = if month == 12 { 1 } else { month + 1 };
            let length = days_in_month(calendar, date.year, month);
            if month == 2 && length == 29 {
                match d {
                    24 => return Some(format!("ante diem bis VI Kalendas {}", genitive(3))),
                    25.. => before(u32::from(28 - (d - 1) + 2), "Kalendas", next),
                    _ => before(u32::from(28 - d + 2), "Kalendas", next),
                }
            } else {
                before(u32::from(length - d + 2), "Kalendas", next)
            }
        }
    })
}

/// A Latin date, long or short, in `style`: the classical forms in the long
/// one, a double year after either in parentheses.
pub fn latin(date: Ymd, form: Form, style: Style<'_>) -> Option<String> {
    if !date.writable() {
        return None;
    }
    let year = date.year as u32;
    let text = match form {
        Form::Long => {
            let mut parts = Vec::new();
            if let Some(day) = date.day {
                parts.push(format!("die {}", la_day(u32::from(day), style.classical)));
            }
            if let Some(month) = date.month {
                parts.push(format!(
                    "mensis {}",
                    MONTHS_LA_GENITIVE[usize::from(month - 1)]
                ));
            }
            parts.push(format!("anno Domini {}", la_year(year, style.classical)));
            parts.join(" ")
        }
        Form::Short => {
            let mut parts = Vec::new();
            if let Some(day) = date.day {
                parts.push(roman(u32::from(day)));
            }
            if let Some(month) = date.month {
                parts.push(MONTHS_LA[usize::from(month - 1)].to_string());
            }
            parts.push(roman(year));
            parts.join(" ")
        }
    };
    Some(with_double(text, style.double))
}

/// `text`, followed by the double year in parentheses when there is one.
fn with_double(text: String, double: Option<&str>) -> String {
    match double {
        Some(double) => format!("{text} ({double})"),
        None => text,
    }
}

/// A Latin date part by part: the words and the numerals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatinParts {
    /// The day: its figure, its ordinal, its numeral.
    pub day: Option<(u8, String, String)>,
    /// The month: its genitive, its numeral.
    pub month: Option<(String, String)>,
    /// The year: its ordinal, its numeral.
    pub year: (String, String),
}

/// The parts of a Latin date, in the `classical` forms or not.
pub fn latin_parts(date: Ymd, classical: bool) -> Option<LatinParts> {
    if !date.writable() {
        return None;
    }
    Some(LatinParts {
        day: date
            .day
            .map(|d| (d, la_day(u32::from(d), classical), roman(u32::from(d)))),
        month: date.month.map(|m| {
            (
                MONTHS_LA_GENITIVE[usize::from(m - 1)].to_string(),
                roman(u32::from(m)),
            )
        }),
        year: (
            la_year(date.year as u32, classical),
            roman(date.year as u32),
        ),
    })
}

// ── Feasts ───────────────────────────────────────────────────────────────

/// The fixed feasts of the Roman calendar as parish registers met them, in
/// the Latin of the Missal's headings, one per day from 1 January, 29
/// February included; `null` for a day without a feast. Leo XIII's calendar
/// of about 1888, before the 20th-century reforms, from the Divinum Officium
/// tables (`docs/ui-tools.md` §8.1).
const FEASTS_JSON: &str = include_str!("../../../assets/reference/feasts.la.json");

/// The feasts of [`FEASTS_JSON`] by day of the year, 29 February included.
static FEASTS: LazyLock<Vec<Option<String>>> = LazyLock::new(|| {
    let by_day: std::collections::BTreeMap<String, Option<String>> =
        serde_json::from_str(FEASTS_JSON).expect("the embedded feasts must be valid JSON");
    by_day.into_values().collect()
});

/// The movable feasts, by their distance in days from Easter.
const MOVABLE_FEASTS: [(i64, &str); 13] = [
    (-46, "Feria IV Cinerum"),
    (-7, "Dominica in Palmis"),
    (-3, "Feria V in Cena Domini"),
    (-2, "Feria VI in Parasceve"),
    (-1, "Sabbatum Sanctum"),
    (0, "Dominica Resurrectionis"),
    (1, "Feria II infra Octavam Paschae"),
    (7, "Dominica in Albis"),
    (39, "In Ascensione Domini"),
    (49, "Dominica Pentecostes"),
    (50, "Feria II infra Octavam Pentecostes"),
    (56, "Festum Sanctissimae Trinitatis"),
    (60, "Festum Sanctissimi Corporis Christi"),
];

/// The liturgical feast of a complete date of `calendar` (Gregorian or
/// Julian), in Latin: a movable feast of the Easter cycle, else the fixed
/// feast of the day. In a leap year the day inserted is the 24th of
/// February, the bissextile day: the feasts from the 24th on move one day
/// later, St Matthias to the 25th.
pub fn feast(calendar: Calendar, date: Ymd) -> Option<&'static str> {
    use oxidgene_core::calendar::to_jdn;
    let (month, day) = (date.month?, date.day?);
    if !date.writable() || day > days_in_month(calendar, date.year, month) {
        return None;
    }
    let jdn = to_jdn(calendar, date.year, month, day)?;
    let (easter_month, easter_day) = easter(calendar, date.year)?;
    let from_easter = jdn - to_jdn(calendar, date.year, easter_month, easter_day)?;
    if let Some((_, name)) = MOVABLE_FEASTS.iter().find(|(d, _)| *d == from_easter) {
        return Some(*name);
    }
    let leap = days_in_month(calendar, date.year, 2) == 29;
    let stored = match (month, day) {
        (2, 24) if leap => return None,
        (2, 25..) if leap => (2, day - 1),
        _ => (month, day),
    };
    // The index in a year of 366 days: 29 February is stored.
    let index = (1..stored.0)
        .map(|m| usize::from(days_in_month(Calendar::Gregorian, 2000, m)))
        .sum::<usize>()
        + usize::from(stored.1)
        - 1;
    FEASTS.get(index)?.as_deref()
}

// ── Writing ──────────────────────────────────────────────────────────────

/// A date written out in `language`, in `form`: with a double year (`style`),
/// its figures in the short form, or after the date in parentheses.
pub fn written(language: Language, date: Ymd, form: Form, style: Style<'_>) -> Option<String> {
    if !date.writable() {
        return None;
    }
    let locale = language.locale();
    let dates = &locale.dates;
    let index = usize::from(date.month.is_some()) + usize::from(date.day.is_some());
    let template = match form {
        Form::Long => &dates.long[index],
        Form::Short => &dates.short[index],
    };
    let year = match (form, style.double) {
        // The year words come with the Tools page on the web, and a language
        // whose have not arrived writes nothing.
        (Form::Long, _) => dates.years.get(date.year as usize)?.clone(),
        (Form::Short, Some(double)) => double.to_string(),
        (Form::Short, None) => date.year.to_string(),
    };
    let day = date
        .day
        .map(|day| match form {
            Form::Long => dates.days[usize::from(day)].clone(),
            Form::Short => day.to_string(),
        })
        .unwrap_or_default();
    let month = date
        .month
        .map(|month| {
            let months = if date.day.is_some() {
                &dates.months_with_day
            } else {
                &dates.months
            };
            months[usize::from(month - 1)].as_str()
        })
        .unwrap_or_default();
    let text = template
        .replace("{year}", &year)
        .replace("{day}", &day)
        .replace("{month}", month);
    Some(match form {
        Form::Long => with_double(text, style.double),
        Form::Short => text,
    })
}

/// The latest Hebrew year written out.
pub const MAX_HEBREW_YEAR: i32 = 9999;

/// A Hebrew or French Republican date written out in `language`, in its own
/// calendar: the language's month names of that calendar, the day and the
/// year in words (a Hebrew year past 3999 its thousands, then the rest) or
/// in figures, the Republican year in Roman numerals ("an II"). `None` when
/// the language has no words for that calendar, or for another calendar.
pub fn written_in(language: Language, calendar: Calendar, date: Ymd, form: Form) -> Option<String> {
    let locale = language.locale();
    let words = match calendar {
        Calendar::Hebrew => locale.dates.hebrew.as_ref()?,
        Calendar::FrenchRepublican => locale.dates.republican.as_ref()?,
        _ => return None,
    };
    let month = date.month.filter(|m| (1..=13).contains(m));
    if !(1..=MAX_HEBREW_YEAR).contains(&date.year)
        || date.month.is_some() != month.is_some()
        || date
            .day
            .is_some_and(|d| !(1..=31).contains(&d) || month.is_none())
    {
        return None;
    }
    let year = match (form, calendar) {
        (Form::Long, _) => calendar_year_words(&locale.dates, words, date.year)?,
        (Form::Short, Calendar::FrenchRepublican) if date.year <= MAX_YEAR => {
            roman(date.year as u32)
        }
        (Form::Short, _) => date.year.to_string(),
    };
    let day = date.day.map(|day| match form {
        Form::Long => locale.dates.days[usize::from(day)].clone(),
        Form::Short => day.to_string(),
    });
    let slot = usize::from(form == Form::Short);
    let template = match (month, &day, &words.complementary) {
        (Some(13), Some(_), Some(complementary)) => &complementary[slot],
        _ => {
            let index = usize::from(month.is_some()) + usize::from(day.is_some());
            match form {
                Form::Long => &words.long[index],
                Form::Short => &words.short[index],
            }
        }
    };
    let month = month
        .map(|m| {
            let months = if day.is_some() {
                &words.months_with_day
            } else {
                &words.months
            };
            months[usize::from(m - 1)].as_str()
        })
        .unwrap_or_default();
    Some(
        template
            .replace("{year}", &year)
            .replace("{day}", &day.unwrap_or_default())
            .replace("{month}", month),
    )
}

/// A year of another calendar in words: from the years of [`Dates`] up to
/// 3999, its thousands and the rest beyond (a Hebrew year).
fn calendar_year_words(
    dates: &crate::i18n::locale::Dates,
    words: &crate::i18n::locale::CalendarDates,
    year: i32,
) -> Option<String> {
    let year = usize::try_from(year).ok()?;
    if let Some(written) = dates.years.get(year).filter(|_| year > 0) {
        return Some(written.clone());
    }
    let thousands = words.thousands.get(year / 1000)?;
    Some(match year % 1000 {
        0 => thousands.clone(),
        rest => format!(
            "{thousands}{}{}",
            words.thousands_joiner,
            dates.years.get(rest)?
        ),
    })
}

struct Lexicon {
    pieces: HashMap<String, Piece>,
    months: HashMap<String, u8>,
}

impl Lexicon {
    fn load() -> Self {
        let mut lexicon = Self {
            pieces: HashMap::new(),
            months: HashMap::new(),
        };
        crate::i18n::locale::for_each_reading_words(|reading, month_names| {
            for (word, piece) in reading {
                use crate::i18n::locale::ReadingPiece;
                let piece = match piece {
                    ReadingPiece::Add { value } => Piece::Add(*value),
                    ReadingPiece::Hundred => Piece::Hundred,
                    ReadingPiece::Thousand => Piece::Thousand,
                    ReadingPiece::And => Piece::And,
                };
                lexicon.pieces.insert(fold_words(word), piece);
            }
            for months in month_names {
                for (index, name) in months.iter().enumerate() {
                    lexicon.months.insert(fold_words(name), index as u8 + 1);
                }
            }
        });
        for months in [&MONTHS_LA, &MONTHS_LA_GENITIVE, &MONTHS_GEDCOM] {
            for (index, name) in months.iter().enumerate() {
                lexicon.months.insert(fold_words(name), index as u8 + 1);
            }
        }
        for (index, forms) in MONTHS_LA_OTHER.iter().enumerate() {
            for form in forms {
                lexicon.months.insert(fold_words(form), index as u8 + 1);
            }
        }
        // The classical subtractive ordinals, in every case they take:
        // duodevicesima (18), undetricesimo (29), duodecentesimus (98).
        for n in (18..100u32).filter(|n| n % 10 >= 8) {
            let less = 10 - n % 10;
            let Some((prefix, _)) = LA_SUBTRACTIVE.iter().find(|(_, l)| *l == less) else {
                continue;
            };
            let stem = la_next_ten_stem(n).trim_end_matches('o');
            for ending in ["us", "a", "i", "o", "um", "ae", "am"] {
                lexicon
                    .pieces
                    .insert(format!("{prefix}{stem}{ending}"), Piece::Add(n));
            }
        }
        lexicon
    }
}

static LEXICON: LazyLock<RwLock<Arc<Lexicon>>> =
    LazyLock::new(|| RwLock::new(Arc::new(Lexicon::load())));

pub(crate) fn refresh_lexicon() {
    *LEXICON
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Arc::new(Lexicon::load());
}

fn lexicon() -> Arc<Lexicon> {
    LEXICON
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// Why a text could not be read as a date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    /// Nothing to read.
    Empty,
    /// No year could be found.
    NoYear,
    /// The day does not exist in that month.
    NoSuchDay,
}

impl ReadError {
    /// The i18n key of the message.
    pub fn key(self) -> &'static str {
        match self {
            Self::Empty => "tools.words.error.empty",
            Self::NoYear => "tools.words.error.no_year",
            Self::NoSuchDay => "tools.words.error.no_such_day",
        }
    }
}

/// A piece of a written number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Piece {
    /// A value to add: a unit, a ten, "seiscientos", an ordinal.
    Add(u32),
    /// "hundred", "cent", "hundert": multiplies what precedes.
    Hundred,
    /// "thousand", "mille", "tausend": multiplies what precedes.
    Thousand,
    /// "and", "et", "und": joins the parts of one number.
    And,
}

/// fewest pieces wins, so "tredici" stays thirteen.
fn pieces(word: &str) -> Option<Vec<Piece>> {
    let lexicon = lexicon();
    let bytes = word.as_bytes();
    let mut best: Vec<Option<(usize, usize)>> = vec![None; bytes.len() + 1];
    let mut cost: Vec<usize> = vec![usize::MAX; bytes.len() + 1];
    cost[0] = 0;
    for end in 1..=bytes.len() {
        // A word folds to letters outside ASCII too (Cyrillic, Greek, «ᵉʳ»):
        // a piece ends on a character boundary only, so `cost[start]` is
        // finite at a boundary alone and every slice below is valid.
        if !word.is_char_boundary(end) {
            continue;
        }
        for start in 0..end {
            if cost[start] == usize::MAX {
                continue;
            }
            if lexicon.pieces.contains_key(&word[start..end]) && cost[start] + 1 < cost[end] {
                cost[end] = cost[start] + 1;
                best[end] = Some((start, end));
            }
        }
    }
    if cost[bytes.len()] == usize::MAX {
        return None;
    }
    let mut out = Vec::new();
    let mut at = bytes.len();
    while at > 0 {
        let (start, end) = best[at]?;
        out.push(lexicon.pieces[&word[start..end]]);
        at = start;
    }
    out.reverse();
    Some(out)
}

/// The value of number pieces read in order.
fn value(pieces: &[Piece]) -> u32 {
    let (mut total, mut current) = (0_u32, 0_u32);
    for piece in pieces {
        match piece {
            // Words repeated at will ("cent cent cent…") or a custom
            // locale's large value would overflow; a saturated number is
            // then refused as a year by `checked`.
            Piece::Add(v) => current = current.saturating_add(*v),
            Piece::Hundred => current = current.max(1).saturating_mul(100),
            Piece::Thousand => {
                total = current.max(1).saturating_mul(1000).saturating_add(total);
                current = 0;
            }
            Piece::And => {}
        }
    }
    total.saturating_add(current)
}

/// What a word of the text is.
#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(u32),
    /// Number pieces, which join their neighbours into one number.
    Words(Vec<Piece>),
    Month(u8),
    Kalends,
    Nones,
    Ides,
    Pridie,
    Bis,
    Other,
}

fn classify(word: &str) -> Token {
    if let Some(digits) = word
        .find(|c: char| !c.is_ascii_digit())
        .map_or(Some(word), |at| (at > 0).then(|| &word[..at]))
        && let Ok(n) = digits.parse::<u32>()
    {
        return Token::Number(n);
    }
    match word {
        "kalendas" | "kalendis" | "kalendae" | "calendas" | "calendis" | "kal" => {
            return Token::Kalends;
        }
        "nonas" | "nonis" | "nonae" | "non" => return Token::Nones,
        "idus" | "idibus" | "id" => return Token::Ides,
        "pridie" => return Token::Pridie,
        "bis" => return Token::Bis,
        _ => {}
    }
    if let Some(month) = lexicon().months.get(word) {
        return Token::Month(*month);
    }
    if let Some(pieces) = pieces(word) {
        return Token::Words(pieces);
    }
    Token::Other
}

/// Reads a written date: in any of the eight languages or in Latin, with
/// numbers in words, in figures or in Roman numerals, the day before or
/// after the month, or in the Roman reckoning of Kalends, Nones and Ides;
/// also figures alone, day first ("2/2/1650") or year first ("1650-02-02").
pub fn read(text: &str) -> Result<Ymd, ReadError> {
    if text.trim().is_empty() {
        return Err(ReadError::Empty);
    }
    let (numbers, marks) = numbers_and_marks(merge_compounds(tokenize(text)));

    let month_at = marks.iter().find_map(|(i, t)| match t {
        Token::Month(m) => Some((*i, *m)),
        _ => None,
    });
    let anchor = marks.iter().find_map(|(i, t)| match t {
        Token::Kalends | Token::Nones | Token::Ides => Some((*i, t.clone())),
        _ => None,
    });

    let date = match (anchor, month_at) {
        (Some(anchor), Some(month_at)) => roman_reckoning_date(anchor, month_at, &numbers, &marks)?,
        (_, Some(month_at)) => month_name_date(month_at, &numbers)?,
        (_, None) => figures_date(&numbers)?,
    };
    checked(date)
}

/// The words of `text`, classified.
fn tokenize(text: &str) -> Vec<Token> {
    // Roman numerals are only read where written in capitals, or where the
    // Roman reckoning expects one, so that "di" or "mil" stay words.
    let reckoning = fold_words(text)
        .split_whitespace()
        .any(|w| matches!(classify(w), Token::Kalends | Token::Nones | Token::Ides));
    let mut tokens: Vec<Token> = Vec::new();
    for (original, word) in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .flat_map(|w| {
            let folded = fold_words(w);
            let parts: Vec<String> = folded.split_whitespace().map(str::to_string).collect();
            parts.into_iter().map(move |p| (w, p))
        })
    {
        let token = classify(&word);
        let numeral = (original.chars().all(|c| c.is_ascii_uppercase()) || reckoning)
            .then(|| from_roman(&word))
            .flatten();
        // A number word stays a word: "DIX" in capitals is ten, not 509.
        tokens.push(match (token, numeral) {
            (Token::Other, Some(n)) => Token::Number(n),
            (token, _) => token,
        });
    }
    tokens
}

/// Joins the words that make one number between them: "quatre-vingt" is one
/// number, "bis millesimo" two thousand.
fn merge_compounds(tokens: Vec<Token>) -> Vec<Token> {
    let mut merged: Vec<Token> = Vec::new();
    for token in tokens {
        match (merged.last_mut(), token) {
            (Some(last @ Token::Bis), Token::Words(more))
                if more.first() == Some(&Piece::Thousand) =>
            {
                let mut pieces = vec![Piece::Add(2)];
                pieces.extend(more);
                *last = Token::Words(pieces);
            }
            (Some(Token::Words(pieces)), Token::Words(more))
                if pieces.last() == Some(&Piece::Add(4))
                    && more.first() == Some(&Piece::Add(20)) =>
            {
                pieces.pop();
                pieces.push(Piece::Add(80));
                pieces.extend(more.into_iter().skip(1));
            }
            (_, token) => merged.push(token),
        }
    }
    merged
}

/// Values found in a text, each with the position of the token it starts at.
type Positioned<T> = Vec<(usize, T)>;

/// The numbers of a text and its other meaningful tokens, each with the
/// position it holds. Words next to words make one number, joined by "and".
fn numbers_and_marks(merged: Vec<Token>) -> (Positioned<u32>, Positioned<Token>) {
    let mut numbers: Vec<(usize, u32)> = Vec::new();
    let mut run: Vec<Piece> = Vec::new();
    let mut run_start = 0;
    let mut marks: Vec<(usize, Token)> = Vec::new();
    let flush = |run: &mut Vec<Piece>, start: usize, numbers: &mut Vec<(usize, u32)>| {
        if run.iter().any(|p| *p != Piece::And) {
            numbers.push((start, value(run)));
        }
        run.clear();
    };
    for (i, token) in merged.into_iter().enumerate() {
        match token {
            Token::Words(pieces) => {
                if run.is_empty() {
                    run_start = i;
                }
                run.extend(pieces);
            }
            Token::Number(n) => {
                flush(&mut run, run_start, &mut numbers);
                numbers.push((i, n));
            }
            other => {
                flush(&mut run, run_start, &mut numbers);
                if other != Token::Other {
                    marks.push((i, other));
                }
            }
        }
    }
    flush(&mut run, run_start, &mut numbers);
    (numbers, marks)
}

/// A date in the Roman reckoning: a count before the Kalends, Nones or Ides
/// found at `at`, the year after the month.
fn roman_reckoning_date(
    (at, kind): (usize, Token),
    (month_pos, month): (usize, u8),
    numbers: &[(usize, u32)],
    marks: &[(usize, Token)],
) -> Result<Ymd, ReadError> {
    let pridie = marks.iter().any(|(i, t)| *t == Token::Pridie && *i < at);
    let bis = marks.iter().any(|(i, t)| *t == Token::Bis && *i < at);
    let count = if pridie {
        2
    } else {
        numbers
            .iter()
            .filter(|(i, _)| *i < at)
            .map(|(_, n)| *n)
            .next_back()
            .unwrap_or(1)
    };
    let year = numbers
        .iter()
        .find(|(i, _)| *i > month_pos)
        .map(|(_, n)| *n)
        .ok_or(ReadError::NoYear)
        .and_then(year_of)?;
    let (month, day) = match kind {
        Token::Nones => (month, i64::from(nones(month)) - i64::from(count) + 1),
        Token::Ides => (month, i64::from(nones(month) + 8) - i64::from(count) + 1),
        _ if count == 1 => (month, 1),
        _ => before_kalends(year, month, count, bis),
    };
    Ok(Ymd {
        year,
        month: Some(month),
        day: Some(
            u8::try_from(day)
                .ok()
                .filter(|d| *d > 0)
                .ok_or(ReadError::NoSuchDay)?,
        ),
    })
}

/// The month and day `count` days before the Kalends of `month`, counted
/// inclusively. `bis` names the doubled sixth day of a leap February.
fn before_kalends(year: i32, month: u8, count: u32, bis: bool) -> (u8, i64) {
    let previous = if month == 1 { 12 } else { month - 1 };
    let length = i64::from(days_in_month(Calendar::Gregorian, year, previous));
    let count = i64::from(count);
    let day = if previous == 2 && length == 29 {
        if bis {
            24
        } else if count <= 6 {
            31 - count
        } else {
            30 - count
        }
    } else {
        length - count + 2
    };
    (previous, day)
}

/// A date around a month's name: the day and year in figures or words on
/// either side of it.
fn month_name_date(
    (month_pos, month): (usize, u8),
    numbers: &[(usize, u32)],
) -> Result<Ymd, ReadError> {
    let before: Vec<u32> = numbers
        .iter()
        .filter(|(i, _)| *i < month_pos)
        .map(|(_, n)| *n)
        .collect();
    let after: Vec<u32> = numbers
        .iter()
        .filter(|(i, _)| *i > month_pos)
        .map(|(_, n)| *n)
        .collect();
    let (day, year) = match (before.last(), after.as_slice()) {
        (Some(&d), [y, ..]) if (1..=31).contains(&d) => (Some(d), Some(*y)),
        (_, [d, y, ..]) if (1..=31).contains(d) => (Some(*d), Some(*y)),
        (None, [y]) => (None, Some(*y)),
        (Some(&y), []) if y > 31 => (None, Some(y)),
        (Some(&y), [d]) if y > 31 && (1..=31).contains(d) => (Some(*d), Some(y)),
        (_, [y, ..]) => (None, Some(*y)),
        _ => (None, None),
    };
    Ok(Ymd {
        year: year.ok_or(ReadError::NoYear).and_then(year_of)?,
        month: Some(month),
        day: day.map(|d| d as u8),
    })
}

/// A date in figures alone: a year, day first ("2/2/1650"), year first
/// ("1650-02-02"), or a month and a year.
fn figures_date(numbers: &[(usize, u32)]) -> Result<Ymd, ReadError> {
    let values: Vec<u32> = numbers.iter().map(|(_, n)| *n).collect();
    // A month or day typed beyond `u8` is a date that does not exist, not a
    // date without that part.
    let part = |n: u32| u8::try_from(n).map_err(|_| ReadError::NoSuchDay);
    Ok(match values.as_slice() {
        [y] => Ymd {
            year: year_of(*y)?,
            month: None,
            day: None,
        },
        [y, m, d] if *y > 31 => Ymd {
            year: year_of(*y)?,
            month: Some(part(*m)?),
            day: Some(part(*d)?),
        },
        [d, m, y] => Ymd {
            year: year_of(*y)?,
            month: Some(part(*m)?),
            day: Some(part(*d)?),
        },
        [m, y] if *m <= 12 => Ymd {
            year: year_of(*y)?,
            month: Some(part(*m)?),
            day: None,
        },
        _ => return Err(ReadError::NoYear),
    })
}

/// A year read from the text, which a number beyond `i32` cannot be.
fn year_of(n: u32) -> Result<i32, ReadError> {
    i32::try_from(n).map_err(|_| ReadError::NoYear)
}

/// `date`, once its year, month and day are known to exist.
fn checked(date: Ymd) -> Result<Ymd, ReadError> {
    if !(1..=MAX_YEAR).contains(&date.year) {
        return Err(ReadError::NoYear);
    }
    match (date.month, date.day) {
        (None, Some(_)) => Err(ReadError::NoSuchDay),
        (Some(m), _) if !(1..=12).contains(&m) => Err(ReadError::NoSuchDay),
        (Some(m), Some(d)) if d == 0 || d > days_in_month(Calendar::Gregorian, date.year, m) => {
            Err(ReadError::NoSuchDay)
        }
        _ => Ok(date),
    }
}

#[cfg(test)]
mod tests;
