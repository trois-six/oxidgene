//! What the Statistics page reads: the tree's figures, records, growth and
//! the lists the Tools pages build on (docs/api.md, Statistics).

use chrono::{DateTime, NaiveDate, Utc};
use oxidgene_core::enums::{Calendar, DateQualifier, Sex};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Everything the Statistics page draws.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct TreeStatistics {
    pub persons: i64,
    pub men: i64,
    pub women: i64,
    pub unknown_sex: i64,
    pub unions: i64,
    /// Places named by at least one event or media.
    pub places: i64,
    pub sources: i64,
    /// The first and the last year of the tree's dated events.
    pub first_year: Option<i32>,
    pub last_year: Option<i32>,
    /// Persons with a dated birth (or baptism), and with a dated death (or
    /// burial).
    pub dated_births: i64,
    pub dated_deaths: i64,
    /// Persons without a known parent, who are no one's parent, and who
    /// are no one's spouse.
    pub without_parents: i64,
    pub without_children: i64,
    pub without_union: i64,
    /// Distinct family names and first given names.
    pub surnames: i64,
    pub given_names: i64,
    /// Age at death, in years.
    pub lifespan: SexSummary,
    /// Age at the first union, in years.
    pub first_union_age: SexSummary,
    /// Parents' age at the birth of each of their children, in years.
    pub generation_interval: Summary,
    /// Children per union.
    pub family_size: Summary,
    pub top_surnames: Vec<CountEntry>,
    pub top_given_names_men: Vec<CountEntry>,
    pub top_given_names_women: Vec<CountEntry>,
    pub top_occupations: Vec<CountEntry>,
    /// Every event type with how many events it has, most used first; the
    /// label is the `EventType` in its snake_case form.
    pub event_types: Vec<CountEntry>,
    /// How many unions have 0, 1, 2… children, by that number.
    pub children_histogram: Vec<i64>,
    /// Per year, the births, baptisms, unions, deaths and burials dated in
    /// it, however their dates are qualified.
    pub events_by_year: Vec<YearCounts>,
    /// Per year, the births (or baptisms) of men and of women.
    pub births_by_sex: Vec<YearCounts>,
    /// Per year of birth, the births, and the deaths before one and before
    /// five years of age among them.
    pub mortality: Vec<YearCounts>,
    /// Age at death by year of death.
    pub age_at_death: SexSeries,
    /// Age at death by year of birth.
    pub life_expectancy: SexSeries,
    /// Per year, the births in each month.
    pub births_by_month: Vec<YearCounts>,
    pub parents_age: ParentAgeSeries,
    pub age_at_first_union: SexSeries,
    /// Per year, the unions on each weekday, Monday first.
    pub unions_by_weekday: Vec<YearCounts>,
    /// Per year, the unions in each month.
    pub unions_by_month: Vec<YearCounts>,
    /// Union durations, in years.
    pub union_duration: Vec<YearSum>,
    pub children_per_union: Vec<YearSum>,
    /// Time between two births in a family, in months.
    pub birth_spacing: Vec<YearSum>,
    /// Gap between a family's first and last child, in months.
    pub first_last_child_gap: Vec<YearSum>,
    /// Age difference between spouses, in months.
    pub spouse_age_gap: Vec<YearSum>,
    pub pyramid: Vec<PyramidBand>,
    pub records: Vec<StatRecord>,
    pub recent_births: Vec<PersonRecord>,
    pub recent_deaths: Vec<PersonRecord>,
    pub recent_unions: Vec<UnionRecord>,
    pub oldest_possibly_alive: Vec<PersonRecord>,
    pub longest_lives: Vec<PersonRecord>,
    /// The unions with the most children, most first.
    pub largest_families: Vec<FamilyRecord>,
    /// The used places that could be located, for the heat map.
    pub located_places: Vec<PlaceUsage>,
    /// The ten most used places, located or not.
    pub top_places: Vec<PlaceUsage>,
    /// Used places that could not be located.
    pub unlocated_places: i64,
    /// Distinct countries, regions and subdivisions of the used places.
    pub countries: i64,
    pub regions: i64,
    pub subdivisions: i64,
    /// Births (or baptisms) by the country, region and subdivision of their
    /// place, named in the requested language.
    pub births_by_country: Vec<CountEntry>,
    pub births_by_region: Vec<CountEntry>,
    pub births_by_subdivision: Vec<CountEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct CountEntry {
    pub label: String,
    pub count: i64,
}

/// The values one year adds to an average: their sum and how many they
/// are, so a period's average is its years' sums over their counts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct YearSum {
    pub year: i32,
    pub sum: f64,
    pub count: i64,
}

