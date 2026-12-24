//! The three-way merge (docs/geneanet-sync.md §8).
//!
//! A record of either kind is compared as its JSON: the base `B` (what both
//! sides agreed on at the end of the last sync), OxidGene's state `L` and
//! Geneanet's `R`, each absent when the record does not exist on that side.
//! Every field and every list element is one row of §8.1:
//!
//! | B → L | B → R | [`ChangeKind`] |
//! |---|---|---|
//! | same | same | nothing |
//! | changed | same | [`ChangeKind::TakeLocal`]: sent to Geneanet |
//! | same | changed | [`ChangeKind::TakeRemote`]: applied to OxidGene |
//! | changed | changed, equal | [`ChangeKind::BothSame`]: the base takes it |
//! | changed | changed differently | [`ChangeKind::Conflict`] |
//!
//! A change is reported where it happened: the deepest field both sides
//! still share. A date, an event's type and a title's dates are compared
//! whole; a list is compared element by element, the elements of `L` and
//! `R` first matched to those of `B` (§7.3: by kind and rank, then by
//! content when elements of a kind were added or removed). A record's own
//! creation and deletion are changes of the whole record, at the empty
//! path, as are an element's.
//!
//! The paths are `field`, `list[id]` and `list[id].field`, an element's id
//! being its kind and rank in the base (`EPERS_BIRTH#0`) or, for one the
//! base does not have, its kind and rank among the new (`EPERS_BIRTH+0`);
//! the order of an ordered list (the children) is `list.order`.

use std::collections::{BTreeMap, HashMap};
use std::marker::PhantomData;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::canonical::Canonical;

/// A side of the synchronisation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// OxidGene.
    Local,
    /// Geneanet.
    Remote,
}

/// What a field or an element does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    /// Changed in OxidGene only: Geneanet takes OxidGene's value.
    TakeLocal,
    /// Changed on Geneanet only: OxidGene takes Geneanet's value.
    TakeRemote,
    /// Changed alike on both sides: only the base moves.
    BothSame,
    /// Changed differently on both sides: the reader settles it.
    Conflict,
}

/// One changed field or element, with its three values (`null` where it is
/// absent).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FieldChange {
    /// Where, as the module documentation writes it; empty for the whole
    /// record.
    pub path: String,
    /// What it does.
    pub kind: ChangeKind,
    /// The base's value.
    pub base: Value,
    /// OxidGene's value.
    pub local: Value,
    /// Geneanet's value.
    pub remote: Value,
    /// The event a change of one of its fields belongs to, whole: as
    /// OxidGene has it, else Geneanet; `null` for any other change.
    #[serde(default)]
    pub event: Value,
}

/// What a record does as a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Nothing changed on either side.
    Unchanged,
    /// Both sides changed it alike: only the base moves.
    BothSame,
    /// Only OxidGene's changes: Geneanet takes them.
    TakeLocal,
    /// Only Geneanet's changes: OxidGene takes them.
    TakeRemote,
    /// Changes of both sides on different fields: each side takes the
    /// other's.
    Merged,
    /// At least one conflict.
    Conflict,
}

/// How the reader settled a record's conflicts (§8.2), or turned the whole
/// record one way (§8.3).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolution {
    /// The side whose state the record takes whole, every change of the
    /// other side undone; `None` to settle field by field.
    pub whole: Option<Side>,
    /// The side kept for each conflict, by path.
    pub fields: BTreeMap<String, Side>,
}

impl Resolution {
    /// Keeps one side's state for the whole record: §8.3's direction of a
    /// whole sync is this resolution for every record listed.
    pub fn whole(side: Side) -> Self {
        Self {
            whole: Some(side),
            fields: BTreeMap::new(),
        }
    }
}

/// The state both sides take once a record is settled.
#[derive(Clone, Debug, PartialEq)]
pub struct Agreed<T> {
    /// The record, the new base; `None` when it is deleted on both sides.
    pub record: Option<T>,
    /// Whether OxidGene's state differs from it and is to be written.
    pub write_local: bool,
    /// Whether Geneanet's state differs from it and is to be written.
    pub write_remote: bool,
}

/// The conflicts a resolution leaves unsettled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unresolved {
    /// Their paths.
    pub paths: Vec<String>,
}

