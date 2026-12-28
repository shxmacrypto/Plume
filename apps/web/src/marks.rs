//! Favorites edited in place (new tab page, favorites bar, the star's bubble): what `bm-add`, `bm-set`, `bm-move`,
//! `bm-fold`, `bm-del` and `bm-put` do to the list. A folder is only the name `d` its favorites share (one level): they
//! stay side by side in the list, the folder stands where the first one is, and goes with the last one.
use super::*;

/// Longest name kept for a favorite (characters), longest address (bytes).
const NAME_MAX: usize = 200;
const URL_MAX: usize = 4096;

/// The address of a favorite as typed: with a scheme it is kept, a site name gets https:// (http:// for a local server).
/// Anything else (words, an empty field) is not an address.
pub fn address(typed: &str) -> Option<String> {
    let s = typed.trim();
    if s.is_empty() || s.len() > URL_MAX || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    if let Some((scheme, rest)) = s.split_once("://") {
        let ok = !rest.is_empty()
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b));
        return ok.then(|| s.to_string());
    }
    if s.starts_with("about:") || s.starts_with("file:") {
        return Some(s.to_string());
    }
    // the same rules as the address bar; what it would search for is not an address
    let u = to_url(s, "?");
    (!u.starts_with('?')).then_some(u)
}

fn name_of(typed: &str, url: &str) -> String {
    let t: String = typed.trim().chars().filter(|c| !c.is_control()).take(NAME_MAX).collect();
    if t.is_empty() { import::host_of(url) } else { t }
}

/// The name of a folder as kept: '' for none.
pub fn folder(typed: &str) -> String {
    let t: String = typed.chars().map(|c| if c.is_control() { ' ' } else { c }).take(NAME_MAX).collect();
    t.trim().to_string()
}

/// The space a favorite belongs to (Main when it does not say).
fn space_of(b: &Value) -> u64 {
    b["sp"].as_u64().unwrap_or(0)
}

/// The favorite shows in the space `sp` (None: every space shares the same favorites).
pub fn here(b: &Value, sp: Option<u32>) -> bool {
    sp.is_none_or(|sp| space_of(b) == sp as u64)
}

/// The space `sp` is deleted: its favorites go to Main, those Main already has only once.
pub fn to_main(list: &mut Vec<Value>, sp: u32) {
    let main: Vec<Value> = list.iter().filter(|b| space_of(b) == 0).map(|b| b["u"].clone()).collect();
    list.retain(|b| space_of(b) != sp as u64 || !main.contains(&b["u"]));
    list.iter_mut().filter(|b| space_of(b) == sp as u64).for_each(|b| b["sp"] = json!(0));
}

fn folder_of(b: &Value) -> &str {
    b["d"].as_str().unwrap_or("")
}

fn set_folder(b: &mut Value, name: &str) {
    if name.is_empty() {
        if let Some(o) = b.as_object_mut() {
            o.remove("d");
        }
    } else {
        b["d"] = json!(name);
    }
}

/// The favorites of a folder stand together, where the first of them is.
pub fn gather(list: &mut Vec<Value>) {
    let mut out: Vec<Value> = Vec::with_capacity(list.len());
    for b in list.drain(..) {
        let last = if folder_of(&b).is_empty() { None } else { out.iter().rposition(|x| folder_of(x) == folder_of(&b)) };
        match last {
            Some(i) => out.insert(i + 1, b),
            None => out.push(b),
        }
    }
    *list = out;
}

/// Puts the favorite `from` where `to` is (after it when it comes from before). Both in the same folder: it stays in
/// it. Anywhere else it leaves its folder, and never lands inside another one. `whole`: the folder of `from` moves.
pub fn place(list: &mut Vec<Value>, from: usize, to: usize, whole: bool) -> bool {
    if from >= list.len() || to >= list.len() || from == to {
        return false;
    }
    let (d, td) = (folder_of(&list[from]).to_string(), folder_of(&list[to]).to_string());
    if !d.is_empty() && d == td {
        if !whole {
            let b = list.remove(from);
            list.insert(to, b);
        }
        return !whole;
    }
    let target = (list[to]["u"].clone(), space_of(&list[to]));
    let mut moved = vec![];
    if whole && !d.is_empty() {
        let (a, b) = std::mem::take(list).into_iter().partition(|b| folder_of(b) == d);
        (moved, *list) = (a, b);
    } else {
        let mut b = list.remove(from);
        set_folder(&mut b, "");
        moved.push(b);
    }
    let same = |b: &Value| (b["u"] == target.0 && space_of(b) == target.1) || (!td.is_empty() && folder_of(b) == td);
    let at = if to > from { list.iter().rposition(same).map(|i| i + 1) } else { list.iter().position(same) }.unwrap_or(list.len());
    list.splice(at..at, moved);
    true
}

