#[cfg(not(target_arch = "wasm32"))]
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};

#[cfg(target_arch = "wasm32")]
mod web;

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomLanguage {
    pub code: String,
    pub name: String,
    pub flag: String,
    #[serde(default = "english_code")]
    pub reference_language: String,
    pub plurals: Plurals,
    pub dates: Dates,
    pub translations: HashMap<String, String>,
}

fn english_code() -> String {
    "en".to_owned()
}

impl CustomLanguage {
    pub fn code(&self) -> &str {
        &self.code
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dates {
    pub months: [String; 12],
    pub months_with_day: [String; 12],
    pub long: [String; 3],
    pub short: [String; 3],
    pub display: [String; 3],
    pub numeric: [String; 3],
    pub years: Vec<String>,
    pub days: Vec<String>,
    pub reading: HashMap<String, ReadingPiece>,
    /// Hebrew dates written out; a locale without them writes a Hebrew date
    /// from its Gregorian day.
    #[serde(default)]
    pub hebrew: Option<CalendarDates>,
    /// French Republican dates written out, likewise.
    #[serde(default)]
    pub republican: Option<CalendarDates>,
}

/// The dates of a calendar other than the Gregorian and Julian ones, written
/// out: its thirteen months, and the templates of [`Dates`] (`long` with the
/// day and year in words, `short` in figures, the Republican year in Roman
/// numerals).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalendarDates {
    pub months: Vec<String>,
    pub months_with_day: Vec<String>,
    pub long: [String; 3],
    pub short: [String; 3],
    /// A day of the Republican complementary days (the thirteenth month),
    /// long and short, with `{day}` and `{year}`.
    #[serde(default)]
    pub complementary: Option<[String; 2]>,
    /// The thousands in words, 0 to 9, which `years` stops short of: a
    /// Hebrew year is 5610.
    #[serde(default)]
    pub thousands: Vec<String>,
    /// What joins the thousands to the rest of the year: a space, or nothing
    /// where the language writes the year as one word.
    #[serde(default)]
    pub thousands_joiner: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum ReadingPiece {
    Add { value: u32 },
    Hundred,
    Thousand,
    And,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plurals {
    pub rules: Vec<PluralRule>,
    pub default: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluralRule {
    pub suffix: String,
    pub conditions: Vec<Condition>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    #[serde(default)]
    pub modulo: Option<usize>,
    #[serde(default)]
    pub min: Option<usize>,
    #[serde(default)]
    pub max: Option<usize>,
    #[serde(default)]
    pub exclude: Vec<[usize; 2]>,
}

impl Condition {
    fn matches(&self, count: usize) -> bool {
        let value = self.modulo.map_or(count, |modulo| count % modulo);
        self.min.is_none_or(|min| value >= min)
            && self.max.is_none_or(|max| value <= max)
            && !self
                .exclude
                .iter()
                .any(|[min, max]| (*min..=*max).contains(&value))
    }
}

struct Entry {
    code: &'static str,
    /// The language's document: on the web a builtin language is only named
    /// (its code, name and flag) until [`Language::ensure_loaded`] fetches
    /// the rest.
    locale: Arc<CustomLanguage>,
    builtin: bool,
    available: bool,
    /// Whether `locale` holds the translations and the dates. The browser
    /// build fetches them; the others have them whole.
    #[cfg(target_arch = "wasm32")]
    loaded: bool,
    /// Whether `locale.dates` holds what the date tool writes with.
    #[cfg(target_arch = "wasm32")]
    years_loaded: bool,
}

impl Entry {
    /// A language whose document is whole: embedded, or a personal file.
    fn whole(code: &'static str, locale: CustomLanguage, builtin: bool) -> Self {
        Self {
            code,
            locale: Arc::new(locale),
            builtin,
            available: true,
            #[cfg(target_arch = "wasm32")]
            loaded: true,
            #[cfg(target_arch = "wasm32")]
            years_loaded: true,
        }
    }
}

static REGISTRY: LazyLock<RwLock<Vec<Entry>>> = LazyLock::new(|| {
    let entries = builtin_entries();
    assert!(
        entries.iter().any(|entry| entry.code == "en"),
        "English fallback locale"
    );
    RwLock::new(entries)
});

/// The languages the application ships, all loaded: the native builds embed
/// every document.
#[cfg(not(target_arch = "wasm32"))]
fn builtin_entries() -> Vec<Entry> {
    let mut entries = Vec::new();
    for source in embedded_documents() {
        let locale = parse_locale(&source).expect("valid embedded locale");
        assert!(
            !entries
                .iter()
                .any(|entry: &Entry| entry.code == locale.code),
            "duplicate embedded locale"
        );
        entries.push(Entry::whole(
            Box::leak(locale.code.clone().into_boxed_str()),
            locale,
            true,
        ));
    }
    entries
}

/// The languages the application ships: English loaded, the others named.
#[cfg(target_arch = "wasm32")]
fn builtin_entries() -> Vec<Entry> {
    web::entries()
}

#[cfg(all(feature = "compressed-locales", not(target_arch = "wasm32")))]
fn embedded_documents() -> Vec<Cow<'static, str>> {
    use std::io::Read;
    let documents: &[&[u8]] = include!(concat!(env!("OUT_DIR"), "/locales.rs"));
    documents
        .iter()
        .map(|compressed| {
            let mut source = String::new();
            brotli_decompressor::Decompressor::new(*compressed, 1 << 16)
                .read_to_string(&mut source)
                .expect("valid embedded Brotli locale");
            Cow::Owned(source)
        })
        .collect()
}

#[cfg(all(not(feature = "compressed-locales"), not(target_arch = "wasm32")))]
fn embedded_documents() -> Vec<Cow<'static, str>> {
    let documents: &[&str] = include!(concat!(env!("OUT_DIR"), "/locales.rs"));
    documents
        .iter()
        .map(|source| Cow::Borrowed(*source))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language(usize);

impl Language {
    pub fn english() -> Self {
        Self::from_storage_id("en").expect("English fallback")
    }

    pub fn builtins() -> Vec<Self> {
        REGISTRY
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.builtin)
            .map(|(index, _)| Self(index))
            .collect()
    }

    pub fn available() -> Vec<Self> {
        REGISTRY
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.available)
            .map(|(index, _)| Self(index))
            .collect()
    }

    pub(crate) fn locale(self) -> Arc<CustomLanguage> {
        REGISTRY
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)[self.0]
            .locale
            .clone()
    }