impl std::fmt::Display for Unresolved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unsettled conflicts: {}", self.paths.join(", "))
    }
}

impl std::error::Error for Unresolved {}

/// A record merged: its changes, and what is needed to settle it.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordMerge<T> {
    /// What the record does as a whole.
    pub outcome: Outcome,
    /// Every change, conflicts included, in the record's field order.
    pub changes: Vec<FieldChange>,
    base: Option<Value>,
    local: Option<Value>,
    remote: Option<Value>,
    record: PhantomData<T>,
}

/// Merges a record's three states.
pub fn merge<T: Canonical>(
    base: Option<&T>,
    local: Option<&T>,
    remote: Option<&T>,
) -> RecordMerge<T> {
    let base = base.map(to_value);
    let local = local.map(to_value);
    let remote = remote.map(to_value);
    let mut engine = Engine::new(None);
    engine.value("", "", base.as_ref(), local.as_ref(), remote.as_ref());
    RecordMerge {
        outcome: outcome(&engine.changes),
        changes: engine.changes,
        base,
        local,
        remote,
        record: PhantomData,
    }
}

/// Whether the record Geneanet answered is the one of the base: same
/// `digest`, and the base has one (§6.2). Then the change the history
/// lists is the synchronisation's own write, or one undone since, and the
/// record is not a remote change. A family has no digest of its own.
pub fn unchanged_since_base(base_digest: Option<&str>, read_digest: Option<&str>) -> bool {
    matches!((base_digest, read_digest), (Some(base), Some(read)) if !base.is_empty() && base == read)
}

/// [`merge`], with the remote state read with its `digest`: when
/// [`unchanged_since_base`], the remote state is the base's.
pub fn merge_read<T: Canonical>(
    base: Option<&T>,
    base_digest: Option<&str>,
    local: Option<&T>,
    remote: Option<&T>,
    remote_digest: Option<&str>,
) -> RecordMerge<T> {
    let remote = if base.is_some() && unchanged_since_base(base_digest, remote_digest) {
        base
    } else {
        remote
    };
    merge(base, local, remote)
}

impl<T: Canonical> RecordMerge<T> {
    /// The conflicts, which the reader settles.
    pub fn conflicts(&self) -> impl Iterator<Item = &FieldChange> {
        self.changes
            .iter()
            .filter(|change| change.kind == ChangeKind::Conflict)
    }

    /// The record both sides take under `resolution`.
    ///
    /// # Errors
    ///
    /// When a conflict is left unsettled, or the merged record is not one
    /// (which a merge of two records never makes).
    pub fn resolve(&self, resolution: &Resolution) -> Result<Agreed<T>, anyhow::Error> {
        let merged = match resolution.whole {
            Some(Side::Local) => self.local.clone(),
            Some(Side::Remote) => self.remote.clone(),
            None => {
                let mut engine = Engine::new(Some(resolution));
                let merged = engine.value(
                    "",
                    "",
                    self.base.as_ref(),
                    self.local.as_ref(),
                    self.remote.as_ref(),
                );
                if !engine.unresolved.is_empty() {
                    return Err(Unresolved {
                        paths: engine.unresolved,
                    }
                    .into());
                }
                merged
            }
        };
        let record = match merged {
            Some(value) => {
                let mut record: T = serde_json::from_value(value)?;
                record.normalize();
                Some(record)
            }
            None => None,
        };
        let value = record.as_ref().map(to_value);
        Ok(Agreed {
            write_local: value != self.local,
            write_remote: value != self.remote,
            record,
        })
    }
}

fn to_value<T: Serialize>(record: &T) -> Value {
    serde_json::to_value(record).unwrap_or(Value::Null)
}

fn outcome(changes: &[FieldChange]) -> Outcome {
    let has = |kind| changes.iter().any(|change| change.kind == kind);
    if changes.is_empty() {
        Outcome::Unchanged
    } else if has(ChangeKind::Conflict) {
        Outcome::Conflict
    } else {
        match (has(ChangeKind::TakeLocal), has(ChangeKind::TakeRemote)) {
            (true, true) => Outcome::Merged,
            (true, false) => Outcome::TakeLocal,
            (false, true) => Outcome::TakeRemote,
            (false, false) => Outcome::BothSame,
        }
    }
}