/// Another name for the folder `d`; an empty one takes its favorites out of it.
pub fn refold(list: &mut Vec<Value>, d: &str, name: &str) -> bool {
    let name = folder(name);
    if d.is_empty() || d == name || !list.iter().any(|b| folder_of(b) == d) {
        return false;
    }
    list.iter_mut().filter(|b| folder_of(b) == d).for_each(|b| set_folder(b, &name));
    gather(list);
    true
}

/// Adds a favorite at place `at` (the end by default). An address already in the list only takes the new name.
/// `apart`: each space has its own favorites, so its own list.
pub fn add(list: &mut Vec<Value>, v: &Value, apart: bool) -> bool {
    let Some(u) = address(v["u"].as_str().unwrap_or("")) else { return false };
    let t = name_of(v["t"].as_str().unwrap_or(""), &u);
    let d = v["d"].as_str().map(folder);
    if let Some(b) = list.iter_mut().find(|b| b["u"] == u.as_str() && (!apart || space_of(b) == space_of(v))) {
        b["t"] = json!(t);
        if let Some(d) = d {
            set_folder(b, &d);
            gather(list);
        }
        return true;
    }
    let mut b = json!({"u": u, "t": t, "f": v["f"].as_str().unwrap_or("")});
    set_folder(&mut b, &d.unwrap_or_default());
    if let Some(sp) = v["sp"].as_u64() {
        b["sp"] = json!(sp);
    }
    let at = v["at"].as_u64().map_or(list.len(), |i| (i as usize).min(list.len()));
    list.insert(at, b);
    gather(list);
    true
}

/// Changes the name and, when `nu` or `d` is there, the address or the folder of the favorite `u`. The icon stays only
/// on the same site. `sp`: the space whose favorites are meant (see `here`).
pub fn edit(list: &mut Vec<Value>, v: &Value, sp: Option<u32>) -> bool {
    let Some(i) = list.iter().position(|b| b["u"] == v["u"] && here(b, sp)) else { return false };
    let old = str_of(&list[i]["u"]);
    let new = match v["nu"].as_str() {
        Some(s) => match address(s) {
            Some(u) => u,
            None => return false,
        },
        None => old.clone(),
    };
    list[i]["t"] = json!(name_of(v["t"].as_str().unwrap_or(""), &new));
    if let Some(d) = v["d"].as_str() {
        set_folder(&mut list[i], &folder(d));
    }
    if new != old {
        if import::host_of(&new) != import::host_of(&old) {
            list[i]["f"] = json!("");
        }
        list[i]["u"] = json!(new);
        // another favorite already had this address: one is enough
        let mut n = 0;
        list.retain(|b| {
            n += 1;
            n - 1 == i || b["u"] != new.as_str() || !here(b, sp)
        });
    }
    gather(list);
    true
}

impl App {
    /// The space whose favorites the current window shows; None: they are shared by all.
    pub fn bm_space(&self) -> Option<u32> {
        (self.cfg["spaces"] == true && self.cfg["spacesBm"] == "separate").then_some(self.x.space)
    }

