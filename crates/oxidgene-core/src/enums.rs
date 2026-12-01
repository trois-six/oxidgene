//! Domain enums for OxidGene.
//!
//! All enums are serializable and use string representations for database storage.

use serde::{Deserialize, Serialize};

/// Biological sex of a person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlSex")
)]
pub enum Sex {
    Male,
    Female,
    Unknown,
}

impl std::fmt::Display for Sex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Male => write!(f, "male"),
            Self::Female => write!(f, "female"),
            Self::Unknown => write!(f, "unknown"),
        }
    }
}

/// Type of a person's name.
///
/// `Alias`, `Byname`, `Sobriquet` and `GivenName` are OxidGene-specific
/// refinements of "also known as": GEDCOM's `NAME.TYPE` enumeration has no
/// equivalent, so all four export as `aka` (see `oxidgene-gedcom`). They exist
/// because the UI lets the user pick between them, and collapsing them onto
/// [`Self::AlsoKnownAs`] on save made the choice unrecoverable on reload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlNameType")
)]
pub enum NameType {
    Birth,
    Married,
    AlsoKnownAs,
    Maiden,
    Religious,
    /// An additional given name, recorded on its own rather than as part of
    /// the birth name's `given_names` piece.
    GivenName,
    /// A formally adopted alternative name (stage name, pen name).
    Alias,
    /// A byname the person was commonly known by.
    Byname,
    /// A familiar or ironic nickname, distinct from a plain byname.
    Sobriquet,
    Other,
}

impl std::fmt::Display for NameType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Birth => write!(f, "Birth name"),
            Self::Married => write!(f, "Married name"),
            Self::AlsoKnownAs => write!(f, "Also known as"),
            Self::Maiden => write!(f, "Maiden name"),
            Self::Religious => write!(f, "Religious name"),
            Self::GivenName => write!(f, "Given name"),
            Self::Alias => write!(f, "Alias"),
            Self::Byname => write!(f, "Byname"),
            Self::Sobriquet => write!(f, "Sobriquet"),
            Self::Other => write!(f, "Other"),
        }
    }
}

/// Role of a spouse in a family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlSpouseRole")
)]
pub enum SpouseRole {
    Husband,
    Wife,
    Partner,
}

impl std::fmt::Display for SpouseRole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Husband => write!(f, "husband"),
            Self::Wife => write!(f, "wife"),
            Self::Partner => write!(f, "partner"),
        }
    }
}

/// Type of relationship between a child and a family.
///
/// Biological by default, as GEDCOM reads a `FAMC` without a `PEDI`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlChildType")
)]
pub enum ChildType {
    #[default]
    Biological,
    Adopted,
    Foster,
    Step,
    Unknown,
}

impl std::fmt::Display for ChildType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Biological => write!(f, "biological"),
            Self::Adopted => write!(f, "adopted"),
            Self::Foster => write!(f, "foster"),
            Self::Step => write!(f, "step"),
            Self::Unknown => write!(f, "unknown"),
        }
    }
}

/// Per-person privacy override (§7 of the person edit modal spec).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlPrivacy")
)]
pub enum Privacy {
    /// Follows the tree-level privacy settings.
    #[default]
    Default,
    /// Always visible regardless of tree settings.
    Public,
    /// Always hidden regardless of tree settings.
    Private,
}

impl std::fmt::Display for Privacy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Default => write!(f, "default"),
            Self::Public => write!(f, "public"),
            Self::Private => write!(f, "private"),
        }
    }
}

/// Qualifier describing the precision/shape of a date entry (§5 of the
/// person edit modal spec). `Or` and `Between` use two date values; the
/// rest use a single one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlDateQualifier")
)]
pub enum DateQualifier {
    #[default]
    Exact,
    About,
    /// Worked out from other facts (GEDCOM `CAL`).
    Calculated,
    /// Guessed from indirect evidence (GEDCOM `EST`).
    Estimated,
    Perhaps,
    Before,
    After,
    Or,
    Between,
    FromAge,
}

impl std::fmt::Display for DateQualifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Exact => write!(f, "exact"),
            Self::About => write!(f, "about"),
            Self::Calculated => write!(f, "calculated"),
            Self::Estimated => write!(f, "estimated"),
            Self::Perhaps => write!(f, "perhaps"),
            Self::Before => write!(f, "before"),
            Self::After => write!(f, "after"),
            Self::Or => write!(f, "or"),
            Self::Between => write!(f, "between"),
            Self::FromAge => write!(f, "from_age"),
        }
    }
}

impl DateQualifier {
    /// Returns `true` if this qualifier requires two date fields (`Or`, `Between`).
    pub fn needs_second_date(&self) -> bool {
        matches!(self, Self::Or | Self::Between)
    }

