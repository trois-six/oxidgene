//! The subset of `api_saisie_write.proto` the synchronisation reads and
//! writes.
//!
//! Package `Geneanet.Geneweb.Api.Proto.SaisieWrite.Model`. Every field keeps
//! the number, the type and the label of the `.proto` (see [`super`]). An
//! enum's variants are the `.proto`'s names in camel case, without the
//! prefix stripping `prost-build` would do, so that the pin can compare them
//! name for name; the enums the
//! canonical form stores serialise under the `.proto`'s own names.
//!
//! Fields of a message that are not declared are skipped when decoding, as
//! protobuf skips any unknown field: `Config` declares only the place format.

use serde::{Deserialize, Serialize};

/// Whether a person is the Sosa reference, a Sosa or neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, prost::Enumeration)]
#[repr(i32)]
pub enum Sosa {
    SosaRef = 0,
    Sosa = 1,
    NoSosa = 2,
}

/// A date's calendar.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    prost::Enumeration,
    Serialize,
    Deserialize,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[repr(i32)]
pub enum Calendar {
    Gregorian = 0,
    Julian = 1,
    French = 2,
    Hebrew = 3,
    Islamic = 4,
}

/// The part a witness played at an event.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    prost::Enumeration,
    Serialize,
    Deserialize,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[repr(i32)]
pub enum WitnessType {
    Witness = 0,
    WitnessGodparent = 1,
    WitnessCivilofficer = 2,
    WitnessReligiousofficer = 3,
    WitnessInformant = 4,
    WitnessAttending = 5,
    WitnessMentioned = 6,
    WitnessOther = 7,
}

/// A date's precision.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    prost::Enumeration,
    Serialize,
    Deserialize,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[repr(i32)]
pub enum Precision {
    Sure = 0,
    About = 1,
    Maybe = 2,
    Before = 3,
    After = 4,
    Oryear = 5,
    Yearint = 6,
}

/// Day, month and year, each 0 when unknown; `delta` is GeneWeb's own.
#[derive(Clone, PartialEq, prost::Message)]
pub struct Dmy {
    #[prost(int32, optional, tag = "1")]
    pub day: Option<i32>,
    #[prost(int32, optional, tag = "2")]
    pub month: Option<i32>,
    #[prost(sint32, optional, tag = "3")]
    pub year: Option<i32>,
    #[prost(int32, optional, tag = "4")]
    pub delta: Option<i32>,
}

/// A date: a day, month and year with a precision and calendar, a second
/// one for `ORYEAR` and `YEARINT`, or a date in words (`text`).
#[derive(Clone, PartialEq, prost::Message)]
pub struct Date {
    #[prost(enumeration = "Calendar", optional, tag = "1")]
    pub cal: Option<i32>,
    #[prost(enumeration = "Precision", optional, tag = "2")]
    pub prec: Option<i32>,
    #[prost(message, optional, tag = "3")]
    pub dmy: Option<Dmy>,
    #[prost(message, optional, tag = "4")]
    pub dmy2: Option<Dmy>,
    #[prost(string, optional, tag = "5")]
    pub text: Option<String>,
}

/// A person's sex.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    prost::Enumeration,
    Serialize,
    Deserialize,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[repr(i32)]
pub enum Sex {
    Male = 0,
    Female = 1,
    Unknown = 2,
}

/// Whether, and how surely, a person is dead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, prost::Enumeration)]
#[repr(i32)]
pub enum DeathType {
    NotDead = 0,
    Dead = 1,
    DeadYoung = 2,
    DeadDontKnowWhen = 3,
    DontKnowIfDead = 4,
    OfCourseDead = 5,
}

/// Whether a person shows to the tree's visitors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, prost::Enumeration)]
#[repr(i32)]
pub enum Visibility {
    VisibilityPublic = 0,
    VisibilitySemiPublic = 1,
    VisibilityPrivate = 2,
}

