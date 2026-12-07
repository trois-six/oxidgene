//! The subset of `api_saisie_read.proto` the synchronisation reads: the
//! graph of `API_GRAPH_TREE_V2`, which resolves a GeneWeb key to the
//! person's index and gives the indexes of their parents, spouses, children
//! and families with it (docs/geneanet-sync.md §6.2).
//!
//! Package `Geneanet.Geneweb.Api.Proto.SaisieRead.Model`; the same rules as
//! [`super::write`].

/// Whether a person is the Sosa reference, a Sosa or neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, prost::Enumeration)]
#[repr(i32)]
pub enum Sosa {
    NoSosa = 2,
    SosaRef = 0,
    Sosa = 1,
}

/// A person's sex.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, prost::Enumeration)]
#[repr(i32)]
pub enum Sex {
    Male = 0,
    Female = 1,
    Unknown = 2,
}

/// A person of the graph, with their index and their key.
#[derive(Clone, PartialEq, prost::Message)]
pub struct PersonTree {
    #[prost(int32, required, tag = "1")]
    pub index: i32,
    #[prost(enumeration = "Sex", required, tag = "2")]
    pub sex: i32,
    #[prost(string, required, tag = "3")]
    pub lastname: String,
    #[prost(string, required, tag = "4")]
    pub firstname: String,
    #[prost(string, required, tag = "5")]
    pub n: String,
    #[prost(string, required, tag = "6")]
    pub p: String,
    #[prost(int32, required, tag = "7")]
    pub occ: i32,
    #[prost(string, optional, tag = "8")]
    pub dates: Option<String>,
    #[prost(string, optional, tag = "9")]
    pub image: Option<String>,
    #[prost(enumeration = "Sosa", required, tag = "10")]
    pub sosa: i32,
    #[prost(bool, required, tag = "11")]
    pub has_more_infos: bool,
    #[prost(string, required, tag = "12")]
    pub baseprefix: String,
    #[prost(bool, required, tag = "13")]
    pub name_is_hidden: bool,
    #[prost(bool, required, tag = "14")]
    pub name_is_restricted: bool,
}

/// A node of the graph: a person, and for a spouse or a child the family
/// it belongs to.
#[derive(Clone, PartialEq, prost::Message)]
pub struct Node {
    #[prost(int64, required, tag = "1")]
    pub id: i64,
    #[prost(message, required, tag = "2")]
    pub person: PersonTree,
    #[prost(int64, optional, tag = "3")]
    pub ifam: Option<i64>,
}

/// An edge of the graph, between two nodes' ids.
#[derive(Clone, PartialEq, prost::Message)]
pub struct Edge {
    #[prost(int64, required, tag = "1")]
    pub from_node: i64,
    #[prost(int64, required, tag = "2")]
    pub to_node: i64,
}

/// The answer of `API_GRAPH_TREE_V2`. `nodes_asc` starts with the person
/// asked for; `nodes_desc` holds their spouses and children with the family
/// of each.
#[derive(Clone, PartialEq, prost::Message)]
pub struct GraphTree {
    #[prost(message, repeated, tag = "1")]
    pub nodes_asc: Vec<Node>,
    #[prost(message, repeated, tag = "2")]
    pub edges_asc: Vec<Edge>,
    #[prost(message, repeated, tag = "3")]
    pub nodes_desc: Vec<Node>,
    #[prost(message, repeated, tag = "4")]
    pub edges_desc: Vec<Edge>,
    #[prost(message, repeated, tag = "5")]
    pub nodes_siblings: Vec<Node>,
    #[prost(message, repeated, tag = "6")]
    pub nodes_siblings_before: Vec<Node>,
    #[prost(message, repeated, tag = "7")]
    pub nodes_siblings_after: Vec<Node>,
}

/// The request of `API_GRAPH_TREE_V2`.
#[derive(Clone, PartialEq, prost::Message)]
pub struct GraphTreeParams {
    #[prost(message, required, tag = "1")]
    pub identifier_person: IdentifierPerson,
    #[prost(int32, optional, tag = "2")]
    pub nb_asc: Option<i32>,
    #[prost(int32, optional, tag = "3")]
    pub nb_desc: Option<i32>,
    #[prost(int32, optional, tag = "4")]
    pub indexz: Option<i32>,
}

/// A person named by their index, or by their key `n`, `p`, `oc` (all three
/// given: the plugin then looks the key up exactly).
#[derive(Clone, PartialEq, prost::Message)]
pub struct IdentifierPerson {
    #[prost(int32, optional, tag = "1")]
    pub index: Option<i32>,
    #[prost(string, optional, tag = "2")]
    pub n: Option<String>,
    #[prost(string, optional, tag = "3")]
    pub p: Option<String>,
    #[prost(int32, optional, tag = "4")]
    pub oc: Option<i32>,
    #[prost(bool, optional, tag = "5")]
    pub track_visit: Option<bool>,
}