    /// Messages from the interface: `bm-add` {u, t, f, d, sp, at}, `bm-set` {u, t, nu, d}, `bm-move` {from, to, whole},
    /// `bm-fold` {d, name}, `bm-del` {l: addresses}, `bm-put` {l: favorites, at} (the Undo of `bm-del`).
    pub fn on_ui_marks(&mut self, c: &str, v: &Value) {
        let sp = self.bm_space();
        let l = &mut self.bookmarks;
        let done = match c {
            "bm-add" => {
                let mut v = v.clone();
                if let Some(sp) = sp.filter(|_| v["sp"].is_null()) {
                    v["sp"] = json!(sp);
                }
                add(l, &v, sp.is_some())
            }
            "bm-move" => place(l, v["from"].as_u64().unwrap_or(0) as usize, v["to"].as_u64().unwrap_or(0) as usize, v["whole"] == true),
            "bm-fold" => refold(l, v["d"].as_str().unwrap_or(""), v["name"].as_str().unwrap_or("")),
            "bm-del" => {
                let (gone, n) = (v["l"].as_array().cloned().unwrap_or_default(), l.len());
                l.retain(|b| !gone.contains(&b["u"]) || !here(b, sp));
                l.len() < n
            }
            "bm-put" => {
                let at = v["at"].as_u64().unwrap_or(u64::MAX);
                let mut n = 0;
                for (i, b) in v["l"].as_array().into_iter().flatten().enumerate() {
                    let mut b = b.clone();
                    b["at"] = json!(at.saturating_add(i as u64));
                    n += add(l, &b, sp.is_some()) as usize;
                }
                n > 0
            }
            _ => edit(l, v, sp),
        };
        if done {
            self.save();
            self.push();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Vec<Value> {
        vec![
            json!({"u": "https://a.example/", "t": "A", "f": "https://a.example/i.png"}),
            json!({"u": "https://b.example/x", "t": "B", "f": "", "sp": 2}),
            json!({"u": "https://c.example/", "t": "C", "f": ""}),
        ]
    }
    fn urls(l: &[Value]) -> Vec<&str> {
        l.iter().map(|b| b["u"].as_str().unwrap()).collect()
    }

    #[test]
    fn typed_addresses() {
        assert_eq!(address(" example.com/page ").as_deref(), Some("https://example.com/page"));
        assert_eq!(address("localhost:3000").as_deref(), Some("http://localhost:3000"));
        assert_eq!(address("192.168.1.10/admin").as_deref(), Some("http://192.168.1.10/admin"));
        assert_eq!(address("http://old.example/").as_deref(), Some("http://old.example/"));
        assert_eq!(address("plume://history").as_deref(), Some("plume://history"));
        assert_eq!(address("file:///C:/page.html").as_deref(), Some("file:///C:/page.html"));
        for bad in ["", "   ", "two words", "word", "https://", "://x", "javascript:alert(1)", "https://a.example/ b", "https://a\n.example/"] {
            assert_eq!(address(bad), None, "{bad:?}");
        }
        assert_eq!(address(&format!("https://a.example/{}", "x".repeat(URL_MAX))), None);
    }

    #[test]
    fn added_at_its_place_once() {
        let mut l = list();
        assert!(add(&mut l, &json!({"u": "new.example", "t": " New ", "at": 1}), false));
        assert_eq!(urls(&l), ["https://a.example/", "https://new.example", "https://b.example/x", "https://c.example/"]);
        assert_eq!(l[1]["t"], "New");
        assert!(l[1].get("sp").is_none());
        // the same address again: renamed, not doubled
        assert!(add(&mut l, &json!({"u": "https://c.example/", "t": "Sea", "at": 0}), false));
        assert_eq!((l.len(), l[3]["t"].as_str()), (4, Some("Sea")));
        // no name: the site's; past the end: the end; a removed favorite comes back with its space and icon
        assert!(add(&mut l, &json!({"u": "https://www.d.example/x", "t": "", "f": "https://d.example/i.png", "sp": 3, "at": 99}), false));
        assert_eq!(l[4], json!({"u": "https://www.d.example/x", "t": import::host_of("https://www.d.example/x"), "f": "https://d.example/i.png", "sp": 3}));
        assert!(!add(&mut l, &json!({"u": "not an address", "t": "x"}), false));
        assert_eq!(l.len(), 5);
    }

    fn shown(l: &[Value]) -> String {
        l.iter().map(|b| format!("{}{}", b["t"].as_str().unwrap(), folder_of(b))).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn folders_stay_together_and_move_whole() {
        let mut l: Vec<Value> =
            ["A", "B", "C", "D", "E"].iter().map(|t| json!({"u": format!("https://{}.example/", t.to_lowercase()), "t": t, "f": ""})).collect();
        let set = |l: &mut Vec<Value>, u: &str, d: &str| {
            let u = format!("https://{}.example/", u.to_lowercase());
            let t = l.iter().find(|b| b["u"] == u.as_str()).unwrap()["t"].clone();
            assert!(edit(l, &json!({"u": u, "t": t, "d": d}), None));
        };
        set(&mut l, "B", " 1 ");
        set(&mut l, "D", "1");
        assert_eq!(shown(&l), "A B1 D1 C E", "a folder stands where its first favorite is");
        // inside: the order of the folder; outside: past the whole folder, never in the middle of it
        assert!(place(&mut l, 1, 2, false));
        assert_eq!(shown(&l), "A D1 B1 C E");
        assert!(place(&mut l, 0, 1, false));
        assert_eq!(shown(&l), "D1 B1 A C E");
        assert!(place(&mut l, 3, 1, false));
        assert_eq!(shown(&l), "C D1 B1 A E");
        // the folder as one thing; a favorite dropped on another one leaves its folder
        assert!(place(&mut l, 1, 4, true));
        assert_eq!(shown(&l), "C A E D1 B1");
        assert!(!place(&mut l, 3, 4, true), "on itself");
        assert!(place(&mut l, 4, 0, false));
        assert_eq!(shown(&l), "B C A E D1");
        assert!(l[0].get("d").is_none());
        assert!(!place(&mut l, 9, 0, false) && !place(&mut l, 0, 9, false));
        // renamed into the name of another one: the two become one; '' takes everything out
        set(&mut l, "C", "2");
        set(&mut l, "B", "1");
        assert_eq!(shown(&l), "B1 D1 C2 A E");
        assert!(refold(&mut l, "2", "1"));
        assert_eq!(shown(&l), "B1 D1 C1 A E");
        assert!(!refold(&mut l, "gone", "x") && !refold(&mut l, "", "x"));
        assert!(refold(&mut l, "1", " "));
        assert_eq!(shown(&l), "B D C A E");
        // a new one with a folder joins it, wherever it was asked
        assert!(
            add(&mut l, &json!({"u": "f.example", "t": "F", "d": "1", "at": 0}), false) && add(&mut l, &json!({"u": "g.example", "t": "G", "d": "1"}), false)
        );
        assert_eq!(shown(&l), "F1 G1 B D C A E");
        // the bubble of the star only knows the name: the folder stays
        assert!(edit(&mut l, &json!({"u": "https://f.example", "t": "F"}), None));
        assert_eq!(folder_of(&l[0]), "1");
    }

    #[test]
    fn renamed_and_moved_to_another_address() {
        let mut l = list();
        assert!(edit(&mut l, &json!({"u": "https://a.example/", "t": "Alpha"}), None));
        assert_eq!((l[0]["t"].as_str(), l[0]["f"].as_str()), (Some("Alpha"), Some("https://a.example/i.png")));
        // same site: the icon stays; another site: it goes
        assert!(edit(&mut l, &json!({"u": "https://a.example/", "t": "Alpha", "nu": "https://a.example/mail"}), None));
        assert_eq!((l[0]["u"].as_str(), l[0]["f"].as_str()), (Some("https://a.example/mail"), Some("https://a.example/i.png")));
        assert!(edit(&mut l, &json!({"u": "https://a.example/mail", "t": "", "nu": "z.example"}), None));
        assert_eq!((l[0]["u"].as_str(), l[0]["t"].as_str(), l[0]["f"].as_str()), (Some("https://z.example"), Some("z.example"), Some("")));
        // the address of another favorite: one entry left, at this one's place
        assert!(edit(&mut l, &json!({"u": "https://b.example/x", "t": "Both", "nu": "https://c.example/"}), None));
        assert_eq!(urls(&l), ["https://z.example", "https://c.example/"]);
        assert_eq!((l[1]["t"].as_str(), l[1]["sp"].as_u64()), (Some("Both"), Some(2)));
        assert!(!edit(&mut l, &json!({"u": "https://gone.example/", "t": "x"}), None));
        assert!(!edit(&mut l, &json!({"u": "https://z.example", "t": "x", "nu": "two words"}), None));
        assert_eq!(l[0]["t"], "z.example");
    }

    /// Favorites separate for each space: the same page may be in several of them, each with its own name.
    #[test]
    fn each_space_has_its_own() {
        let page = "https://a.example/";
        let mut l = list(); // a.example is in Main (no space written)
        assert!(here(&l[0], None) && here(&l[0], Some(0)) && !here(&l[0], Some(2)) && here(&l[1], Some(2)));
        assert!(add(&mut l, &json!({"u": page, "t": "Mine", "sp": 2}), true));
        assert_eq!((l.len(), l[0]["t"].as_str(), l[3]["sp"].as_u64()), (4, Some("A"), Some(2)), "Main's stays as it was");
        assert!(add(&mut l, &json!({"u": page, "t": "Again", "sp": 2}), true) && l.len() == 4);
        // renamed, moved to another address: only the one shown
        assert!(edit(&mut l, &json!({"u": page, "t": "Two"}), Some(2)));
        assert_eq!((l[0]["t"].as_str(), l[3]["t"].as_str()), (Some("A"), Some("Two")));
        assert!(edit(&mut l, &json!({"u": page, "t": "Two", "nu": "https://c.example/"}), Some(2)));
        assert_eq!(urls(&l), [page, "https://b.example/x", "https://c.example/", "https://c.example/"], "Main keeps its own");
        assert!(!edit(&mut l, &json!({"u": page, "t": "x"}), Some(2)));
        // dropped before the one it was dropped on, not before the same page of another space
        let mut m = l.clone();
        assert!(place(&mut m, 1, 3, false));
        assert_eq!(m.iter().map(space_of).collect::<Vec<_>>(), [0, 0, 2, 2]);
        assert_eq!(m[3]["u"], "https://b.example/x");
        // the space is deleted: once in Main
        to_main(&mut l, 2);
        assert_eq!(urls(&l), [page, "https://b.example/x", "https://c.example/"]);
        assert!(l.iter().all(|b| space_of(b) == 0) && l[2]["t"] == "C");
        // shared by all: one address, one favorite
        assert!(add(&mut l, &json!({"u": page, "t": "Shared", "sp": 5}), false) && l.len() == 3);
    }
}
