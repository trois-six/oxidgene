//! The calls of the saisie API, built and decoded without any I/O
//! (docs/geneanet-sync.md §3).
//!
//! A call is a `POST` of `/setup/api/index.php` on `gw.geneanet.org`, its
//! query naming the base, the plugin's mode and the base's Sosa reference,
//! its form body carrying the request message as percent-encoded protobuf
//! bytes. This module builds the URL and the body; the login window sends
//! them ([`crate::script::ipc_saisie`]) and hands the answer's bytes back,
//! which [`decode`] reads as the mode's answer message.

use anyhow::{Context, Result};
use prost::Message;

use super::proto::{read, write};
use crate::key::RemoteKey;

/// The path every saisie call is posted to, on `gw.geneanet.org`.
pub const SAISIE_PATH: &str = "/setup/api/index.php";

/// The plugin modes the synchronisation's reads use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// `API_EDIT_PERSON`: [`write::IndexPerson`] → [`write::Person`].
    EditPerson,
    /// `API_EDIT_FAMILY`: [`write::IndexPersonAndFamily`] →
    /// [`write::EditFamily`].
    EditFamily,
    /// `API_EDIT_FAMILY_REQUEST`: [`write::AddChildRequest`] →
    /// [`write::EditFamilyRequest`], every family of a person.
    EditFamilyRequest,
    /// `API_GRAPH_TREE_V2`: [`read::GraphTreeParams`] → [`read::GraphTree`].
    GraphTreeV2,
    /// `API_GET_CONFIG`: nothing → [`write::Config`].
    GetConfig,
}

impl Mode {
    /// The `arbre` value: the mode in lower case without its `API_` prefix,
    /// but for `API_GRAPH_TREE_V2`, which the website calls `graph_v2`.
    pub fn arbre(self) -> &'static str {
        match self {
            Self::EditPerson => "edit_person",
            Self::EditFamily => "edit_family",
            Self::EditFamilyRequest => "edit_family_request",
            // Observed on the website (2026-12-07): the proxy's name for
            // the mode, not the rule's `graph_tree_v2`.
            Self::GraphTreeV2 => "graph_v2",
            Self::GetConfig => "get_config",
        }
    }
}

/// What every call of a linked tree's sync shares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Base {
    /// The GeneWeb base name (`sourcename`).
    pub name: String,
    /// The language of the answers' labels (`lang`), the user's.
    pub lang: String,
    /// The base's Sosa reference (`iz`), which the plugin uses only to
    /// number Sosas; left out when unknown.
    pub sosa_reference: Option<i32>,
}

/// One call, ready for the window: the path with its query, and the form
/// body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    /// The mode, which says how to decode the answer.
    pub mode: Mode,
    /// `/setup/api/index.php?…`, relative to `https://gw.geneanet.org`.
    pub url: String,
    /// `data=<percent-encoded protobuf>`, of content type
    /// `application/x-www-form-urlencoded`.
    pub body: String,
}

impl Base {
    /// The call of `mode` with `message` as its request.
    pub fn call(&self, mode: Mode, message: &impl Message) -> Call {
        let mut url = format!(
            "{SAISIE_PATH}?sourcename={}&type=w&lang={}",
            percent_encode(self.name.as_bytes()),
            percent_encode(self.lang.as_bytes())
        );
        if let Some(iz) = self.sosa_reference {
            url.push_str(&format!("&iz={iz}"));
        }
        url.push_str("&arbre=");
        url.push_str(mode.arbre());
        Call {
            mode,
            url,
            body: format!("data={}", percent_encode(&message.encode_to_vec())),
        }
    }

    /// Reads a person and their `digest` by index.
    pub fn read_person(&self, index: i32) -> Call {
        self.call(Mode::EditPerson, &write::IndexPerson { index })
    }

    /// Reads one family whole, through one of its spouses.
    pub fn read_family(&self, person_index: i32, family_index: i32) -> Call {
        let request = write::IndexPersonAndFamily {
            index_person: person_index,
            index_family: family_index,
        };
        self.call(Mode::EditFamily, &request)
    }

    /// Lists a person's families, the first of them whole.
    pub fn list_families(&self, person_index: i32) -> Call {
        let request = write::AddChildRequest {
            index: person_index,
            index_family: None,
            sex: None,
        };
        self.call(Mode::EditFamilyRequest, &request)
    }

    /// Finds a person by key: the graph of their parents, spouses and
    /// children, one generation each way, with every index
    /// ([`indexes`] reads them).
    pub fn resolve_key(&self, key: &RemoteKey) -> Call {
        let request = read::GraphTreeParams {
            identifier_person: read::IdentifierPerson {
                index: None,
                n: Some(key.n.clone()),
                p: Some(key.p.clone()),
                oc: Some(i32::try_from(key.oc).unwrap_or(i32::MAX)),
                track_visit: None,
            },
            nb_asc: Some(2),
            nb_desc: Some(2),
            indexz: None,
        };
        self.call(Mode::GraphTreeV2, &request)
    }

    /// Reads the tree's editing configuration, for its place format.
    pub fn read_config(&self) -> Call {
        self.call(Mode::GetConfig, &())
    }
}

/// Decodes an answer's bytes as the mode's answer message.
///
/// # Errors
///
/// When the bytes are not that message: an HTML error page, or a mode
/// answered with something else.
pub fn decode<M: Message + Default>(bytes: &[u8]) -> Result<M> {
    M::decode(bytes).context("the saisie answer is not the expected protobuf message")
}

/// A message's bytes, as a call's body carries them and as Geneanet
/// answers: what a fake remote of the tests answers with.
pub fn encode(message: &impl Message) -> Vec<u8> {
    message.encode_to_vec()
}