/// Another person, as a link of the record read: a parent, a spouse.
#[derive(Clone, PartialEq, prost::Message)]
pub struct SimplePerson {
    #[prost(int32, required, tag = "1")]
    pub index: i32,
    #[prost(enumeration = "Sex", required, tag = "2")]
    pub sex: i32,
    #[prost(string, required, tag = "3")]
    pub lastname: String,
    #[prost(string, required, tag = "4")]
    pub firstname: String,
    #[prost(string, optional, tag = "5")]
    pub birth_short_date: Option<String>,
    #[prost(string, optional, tag = "6")]
    pub birth_place: Option<String>,
    #[prost(string, optional, tag = "7")]
    pub death_short_date: Option<String>,
    #[prost(string, optional, tag = "8")]
    pub death_place: Option<String>,
    #[prost(string, optional, tag = "9")]
    pub image: Option<String>,
    #[prost(enumeration = "Sosa", required, tag = "10")]
    pub sosa: i32,
    #[prost(message, required, tag = "11")]
    pub reference: PersonReference,
    #[prost(enumeration = "Access", required, tag = "12")]
    pub access: i32,
    #[prost(enumeration = "Visibility", required, tag = "13")]
    pub visible_for_visitors: i32,
}

/// Whether a person of a message is created or linked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, prost::Enumeration)]
#[repr(i32)]
pub enum CreateOrLink {
    Create = 0,
    Link = 1,
    CreateDefaultOcc = 2,
}

/// Another person, as the saisie messages name one: a witness, a child, a
/// related parent.
#[derive(Clone, PartialEq, prost::Message)]
pub struct PersonLink {
    #[prost(enumeration = "CreateOrLink", required, tag = "1")]
    pub create_link: i32,
    #[prost(int32, required, tag = "2")]
    pub index: i32,
    #[prost(enumeration = "Sex", required, tag = "3")]
    pub sex: i32,
    #[prost(string, required, tag = "4")]
    pub lastname: String,
    #[prost(string, required, tag = "5")]
    pub firstname: String,
    #[prost(int32, optional, tag = "6")]
    pub occ: Option<i32>,
    #[prost(string, optional, tag = "7")]
    pub dates: Option<String>,
}

/// A witness of an event.
#[derive(Clone, PartialEq, prost::Message)]
pub struct Witness {
    #[prost(enumeration = "WitnessType", required, tag = "1")]
    pub witness_type: i32,
    #[prost(message, optional, tag = "2")]
    pub person: Option<PersonLink>,
    #[prost(string, optional, tag = "3")]
    pub witness_note: Option<String>,
}

/// A family event's type; a custom one has none and a name in
/// `event_perso`.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    prost::Enumeration,
    Serialize,
    Deserialize,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[repr(i32)]
pub enum FeventName {
    EfamMarriage = 0,
    EfamNoMarriage = 1,
    EfamNoMention = 2,
    EfamEngage = 3,
    EfamDivorce = 4,
    EfamSeparated = 5,
    EfamAnnulation = 6,
    EfamMarriageBann = 7,
    EfamMarriageContract = 8,
    EfamMarriageLicense = 9,
    EfamPacs = 10,
    EfamResidence = 11,
}

/// A family event.
#[derive(Clone, PartialEq, prost::Message)]
pub struct Fevent {
    #[prost(enumeration = "FeventName", optional, tag = "1")]
    pub fevent_type: Option<i32>,
    #[prost(message, optional, tag = "2")]
    pub date: Option<Date>,
    #[prost(string, optional, tag = "3")]
    pub place: Option<String>,
    #[prost(string, optional, tag = "4")]
    pub reason: Option<String>,
    #[prost(string, optional, tag = "5")]
    pub note: Option<String>,
    #[prost(string, optional, tag = "6")]
    pub src: Option<String>,
    #[prost(message, repeated, tag = "7")]
    pub witnesses: Vec<Witness>,
    #[prost(string, optional, tag = "8")]
    pub event_perso: Option<String>,
}