    /// The mark that goes in front of a bare year on a pedigree card, so that
    /// `ca 1849–< 1917` reads as "born about 1849, died before 1917" at a
    /// glance rather than claiming two dates we do not have.
    ///
    /// These are GeneWeb's own symbols (`prec_text`, `lib/dateDisplay.ml`),
    /// which is what Geneanet draws and therefore what anyone arriving from a
    /// Geneanet tree already reads fluently. The trailing space is part of the
    /// mark: `ca 1849`, `< 1917`.
    ///
    /// `Calculated`, `Estimated` and `FromAge` have no GeneWeb counterpart and
    /// all fold into `ca`. Each is an approximation arrived at by a different
    /// route, and once the arithmetic is done the reader of a *card* wants the
    /// same warning from all three. The distinction is not lost — it stays on
    /// the event, and the edit modal and the events panel still name it in
    /// full — it is simply not what four characters of card should spend
    /// themselves on.
    pub fn short_prefix(&self) -> &'static str {
        match self {
            Self::Exact => "",
            Self::About | Self::Calculated | Self::Estimated | Self::FromAge => "ca ",
            Self::Perhaps => "? ",
            Self::Before => "< ",
            Self::After => "> ",
            Self::Or => "| ",
            Self::Between => ".. ",
        }
    }
}

/// Calendar system used to record a date (§8 of the person edit modal spec).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlCalendar")
)]
pub enum Calendar {
    #[default]
    Gregorian,
    Julian,
    Hebrew,
    FrenchRepublican,
}

impl std::fmt::Display for Calendar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Gregorian => write!(f, "gregorian"),
            Self::Julian => write!(f, "julian"),
            Self::Hebrew => write!(f, "hebrew"),
            Self::FrenchRepublican => write!(f, "french_republican"),
        }
    }
}

/// What `Privacy::Default` resolves to, for one tree.
///
/// Deliberately *not* [`Privacy`]: that enum's own `Default` variant means
/// "follow the tree", and a tree whose default followed the tree would be
/// circular. Two variants, so the nonsensical state cannot be written down.
///
/// `Public` is the default (`docs/privacy.md` §3.1): a record nobody
/// classified is public, while the contemporary rule hides living persons
/// from visitors whatever their own privacy, and an explicit `Private` or an
/// exclusion hides more. A tree set to `Private` limits visitors to what was
/// published explicitly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlTreeDefaultPrivacy")
)]
pub enum TreeDefaultPrivacy {
    #[default]
    Public,
    Private,
}

impl std::fmt::Display for TreeDefaultPrivacy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl TreeDefaultPrivacy {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Private => "private",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "public" => Some(Self::Public),
            "private" => Some(Self::Private),
            _ => None,
        }
    }

    /// Resolve one record's setting against this tree's default.
    ///
    /// The whole point of the pair: a record saying `Default` has not made a
    /// choice, so the tree makes it. `Public` and `Private` on the record are
    /// choices, and override.
    #[must_use]
    pub fn resolve(self, privacy: Privacy) -> Self {
        match privacy {
            Privacy::Public => Self::Public,
            Privacy::Private => Self::Private,
            Privacy::Default => self,
        }
    }
}

/// What an exclusion from sharing covers (`docs/privacy.md` §6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlExclusionKind")
)]
pub enum ExclusionKind {
    /// One person.
    Person,
    /// The ancestors of a root person.
    Ancestors,
    /// The descendants of a root person.
    Descendants,
}

impl ExclusionKind {
    /// Every kind: the values the `privacy_exclusion.kind` column accepts.
    pub const ALL: [Self; 3] = [Self::Person, Self::Ancestors, Self::Descendants];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::Ancestors => "ancestors",
            Self::Descendants => "descendants",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "person" => Some(Self::Person),
            "ancestors" => Some(Self::Ancestors),
            "descendants" => Some(Self::Descendants),
            _ => None,
        }
    }
}

impl std::fmt::Display for ExclusionKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// How a person hidden from a viewer appears (`docs/privacy.md` §5), and how
/// an export leaving them out writes them (§8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlHiddenDisplay")
)]
pub enum HiddenDisplay {
    /// A placeholder keeping the tree's shape: sex and family links.
    #[default]
    Stub,
    /// The placeholder with the initials of the first given name and the
    /// surname.
    Initials,
    /// Absent: in no list, chart, count or link.
    Hidden,
}

impl std::fmt::Display for HiddenDisplay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl HiddenDisplay {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stub => "stub",
            Self::Initials => "initials",
            Self::Hidden => "hidden",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "stub" => Some(Self::Stub),
            "initials" => Some(Self::Initials),
            "hidden" => Some(Self::Hidden),
            _ => None,
        }
    }
}

/// How much of a date the pages write, and how (`docs/ui-app-settings.md` §8).
///
/// A display choice only: the stored date keeps whatever precision it was
/// entered with, and a qualifier is written whatever the format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateDisplayFormat {
    /// `12 Mar 1842`, the month named in the reader's language.
    #[default]
    DayMonthYear,
    /// `12/03/1842`.
    Numeric,
    /// `Mar 1842`: the day is left out.
    MonthYear,
    /// `1842`: the day and the month are left out.
    Year,
}

