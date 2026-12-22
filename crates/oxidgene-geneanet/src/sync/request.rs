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

/// The plugin modes the synchronisation uses: its reads, and the writes of
/// phase 3, each answered by a [`write::ModificationStatus`].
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
    /// `API_EDIT_PERSON_OK`: [`write::Person`], a person written.
    EditPersonOk,
    /// `API_EDIT_FAMILY_OK`: [`write::EditFamilyOk`], a family written.
    EditFamilyOk,
    /// `API_ADD_FAMILY_OK`: [`write::AddFamilyOk`], a family created.
    AddFamilyOk,
    /// `API_ADD_CHILD_OK`: [`write::AddChildOk`], a child created.
    AddChildOk,
    /// `API_ADD_PARENTS_OK`: [`write::AddParentsOk`], a person's parents
    /// created.
    AddParentsOk,
    /// `API_DEL_PERSON_OK`: [`write::IndexPerson`], a person deleted.
    DelPersonOk,
    /// `API_DEL_FAMILY_OK`: [`write::IndexPersonAndFamily`], a family
    /// deleted.
    DelFamilyOk,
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
            // Observed on the website (2026-12-21, docs/geneanet-sync.md §3).
            Self::EditPersonOk => "edit_person_ok",
            Self::EditFamilyOk => "edit_family_ok",
            Self::AddFamilyOk => "add_family_ok",
            Self::AddChildOk => "add_child_ok",
            Self::AddParentsOk => "add_parents_ok",
            Self::DelPersonOk => "del_person_ok",
            Self::DelFamilyOk => "del_family_ok",
        }
    }

    /// Whether the mode changes the base, and is answered by a
    /// [`write::ModificationStatus`].
    pub fn writes(self) -> bool {
        !matches!(
            self,
            Self::EditPerson
                | Self::EditFamily
                | Self::EditFamilyRequest
                | Self::GraphTreeV2
                | Self::GetConfig
        )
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
    /// `data=<protobuf, percent-encoded twice>`, of content type
    /// `application/x-www-form-urlencoded` ([`form_data`]).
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
            body: format!("data={}", form_data(&message.encode_to_vec())),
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

    /// Writes a person: the one read, with the agreed fields
    /// ([`super::outbound::person`]) and the `digest` it was read with.
    pub fn write_person(&self, person: &write::Person) -> Call {
        self.call(Mode::EditPersonOk, person)
    }

    /// Writes a family through its spouse `person_index`
    /// ([`super::outbound::family`]).
    pub fn write_family(&self, person_index: i32, family: write::Family) -> Call {
        let request = write::EditFamilyOk {
            index_person: person_index,
            family,
        };
        self.call(Mode::EditFamilyOk, &request)
    }

    /// Creates a family for the spouse `person_index`, `-1` when both its
    /// spouses are created with it.
    pub fn add_family(&self, person_index: i32, family: write::Family) -> Call {
        let request = write::AddFamilyOk {
            index_person: person_index,
            family,
        };
        self.call(Mode::AddFamilyOk, &request)
    }

    /// Creates the family of the parents of the person `person_index`,
    /// whom it names among its children.
    pub fn add_parents(&self, person_index: i32, family: write::Family) -> Call {
        let request = write::AddParentsOk {
            index_person: person_index,
            family,
        };
        self.call(Mode::AddParentsOk, &request)
    }

    /// Creates `child` in the family `family_index` of the person
    /// `person_index`.
    pub fn add_child(&self, person_index: i32, family_index: i32, child: write::Person) -> Call {
        let request = write::AddChildOk {
            index_person: person_index,
            index_family: family_index,
            new_family: false,
            child,
        };
        self.call(Mode::AddChildOk, &request)
    }

    /// Deletes a family, through one of its spouses.
    pub fn delete_family(&self, person_index: i32, family_index: i32) -> Call {
        let request = write::IndexPersonAndFamily {
            index_person: person_index,
            index_family: family_index,
        };
        self.call(Mode::DelFamilyOk, &request)
    }

    /// Deletes a person, whose families are deleted first.
    pub fn delete_person(&self, index: i32) -> Call {
        self.call(Mode::DelPersonOk, &write::IndexPerson { index })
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

/// A message's bytes as the `data` field of a form body: percent-encoded
/// twice, as the website encodes them (docs/geneanet-sync.md §3). The
/// server decodes the form, then the data; encoded once, a `%` byte before
/// two hexadecimal digits would be decoded a second time.
pub fn form_data(bytes: &[u8]) -> String {
    percent_encode(percent_encode(bytes).as_bytes())
}

/// The protobuf bytes of a call's form body (`data=<percent-encoded
/// twice>`), or `None` when it is not one.
pub fn body_bytes(body: &str) -> Option<Vec<u8>> {
    let once = percent_decode(body.strip_prefix("data=")?.as_bytes())?;
    percent_decode(&once)
}

/// Decodes every `%XX` of `bytes`; `None` when one is not hexadecimal.
fn percent_decode(bytes: &[u8]) -> Option<Vec<u8>> {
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

/// The bytes an answer was before a text conversion read them as
/// Latin-1, or Windows-1252, and wrote them as UTF-8: each character back
/// to its byte. `None` when `bytes` are not UTF-8, hold no character past
/// ASCII, or hold one neither encoding has a byte for — a conversion that
/// lost bytes, which nothing can undo.
///
/// Observed on `graph_v2` answers (2026-12-15): whole UTF-8, every byte
/// over 127 doubled, so that no length of the message held.
pub fn undo_text_conversion(bytes: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(bytes).ok()?;
    if text.is_ascii() {
        return None;
    }
    text.chars().map(byte_of).collect()
}

/// The Latin-1 or Windows-1252 byte a character stands for.
fn byte_of(c: char) -> Option<u8> {
    if let Ok(byte) = u8::try_from(u32::from(c)) {
        return Some(byte);
    }
    // Windows-1252's characters for 0x80-0x9F; its five unassigned bytes
    // are read as the C1 controls of the same value, above.
    const CP1252: [(char, u8); 27] = [
        ('\u{20ac}', 0x80),
        ('\u{201a}', 0x82),
        ('\u{0192}', 0x83),
        ('\u{201e}', 0x84),
        ('\u{2026}', 0x85),
        ('\u{2020}', 0x86),
        ('\u{2021}', 0x87),
        ('\u{02c6}', 0x88),
        ('\u{2030}', 0x89),
        ('\u{0160}', 0x8a),
        ('\u{2039}', 0x8b),
        ('\u{0152}', 0x8c),
        ('\u{017d}', 0x8e),
        ('\u{2018}', 0x91),
        ('\u{2019}', 0x92),
        ('\u{201c}', 0x93),
        ('\u{201d}', 0x94),
        ('\u{2022}', 0x95),
        ('\u{2013}', 0x96),
        ('\u{2014}', 0x97),
        ('\u{02dc}', 0x98),
        ('\u{2122}', 0x99),
        ('\u{0161}', 0x9a),
        ('\u{203a}', 0x9b),
        ('\u{0153}', 0x9c),
        ('\u{017e}', 0x9e),
        ('\u{0178}', 0x9f),
    ];
    CP1252
        .iter()
        .find_map(|(character, byte)| (*character == c).then_some(*byte))
}