    pub fn code(self) -> &'static str {
        REGISTRY
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)[self.0]
            .code
    }

    pub fn reference_code(self) -> &'static str {
        let code = self.locale().reference_language.clone();
        Self::from_storage_id(&code)
            .unwrap_or_else(Self::english)
            .code()
    }

    pub fn id(self) -> String {
        let registry = REGISTRY
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let entry = &registry[self.0];
        if entry.builtin {
            entry.code.to_owned()
        } else {
            format!("custom:{}", entry.code)
        }
    }

    /// Makes the language's translations available. Instant where the
    /// language is embedded, which is every language but the web's builtin
    /// ones: those are fetched, from the versioned file the build bundled.
    ///
    /// # Errors
    /// When the language's file cannot be fetched or is not valid.
    pub async fn ensure_loaded(self) -> Result<(), LoadError> {
        #[cfg(target_arch = "wasm32")]
        web::load(self).await?;
        Ok(())
    }

    pub fn label(self) -> String {
        self.code().to_ascii_uppercase()
    }
    pub fn native_name(self) -> String {
        self.locale().name.clone()
    }
    pub fn flag(self) -> String {
        self.locale().flag.clone()
    }

    pub fn plural_suffix(self, count: usize) -> String {
        let locale = self.locale();
        locale
            .plurals
            .rules
            .iter()
            .find(|rule| {
                rule.conditions
                    .iter()
                    .all(|condition| condition.matches(count))
            })
            .map_or_else(
                || locale.plurals.default.clone(),
                |rule| rule.suffix.clone(),
            )
    }

    pub fn try_from_code(code: &str) -> Option<Self> {
        let code = code.replace('_', "-").to_ascii_lowercase();
        let mut candidate = code.as_str();
        loop {
            if let Some(language) = Self::from_storage_id(candidate) {
                return Some(language);
            }
            candidate = candidate.rsplit_once('-')?.0;
        }
    }

    pub fn from_preferences<'a>(codes: impl IntoIterator<Item = &'a str>) -> Self {
        codes
            .into_iter()
            .find_map(Self::try_from_code)
            .unwrap_or_else(Self::english)
    }

    pub(super) fn from_storage_id(id: &str) -> Option<Self> {
        let code = id.strip_prefix("custom:").unwrap_or(id);
        REGISTRY
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .position(|entry| entry.available && entry.code == code)
            .map(Self)
    }

    pub(super) fn translation(self, key: &str) -> Option<String> {
        let locale = self.locale();
        let english = Self::english().locale();
        locale
            .translations
            .get(key)
            .or_else(|| english.translations.get(key))
            .or_else(|| {
                ["_zero", "_two", "_few", "_many"]
                    .iter()
                    .find_map(|suffix| {
                        let other = format!("{}_other", key.strip_suffix(suffix)?);
                        locale
                            .translations
                            .get(&other)
                            .or_else(|| english.translations.get(&other))
                    })
            })
            .cloned()
    }

    #[cfg(test)]
    pub(crate) fn translations(self) -> HashMap<String, String> {
        self.locale().translations.clone()
    }
}