/// One year's counts per category (a month, a weekday, a kind of event).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct YearCounts {
    pub year: i32,
    pub counts: Vec<i64>,
}

/// An average for men and for women, by year.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct SexSeries {
    pub men: Vec<YearSum>,
    pub women: Vec<YearSum>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct ParentAgeSeries {
    pub father_first_child: Vec<YearSum>,
    pub mother_first_child: Vec<YearSum>,
    pub father_last_child: Vec<YearSum>,
    pub mother_last_child: Vec<YearSum>,
    /// At the birth of each child, by year of that birth.
    pub father_every_child: Vec<YearSum>,
    pub mother_every_child: Vec<YearSum>,
}

/// A set of values in brief, to a tenth; every figure is absent when there
/// is no value.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct Summary {
    pub count: i64,
    pub mean: Option<f64>,
    pub median: Option<f64>,
    /// Population standard deviation.
    pub std_dev: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

/// A summary over everyone, over men and over women.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct SexSummary {
    pub all: Summary,
    pub men: Summary,
    pub women: Summary,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct PyramidBand {
    /// First age of the band, which spans five years.
    pub from: i64,
    pub men: i64,
    pub women: i64,
}

/// A date as recorded, for the client to format in its language.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct RecordDate {
    pub value: Option<String>,
    pub value2: Option<String>,
    pub qualifier: DateQualifier,
    pub calendar: Calendar,
    pub sort: Option<NaiveDate>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct PersonRecord {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "person_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub person_id: Uuid,
    pub name: String,
    pub sex: Sex,
    /// The event the list is about (a birth, a death).
    pub date: Option<RecordDate>,
    pub place: Option<String>,
    pub birth: Option<RecordDate>,
    pub death: Option<RecordDate>,
    /// Age in whole years, at death or today.
    pub age: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct UnionRecord {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "family_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub family_id: Uuid,
    pub spouses: Vec<PersonRef>,
    pub date: RecordDate,
    pub place: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct FamilyRecord {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "family_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub family_id: Uuid,
    pub spouses: Vec<PersonRef>,
    pub children: i64,
    /// The union's date, when it has one.
    pub date: Option<RecordDate>,
}

/// A person named in a list or a record.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct PersonRef {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "person_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub person_id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct PlaceUsage {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "place_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub place_id: Uuid,
    pub name: String,
    pub count: i64,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

/// One record.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct StatRecord {
    /// What the record is, in snake_case: `longest_life_man`,
    /// `longest_life_woman`, `earliest_birth`, `latest_birth`,
    /// `youngest_at_union`, `oldest_at_union`, `longest_union`,
    /// `most_unions`, `first_union`, `last_union`, `most_children`,
    /// `oldest_first_child`, `youngest_first_child`, `youngest_death`,
    /// `largest_spouse_gap`, `most_places`, `longest_widowhood`,
    /// `largest_sibling_gap` or `most_generations`.
    pub kind: String,
    /// Who holds it: one person, a couple, a survivor and the spouse they
    /// outlived, or the eldest and the youngest sibling.
    pub persons: Vec<PersonRef>,
    /// Days for an age or a duration, a number for a count; absent for a
    /// record that is a date only.
    pub value: Option<f64>,
    /// The spouses the parent with the most children had them with.
    pub value2: Option<i64>,
    /// The event the record is about, when it is one.
    pub date: Option<RecordDate>,
}

/// How the number of persons in a tree changed, day by day.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct TreeGrowth {
    /// Each day (UTC) the number of persons changed, oldest first. Their
    /// running total of `added - removed` is the number of persons at the end
    /// of each day, and the last one the tree's persons now.
    pub days: Vec<GrowthDay>,
    /// The tree's recorded imports, oldest first.
    pub imports: Vec<GrowthImport>,
}

/// One day's changes to the number of persons.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct GrowthDay {
    pub date: NaiveDate,
    /// Persons created, imported or restored that day.
    pub added: i64,
    /// Persons deleted or merged into another that day.
    pub removed: i64,
}

/// A completed import, to mark on the chart.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "graphql", derive(async_graphql::SimpleObject))]
pub struct GrowthImport {
    pub occurred_at: DateTime<Utc>,
    /// `gedcom`, `gedzip`, `geneweb`, `geneanet`, or `duplicate`.
    pub format: Option<String>,
    /// The imported file's name, or the source tree's for a duplication.
    pub file_name: Option<String>,
    /// Persons the import brought.
    pub persons: i64,
}