/// The protobuf bytes of a call's form body (`data=<percent-encoded>`), or
/// `None` when it is not one.
pub fn body_bytes(body: &str) -> Option<Vec<u8>> {
    let encoded = body.strip_prefix("data=")?;
    let bytes = encoded.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = std::str::from_utf8(bytes.get(at + 1..at + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    Some(out)
}

/// A node's person found by [`Base::resolve_key`], with the family it
/// belongs to for a spouse or a child.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Located {
    /// The person's key; `None` for one GeneWeb does not name, or whose
    /// name the base hides.
    pub key: Option<RemoteKey>,
    /// Their index in the base.
    pub index: i32,
    /// The family through which the node was reached (a spouse's or a
    /// child's), when there is one.
    pub family_index: Option<i64>,
}

/// Every person of a graph with their index, the person asked for first.
pub fn indexes(graph: &read::GraphTree) -> Vec<Located> {
    let nodes = graph
        .nodes_asc
        .iter()
        .chain(&graph.nodes_desc)
        .chain(&graph.nodes_siblings)
        .chain(&graph.nodes_siblings_before)
        .chain(&graph.nodes_siblings_after);
    let mut out: Vec<Located> = Vec::new();
    for node in nodes {
        let person = &node.person;
        let located = Located {
            key: (!person.n.is_empty() && !person.p.is_empty())
                .then(|| RemoteKey::folded(&person.n, &person.p, oc(person.occ))),
            index: person.index,
            family_index: node.ifam,
        };
        if !out.contains(&located) {
            out.push(located);
        }
    }
    out
}

/// An occurrence number as the plugin sends it, never negative.
pub(crate) fn oc(occ: i32) -> u32 {
    u32::try_from(occ).unwrap_or(0)
}

/// Percent-encodes bytes for a query or a form body: unreserved characters
/// as they are, every other byte as `%XX`.
pub fn percent_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 3);
    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The shape of protobuf bytes that did not decode, for a log: each field
/// as its number and wire type, a varint without its value, a
/// length-delimited field by its length, read as nested fields when its
/// bytes are a sequence of fields (`2{…}`) and otherwise as bytes, `u` when
/// they are UTF-8 (`3:12u`); a length past the end of its message is
/// marked `!` with what remained (`2:300!120`), where the walk stops. No
/// value of the message is in it. At most `limit` characters.
pub fn wire_outline(bytes: &[u8], limit: usize) -> String {
    let mut out = String::new();
    outline_into(bytes, 3, &mut out, limit);
    out
}

/// A varint at the start of `bytes`: its value and its length.
fn varint(bytes: &[u8]) -> Option<(u64, usize)> {
    let mut value = 0u64;
    for (at, byte) in bytes.iter().enumerate().take(10) {
        value |= u64::from(byte & 0x7f) << (7 * at);
        if byte & 0x80 == 0 {
            return Some((value, at + 1));
        }
    }
    None
}

/// Whether `bytes` read whole as a sequence of fields.
fn is_fields(bytes: &[u8]) -> bool {
    let mut at = 0;
    while at < bytes.len() {
        let Some((key, used)) = varint(&bytes[at..]) else {
            return false;
        };
        at += used;
        let skip = match key & 7 {
            0 => varint(&bytes[at..]).map(|(_, n)| n),
            1 => Some(8),
            5 => Some(4),
            2 => varint(&bytes[at..]).and_then(|(len, n)| usize::try_from(len).ok().map(|l| n + l)),
            _ => None,
        };
        match skip {
            Some(n) if key >> 3 != 0 && at + n <= bytes.len() => at += n,
            _ => return false,
        }
    }
    true
}

fn outline_into(bytes: &[u8], depth: usize, out: &mut String, limit: usize) {
    use std::fmt::Write as _;
    let mut at = 0;
    while at < bytes.len() && out.len() < limit {
        let Some((key, used)) = varint(&bytes[at..]) else {
            out.push_str("?key");
            return;
        };
        at += used;
        let (field, wire) = (key >> 3, key & 7);
        let _ = write!(out, "{field}:");
        match wire {
            0 => {
                let Some((_, n)) = varint(&bytes[at..]) else {
                    out.push_str("v?");
                    return;
                };
                at += n;
                out.push('v');
            }
            1 | 5 => {
                at += if wire == 1 { 8 } else { 4 };
                out.push(if wire == 1 { 'q' } else { 'd' });
            }
            2 => {
                let Some((len, n)) = varint(&bytes[at..]) else {
                    out.push_str("L?");
                    return;
                };
                at += n;
                let remaining = bytes.len().saturating_sub(at);
                let len = usize::try_from(len).unwrap_or(usize::MAX);
                if len > remaining {
                    let _ = write!(out, "{len}!{remaining}");
                    return;
                }
                let inner = &bytes[at..at + len];
                at += len;
                // Text has no control byte; a message almost always has
                // one, in its keys and small lengths.
                let text = std::str::from_utf8(inner)
                    .is_ok_and(|t| t.chars().all(|c| !c.is_control() || c.is_whitespace()));
                if depth > 0 && !inner.is_empty() && !text && is_fields(inner) {
                    out.push('{');
                    outline_into(inner, depth - 1, out, limit);
                    out.push('}');
                } else {
                    let utf8 = if std::str::from_utf8(inner).is_ok() {
                        "u"
                    } else {
                        ""
                    };
                    let _ = write!(out, "{len}{utf8}");
                }
            }
            other => {
                let _ = write!(out, "w{other}");
                return;
            }
        }
        out.push(' ');
    }
}
