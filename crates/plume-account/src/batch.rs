//! A batch: records laid out by columns, as JSON, deflated. About 50 bytes a song. What comes from outside is taken
//! whole or not at all, and never grows past `PLAIN`.

use crate::merge::{MAX_STAMP, Rec};
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashMap};

pub const PACKED: usize = 512 * 1024;
pub const PLAIN: usize = 24 * 1024 * 1024;
const RECORDS: usize = 100_000;
const NAME: usize = 2000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bad {
    /// Of a later version of Plume.
    Later,
    /// Not a batch, or a damaged one.
    Broken,
}

fn whole(v: &Value) -> Option<i64> {
    let ok = |n: i64| (n.unsigned_abs() <= MAX_STAMP).then_some(n);
    // ("5.0" is 5 in a page)
    v.as_i64().and_then(ok).or_else(|| v.as_f64().filter(|f| f.fract() == 0.0 && f.abs() <= MAX_STAMP as f64).map(|f| f as i64))
}

fn deltas(v: impl IntoIterator<Item = i64>) -> Value {
    let mut last = 0;
    Value::Array(
        v.into_iter()
            .map(|x| {
                let d = x - last;
                last = x;
                json!(d)
            })
            .collect(),
    )
}

fn sums(v: &Value) -> Option<Vec<i64>> {
    let mut x = 0i64;
    v.as_array()?
        .iter()
        .map(|d| {
            x += whole(d)?;
            (x.unsigned_abs() <= MAX_STAMP).then_some(x)
        })
        .collect()
}

fn column(v: Vec<&Value>) -> Value {
    if !v.is_empty() && v.iter().all(|x| whole(x).is_some()) {
        return json!([1, deltas(v.iter().filter_map(|x| whole(x)))]);
    }
    let n = v.first().and_then(|x| x.as_array()).map_or(0, Vec::len);
    if n > 0 && v.iter().all(|x| x.as_array().is_some_and(|a| a.len() == n)) {
        return json!([2, (0..n).map(|i| column(v.iter().map(|x| &x[i]).collect())).collect::<Vec<_>>()]);
    }
    json!([0, v])
}

/// A value of ours, its whole numbers made plain.
fn good(v: &Value, deep: u8) -> Option<Value> {
    match v {
        Value::Null | Value::Bool(_) | Value::String(_) => Some(v.clone()),
        Value::Number(_) => whole(v).map(|n| json!(n)),
        Value::Array(a) if deep < 4 => a.iter().map(|x| good(x, deep + 1)).collect::<Option<_>>().map(Value::Array),
        _ => None,
    }
}

fn values(c: &Value, n: usize, deep: u8) -> Option<Vec<Value>> {
    let (kind, v) = (c.get(0)?.as_i64()?, c.get(1)?.as_array()?);
    if deep > 4 {
        return None;
    }
    match kind {
        2 => {
            let mut cols: Vec<_> = v.iter().map(|x| values(x, n, deep + 1).map(Vec::into_iter)).collect::<Option<_>>()?;
            Some((0..n).map(|_| Value::Array(cols.iter_mut().filter_map(Iterator::next).collect())).collect())
        }
        _ if v.len() != n => None,
        1 => Some(sums(&c[1])?.into_iter().map(|x| json!(x)).collect()),
        0 => v.iter().map(|x| good(x, 0)).collect(),
        _ => None,
    }
}