pub fn is_valid_custom_language_code(code: &str) -> bool {
    (2..=35).contains(&code.len())
        && code.split('-').all(|part| {
            !part.is_empty()
                && part.len() <= 8
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
        && code
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase())
}

fn parse_locale(source: &str) -> Result<CustomLanguage, String> {
    parse_document(source, true)
}

/// A locale document. The browser build serves the year words apart from the
/// rest (`years_included` false), so that its document carries none.
fn parse_document(source: &str, years_included: bool) -> Result<CustomLanguage, String> {
    let locale: CustomLanguage = serde_json::from_str(source).map_err(|error| error.to_string())?;
    if !is_valid_custom_language_code(&locale.code) || locale.name.trim().is_empty() {
        return Err("invalid locale code or empty name".to_owned());
    }
    validate_dates(&locale.dates, years_included)?;
    for rule in &locale.plurals.rules {
        if rule.conditions.iter().any(|condition| {
            condition.modulo == Some(0)
                || condition
                    .min
                    .zip(condition.max)
                    .is_some_and(|(min, max)| min > max)
                || condition.exclude.iter().any(|[min, max]| min > max)
        }) {
            return Err("invalid plural condition".to_owned());
        }
    }
    if std::iter::once(&locale.plurals.default)
        .chain(locale.plurals.rules.iter().map(|rule| &rule.suffix))
        .any(|suffix| {
            !["_zero", "_one", "_two", "_few", "_many", "_other"].contains(&suffix.as_str())
        })
    {
        return Err("unknown plural category".to_owned());
    }
    Ok(locale)
}

/// A language's dates: the year words (when `years_included`; the browser
/// build serves them with the rest of the dates, apart from the document),
/// the days, the month names and the date templates.
pub(crate) fn validate_dates(dates: &Dates, years_included: bool) -> Result<(), String> {
    let years_valid = if years_included {
        dates.years.len() == 4000 && dates.years[1..].iter().all(|word| !word.trim().is_empty())
    } else {
        dates.years.is_empty()
    };
    if !years_valid
        || dates.days.len() != 32
        || dates.days[1..].iter().any(|word| word.trim().is_empty())
        || dates
            .months
            .iter()
            .chain(&dates.months_with_day)
            .any(|word| word.trim().is_empty())
    {
        return Err(
            "dates require 12 month names, 32 day forms and 4000 year forms (index zero is unused)"
                .to_owned(),
        );
    }
    validate_date_templates(dates)
}

fn validate_date_templates(dates: &Dates) -> Result<(), String> {
    let calendars = [&dates.hebrew, &dates.republican];
    for calendar in calendars.into_iter().flatten() {
        validate_calendar_dates(calendar)?;
    }
    let extra = calendars
        .into_iter()
        .flatten()
        .flat_map(|calendar| [&calendar.long, &calendar.short]);
    for templates in [&dates.long, &dates.short, &dates.display, &dates.numeric]
        .into_iter()
        .chain(extra)
    {
        for (index, template) in templates.iter().enumerate() {
            let allowed = [
                &["year"][..],
                &["year", "month"][..],
                &["year", "month", "day"][..],
            ][index];
            let placeholders = placeholders(template);
            if placeholders.len() != allowed.len()
                || allowed.iter().any(|name| !placeholders.contains(*name))
            {
                return Err(
                    "date templates must contain the corresponding year/month/day placeholders"
                        .to_owned(),
                );
            }
        }
    }
    Ok(())
}

/// A calendar's dates: thirteen month names in each form, complementary-day
/// templates naming the day and the year, ten thousands when there are any.
fn validate_calendar_dates(calendar: &CalendarDates) -> Result<(), String> {
    let named =
        |months: &[String]| months.len() == 13 && months.iter().all(|m| !m.trim().is_empty());
    if !named(&calendar.months) || !named(&calendar.months_with_day) {
        return Err("a calendar's dates require 13 month names in each form".to_owned());
    }
    let complementary = calendar.complementary.iter().flatten().all(|template| {
        let placeholders = placeholders(template);
        placeholders.len() == 2 && placeholders.contains("day") && placeholders.contains("year")
    });
    if !complementary {
        return Err(
            "complementary-day templates must contain the day and year placeholders".to_owned(),
        );
    }
    if !(calendar.thousands.is_empty() || calendar.thousands.len() == 10) {
        return Err("a calendar's thousands are ten forms (index zero is unused)".to_owned());
    }
    Ok(())
}

pub fn parse_custom_language(source: &str) -> Result<CustomLanguage, String> {
    let locale = parse_locale(source)?;
    if Language::builtins()
        .iter()
        .any(|language| language.code() == locale.code)
    {
        return Err("custom locale cannot replace an embedded locale".to_owned());
    }
    let english = Language::english().locale();
    for (key, text) in &locale.translations {
        let reference = english
            .translations
            .get(key)
            .or_else(|| {
                ["_zero", "_two", "_few", "_many"]
                    .iter()
                    .find_map(|suffix| {
                        english
                            .translations
                            .get(&format!("{}_other", key.strip_suffix(suffix)?))
                    })
            })
            .ok_or_else(|| format!("unknown translation key: {key}"))?;
        if placeholders(reference) != placeholders(text) {
            return Err(format!("different interpolation placeholders: {key}"));
        }
    }
    if !Language::builtins()
        .iter()
        .any(|language| language.code() == locale.reference_language)
    {
        return Err("unknown reference dictionary language".to_owned());
    }
    Ok(locale)
}

pub(super) fn replace_custom_languages(locales: Vec<CustomLanguage>) -> Vec<Language> {
    let mut registry = REGISTRY
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for entry in registry.iter_mut().filter(|entry| !entry.builtin) {
        entry.available = false;
    }
    let mut languages = Vec::new();
    for locale in locales {
        let index = if let Some(index) = registry.iter().position(|entry| entry.code == locale.code)
        {
            if registry[index].builtin {
                continue;
            }
            registry[index].locale = Arc::new(locale);
            registry[index].available = true;
            index
        } else {
            let index = registry.len();
            registry.push(Entry::whole(
                Box::leak(locale.code.clone().into_boxed_str()),
                locale,
                false,
            ));
            index
        };
        if !languages.contains(&Language(index)) {
            languages.push(Language(index));
        }
    }
    drop(registry);
    crate::date_words::refresh_lexicon();
    languages
}

fn placeholders(text: &str) -> std::collections::BTreeSet<String> {
    let mut found = std::collections::BTreeSet::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else { break };
        found.insert(after[..close].to_owned());
        rest = &after[close + 1..];
    }
    found
}