impl DateDisplayFormat {
    /// Every format, in the order a choice offers them.
    pub const ALL: [Self; 4] = [
        Self::DayMonthYear,
        Self::Numeric,
        Self::MonthYear,
        Self::Year,
    ];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DayMonthYear => "day_month_year",
            Self::Numeric => "numeric",
            Self::MonthYear => "month_year",
            Self::Year => "year",
        }
    }
}

/// The order and form of a date field's parts while a date is entered
/// (`docs/ui-app-settings.md` §9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateInputFormat {
    /// Day, month and year, the month typed as a number: `dd/mm/yyyy`.
    #[default]
    Slashes,
    /// The same order: `dd-mm-yyyy`.
    Dashes,
    /// Year, month and day: `yyyy-mm-dd` (ISO 8601).
    Iso,
    /// Day, month and year, the month picked by name: `dd Mmm yyyy`.
    MonthName,
}

impl DateInputFormat {
    /// Every format, in the order a choice offers them.
    pub const ALL: [Self; 4] = [Self::Slashes, Self::Dashes, Self::Iso, Self::MonthName];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Slashes => "slashes",
            Self::Dashes => "dashes",
            Self::Iso => "iso",
            Self::MonthName => "month_name",
        }
    }
}

/// What kind of thing a medium physically *is* — GEDCOM's
/// `SOURCE_MEDIA_TYPE`.
///
/// This is the vocabulary GEDCOM defines, exactly: `OBJE.FILE.FORM.TYPE` in
/// 5.5.1, `FORM.MEDI` in 7.0. Keeping it enumerated rather than free text is
/// what makes an export readable by other genealogy software, so the variants
/// are GEDCOM's and are not ours to extend — a distinction GEDCOM does not
/// draw belongs in [`DocumentCategory`] instead.
///
/// Note what it describes: the *carrier*, not the content. A census return
/// and a notarial deed are both `Manuscript` here; that they are different
/// kinds of record is a genealogical fact GEDCOM has no field for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlSourceMediaType")
)]
pub enum SourceMediaType {
    Audio,
    Book,
    Card,
    Electronic,
    Fiche,
    Film,
    Magazine,
    Manuscript,
    Map,
    Newspaper,
    Photo,
    Tombstone,
    Video,
    #[default]
    Other,
}

impl std::fmt::Display for SourceMediaType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl SourceMediaType {
    /// The snake_case spelling used on the wire and in the database.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Book => "book",
            Self::Card => "card",
            Self::Electronic => "electronic",
            Self::Fiche => "fiche",
            Self::Film => "film",
            Self::Magazine => "magazine",
            Self::Manuscript => "manuscript",
            Self::Map => "map",
            Self::Newspaper => "newspaper",
            Self::Photo => "photo",
            Self::Tombstone => "tombstone",
            Self::Video => "video",
            Self::Other => "other",
        }
    }

    /// The GEDCOM tag value, which is the same word in upper case.
    #[must_use]
    pub fn gedcom_value(self) -> &'static str {
        match self {
            Self::Audio => "AUDIO",
            Self::Book => "BOOK",
            Self::Card => "CARD",
            Self::Electronic => "ELECTRONIC",
            Self::Fiche => "FICHE",
            Self::Film => "FILM",
            Self::Magazine => "MAGAZINE",
            Self::Manuscript => "MANUSCRIPT",
            Self::Map => "MAP",
            Self::Newspaper => "NEWSPAPER",
            Self::Photo => "PHOTO",
            Self::Tombstone => "TOMBSTONE",
            Self::Video => "VIDEO",
            Self::Other => "OTHER",
        }
    }

    /// Read a GEDCOM value or a stored spelling, case-insensitively.
    ///
    /// `None` for anything outside the enumeration — a producer that wrote
    /// something of its own. The caller keeps `Other` rather than inventing a
    /// meaning.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value.trim().to_ascii_lowercase().as_str() {
            "audio" => Self::Audio,
            "book" => Self::Book,
            "card" => Self::Card,
            "electronic" => Self::Electronic,
            "fiche" => Self::Fiche,
            "film" => Self::Film,
            "magazine" => Self::Magazine,
            "manuscript" => Self::Manuscript,
            "map" => Self::Map,
            "newspaper" => Self::Newspaper,
            "photo" => Self::Photo,
            "tombstone" => Self::Tombstone,
            "video" => Self::Video,
            "other" => Self::Other,
            _ => return None,
        })
    }

    /// Every variant, in the order a picker should list them.
    #[must_use]
    pub fn all() -> &'static [Self] {
        &[
            Self::Photo,
            Self::Manuscript,
            Self::Book,
            Self::Card,
            Self::Newspaper,
            Self::Magazine,
            Self::Map,
            Self::Tombstone,
            Self::Fiche,
            Self::Film,
            Self::Audio,
            Self::Video,
            Self::Electronic,
            Self::Other,
        ]
    }
}