/// The kind of a related parent, and whether they are the father or the
/// mother of the relation.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    prost::Enumeration,
    Serialize,
    Deserialize,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[repr(i32)]
pub enum RelationParentType {
    RptAdoptionFather = 0,
    RptAdoptionMother = 1,
    RptRecognitionFather = 2,
    RptRecognitionMother = 3,
    RptCandidateParentFather = 4,
    RptCandidateParentMother = 5,
    RptGodParentFather = 6,
    RptGodParentMother = 7,
    RptFosterParentFather = 8,
    RptFosterParentMother = 9,
}

/// A related parent: adoptive, recognising, candidate, god- or foster
/// parent.
#[derive(Clone, PartialEq, prost::Message)]
pub struct RelationParent {
    #[prost(enumeration = "RelationParentType", required, tag = "1")]
    pub rpt_type: i32,
    #[prost(message, optional, tag = "2")]
    pub person: Option<PersonLink>,
    #[prost(string, optional, tag = "3")]
    pub source: Option<String>,
}

/// A title of nobility or of office.
#[derive(Clone, PartialEq, prost::Message)]
pub struct Title {
    #[prost(string, optional, tag = "1")]
    pub name: Option<String>,
    #[prost(string, optional, tag = "2")]
    pub title: Option<String>,
    #[prost(string, optional, tag = "3")]
    pub fief: Option<String>,
    #[prost(message, optional, tag = "4")]
    pub date_begin: Option<Date>,
    #[prost(message, optional, tag = "5")]
    pub date_end: Option<Date>,
    #[prost(int32, optional, tag = "6")]
    pub nth: Option<i32>,
}

/// An individual event's type; a custom one has none and a name in
/// `event_perso`. There is no 50.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    prost::Enumeration,
    Serialize,
    Deserialize,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[repr(i32)]
pub enum PeventName {
    EpersBirth = 0,
    EpersBaptism = 1,
    EpersDeath = 2,
    EpersBurial = 3,
    EpersCremation = 4,
    EpersAccomplishment = 5,
    EpersAcquisition = 6,
    EpersAdhesion = 7,
    EpersBaptismlds = 8,
    EpersBarmitzvah = 9,
    EpersBatmitzvah = 10,
    EpersBenediction = 11,
    EpersChangename = 12,
    EpersCircumcision = 13,
    EpersConfirmation = 14,
    EpersConfirmationlds = 15,
    EpersDecoration = 16,
    EpersDemobilisationmilitaire = 17,
    EpersDiploma = 18,
    EpersDistinction = 19,
    EpersDotation = 20,
    EpersDotationlds = 21,
    EpersEducation = 22,
    EpersElection = 23,
    EpersEmigration = 24,
    EpersExcommunication = 25,
    EpersFamilylinklds = 26,
    EpersFirstcommunion = 27,
    EpersFuneral = 28,
    EpersGraduate = 29,
    EpersHospitalisation = 30,
    EpersIllness = 31,
    EpersImmigration = 32,
    EpersListepassenger = 33,
    EpersMilitarydistinction = 34,
    EpersMilitarypromotion = 35,
    EpersMilitaryservice = 36,
    EpersMobilisationmilitaire = 37,
    EpersNaturalisation = 38,
    EpersOccupation = 39,
    EpersOrdination = 40,
    EpersProperty = 41,
    EpersRecensement = 42,
    EpersResidence = 43,
    EpersRetired = 44,
    EpersScellentchildlds = 45,
    EpersScellentparentlds = 46,
    EpersScellentspouselds = 47,
    EpersVentebien = 48,
    EpersWill = 49,
    EpersAdoption = 51,
}