/// Hands `visit` the words the date reader recognises, language by language:
/// the reading words and the month names (plain, then with a day).
///
/// On the web the builtin languages' words are not in their documents but in
/// the lexicon [`load_date_words`] fetches; this visits what has arrived.
pub(crate) fn for_each_reading_words(
    mut visit: impl FnMut(&HashMap<String, ReadingPiece>, [&[String]; 2]),
) {
    let locales: Vec<Arc<CustomLanguage>> = REGISTRY
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .filter(|entry| entry.available)
        .map(|entry| entry.locale.clone())
        .collect();
    for locale in &locales {
        visit(
            &locale.dates.reading,
            [&locale.dates.months, &locale.dates.months_with_day],
        );
    }
    #[cfg(target_arch = "wasm32")]
    web::for_each_lexicon_words(&mut visit);
}

/// Makes the year words and the reading words of every language available,
/// for the written-date tool of the Tools page: the date it writes in each
/// language and the date it reads in any of them. On the web they are
/// fetched, once; elsewhere they are embedded with the documents.
///
/// # Errors
/// When a file cannot be fetched or is not what the build wrote.
pub async fn load_date_words() -> Result<(), LoadError> {
    #[cfg(target_arch = "wasm32")]
    web::load_date_words().await?;
    Ok(())
}