/// What kind of *record* a medium is — the distinction GEDCOM does not draw.
///
/// [`SourceMediaType`] says a document is a `Manuscript`; it cannot say
/// whether that manuscript is a census return, a notarial deed or a military
/// register, and to a genealogist that is most of what matters. Geneanet's
/// own media types make exactly this distinction, which is why importing from
/// there and exporting to GEDCOM need two fields rather than one.
///
/// Optional: a photograph somebody uploaded is a photograph, and forcing a
/// category onto it would be inventing information. Each variant knows the
/// physical medium it implies, so a category answers both questions and a
/// bare `SourceMediaType` still answers the one GEDCOM asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlDocumentCategory")
)]
pub enum DocumentCategory {
    /// A portrait of one person.
    Portrait,
    /// A photograph of several people together.
    GroupPhoto,
    /// Family papers — letters, faire-parts, remembrance cards.
    FamilyDocument,
    /// Civil registration: birth, marriage and death records.
    CivilRecord,
    /// Parish registers, which predate civil registration.
    ParishRecord,
    /// Deeds, wills, marriage contracts and inventories.
    NotarialArchive,
    /// Conscription registers and service records.
    MilitaryArchive,
    /// Census returns.
    Census,
    /// A coat of arms.
    CoatOfArms,
    /// A grave or headstone.
    Grave,
    Other,
}

impl std::fmt::Display for DocumentCategory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl DocumentCategory {
    /// Every category: the values the `media.document_category` column
    /// accepts.
    pub const ALL: [Self; 11] = [
        Self::Portrait,
        Self::GroupPhoto,
        Self::FamilyDocument,
        Self::CivilRecord,
        Self::ParishRecord,
        Self::NotarialArchive,
        Self::MilitaryArchive,
        Self::Census,
        Self::CoatOfArms,
        Self::Grave,
        Self::Other,
    ];

    /// The snake_case spelling used on the wire and in the database.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Portrait => "portrait",
            Self::GroupPhoto => "group_photo",
            Self::FamilyDocument => "family_document",
            Self::CivilRecord => "civil_record",
            Self::ParishRecord => "parish_record",
            Self::NotarialArchive => "notarial_archive",
            Self::MilitaryArchive => "military_archive",
            Self::Census => "census",
            Self::CoatOfArms => "coat_of_arms",
            Self::Grave => "grave",
            Self::Other => "other",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value.trim().to_ascii_lowercase().as_str() {
            "portrait" => Self::Portrait,
            "group_photo" => Self::GroupPhoto,
            "family_document" => Self::FamilyDocument,
            "civil_record" => Self::CivilRecord,
            "parish_record" => Self::ParishRecord,
            "notarial_archive" => Self::NotarialArchive,
            "military_archive" => Self::MilitaryArchive,
            "census" => Self::Census,
            "coat_of_arms" => Self::CoatOfArms,
            "grave" => Self::Grave,
            "other" => Self::Other,
            _ => return None,
        })
    }

    /// The physical medium this kind of record is normally carried on.
    ///
    /// What a GEDCOM export writes when the user chose a category and never
    /// touched the medium — which is the common case, since the category is
    /// the question they can actually answer about a scan.
    #[must_use]
    pub fn implied_medium(self) -> SourceMediaType {
        match self {
            Self::Portrait | Self::GroupPhoto => SourceMediaType::Photo,
            Self::FamilyDocument
            | Self::CivilRecord
            | Self::ParishRecord
            | Self::NotarialArchive
            | Self::MilitaryArchive
            | Self::Census => SourceMediaType::Manuscript,
            Self::Grave => SourceMediaType::Tombstone,
            Self::CoatOfArms | Self::Other => SourceMediaType::Other,
        }
    }

    /// Every variant, in the order a picker should list them.
    #[must_use]
    pub fn all() -> &'static [Self] {
        &[
            Self::Portrait,
            Self::GroupPhoto,
            Self::FamilyDocument,
            Self::CivilRecord,
            Self::ParishRecord,
            Self::NotarialArchive,
            Self::MilitaryArchive,
            Self::Census,
            Self::CoatOfArms,
            Self::Grave,
            Self::Other,
        ]
    }
}

/// The format of a media's file, read from its MIME type: what a library
/// filter calls a photo, a PDF or a recording.
///
/// A document has no file of its own, so it is of every kind its pages are.
/// Distinct from [`SourceMediaType`], which is what the *record* physically
/// was: a photographed register page is a `manuscript` held as an `image`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlMediaFileKind")
)]
pub enum MediaFileKind {
    Image,
    Pdf,
    Video,
    Audio,
    /// Anything else, including a remote page whose type is unknown.
    Other,
}

