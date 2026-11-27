//! The browser build's languages.
//!
//! The browser does not carry the eight locale documents in its WebAssembly:
//! it carries English (the default, the fallback of a missing key, and what
//! the interface says when another language cannot be fetched) and fetches
//! the others, one file each, when the reader's language is one of them.
//! `build.rs` splits each document (`assets/i18n/*.json`) in three, which
//! `dx` bundles under names carrying their content hash
//! (`/assets/{name}-dxh{hash}.json`, docs/architecture.md §4.3), so a
//! browser keeps each a year:
//!
//! - the language's translations and dates, loaded before the first paint;
//! - its dates whole, with the 4,000 year words, loaded with the date tool of
//!   the Tools page;
//! - the reading words and month names of every language, loaded with the
//!   same tool, which reads a date written in any of them.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};

use dioxus::prelude::*;

use super::{
    CustomLanguage, Dates, Entry, Language, LoadError, Plurals, REGISTRY, ReadingPiece,
    parse_document, validate_dates,
};

/// A language the build found in `assets/i18n/`, and where its files are.
struct Described {
    code: &'static str,
    name: &'static str,
    flag: &'static str,
    reference: &'static str,
    /// The address of the document without its year words.
    locale: fn() -> String,
    /// The address of its dates whole, year words included.
    dates: fn() -> String,
}

/// Every language of `assets/i18n/`, in the order of its files.
fn described() -> Vec<Described> {
    include!(concat!(env!("OUT_DIR"), "/web_locales.rs"))
}

/// The address of the reading words and month names of every language.
fn lexicon_address() -> String {
    include!(concat!(env!("OUT_DIR"), "/web_lexicon.rs"))
}

/// The English document, without its year words.
const ENGLISH: &str = include_str!(concat!(env!("OUT_DIR"), "/web_english.json"));

/// The builtin languages: English whole, the others named until loaded.
pub(super) fn entries() -> Vec<Entry> {
    described()
        .into_iter()
        .map(|language| {
            let (locale, loaded) = if language.code == "en" {
                (
                    parse_document(ENGLISH, false).expect("valid embedded English locale"),
                    true,
                )
            } else {
                (named(&language), false)
            };
            Entry {
                code: language.code,
                locale: Arc::new(locale),
                builtin: true,
                available: true,
                loaded,
                years_loaded: false,
            }
        })
        .collect()
}

/// What the list of languages shows of one not yet loaded: its name and flag.
fn named(language: &Described) -> CustomLanguage {
    CustomLanguage {
        code: language.code.to_owned(),
        name: language.name.to_owned(),
        flag: language.flag.to_owned(),
        reference_language: language.reference.to_owned(),
        plurals: Plurals {
            rules: Vec::new(),
            default: "_other".to_owned(),
        },
        dates: Dates {
            months: Default::default(),
            months_with_day: Default::default(),
            long: Default::default(),
            short: Default::default(),
            display: Default::default(),
            numeric: Default::default(),
            years: Vec::new(),
            days: Vec::new(),
            reading: HashMap::new(),
            hebrew: None,
            republican: None,
        },
        translations: HashMap::new(),
    }
}

/// Fetches `address`, a file of this origin, as text.
async fn fetch(address: &str) -> Result<String, LoadError> {
    let address = serde_json::to_string(address).map_err(|error| LoadError(error.to_string()))?;
    let value = document::eval(&format!(
        "const response = await fetch({address}); \
         if (!response.ok) {{ throw new Error('status ' + response.status); }} \
         return await response.text();"
    ))
    .await
    .map_err(|error| LoadError(format!("{address}: {error}")))?;
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| LoadError(format!("{address}: not text")))
}

/// Fetches `language`'s translations and dates, once.
pub(super) async fn load(language: Language) -> Result<(), LoadError> {
    let (code, loaded) = {
        let registry = REGISTRY
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let entry = &registry[language.0];
        (entry.code, entry.loaded)
    };
    if loaded {
        return Ok(());
    }
    let described = described()
        .into_iter()
        .find(|described| described.code == code)
        .ok_or_else(|| LoadError(format!("{code}: no such language")))?;
    let source = fetch(&(described.locale)()).await?;
    let mut locale =
        parse_document(&source, false).map_err(|error| LoadError(format!("{code}: {error}")))?;
    if locale.code != code {
        return Err(LoadError(format!("{code}: another language's document")));
    }
    let mut registry = REGISTRY
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let entry = &mut registry[language.0];
    // The dates may have come first, with the year words.
    if entry.years_loaded {
        locale.dates = entry.locale.dates.clone();
    }
    entry.locale = Arc::new(locale);
    entry.loaded = true;
    Ok(())
}

/// The reading words and month names the date reader knows, per [`load_date_words`].
#[derive(serde::Deserialize)]
struct Lexicon {
    reading: HashMap<String, ReadingPiece>,
    /// Every language's month names, plain and with a day.
    months: Vec<Vec<String>>,
}

static LEXICON: LazyLock<RwLock<Option<Arc<Lexicon>>>> = LazyLock::new(|| RwLock::new(None));

/// Visits what the lexicon holds, if it has been fetched.
pub(super) fn for_each_lexicon_words(
    visit: &mut impl FnMut(&HashMap<String, ReadingPiece>, [&[String]; 2]),
) {
    let Some(lexicon) = LEXICON
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
    else {
        return;
    };
    visit(&lexicon.reading, [&[], &[]]);
    let no_reading = HashMap::new();
    for months in &lexicon.months {
        visit(&no_reading, [months, &[]]);
    }
}

/// Fetches the dates of every language, year words included, and the
/// lexicon, once each.
pub(super) async fn load_date_words() -> Result<(), LoadError> {
    let mut changed = false;
    let lexicon_loaded = LEXICON
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_some();
    let lexicon = async {
        if lexicon_loaded {
            return Ok(None);
        }
        let source = fetch(&lexicon_address()).await?;
        serde_json::from_str::<Lexicon>(&source)
            .map(|lexicon| Some(Arc::new(lexicon)))
            .map_err(|error| LoadError(format!("lexicon: {error}")))
    };
    let wanted: Vec<Described> = {
        let registry = REGISTRY
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        described()
            .into_iter()
            .filter(|language| {
                registry
                    .iter()
                    .any(|entry| entry.code == language.code && !entry.years_loaded)
            })
            .collect()
    };
    let dates = futures_util::future::try_join_all(wanted.iter().map(|language| async move {
        let source = fetch(&(language.dates)()).await?;
        let dates: Dates = serde_json::from_str(&source)
            .map_err(|error| LoadError(format!("{}: {error}", language.code)))?;
        validate_dates(&dates, true)
            .map_err(|error| LoadError(format!("{}: {error}", language.code)))?;
        Ok((language.code, dates))
    }));
    let (lexicon, dates) = futures_util::future::try_join(lexicon, dates).await?;
    if let Some(lexicon) = lexicon {
        *LEXICON
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(lexicon);
        changed = true;
    }
    {
        let mut registry = REGISTRY
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for (code, dates) in dates {
            if let Some(entry) = registry
                .iter_mut()
                .find(|entry| entry.builtin && entry.code == code)
            {
                let mut locale = (*entry.locale).clone();
                locale.dates = dates;
                entry.locale = Arc::new(locale);
                entry.years_loaded = true;
                changed = true;
            }
        }
    }
    if changed {
        crate::date_words::refresh_lexicon();
    }
    Ok(())
}