/// An individual event.
#[derive(Clone, PartialEq, prost::Message)]
pub struct Pevent {
    #[prost(enumeration = "PeventName", optional, tag = "1")]
    pub pevent_type: Option<i32>,
    #[prost(message, optional, tag = "2")]
    pub date: Option<Date>,
    #[prost(string, optional, tag = "3")]
    pub place: Option<String>,
    #[prost(string, optional, tag = "4")]
    pub reason: Option<String>,
    #[prost(string, optional, tag = "5")]
    pub note: Option<String>,
    #[prost(string, optional, tag = "6")]
    pub src: Option<String>,
    #[prost(message, repeated, tag = "7")]
    pub witnesses: Vec<Witness>,
    #[prost(string, optional, tag = "8")]
    pub event_perso: Option<String>,
}

/// A person's access right.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, prost::Enumeration)]
#[repr(i32)]
pub enum Access {
    AccessIftitles = 0,
    AccessPublic = 1,
    AccessPrivate = 2,
}

/// A person as `API_EDIT_PERSON` answers it, with its `digest`.
///
/// The plugin adds an empty birth when the person has none, and an empty
/// death when they are not known alive and have none: the canonical form
/// leaves both out.
#[derive(Clone, PartialEq, prost::Message)]
pub struct Person {
    #[prost(string, required, tag = "1")]
    pub digest: String,
    #[prost(enumeration = "CreateOrLink", required, tag = "2")]
    pub create_link: i32,
    #[prost(int32, required, tag = "3")]
    pub index: i32,
    #[prost(enumeration = "Sex", required, tag = "4")]
    pub sex: i32,
    #[prost(string, required, tag = "5")]
    pub lastname: String,
    #[prost(string, required, tag = "6")]
    pub firstname: String,
    #[prost(int32, optional, tag = "7")]
    pub occ: Option<i32>,
    #[prost(string, optional, tag = "8")]
    pub public_name: Option<String>,
    #[prost(string, repeated, tag = "9")]
    pub aliases: Vec<String>,
    #[prost(string, repeated, tag = "10")]
    pub qualifiers: Vec<String>,
    #[prost(string, repeated, tag = "11")]
    pub firstname_aliases: Vec<String>,
    #[prost(string, repeated, tag = "12")]
    pub surname_aliases: Vec<String>,
    #[prost(string, optional, tag = "13")]
    pub image: Option<String>,
    #[prost(enumeration = "DeathType", required, tag = "14")]
    pub death_type: i32,
    #[prost(string, optional, tag = "15")]
    pub occupation: Option<String>,
    #[prost(string, optional, tag = "16")]
    pub psources: Option<String>,
    #[prost(string, optional, tag = "17")]
    pub notes: Option<String>,
    #[prost(message, repeated, tag = "18")]
    pub titles: Vec<Title>,
    #[prost(message, repeated, tag = "19")]
    pub pevents: Vec<Pevent>,
    #[prost(int32, repeated, packed = "false", tag = "20")]
    pub related: Vec<i32>,
    #[prost(message, repeated, tag = "21")]
    pub rparents: Vec<RelationParent>,
    #[prost(
        enumeration = "Access",
        optional,
        tag = "22",
        default = "AccessIftitles"
    )]
    pub access: Option<i32>,
    #[prost(int32, optional, tag = "23")]
    pub parents: Option<i32>,
    #[prost(int32, repeated, packed = "false", tag = "24")]
    pub families: Vec<i32>,
    #[prost(bool, required, tag = "25")]
    pub is_contemporary: bool,
    #[prost(bool, required, tag = "26")]
    pub name_is_hidden: bool,
    #[prost(bool, required, tag = "27")]
    pub name_is_restricted: bool,
    #[prost(message, optional, tag = "28")]
    pub father: Option<SimplePerson>,
    #[prost(message, optional, tag = "29")]
    pub mother: Option<SimplePerson>,
}