fn field(s: &str) -> bool {
    (1..=16).contains(&s.len()) && s.starts_with(|c: char| c.is_ascii_lowercase()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// "<list>\n<song>\n<copy>"
pub fn item(n: &str) -> Option<(&str, &str, u32)> {
    let (list, rest) = n.split_once('\n')?;
    let (song, copy) = rest.rsplit_once('\n')?;
    Some((list, song, copy.parse().ok()?))
}

/// Sorted so that it packs well (any order is right).
fn sort(v: &mut [&Rec]) {
    let info = |r: &Rec, i: usize| r.f.get("i").and_then(|x| x.1.get(i)).cloned().unwrap_or_default();
    v.sort_by_cached_key(|r| match r.k.as_str() {
        "song" => (info(r, 1).as_str().unwrap_or("").to_string(), info(r, 2).as_str().unwrap_or("").to_string(), info(r, 5).as_i64().unwrap_or(0), r.n.clone()),
        "item" => {
            let o = r.f.get("o").and_then(|x| x.1.as_str()).unwrap_or("").to_string();
            (r.n.split('\n').next().unwrap_or("").to_string(), o, 0, r.n.clone())
        }
        _ => (r.n.clone(), String::new(), 0, String::new()),
    });
}

pub fn text(records: &[Rec]) -> String {
    let mut kinds: HashMap<&str, Vec<&Rec>> = HashMap::new();
    for r in records {
        kinds.entry(&r.k).or_default().push(r);
    }
    let mut order: Vec<&str> = kinds.keys().copied().collect();
    // songs first, then playlists: the items point at them
    order.sort_by_key(|k| (["song", "list", "item"].iter().position(|x| x == k).unwrap_or(3), *k));
    let mut at: HashMap<(&str, &str), usize> = HashMap::new();
    let mut t = Vec::new();
    for k in order {
        let mut rs = kinds.remove(k).unwrap_or_default();
        sort(&mut rs);
        for (i, r) in rs.iter().enumerate().filter(|_| k == "song" || k == "list") {
            at.insert((k, &r.n), i);
        }
        let names = if k == "item" {
            let place = |k: &'static str, n: &str| at.get(&(k, n)).map_or_else(|| json!(n), |i| json!(i));
            rs.retain(|r| item(&r.n).is_some());
            let cut: Vec<_> = rs.iter().filter_map(|r| item(&r.n)).collect();
            json!([
                cut.iter().map(|c| place("list", c.0)).collect::<Vec<_>>(),
                cut.iter().map(|c| place("song", c.1)).collect::<Vec<_>>(),
                cut.iter().map(|c| c.2).collect::<Vec<_>>()
            ])
        } else {
            json!(rs.iter().map(|r| &r.n).collect::<Vec<_>>())
        };
        let mut fields = Map::new();
        for f in rs.iter().flat_map(|r| r.f.keys()).collect::<BTreeSet<_>>() {
            let has: Vec<_> = rs.iter().enumerate().filter_map(|(i, r)| Some((i as i64, r.f.get(f)?))).collect();
            let places = if has.len() == rs.len() { json!(0) } else { deltas(has.iter().map(|x| x.0)) };
            fields.insert(f.clone(), json!([places, deltas(has.iter().map(|x| x.1.0 as i64)), column(has.iter().map(|x| &x.1.1).collect())]));
        }
        t.push(json!([k, names, fields]));
    }
    json!({"v": 1, "t": t}).to_string()
}

pub fn records(text: &str) -> Option<Vec<Rec>> {
    let v: Value = serde_json::from_str(text).ok()?;
    if whole(v.get("v")?) != Some(1) {
        return None;
    }
    let (mut out, mut names): (Vec<Rec>, HashMap<String, Vec<String>>) = Default::default();
    for t in v.get("t")?.as_array()? {
        let (k, given, fields) = (t.get(0)?.as_str().filter(|k| field(k))?, t.get(1)?.as_array()?, t.get(2)?.as_object()?);
        let ns: Vec<String> = if k == "item" {
            let [lists, songs, copies] = &given[..] else { return None };
            let (lists, songs, copies) = (lists.as_array()?, songs.as_array()?, copies.as_array()?);
            if songs.len() != lists.len() || copies.len() != lists.len() {
                return None;
            }
            let name = |x: &Value, of: &str| match x {
                Value::String(s) => Some(s.clone()),
                x => names.get(of)?.get(usize::try_from(whole(x)?).ok()?).cloned(),
            };
            (0..lists.len())
                .map(|i| Some(format!("{}\n{}\n{}", name(&lists[i], "list")?, name(&songs[i], "song")?, whole(&copies[i])?)))
                .collect::<Option<_>>()?
        } else {
            given.iter().map(|n| n.as_str().map(String::from)).collect::<Option<_>>()?
        };
        if out.len() + ns.len() > RECORDS || ns.iter().any(|n| n.is_empty() || n.len() > NAME && n.encode_utf16().count() > NAME) {
            return None;
        }
        let mut rs: Vec<Rec> = ns.iter().map(|n| Rec { k: k.into(), n: n.clone(), f: Default::default() }).collect();
        names.insert(k.into(), ns);
        for (f, x) in fields {
            if !field(f) {
                return None;
            }
            let at = if whole(x.get(0)?) == Some(0) { (0..rs.len() as i64).collect() } else { sums(x.get(0)?)? };
            let (stamps, vals) = (sums(x.get(1)?)?, values(x.get(2)?, at.len(), 0)?);
            if stamps.len() != at.len() || vals.len() != at.len() {
                return None;
            }
            for ((i, s), v) in at.into_iter().zip(stamps).zip(vals) {
                let r = rs.get_mut(usize::try_from(i).ok()?)?;
                if s <= 0 || r.f.insert(f.clone(), (s as u64, v)).is_some() {
                    return None;
                }
            }
        }
        out.append(&mut rs);
    }
    Some(out)
}

/// The records as batches, each small enough to be sent.
pub fn pack(records: &[Rec]) -> Vec<Vec<u8>> {
    let mut b = vec![1u8];
    let t = text(records);
    b.extend(miniz_oxide::deflate::compress_to_vec(t.as_bytes(), 6));
    if records.len() > 1 && (b.len() > PACKED || t.len() > PLAIN || records.len() > RECORDS) {
        let mut v = pack(&records[..records.len() / 2]);
        v.extend(pack(&records[records.len() / 2..]));
        return v;
    }
    vec![b]
}

pub fn unpack(b: &[u8]) -> Result<Vec<Rec>, Bad> {
    match b.split_first() {
        Some((1, z)) => miniz_oxide::inflate::decompress_to_vec_with_limit(z, PLAIN)
            .ok()
            .and_then(|v| String::from_utf8(v).ok())
            .and_then(|t| records(&t))
            .ok_or(Bad::Broken),
        Some((2.., _)) => Err(Bad::Later),
        _ => Err(Bad::Broken),
    }
}