/// Fields compared whole, never field by field: merging two halves of a
/// date or of a type would be guesswork.
const ATOMIC: &[&str] = &["date", "begin", "end", "name", "kind"];

/// How a list's elements are matched and ordered.
struct ListRule {
    /// The kind an element is matched within.
    kind: fn(&Value) -> String,
    /// The fields whose equality makes two elements of a kind the same one
    /// when their counts differ.
    similar: &'static [&'static str],
    /// Whether the order of the elements means something.
    ordered: bool,
}

fn rule(field: &str) -> Option<ListRule> {
    let whole = |value: &Value| label(value);
    Some(match field {
        "events" => ListRule {
            kind: |value| label(&value["name"]),
            similar: &["date", "place"],
            ordered: false,
        },
        "witnesses" => ListRule {
            kind: |value| label(&value["person"]),
            similar: &[],
            ordered: false,
        },
        "titles" => ListRule {
            kind: |value| label(&value["text"]),
            similar: &["begin", "end"],
            ordered: false,
        },
        "children" => ListRule {
            kind: whole,
            similar: &[],
            ordered: true,
        },
        "other_names" | "qualifiers" | "related_parents" => ListRule {
            kind: whole,
            similar: &[],
            ordered: false,
        },
        _ => return None,
    })
}

/// A short text naming a value: a string as it is, an enum's variant by
/// its value (a custom event as `custom:<name>`), anything else as JSON.
fn label(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Object(map) if map.len() == 1 => {
            let (variant, inner) = map.iter().next().expect("one entry");
            if variant == "custom" {
                format!("custom:{}", label(inner))
            } else {
                label(inner)
            }
        }
        other => other.to_string(),
    }
}

/// Joins a path and a field.
fn join(path: &str, field: &str) -> String {
    if path.is_empty() {
        field.to_owned()
    } else {
        format!("{path}.{field}")
    }
}

/// The merge itself, run once to list the changes and once more to settle
/// them.
struct Engine<'a> {
    resolution: Option<&'a Resolution>,
    changes: Vec<FieldChange>,
    unresolved: Vec<String>,
}

impl<'a> Engine<'a> {
    fn new(resolution: Option<&'a Resolution>) -> Self {
        Self {
            resolution,
            changes: Vec::new(),
            unresolved: Vec::new(),
        }
    }

    fn record(&mut self, path: &str, kind: ChangeKind, values: [Option<&Value>; 3]) {
        let [base, local, remote] = values.map(|v| v.cloned().unwrap_or(Value::Null));
        self.changes.push(FieldChange {
            path: path.to_owned(),
            kind,
            base,
            local,
            remote,
            event: Value::Null,
        });
    }

    /// Merges one value: a field (`field` its name) or a list element.
    fn value(
        &mut self,
        path: &str,
        field: &str,
        b: Option<&Value>,
        l: Option<&Value>,
        r: Option<&Value>,
    ) -> Option<Value> {
        if l == r {
            if b != l {
                self.record(path, ChangeKind::BothSame, [b, l, r]);
            }
            return l.cloned();
        }
        if ATOMIC.contains(&field) {
            return self.leaf(path, b, l, r);
        }
        match (b, l, r) {
            (None | Some(Value::Object(_)), Some(Value::Object(lo)), Some(Value::Object(ro))) => {
                let bo = b.and_then(Value::as_object);
                Some(Value::Object(self.object(path, bo, lo, ro)))
            }
            (None | Some(Value::Array(_)), Some(Value::Array(la)), Some(Value::Array(ra))) => {
                match rule(field) {
                    Some(rule) => {
                        let ba = b.and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
                        Some(Value::Array(self.list(path, &rule, ba, la, ra)))
                    }
                    None => self.leaf(path, b, l, r),
                }
            }
            _ => self.leaf(path, b, l, r),
        }
    }

    /// A value compared whole.
    fn leaf(
        &mut self,
        path: &str,
        b: Option<&Value>,
        l: Option<&Value>,
        r: Option<&Value>,
    ) -> Option<Value> {
        if l == b {
            self.record(path, ChangeKind::TakeRemote, [b, l, r]);
            return r.cloned();
        }
        if r == b {
            self.record(path, ChangeKind::TakeLocal, [b, l, r]);
            return l.cloned();
        }
        self.record(path, ChangeKind::Conflict, [b, l, r]);
        match self.decide(path) {
            Some(Side::Local) => l.cloned(),
            Some(Side::Remote) => r.cloned(),
            None => b.cloned(),
        }
    }