impl MediaFileKind {
    /// The snake_case spelling used on the wire.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Pdf => "pdf",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Other => "other",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Self::all()
            .iter()
            .copied()
            .find(|kind| kind.as_str() == value.trim().to_ascii_lowercase())
    }

    /// Every variant, in the order a picker should list them.
    #[must_use]
    pub fn all() -> &'static [Self] {
        &[
            Self::Image,
            Self::Pdf,
            Self::Video,
            Self::Audio,
            Self::Other,
        ]
    }
}

/// Type of genealogical event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlEventType")
)]
pub enum EventType {
    // Individual events
    Birth,
    Death,
    Baptism,
    Confirmation,
    FirstCommunion,
    BarBatMitzvah,
    BasMitzvah,
    MilitaryService,
    Burial,
    Cremation,
    Graduation,
    Immigration,
    Emigration,
    Naturalization,
    Census,
    Occupation,
    Residence,
    Retirement,
    Will,
    Probate,
    /// Adoption (GEDCOM `ADOP`) — an individual-level event, not a family
    /// event: its adoptive family, a nested `FAMC`, is its `related_family_id`.
    Adoption,
    /// Caste name (GEDCOM `CAST`).
    CasteName,
    /// Physical description (GEDCOM `DSCR`).
    PhysicalDescription,
    /// Education / scholastic achievement (GEDCOM `EDUC`).
    Education,
    /// National ID number (GEDCOM `IDNO`).
    NationalId,
    /// National or tribal origin (GEDCOM `NATI`).
    NationalOrigin,
    /// Count of children (GEDCOM `NCHI`).
    ChildrenCount,
    /// Count of marriages (GEDCOM `NMR`).
    MarriagesCount,
    /// Possessions / property (GEDCOM `PROP`).
    Property,
    /// Religious affiliation (GEDCOM `RELI`).
    Religion,
    /// Social security number (GEDCOM `SSN`).
    SocialSecurityNumber,
    /// Title of nobility (GEDCOM `TITL` as an individual attribute).
    NobilityTitle,
    /// Generic fact (GEDCOM `FACT`).
    Fact,
    // Family events
    Marriage,
    Divorce,
    Annulment,
    Engagement,
    MarriageBann,
    MarriageContract,
    MarriageLicense,
    MarriageSettlement,
    /// Civil union / PACS / cohabitation — an unmarried partnership recorded
    /// via GEDCOM's generic `EVEN` family tag (no dedicated tag exists).
    CivilUnion,
    /// Legal separation, not yet a divorce. No GEDCOM version has a tag for
    /// it: a generic `EVEN` typed `Separation`, though a `SEP` is read too.
    Separation,
    /// Divorce petition filed but not finalized (GEDCOM `DIVF` tag).
    DivorceFiled,
    // GeneWeb's own vocabulary — see `oxidgene_gedcom::import`. GEDCOM has
    // no tag for most of these, so they travel as a generic `EVEN` whose
    // `TYPE` names them.
    /// GEDCOM `Blessing`.
    Blessing,
    /// GEDCOM `Ordination`.
    Ordination,
    /// GEDCOM `Christening`.
    Christening,
    /// GEDCOM `AdultChristening`.
    AdultChristening,
    /// GeneWeb generic `EVEN` labelled `Accomplishment`.
    Accomplishment,
    /// GeneWeb generic `EVEN` labelled `Acquisition`.
    Acquisition,
    /// GeneWeb generic `EVEN` labelled `Membership`.
    Membership,
    /// GeneWeb generic `EVEN` labelled `Change name`.
    ChangeName,
    /// GeneWeb generic `EVEN` labelled `Circumcision`.
    Circumcision,
    /// GeneWeb generic `EVEN` labelled `Award`.
    Award,
    /// GeneWeb generic `EVEN` labelled `Military discharge`.
    MilitaryDischarge,
    /// GeneWeb generic `EVEN` labelled `Degree`.
    Degree,
    /// GeneWeb generic `EVEN` labelled `Distinction`.
    Distinction,
    /// GeneWeb generic `EVEN` labelled `Election`.
    Election,
    /// GeneWeb generic `EVEN` labelled `Excommunication`.
    Excommunication,
    /// GeneWeb generic `EVEN` labelled `Funeral`.
    Funeral,
    /// GeneWeb generic `EVEN` labelled `Hospitalization`.
    Hospitalization,
    /// GeneWeb generic `EVEN` labelled `Illness`.
    Illness,
    /// GeneWeb generic `EVEN` labelled `Passenger list`.
    PassengerList,
    /// GeneWeb generic `EVEN` labelled `Military distinction`.
    MilitaryDistinction,
    /// GeneWeb generic `EVEN` labelled `Military promotion`.
    MilitaryPromotion,
    /// GeneWeb generic `EVEN` labelled `Military mobilization`.
    MilitaryMobilization,
    /// GeneWeb generic `EVEN` labelled `Property sale`.
    PropertySale,
    /// GeneWeb generic `EVEN` labelled `ENDL`.
    Endowment,
    /// GeneWeb generic `EVEN` labelled `DotationLDS`.
    LdsDotation,
    /// GeneWeb generic `EVEN` labelled `SLGC`.
    SealingChild,
    /// GeneWeb generic `EVEN` labelled `SLGS`.
    SealingSpouse,
    /// GeneWeb generic `EVEN` labelled `Scellent parent LDS`.
    SealingParent,
    /// GeneWeb generic `EVEN` labelled `Family link LDS`.
    FamilyLinkLds,
    /// GeneWeb generic `EVEN` labelled `unmarried`.
    NoMarriage,
    /// GeneWeb generic `EVEN` labelled `nomen`.
    NoMention,
    /// GeneWeb generic `EVEN` labelled `BAPL`.
    LdsBaptism,
    /// GeneWeb generic `EVEN` labelled `CONL`.
    LdsConfirmation,
    /// GEDCOM 7.x `INIL` ordinance: the initiatory performed for the living
    /// or the dead.
    LdsInitiatory,
    // Generic
    Other,
}