/// Why a language's words could not be made available.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadError(pub String);

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LoadError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        date_words::{self, Form, Ymd},
        i18n::I18n,
    };

    #[cfg(all(feature = "compressed-locales", not(target_arch = "wasm32")))]
    #[test]
    fn compressed_documents_preserve_every_source_byte() {
        let documents: &[&[u8]] = include!(concat!(env!("OUT_DIR"), "/locales.rs"));
        let source_directory =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/i18n");
        let mut files: Vec<_> = std::fs::read_dir(source_directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|file| {
                file.extension()
                    .is_some_and(|extension| extension == "json")
            })
            .collect();
        files.sort();
        assert_eq!(files.len(), documents.len());
        for ((file, compressed), decoded) in files.iter().zip(documents).zip(embedded_documents()) {
            let source = std::fs::read_to_string(file).unwrap();
            assert_eq!(decoded, source);
            assert!(compressed.len() < source.len(), "{}", file.display());
        }
    }

    /// What the build script writes for the browser, `assets/web/`, holds
    /// every document whole: the translations of a language, its dates with
    /// the year words, and the reading words and month names of all of them.
    #[test]
    fn the_files_the_browser_fetches_hold_every_document_whole() {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let read = |file: std::path::PathBuf| -> serde_json::Value {
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap_or_else(|error| {
                panic!("{}: {error}", file.display());
            }))
            .unwrap()
        };
        let lexicon = read(manifest.join("assets/web/lexicon.json"));
        let mut checked = 0;
        for entry in std::fs::read_dir(manifest.join("../../assets/i18n")).unwrap() {
            let file = entry.unwrap().path();
            let source = read(file);
            let code = source["code"].as_str().unwrap().to_owned();
            // English is embedded in the browser build, not served.
            let mut split = read(if code == "en" {
                std::path::Path::new(env!("OUT_DIR")).join("web_english.json")
            } else {
                manifest.join(format!("assets/web/locale-{code}.json"))
            });
            parse_document(&split.to_string(), false)
                .unwrap_or_else(|error| panic!("{code}: {error}"));
            let dates = read(manifest.join(format!("assets/web/dates-{code}.json")));
            assert_eq!(dates["years"].as_array().unwrap().len(), 4000, "{code}");
            serde_json::from_value::<Dates>(dates.clone()).unwrap();
            split["dates"] = dates;
            split["dates"]["reading"] = source["dates"]["reading"].clone();
            assert_eq!(split, source, "{code}: the split documents lose nothing");
            for (word, piece) in source["dates"]["reading"].as_object().unwrap() {
                assert_eq!(&lexicon["reading"][word], piece, "{code}: {word}");
            }
            let months = lexicon["months"].as_array().unwrap();
            for list in [
                &source["dates"]["months"],
                &source["dates"]["months_with_day"],
            ] {
                assert!(months.contains(list), "{code}: month names");
            }
            checked += 1;
        }
        assert_eq!(checked, Language::builtins().len());
    }

    #[test]
    fn one_document_defines_a_new_locale_and_stable_handles() {
        let mut document: serde_json::Value =
            serde_json::from_str(include_str!("../../../../assets/i18n/en.json")).unwrap();
        document["code"] = "zz-test".into();
        document["name"] = "Example locale".into();
        document["reference_language"] = "en".into();
        document["translations"] = serde_json::json!({"common.save":"Example save"});
        document["dates"]["short"][2] = "{year} / {month} / {day}".into();
        document["dates"]["display"][2] = "{month} {day}, {year}".into();
        document["dates"]["numeric"][2] = "{year}-{month}-{day}".into();
        document["dates"]["months"][1] = "examplemonth".into();
        document["dates"]["months_with_day"][1] = "examplemonth".into();
        document["dates"]["reading"]["exampletwo"] = serde_json::json!({"kind":"add","value":2});
        document["plurals"]["rules"][0]["conditions"][0]["max"] = 2.into();
        let locale = parse_custom_language(&document.to_string()).unwrap();
        let language = replace_custom_languages(vec![locale.clone()])[0];
        assert_eq!(Language::try_from_code("zz-TEST"), Some(language));
        assert_eq!(language.code(), "zz-test");
        assert_eq!(language.reference_code(), "en");
        assert_eq!(language.plural_suffix(2), "_one");
        assert_eq!(I18n::new(language).t("common.save"), "Example save");
        assert_eq!(I18n::new(language).t("common.cancel"), "Cancel");
        let date = Ymd {
            year: 1650,
            month: Some(2),
            day: Some(2),
        };
        assert_eq!(
            date_words::written(language, date, Form::Short, Default::default()).unwrap(),
            "1650 / examplemonth / 2"
        );
        assert_eq!(
            date_words::read("exampletwo examplemonth 1650").unwrap(),
            date
        );
        use crate::components::date_input::format_date;
        use oxidgene_core::enums::{Calendar, DateDisplayFormat, DateQualifier};
        let i18n = I18n::new(language);
        assert_eq!(
            format_date(
                &i18n,
                Calendar::Gregorian,
                DateQualifier::Exact,
                Some("2 FEB 1650"),
                None
            ),
            "Feb 2, 1650"
        );
        let numeric = i18n.with_dates(crate::i18n::DateStyle {
            format: DateDisplayFormat::Numeric,
            ..crate::i18n::DateStyle::DEFAULT
        });
        assert_eq!(
            format_date(
                &numeric,
                Calendar::Gregorian,
                DateQualifier::Exact,
                Some("2 FEB 1650"),
                None
            ),
            "1650-02-02"
        );
        assert_eq!(replace_custom_languages(vec![locale])[0], language);
        replace_custom_languages(Vec::new());
        assert_eq!(Language::from_storage_id("custom:zz-test"), None);
        assert_eq!(
            Language::from_storage_id("custom:zz-test").unwrap_or_else(Language::english),
            Language::english()
        );
    }

    #[test]
    fn rejects_invalid_data_before_registering_it() {
        let source = include_str!("../../../../assets/i18n/en.json");
        let mut document: serde_json::Value = serde_json::from_str(source).unwrap();
        document["code"] = "zz-invalid".into();
        document["plurals"]["rules"][0]["conditions"][0]["modulo"] = 0.into();
        assert!(parse_custom_language(&document.to_string()).is_err());
        document["plurals"]["rules"][0]["conditions"][0]
            .as_object_mut()
            .unwrap()
            .remove("modulo");
        document["dates"]["short"][2] = "{year} {unknown}".into();
        assert!(parse_custom_language(&document.to_string()).is_err());
    }
}