    /// The side a resolution keeps at a path, noting it unsettled when
    /// there is a resolution and it says nothing.
    fn decide(&mut self, path: &str) -> Option<Side> {
        let resolution = self.resolution?;
        let side = resolution.fields.get(path).copied().or(resolution.whole);
        if side.is_none() {
            self.unresolved.push(path.to_owned());
        }
        side
    }

    fn object(
        &mut self,
        path: &str,
        b: Option<&Map<String, Value>>,
        l: &Map<String, Value>,
        r: &Map<String, Value>,
    ) -> Map<String, Value> {
        let mut keys: Vec<&String> = l.keys().collect();
        keys.extend(r.keys().filter(|key| !l.contains_key(*key)));
        let mut out = Map::new();
        for key in keys {
            let child = join(path, key);
            let b_value = b.map(|b| b.get(key).unwrap_or(&Value::Null));
            let merged = self.value(&child, key, b_value, l.get(key), r.get(key));
            out.insert(key.clone(), merged.unwrap_or(Value::Null));
        }
        out
    }

    fn list(
        &mut self,
        path: &str,
        rule: &ListRule,
        b: &[Value],
        l: &[Value],
        r: &[Value],
    ) -> Vec<Value> {
        let ids = Ids::assign(rule, b, l, r);
        let mut merged: Vec<(String, Value)> = Vec::new();
        for id in ids.union() {
            let element = format!("{path}[{id}]");
            let before = self.changes.len();
            let value = self.value(
                &element,
                "",
                ids.base.get(&id).map(|&i| &b[i]),
                ids.local.get(&id).map(|&i| &l[i]),
                ids.remote.get(&id).map(|&i| &r[i]),
            );
            if path == "events" {
                let event = ids.local.get(&id).map(|&i| &l[i]);
                let event = event.or_else(|| ids.remote.get(&id).map(|&i| &r[i]));
                for change in &mut self.changes[before..] {
                    if change.path != element {
                        change.event = event.cloned().unwrap_or(Value::Null);
                    }
                }
            }
            if let Some(value) = value {
                merged.push((id, value));
            }
        }
        if rule.ordered {
            let kept: Vec<&String> = merged.iter().map(|(id, _)| id).collect();
            let order = self.order(path, &ids, [b, l, r], &kept);
            let mut by_id: HashMap<String, Value> = merged.into_iter().collect();
            order.iter().filter_map(|id| by_id.remove(id)).collect()
        } else {
            merged.into_iter().map(|(_, value)| value).collect()
        }
    }

    /// The order of an ordered list's kept elements. Only the relative
    /// order of the elements all three sides have is compared: an element
    /// added or removed is not a move.
    fn order(
        &mut self,
        path: &str,
        ids: &Ids,
        values: [&[Value]; 3],
        kept: &[&String],
    ) -> Vec<String> {
        let common: Vec<&String> = ids
            .base_order
            .iter()
            .filter(|id| ids.local.contains_key(*id) && ids.remote.contains_key(*id))
            .collect();
        let project = |order: &[String]| -> Vec<String> {
            order
                .iter()
                .filter(|id| common.contains(id))
                .cloned()
                .collect()
        };
        let [ob, ol, or] =
            [&ids.base_order, &ids.local_order, &ids.remote_order].map(|o| project(o));
        let as_values = |order: &[String], side: usize, map: &HashMap<String, usize>| {
            Value::Array(
                order
                    .iter()
                    .map(|id| values[side][map[id]].clone())
                    .collect(),
            )
        };
        let triple = || {
            [
                as_values(&ob, 0, &ids.base),
                as_values(&ol, 1, &ids.local),
                as_values(&or, 2, &ids.remote),
            ]
        };
        let path = format!("{path}.order");
        let primary = match (ol != ob, or != ob) {
            (false, false) => &ids.base_order,
            (true, false) => {
                let [b, l, r] = triple();
                self.record(&path, ChangeKind::TakeLocal, [Some(&b), Some(&l), Some(&r)]);
                &ids.local_order
            }
            (false, true) => {
                let [b, l, r] = triple();
                self.record(
                    &path,
                    ChangeKind::TakeRemote,
                    [Some(&b), Some(&l), Some(&r)],
                );
                &ids.remote_order
            }
            (true, true) => {
                let [b, l, r] = triple();
                if ol == or {
                    self.record(&path, ChangeKind::BothSame, [Some(&b), Some(&l), Some(&r)]);
                    &ids.local_order
                } else {
                    self.record(&path, ChangeKind::Conflict, [Some(&b), Some(&l), Some(&r)]);
                    match self.decide(&path) {
                        Some(Side::Local) => &ids.local_order,
                        Some(Side::Remote) => &ids.remote_order,
                        None => &ids.base_order,
                    }
                }
            }
        };
        weave(
            primary,
            [&ids.local_order, &ids.remote_order, &ids.base_order],
            kept,
        )
    }
}