impl EventType {
    /// Whether the event attests a union between the spouses of its family:
    /// a marriage or a civil union, what prepares one (banns, contract,
    /// licence, settlement), or what only a union can end (separation,
    /// divorce, annulment). An engagement promises a union but does not
    /// attest one.
    pub fn attests_union(self) -> bool {
        matches!(
            self,
            Self::Marriage
                | Self::CivilUnion
                | Self::MarriageBann
                | Self::MarriageContract
                | Self::MarriageLicense
                | Self::MarriageSettlement
                | Self::Separation
                | Self::DivorceFiled
                | Self::Divorce
                | Self::Annulment
        )
    }
}

impl std::fmt::Display for EventType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Birth => write!(f, "birth"),
            Self::Death => write!(f, "death"),
            Self::Baptism => write!(f, "baptism"),
            Self::Confirmation => write!(f, "confirmation"),
            Self::FirstCommunion => write!(f, "first_communion"),
            Self::BarBatMitzvah => write!(f, "bar_bat_mitzvah"),
            Self::BasMitzvah => write!(f, "bas_mitzvah"),
            Self::MilitaryService => write!(f, "military_service"),
            Self::Burial => write!(f, "burial"),
            Self::Cremation => write!(f, "cremation"),
            Self::Graduation => write!(f, "graduation"),
            Self::Immigration => write!(f, "immigration"),
            Self::Emigration => write!(f, "emigration"),
            Self::Naturalization => write!(f, "naturalization"),
            Self::Census => write!(f, "census"),
            Self::Occupation => write!(f, "occupation"),
            Self::Residence => write!(f, "residence"),
            Self::Retirement => write!(f, "retirement"),
            Self::Will => write!(f, "will"),
            Self::Probate => write!(f, "probate"),
            Self::Adoption => write!(f, "adoption"),
            Self::CasteName => write!(f, "caste_name"),
            Self::PhysicalDescription => write!(f, "physical_description"),
            Self::Education => write!(f, "education"),
            Self::NationalId => write!(f, "national_id"),
            Self::NationalOrigin => write!(f, "national_origin"),
            Self::ChildrenCount => write!(f, "children_count"),
            Self::MarriagesCount => write!(f, "marriages_count"),
            Self::Property => write!(f, "property"),
            Self::Religion => write!(f, "religion"),
            Self::SocialSecurityNumber => write!(f, "social_security_number"),
            Self::NobilityTitle => write!(f, "nobility_title"),
            Self::Fact => write!(f, "fact"),
            Self::Marriage => write!(f, "marriage"),
            Self::Divorce => write!(f, "divorce"),
            Self::Annulment => write!(f, "annulment"),
            Self::Engagement => write!(f, "engagement"),
            Self::MarriageBann => write!(f, "marriage_bann"),
            Self::MarriageContract => write!(f, "marriage_contract"),
            Self::MarriageLicense => write!(f, "marriage_license"),
            Self::MarriageSettlement => write!(f, "marriage_settlement"),
            Self::CivilUnion => write!(f, "civil_union"),
            Self::Separation => write!(f, "separation"),
            Self::DivorceFiled => write!(f, "divorce_filed"),
            Self::Blessing => write!(f, "blessing"),
            Self::Ordination => write!(f, "ordination"),
            Self::Christening => write!(f, "christening"),
            Self::AdultChristening => write!(f, "adult_christening"),
            Self::Accomplishment => write!(f, "accomplishment"),
            Self::Acquisition => write!(f, "acquisition"),
            Self::Membership => write!(f, "membership"),
            Self::ChangeName => write!(f, "change_name"),
            Self::Circumcision => write!(f, "circumcision"),
            Self::Award => write!(f, "award"),
            Self::MilitaryDischarge => write!(f, "military_discharge"),
            Self::Degree => write!(f, "degree"),
            Self::Distinction => write!(f, "distinction"),
            Self::Election => write!(f, "election"),
            Self::Excommunication => write!(f, "excommunication"),
            Self::Funeral => write!(f, "funeral"),
            Self::Hospitalization => write!(f, "hospitalization"),
            Self::Illness => write!(f, "illness"),
            Self::PassengerList => write!(f, "passenger_list"),
            Self::MilitaryDistinction => write!(f, "military_distinction"),
            Self::MilitaryPromotion => write!(f, "military_promotion"),
            Self::MilitaryMobilization => write!(f, "military_mobilization"),
            Self::PropertySale => write!(f, "property_sale"),
            Self::Endowment => write!(f, "endowment"),
            Self::LdsDotation => write!(f, "lds_dotation"),
            Self::SealingChild => write!(f, "sealing_child"),
            Self::SealingSpouse => write!(f, "sealing_spouse"),
            Self::SealingParent => write!(f, "sealing_parent"),
            Self::FamilyLinkLds => write!(f, "family_link_lds"),
            Self::NoMarriage => write!(f, "no_marriage"),
            Self::NoMention => write!(f, "no_mention"),
            Self::LdsBaptism => write!(f, "lds_baptism"),
            Self::LdsConfirmation => write!(f, "lds_confirmation"),
            Self::LdsInitiatory => write!(f, "lds_initiatory"),
            Self::Other => write!(f, "other"),
        }
    }
}

