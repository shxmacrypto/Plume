//! Records and their merge: field by field the newest stamp wins; the order in which changes arrive never matters.

use serde_json::Value;
use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashMap},
};

/// The greatest stamp (what a JavaScript number holds exactly).
pub const MAX_STAMP: u64 = (1 << 53) - 1;

/// A field: when it was written, and what.
pub type Reg = (u64, Value);
pub type Fields = BTreeMap<String, Reg>;

#[derive(Clone, Debug, PartialEq)]
pub struct Rec {
    pub k: String,
    pub n: String,
    pub f: Fields,
}

/// null < false < true < numbers < texts (by their UTF-8 bytes) < lists (item by item, then the shorter first).
pub fn compare(a: &Value, b: &Value) -> Ordering {
    fn rank(v: &Value) -> u8 {
        match v {
            Value::Null => 0,
            Value::Bool(false) => 1,
            Value::Bool(true) => 2,
            Value::Number(_) => 3,
            Value::String(_) => 4,
            _ => 5,
        }
    }
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_i64().cmp(&y.as_i64()),
        (Value::String(x), Value::String(y)) => x.as_bytes().cmp(y.as_bytes()),
        (Value::Array(x), Value::Array(y)) => x.iter().zip(y).map(|(p, q)| compare(p, q)).find(|o| o.is_ne()).unwrap_or_else(|| x.len().cmp(&y.len())),
        _ => rank(a).cmp(&rank(b)),
    }
}

/// Puts `new` in `old`; true when something changed.
pub fn merge(old: &mut Fields, new: Fields) -> bool {
    let mut any = false;
    for (name, reg) in new {
        match old.get_mut(&name) {
            Some(o) if reg.0.cmp(&o.0).then_with(|| compare(&reg.1, &o.1)).is_gt() => *o = reg,
            Some(_) => continue,
            None => {
                old.insert(name, reg);
            }
        }
        any = true;
    }
    any
}

/// Everything known: kind → name → fields.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doc(pub BTreeMap<String, HashMap<String, Fields>>);

impl Doc {
    pub fn take(&mut self, r: Rec) -> bool {
        merge(self.0.entry(r.k).or_default().entry(r.n).or_default(), r.f)
    }

    pub fn get(&self, k: &str, n: &str) -> Option<&Fields> {
        self.0.get(k)?.get(n)
    }

    pub fn field(&self, k: &str, n: &str, f: &str) -> Option<&Value> {
        self.get(k, n)?.get(f).map(|r| &r.1)
    }

    pub fn all(&self, k: &str) -> impl Iterator<Item = (&String, &Fields)> {
        self.0.get(k).into_iter().flatten()
    }

    pub fn len(&self) -> usize {
        self.0.values().map(HashMap::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn records(&self) -> Vec<Rec> {
        self.0.iter().flat_map(|(k, m)| m.iter().map(|(n, f)| Rec { k: k.clone(), n: n.clone(), f: f.clone() })).collect()
    }
}

/// Steps of 16 ms, never back, always after everything seen: a wrong clock of the PC cannot undo what was done since.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clock(pub u64);

impl Clock {
    pub fn see(&mut self, stamp: u64) {
        if stamp <= MAX_STAMP {
            self.0 = self.0.max(stamp);
        }
    }

    pub fn next(&mut self, now_ms: u64) -> u64 {
        self.0 = (self.0 + 1).max(now_ms / 16).min(MAX_STAMP);
        self.0
    }
}