/// A family as `API_EDIT_FAMILY` answers it, inside [`EditFamily`]: its
/// spouses whole, each with their own `digest`. The family's own `digest`
/// is always empty: the plugin computes none.
#[derive(Clone, PartialEq, prost::Message)]
pub struct Family {
    #[prost(string, required, tag = "1")]
    pub digest: String,
    #[prost(int32, required, tag = "2")]
    pub index: i32,
    #[prost(message, repeated, tag = "3")]
    pub fevents: Vec<Fevent>,
    #[prost(string, optional, tag = "4")]
    pub fsources: Option<String>,
    #[prost(string, optional, tag = "5")]
    pub origin_file: Option<String>,
    #[prost(string, optional, tag = "6")]
    pub comment: Option<String>,
    #[prost(message, required, tag = "7")]
    pub father: Person,
    #[prost(message, required, tag = "8")]
    pub mother: Person,
    #[prost(message, repeated, tag = "9")]
    pub children: Vec<PersonLink>,
    #[prost(int32, repeated, packed = "false", tag = "10")]
    pub old_witnesses: Vec<i32>,
}

/// A person's GeneWeb key: surname, first name and occurrence, folded by
/// GeneWeb.
#[derive(Clone, PartialEq, prost::Message)]
pub struct PersonReference {
    #[prost(string, required, tag = "1")]
    pub n: String,
    #[prost(string, required, tag = "2")]
    pub p: String,
    #[prost(int32, required, tag = "3")]
    pub oc: i32,
}

/// The request of `API_EDIT_PERSON`: a person's index in the base.
#[derive(Clone, PartialEq, prost::Message)]
pub struct IndexPerson {
    #[prost(int32, required, tag = "1")]
    pub index: i32,
}

/// The request of `API_EDIT_FAMILY`: a family and the spouse it is read
/// from, whose sex says which spouse is the father.
#[derive(Clone, PartialEq, prost::Message)]
pub struct IndexPersonAndFamily {
    #[prost(int32, required, tag = "1")]
    pub index_person: i32,
    #[prost(int32, required, tag = "2")]
    pub index_family: i32,
}

/// One family of a person, as `API_EDIT_FAMILY_REQUEST` lists them: the
/// family's index and the other spouse.
#[derive(Clone, PartialEq, prost::Message)]
pub struct FamilySpouse {
    #[prost(int32, required, tag = "1")]
    pub index_family: i32,
    #[prost(int32, required, tag = "2")]
    pub index_person: i32,
    #[prost(enumeration = "Sex", required, tag = "3")]
    pub sex: i32,
    #[prost(string, required, tag = "4")]
    pub lastname: String,
    #[prost(string, required, tag = "5")]
    pub firstname: String,
    #[prost(string, optional, tag = "6")]
    pub dates: Option<String>,
    #[prost(string, optional, tag = "7")]
    pub image: Option<String>,
    #[prost(enumeration = "Sosa", required, tag = "8")]
    pub sosa: i32,
}

/// The request of `API_EDIT_FAMILY_REQUEST`: the person whose families are
/// listed (the other two fields serve `API_ADD_CHILD`).
#[derive(Clone, PartialEq, prost::Message)]
pub struct AddChildRequest {
    #[prost(int32, required, tag = "1")]
    pub index: i32,
    #[prost(int32, optional, tag = "2")]
    pub index_family: Option<i32>,
    #[prost(enumeration = "Sex", optional, tag = "3")]
    pub sex: Option<i32>,
}

/// The answer of `API_EDIT_FAMILY_REQUEST`: every family of the person, and
/// the first of them whole.
#[derive(Clone, PartialEq, prost::Message)]
pub struct EditFamilyRequest {
    #[prost(message, repeated, tag = "1")]
    pub spouses: Vec<FamilySpouse>,
    #[prost(message, optional, tag = "2")]
    pub first_family: Option<EditFamily>,
}