/// Confidence level for a citation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlConfidence")
)]
pub enum Confidence {
    VeryLow,
    Low,
    Medium,
    High,
    VeryHigh,
}

impl std::fmt::Display for Confidence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::VeryLow => write!(f, "very_low"),
            Self::Low => write!(f, "low"),
            Self::Medium => write!(f, "medium"),
            Self::High => write!(f, "high"),
            Self::VeryHigh => write!(f, "very_high"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The marks Geneanet draws on the tree this was modelled from, read off
    /// the live page: `ca 1849-< 1917`, `< 1907-`, `> 1912-`.
    #[test]
    fn short_prefix_matches_geneweb_symbols() {
        assert_eq!(DateQualifier::Exact.short_prefix(), "");
        assert_eq!(DateQualifier::About.short_prefix(), "ca ");
        assert_eq!(DateQualifier::Perhaps.short_prefix(), "? ");
        assert_eq!(DateQualifier::Before.short_prefix(), "< ");
        assert_eq!(DateQualifier::After.short_prefix(), "> ");
        assert_eq!(DateQualifier::Or.short_prefix(), "| ");
        assert_eq!(DateQualifier::Between.short_prefix(), ".. ");
    }

    /// The variant after `category`, the first for `None`. The match is
    /// exhaustive: a new variant does not compile until it is placed here.
    fn category_after(category: Option<DocumentCategory>) -> Option<DocumentCategory> {
        use DocumentCategory::*;
        match category {
            None => Some(Portrait),
            Some(Portrait) => Some(GroupPhoto),
            Some(GroupPhoto) => Some(FamilyDocument),
            Some(FamilyDocument) => Some(CivilRecord),
            Some(CivilRecord) => Some(ParishRecord),
            Some(ParishRecord) => Some(NotarialArchive),
            Some(NotarialArchive) => Some(MilitaryArchive),
            Some(MilitaryArchive) => Some(Census),
            Some(Census) => Some(CoatOfArms),
            Some(CoatOfArms) => Some(Grave),
            Some(Grave) => Some(Other),
            Some(Other) => None,
        }
    }

    /// As [`category_after`], for the exclusion kinds.
    fn exclusion_after(kind: Option<ExclusionKind>) -> Option<ExclusionKind> {
        match kind {
            None => Some(ExclusionKind::Person),
            Some(ExclusionKind::Person) => Some(ExclusionKind::Ancestors),
            Some(ExclusionKind::Ancestors) => Some(ExclusionKind::Descendants),
            Some(ExclusionKind::Descendants) => None,
        }
    }

    /// `ALL` is the list the schema's `CHECK` is written from: it must hold
    /// every variant, or the column would refuse a value the code writes.
    #[test]
    fn the_stored_value_lists_hold_every_variant() {
        let categories: Vec<_> =
            std::iter::successors(category_after(None), |c| category_after(Some(*c))).collect();
        assert_eq!(categories, DocumentCategory::ALL);
        for category in DocumentCategory::ALL {
            assert_eq!(DocumentCategory::parse(category.as_str()), Some(category));
        }
        let kinds: Vec<_> =
            std::iter::successors(exclusion_after(None), |k| exclusion_after(Some(*k))).collect();
        assert_eq!(kinds, ExclusionKind::ALL);
        for kind in ExclusionKind::ALL {
            assert_eq!(ExclusionKind::parse(kind.as_str()), Some(kind));
        }
    }

    /// GEDCOM's `CAL`/`EST` and our own `FromAge` have no GeneWeb counterpart.
    /// They read as `ca` on a card rather than inventing a symbol nobody knows;
    /// the exact qualifier survives on the event for the modal and the panel.
    #[test]
    fn the_approximations_geneweb_lacks_read_as_about() {
        for q in [
            DateQualifier::Calculated,
            DateQualifier::Estimated,
            DateQualifier::FromAge,
        ] {
            assert_eq!(q.short_prefix(), "ca ", "{q} should read as about");
        }
    }

    #[test]
    fn test_sex_display() {
        assert_eq!(Sex::Male.to_string(), "male");
        assert_eq!(Sex::Female.to_string(), "female");
        assert_eq!(Sex::Unknown.to_string(), "unknown");
    }

    #[test]
    fn test_sex_serde_roundtrip() {
        let json = serde_json::to_string(&Sex::Male).unwrap();
        assert_eq!(json, r#""male""#);
        let deserialized: Sex = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, Sex::Male);
    }

    #[test]
    fn test_event_type_serde_roundtrip() {
        let json = serde_json::to_string(&EventType::MarriageBann).unwrap();
        assert_eq!(json, r#""marriage_bann""#);
        let deserialized: EventType = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, EventType::MarriageBann);
    }

    #[test]
    fn test_confidence_serde_roundtrip() {
        let json = serde_json::to_string(&Confidence::VeryHigh).unwrap();
        assert_eq!(json, r#""very_high""#);
        let deserialized: Confidence = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, Confidence::VeryHigh);
    }
}