/// The kept ids in `primary`'s order, each other kept id placed before the
/// one it precedes in the first order that has it, or last when it was
/// last there.
fn weave(primary: &[String], others: [&[String]; 3], kept: &[&String]) -> Vec<String> {
    let mut out: Vec<String> = primary
        .iter()
        .filter(|id| kept.contains(id))
        .cloned()
        .collect();
    for order in others {
        for (at, id) in order.iter().enumerate() {
            if !kept.contains(&id) || out.contains(id) {
                continue;
            }
            let before = order[at + 1..]
                .iter()
                .find_map(|next| out.iter().position(|o| o == next));
            match before {
                Some(position) => out.insert(position, id.clone()),
                None => out.push(id.clone()),
            }
        }
    }
    out
}

/// The ids of a list's elements on the three sides.
struct Ids {
    base: HashMap<String, usize>,
    local: HashMap<String, usize>,
    remote: HashMap<String, usize>,
    base_order: Vec<String>,
    local_order: Vec<String>,
    remote_order: Vec<String>,
}

impl Ids {
    fn assign(rule: &ListRule, b: &[Value], l: &[Value], r: &[Value]) -> Self {
        let kinds = |list: &[Value]| -> Vec<String> { list.iter().map(rule.kind).collect() };
        let (kb, kl, kr) = (kinds(b), kinds(l), kinds(r));
        let base_order = ranked(&kb, "#");
        let local_match = align(rule, b, &kb, l, &kl, true);
        let remote_match = align(rule, b, &kb, r, &kr, true);
        let (new_local, new_remote) = New::assign(
            rule,
            New::of(l, &kl, &local_match),
            New::of(r, &kr, &remote_match),
        );
        let side_order = |matches: &[Option<usize>], new: &BTreeMap<usize, String>| {
            (0..matches.len())
                .map(|i| match matches[i] {
                    Some(j) => base_order[j].clone(),
                    None => new[&i].clone(),
                })
                .collect::<Vec<String>>()
        };
        let local_order = side_order(&local_match, &new_local);
        let remote_order = side_order(&remote_match, &new_remote);
        let index = |order: &[String]| -> HashMap<String, usize> {
            order
                .iter()
                .enumerate()
                .map(|(i, id)| (id.clone(), i))
                .collect()
        };
        Self {
            base: index(&base_order),
            local: index(&local_order),
            remote: index(&remote_order),
            base_order,
            local_order,
            remote_order,
        }
    }

    /// Every id, the base's first, then OxidGene's new ones, then
    /// Geneanet's.
    fn union(&self) -> Vec<String> {
        let mut out = self.base_order.clone();
        for id in self.local_order.iter().chain(&self.remote_order) {
            if !out.contains(id) {
                out.push(id.clone());
            }
        }
        out
    }
}

/// The elements of one side the base does not have.
struct New {
    /// Their indexes in the side's list.
    at: Vec<usize>,
    values: Vec<Value>,
    kinds: Vec<String>,
}

impl New {
    fn of(list: &[Value], kinds: &[String], matched: &[Option<usize>]) -> Self {
        let at: Vec<usize> = (0..list.len()).filter(|&i| matched[i].is_none()).collect();
        Self {
            values: at.iter().map(|&i| list[i].clone()).collect(),
            kinds: at.iter().map(|&i| kinds[i].clone()).collect(),
            at,
        }
    }