/// The answer of `API_EDIT_FAMILY`: a family whole, with the names of the
/// spouse it was read from.
#[derive(Clone, PartialEq, prost::Message)]
pub struct EditFamily {
    #[prost(string, required, tag = "1")]
    pub person_lastname: String,
    #[prost(string, required, tag = "2")]
    pub person_firstname: String,
    #[prost(message, required, tag = "3")]
    pub family: Family,
}

/// The answer of `API_GET_CONFIG`, of which the synchronisation reads the
/// place format alone; the translation tables are left undeclared.
#[derive(Clone, PartialEq, prost::Message)]
pub struct Config {
    #[prost(string, required, tag = "13")]
    pub gwf_place_format: String,
    #[prost(string, required, tag = "14")]
    pub gwf_place_format_placeholder: String,
}

/// The answer of every write mode (docs/geneanet-sync.md §3): whether the
/// base took the write, Geneanet's reasons when it did not, and the record
/// written. A write refused on a stale `digest` answers
/// `is_base_updated = false` with the reason in `base_warnings`, in the
/// base's language, and no HTTP error. The summaries of the persons written
/// the website reads past the 2023 `.proto` (fields 14 to 16) are left
/// undeclared: a sync reads the person again after its write.
#[derive(Clone, PartialEq, prost::Message)]
pub struct ModificationStatus {
    #[prost(bool, required, tag = "1")]
    pub is_base_updated: bool,
    #[prost(string, repeated, tag = "2")]
    pub base_warnings: Vec<String>,
    #[prost(int32, optional, tag = "3")]
    pub index_person: Option<i32>,
    #[prost(string, required, tag = "4")]
    pub lastname: String,
    #[prost(string, required, tag = "5")]
    pub firstname: String,
    #[prost(int32, optional, tag = "6")]
    pub occ: Option<i32>,
    #[prost(int32, optional, tag = "7")]
    pub index_family: Option<i32>,
    #[prost(string, optional, tag = "9")]
    pub lastname_str: Option<String>,
    #[prost(string, optional, tag = "10")]
    pub firstname_str: Option<String>,
    #[prost(string, optional, tag = "11")]
    pub n: Option<String>,
    #[prost(string, optional, tag = "12")]
    pub p: Option<String>,
    #[prost(string, repeated, tag = "13")]
    pub base_miscs: Vec<String>,
}

/// The request of `API_EDIT_FAMILY_OK`: a family whole, written through the
/// spouse `index_person`, its spouses with the `digest` they were read with.
#[derive(Clone, PartialEq, prost::Message)]
pub struct EditFamilyOk {
    #[prost(int32, required, tag = "1")]
    pub index_person: i32,
    #[prost(message, required, tag = "2")]
    pub family: Family,
}

/// The request of `API_ADD_FAMILY_OK`: a family created for the spouse
/// `index_person`, `-1` when both spouses are created with it.
#[derive(Clone, PartialEq, prost::Message)]
pub struct AddFamilyOk {
    #[prost(int32, required, tag = "1")]
    pub index_person: i32,
    #[prost(message, required, tag = "2")]
    pub family: Family,
}

/// The request of `API_ADD_CHILD_OK`: a child created in the family
/// `index_family` of the person `index_person`.
#[derive(Clone, PartialEq, prost::Message)]
pub struct AddChildOk {
    #[prost(int32, required, tag = "1")]
    pub index_person: i32,
    #[prost(int32, required, tag = "2")]
    pub index_family: i32,
    #[prost(bool, required, tag = "3")]
    pub new_family: bool,
    #[prost(message, required, tag = "4")]
    pub child: Person,
}

/// The request of `API_ADD_PARENTS_OK`: the family of the parents of the
/// person `index_person`, the parents created or linked with it.
#[derive(Clone, PartialEq, prost::Message)]
pub struct AddParentsOk {
    #[prost(int32, required, tag = "1")]
    pub index_person: i32,
    #[prost(message, required, tag = "2")]
    pub family: Family,
}