#[cfg(test)]
mod media_type_tests {
    use super::{DocumentCategory, SourceMediaType};

    #[test]
    fn gedcom_values_round_trip_through_the_parser() {
        for medium in SourceMediaType::all() {
            assert_eq!(
                SourceMediaType::parse(medium.gedcom_value()),
                Some(*medium),
                "{medium} must survive an export and a re-import"
            );
            assert_eq!(SourceMediaType::parse(medium.as_str()), Some(*medium));
        }
    }

    #[test]
    fn a_vocabulary_of_someone_elses_is_not_guessed_at() {
        // A producer writing its own word. Reading it as anything in the
        // enumeration would be inventing a fact about the document.
        assert_eq!(SourceMediaType::parse("Acte notarié"), None);
        assert_eq!(SourceMediaType::parse(""), None);
    }

    #[test]
    fn categories_round_trip_through_the_parser() {
        for category in DocumentCategory::all() {
            assert_eq!(DocumentCategory::parse(category.as_str()), Some(*category));
        }
    }

    #[test]
    fn every_category_implies_a_medium_gedcom_can_express() {
        // The point of keeping two fields: whatever the user classified a
        // scan as, the export still has something truthful to write.
        assert_eq!(
            DocumentCategory::Portrait.implied_medium(),
            SourceMediaType::Photo
        );
        assert_eq!(
            DocumentCategory::Grave.implied_medium(),
            SourceMediaType::Tombstone
        );
        // The lossy direction, and the reason `document_category` exists:
        // three different kinds of record, one GEDCOM word.
        for category in [
            DocumentCategory::Census,
            DocumentCategory::NotarialArchive,
            DocumentCategory::MilitaryArchive,
        ] {
            assert_eq!(category.implied_medium(), SourceMediaType::Manuscript);
        }
    }

    #[test]
    fn an_unclassified_medium_defaults_to_admitting_it_does_not_know() {
        // Not `Photo`: the table holds scans and PDFs as readily as
        // photographs, and a default that guessed would mislabel them.
        assert_eq!(SourceMediaType::default(), SourceMediaType::Other);
    }
}

#[cfg(test)]
mod tree_privacy_tests {
    use super::{Privacy, TreeDefaultPrivacy};

    #[test]
    fn a_record_that_has_not_chosen_takes_the_trees_answer() {
        assert_eq!(
            TreeDefaultPrivacy::Public.resolve(Privacy::Default),
            TreeDefaultPrivacy::Public
        );
        assert_eq!(
            TreeDefaultPrivacy::Private.resolve(Privacy::Default),
            TreeDefaultPrivacy::Private
        );
    }

    #[test]
    fn a_record_that_has_chosen_overrides_the_tree() {
        // Marking one person public in a private tree is the whole reason the
        // per-record field exists.
        assert_eq!(
            TreeDefaultPrivacy::Private.resolve(Privacy::Public),
            TreeDefaultPrivacy::Public
        );
        assert_eq!(
            TreeDefaultPrivacy::Public.resolve(Privacy::Private),
            TreeDefaultPrivacy::Private
        );
    }

    #[test]
    fn an_unclassified_tree_is_public() {
        // The contemporary rule, not the default privacy, protects the
        // living (docs/privacy.md §3.1).
        assert_eq!(TreeDefaultPrivacy::default(), TreeDefaultPrivacy::Public);
    }

    #[test]
    fn the_stored_spellings_round_trip() {
        for value in [TreeDefaultPrivacy::Public, TreeDefaultPrivacy::Private] {
            assert_eq!(TreeDefaultPrivacy::parse(value.as_str()), Some(value));
        }
        assert_eq!(TreeDefaultPrivacy::parse("default"), None);
    }
}