    /// The ids of both sides' new elements, by index in each side's list:
    /// OxidGene's ranked among themselves, and Geneanet's taking the id of
    /// the one of OxidGene's they are — matched by content, never by rank
    /// alone, since two additions of a kind are two events until they look
    /// alike — or the next rank.
    fn assign(
        rule: &ListRule,
        local: Self,
        remote: Self,
    ) -> (BTreeMap<usize, String>, BTreeMap<usize, String>) {
        let local_ids = ranked(&local.kinds, "+");
        let cross = align(
            rule,
            &local.values,
            &local.kinds,
            &remote.values,
            &remote.kinds,
            false,
        );
        let mut counters: HashMap<&str, usize> = HashMap::new();
        for kind in &local.kinds {
            *counters.entry(kind).or_default() += 1;
        }
        let remote_ids: Vec<String> = cross
            .iter()
            .zip(&remote.kinds)
            .map(|(matched, kind)| match matched {
                Some(j) => local_ids[*j].clone(),
                None => {
                    let rank = counters.entry(kind).or_default();
                    *rank += 1;
                    format!("{kind}+{}", *rank - 1)
                }
            })
            .collect();
        (
            local.at.iter().copied().zip(local_ids).collect(),
            remote.at.iter().copied().zip(remote_ids).collect(),
        )
    }
}

/// Each element's id: its kind and its rank among the elements of that
/// kind, joined by `mark`.
fn ranked(kinds: &[String], mark: &str) -> Vec<String> {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    kinds
        .iter()
        .map(|kind| {
            let rank = seen.entry(kind).or_default();
            *rank += 1;
            format!("{kind}{mark}{}", *rank - 1)
        })
        .collect()
}

/// For each element of `side`, the element of `base` it is (§7.3): within
/// a kind, by rank when both have as many; otherwise the equal ones, then
/// the most alike (by `rule.similar`), then, when as many are left on both,
/// by rank. Without `by_rank`, by content alone: the equal, then the alike.
fn align(
    rule: &ListRule,
    base: &[Value],
    base_kinds: &[String],
    side: &[Value],
    side_kinds: &[String],
    by_rank: bool,
) -> Vec<Option<usize>> {
    let mut matched: Vec<Option<usize>> = vec![None; side.len()];
    for kind in side_kinds.iter().collect::<std::collections::BTreeSet<_>>() {
        let of = |kinds: &[String]| -> Vec<usize> {
            (0..kinds.len()).filter(|&i| &kinds[i] == kind).collect()
        };
        let (in_base, in_side) = (of(base_kinds), of(side_kinds));
        for (s, b) in align_kind(rule, base, &in_base, side, &in_side, by_rank) {
            matched[s] = Some(b);
        }
    }
    matched
}

/// [`align`] within one kind: pairs of (side index, base index).
fn align_kind(
    rule: &ListRule,
    base: &[Value],
    in_base: &[usize],
    side: &[Value],
    in_side: &[usize],
    by_rank: bool,
) -> Vec<(usize, usize)> {
    if by_rank && in_base.len() == in_side.len() {
        return in_side
            .iter()
            .copied()
            .zip(in_base.iter().copied())
            .collect();
    }
    let mut pairs = Vec::new();
    let mut free_base: Vec<usize> = in_base.to_vec();
    let mut free_side: Vec<usize> = Vec::new();
    for &s in in_side {
        match free_base.iter().position(|&b| base[b] == side[s]) {
            Some(at) => pairs.push((s, free_base.remove(at))),
            None => free_side.push(s),
        }
    }
    let likeness = |b: usize, s: usize| {
        rule.similar
            .iter()
            .filter(|field| !base[b][**field].is_null() && base[b][**field] == side[s][**field])
            .count()
    };
    let mut unmatched = Vec::new();
    for s in free_side {
        let best = (0..free_base.len())
            .map(|at| (likeness(free_base[at], s), at))
            .filter(|(score, _)| *score > 0)
            .max_by(|x, y| x.0.cmp(&y.0).then(y.1.cmp(&x.1)));
        match best {
            Some((_, at)) => pairs.push((s, free_base.remove(at))),
            None => unmatched.push(s),
        }
    }
    if by_rank && unmatched.len() == free_base.len() {
        pairs.extend(unmatched.into_iter().zip(free_base));
    }
    pairs
}
