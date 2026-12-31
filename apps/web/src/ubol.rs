//! uBlock Origin Lite by default (2.0.0).
//!
//! Once per profile, Plume Web adds uBlock Origin Lite (uBOL, by Raymond Hill, GPL-3.0) in the background after the
//! first window shows. Where it comes from: the project's own GitHub release (github.com/uBlockOrigin/uBOL-home),
//! one version pinned here with the SHA-256 of its file. The file is checked against that hash before anything is
//! unpacked or loaded; any other file is refused. Plume already talks to github.com for its own updates, so no new
//! party learns anything; the Chrome Web Store (Google) is not asked.
//!
//! Who never gets it: a profile that already has it or another ad blocker extension, a profile with extensions
//! switched off (Ultra-light mode), and anybody who removes or switches it off afterwards (the decision is written in
//! `extensions/ubol.json` and never taken again).
//!
//! Updates: nothing updates extensions by itself in Plume Web (WebView2 does not update an unpacked extension, and
//! component updates are off). When a Plume Web update moves the pin below, the copy Plume added (and only that copy,
//! still installed, enabled or not) gets the new version: downloaded and checked in the background, swapped in at the
//! next start, before WebView2 loads it (same folder, so the same id, settings and on/off state).
use crate::{App, Ev, ext};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use webview2_com::ProfileAddBrowserExtensionCompletedHandler;
use windows::core::{HSTRING, PWSTR};
use wry::WebViewBuilderExtWindows;

/// uBOL's id in the Chrome Web Store (the "Recommended" row of Settings › Extensions).
pub const STORE_ID: &str = "ddkjiahejlhfcafbddmgiahcphecmpfh";
/// The pinned release (github.com/uBlockOrigin/uBOL-home/releases), its Chromium file and that file's SHA-256 (the
/// value GitHub publishes for the asset, checked again by downloading it).
const VERSION: &str = "2026.1214.1444";
const SHA256: &str = "44d797ceb216896ee5bc61534f04fea7c147ab64b6fc216883499e92000c8fda";
/// Folder in `extensions\` (WebView2 gives an unpacked extension an id made from its path: it must not change).
pub const FOLDER: &str = "ubol-lite";

/// What to download and how to check it.
pub struct Pin {
    pub ver: String,
    pub url: String,
    pub sha: String,
}

pub fn pin() -> Pin {
    let real = Pin {
        ver: VERSION.into(),
        url: format!("https://github.com/uBlockOrigin/uBOL-home/releases/download/{VERSION}/uBOLite_{VERSION}.chromium.zip"),
        sha: SHA256.into(),
    };
    // test builds only: a fake release on this PC (127.0.0.1 / localhost, nothing else)
    #[cfg(feature = "test-hook")]
    if let Ok(url) = std::env::var("PLUME_UBOL_URL")
        && (url.starts_with("http://127.0.0.1:") || url.starts_with("http://localhost:"))
    {
        return Pin { ver: std::env::var("PLUME_UBOL_VER").unwrap_or(real.ver), url, sha: std::env::var("PLUME_UBOL_SHA").unwrap_or(real.sha).to_lowercase() };
    }
    real
}

/// An extension already in the profile: WebView2 id, its folder (the store id for store installs), its name.
pub struct Installed {
    pub id: String,
    pub folder: String,
    pub name: String,
}

/// Store ids of the well-known ad blockers (uBO, uBOL, AdGuard, Adblock Plus, AdBlock, Ghostery).
const BLOCKER_IDS: &[&str] = &[
    "cjpalhdlnbpafiamejdnhcphjbkeiagm",
    STORE_ID,
    "bgnkhhnnamicmpeenaelnjfhikgbkllg",
    "cfhdojbkjhnklbpkdaibdccddilifddb",
    "gighmmpiobklfepjocnamgkkbiglidom",
    "mlomiejdfkolichcflejclcbmpeaniij",
];

/// Is this extension an ad blocker? (its store id, or a name that says so)
pub fn is_blocker(e: &Installed) -> bool {
    let n = e.name.to_lowercase();
    BLOCKER_IDS.contains(&e.folder.as_str())
        || e.folder == FOLDER
        || ["ublock", "adblock", "ad block", "adguard", "ghostery", "ad blocker"].iter().any(|k| n.contains(k))
}

#[derive(Debug, PartialEq)]
pub enum Plan {
    /// not yet (first start: the person is still choosing a mode)
    Wait,
    /// never: the reason is written once and nothing more happens
    Skip(&'static str),
    Install,
    /// the copy Plume added is at an older pin: stage the new version
    Update,
}

/// The decision, from the saved state, extensions on at start (`ext_on`) and now (`cfg.ext`), and what is installed.
pub fn plan(st: &Value, ext_on: bool, cfg: &Value, installed: &[Installed], pin_v: &str) -> Plan {
    if st["done"] == true {
        let ours = st["auto"] == true && st["id"].as_str().is_some_and(|id| installed.iter().any(|e| e.id == id));
        return if ours && ext_on && st["v"] != pin_v && st["next"] != pin_v { Plan::Update } else { Plan::Skip("done") };
    }
    if cfg["ext"] == false {
        return Plan::Skip("extensions-off");
    }
    if !ext_on {
        return Plan::Wait; // switched back on, waiting for the restart that applies it
    }
    if cfg["onboarded"] != true {
        return Plan::Wait;
    }
    if installed.iter().any(is_blocker) {
        return Plan::Skip("has-blocker");
    }
    Plan::Install
}

/// Seconds before the next try after `fails` failures in a row (quiet: offline, GitHub down, a damaged file).
pub fn retry_after(fails: u32) -> u64 {
    #[cfg(feature = "test-hook")]
    if let Some(s) = std::env::var("PLUME_UBOL_RETRY_S").ok().and_then(|s| s.parse().ok()) {
        return s;
    }
    [60, 300, 900].get(fails.saturating_sub(1) as usize).copied().unwrap_or(3600)
}

pub fn load(root: &Path) -> Value {
    crate::store::json(&root.join("ubol.json")).good().filter(Value::is_object).unwrap_or(json!({}))
}

pub fn store(root: &Path, st: &Value) {
    let _ = fs::create_dir_all(root);
    crate::store::write(&root.join("ubol.json"), st.to_string().as_bytes());
}

/// The file is the pinned one (SHA-256), or it is refused.
pub fn check(data: &[u8], sha: &str) -> Result<(), String> {
    let got = plume_update::sha256_hex(data);
    if got != sha.to_lowercase() { Err(format!("uBOL: SHA-256 mismatch ({got})")) } else { Ok(()) }
}

/// Downloads the pinned file, checks it, unpacks it into `root/<into>` (through a `.part` folder: a cut never leaves
/// half an extension in place).
pub fn fetch(pin: &Pin, root: &Path, into: &str) -> Result<PathBuf, String> {
    let data = plume_update::http_get(&pin.url)?;
    check(&data, &pin.sha)?;
    let part = root.join(format!("{into}.part"));
    let _ = fs::remove_dir_all(&part);
    let unpacked = ext::unzip(&data, &part).and_then(|_| {
        let m = ext::manifest(&part);
        if m["manifest_version"].as_u64() != Some(3) || m["version"] != pin.ver.as_str() { Err("uBOL: unexpected manifest".to_string()) } else { Ok(()) }
    });
    if let Err(e) = unpacked {
        let _ = fs::remove_dir_all(&part);
        return Err(e);
    }
    let dir = root.join(into);
    let _ = fs::remove_dir_all(&dir);
    ext::settle(&part, &dir, std::time::Duration::from_secs(5)).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// At start, before WebView2 opens the profile: a staged update replaces the copy Plume added, if it is still there.
pub fn apply_staged(root: &Path) {
    let mut st = load(root);
    let Some(v) = st["next"].as_str().map(String::from) else { return };
    let (cur, next, old) = (root.join(FOLDER), root.join(format!("{FOLDER}.next")), root.join(format!("{FOLDER}.old")));
    let meta = ext::load_meta(root);
    // stopped between the two renames below last time: the copy that worked comes back first
    if !cur.exists() && old.exists() {
        let _ = fs::rename(&old, &cur);
    }
    let ours = st["id"].as_str().is_some_and(|id| meta[id]["dir"].as_str().map(Path::new) == Some(cur.as_path()));
    if ours && next.join("manifest.json").is_file() {
        let _ = fs::remove_dir_all(&old);
        if fs::rename(&cur, &old).is_ok() {
            if fs::rename(&next, &cur).is_ok() {
                st["v"] = json!(v);
                let _ = fs::remove_dir_all(&old);
            } else {
                let _ = fs::rename(&old, &cur);
            }
        }
    }
    let _ = fs::remove_dir_all(&next);
    if let Some(o) = st.as_object_mut() {
        o.remove("next");
    }
    store(root, &st);
}

/// The uBOL that Plume added has another id on this PC, or is there no more: then it is added again, as in a new
/// profile (the person did not remove it: `ext-remove` takes it out of `meta.json`). Returns true if `st` changed.
fn renamed(st: &mut Value, old: &str, new: Option<&str>) -> bool {
    if st["id"] != old || new == Some(old) {
        return false;
    }
    match new {
        Some(id) => st["id"] = json!(id),
        None => *st = json!({}),
    }
    true
}

/// The host name uBOL keys its per-site mode on: Plume's site key (`import::host_of`, "www." already gone) without
/// its port. Nothing for an empty or odd key.
pub fn site_host(h: &str) -> Option<String> {
    let h = if h.starts_with('[') { h.split_inclusive(']').next().unwrap_or("") } else { h.split(':').next().unwrap_or("") };
    (!h.is_empty() && h.bytes().all(|b| b.is_ascii_alphanumeric() || b".-[]:".contains(&b))).then(|| h.to_ascii_lowercase())
}

/// What was added to a list, and what left it.
fn changes(was: &[String], now: &[String]) -> (Vec<String>, Vec<String>) {
    let but = |a: &[String], b: &[String]| a.iter().filter(|h| !b.contains(h)).cloned().collect();
    (but(now, was), but(was, now))
}

/// The script run in a hidden page of uBOL: the same messages its own window sends ("setFilteringMode": 0 = no
/// filtering on that site; its default level again for the sites given back). Then the page title says it is done.
pub fn sync_js(off: &[String], on: &[String]) -> String {
    format!(
        "(async()=>{{try{{const m=(o)=>chrome.runtime.sendMessage(o);const d=await m({{what:'getDefaultFilteringMode'}});\
         for(const h of {off})await m({{what:'setFilteringMode',hostname:h,level:0}});\
         for(const h of {on})await m({{what:'setFilteringMode',hostname:h,level:d}});}}catch(e){{}}document.title='{DONE}';}})()",
        off = json!(off),
        on = json!(on)
    )
}
const DONE: &str = "plume-ubol-done";

/// This session's run: one try at a time, and quiet retries; `note` = the one-time note is still to be seen;
/// `views` = hidden uBOL pages passing on the shield's per-site choices (each dropped when done).
pub struct Run {
    busy: bool,
    fails: u32,
    waiting: bool,
    note: bool,
    views: Vec<(u64, wry::WebView)>,
    next: u64,
    /// The tab to load again once uBOL knows of the shield just switched on its site (`App::ubol_follow` takes it).
    pub reload: Option<u32>,
}

impl Run {
    pub fn new(root: &Path) -> Run {
        Run { busy: false, fails: 0, waiting: false, note: load(root)["note"] == true, views: vec![], next: 0, reload: None }
    }
}

impl App {
    fn ubol_installed(&self) -> Vec<Installed> {
        let Some(m) = self.ext_meta.as_object() else { return vec![] };
        m.iter()
            .map(|(id, e)| {
                let dir = PathBuf::from(e["dir"].as_str().unwrap_or(""));
                let folder =
                    e["store"].as_str().map(String::from).unwrap_or_else(|| dir.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default());
                let folder = if e["auto"] == true { FOLDER.to_string() } else { folder };
                Installed { id: id.clone(), folder, name: ext::manifest_name(&dir, &ext::manifest(&dir)) }
            })
            .collect()
    }

    /// Called when a window is ready, after the first-start choices and when a retry is due. Never shows an error.
    pub fn ubol_tick(&mut self) {
        if self.ubol_run.busy || self.ubol_run.waiting {
            return;
        }
        let pin = pin();
        let st = load(&self.ext_dir);
        match plan(&st, self.ext_on, &self.cfg, &self.ubol_installed(), &pin.ver) {
            Plan::Wait => {}
            Plan::Skip("done") => {}
            Plan::Skip(why) => store(&self.ext_dir, &json!({"done": true, "auto": false, "why": why})),
            p @ (Plan::Install | Plan::Update) => {
                self.ubol_run.busy = true;
                let (proxy, root, update) = (self.proxy.clone(), self.ext_dir.clone(), p == Plan::Update);
                std::thread::spawn(move || {
                    // after the first window: the start and the first page come first
                    std::thread::sleep(Duration::from_secs(3));
                    let into = if update { format!("{FOLDER}.next") } else { FOLDER.to_string() };
                    let r = fetch(&pin, &root, &into);
                    let _ = proxy.send_event(Ev::Do(Box::new(move |app: &mut App| app.ubol_fetched(r, update, pin.ver))));
                });
            }
        }
    }

    fn ubol_retry(&mut self) {
        self.ubol_run.busy = false;
        self.ubol_run.fails += 1;
        self.ubol_run.waiting = true;
        let (proxy, s) = (self.proxy.clone(), retry_after(self.ubol_run.fails));
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(s));
            let _ = proxy.send_event(Ev::Do(Box::new(|app: &mut App| {
                app.ubol_run.waiting = false;
                app.ubol_tick();
            })));
        });
    }

    fn ubol_fetched(&mut self, r: Result<PathBuf, String>, update: bool, ver: String) {
        let dir = match r {
            Ok(d) => d,
            Err(_) => return self.ubol_retry(),
        };
        if update {
            self.ubol_run.busy = false;
            let mut st = load(&self.ext_dir);
            st["next"] = json!(ver);
            store(&self.ext_dir, &st);
            return;
        }
        // things may have changed during the download (extensions switched off, another blocker added)
        let st = load(&self.ext_dir);
        if plan(&st, self.ext_on, &self.cfg, &self.ubol_installed(), &ver) != Plan::Install {
            self.ubol_run.busy = false;
            let _ = fs::remove_dir_all(&dir);
            return self.ubol_tick();
        }
        let Some(p7) = self.profile7() else { return self.ubol_retry() };
        let p = self.proxy.clone();
        let d2 = dir.clone();
        let res = unsafe {
            p7.AddBrowserExtension(
                &HSTRING::from(dir.as_path()),
                &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |res, e| {
                    let out = match (res, e) {
                        (Ok(()), Some(e)) => {
                            let mut id = PWSTR::null();
                            e.Id(&mut id)?;
                            Ok(webview2_com::take_pwstr(id))
                        }
                        (r, _) => Err(format!("{:?}", r.err())),
                    };
                    let (d, v) = (d2.clone(), ver.clone());
                    let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| app.ubol_added(out, d, v))));
                    Ok(())
                })),
            )
        };
        if res.is_err() {
            let _ = fs::remove_dir_all(&dir);
            self.ubol_retry();
        }
    }

    fn ubol_added(&mut self, r: Result<String, String>, dir: PathBuf, ver: String) {
        let Ok(id) = r else {
            let _ = fs::remove_dir_all(&dir);
            return self.ubol_retry();
        };
        self.ubol_run.busy = false;
        let mut m = ext::manifest_info(&dir);
        m["dir"] = json!(dir);
        m["store"] = json!(STORE_ID);
        m["auto"] = json!(true);
        self.ext_gone.retain(|g| *g != id);
        self.ext_meta[&id] = m;
        self.save_ext_meta();
        self.ubol_allow(&id);
        store(&self.ext_dir, &json!({"done": true, "auto": true, "id": id, "v": ver, "note": true}));
        self.ubol_run.note = true;
        // a container opened earlier in this session gets it at its next opening (as for any new extension)
        self.refresh_exts();
        self.push();
    }

    /// Sites where the person already turned Plume's shield off stay unblocked.
    fn ubol_allow(&mut self, id: &str) {
        let allow: Vec<String> = self.cfg["allow"].as_array().map(|a| a.iter().filter_map(|h| h.as_str().map(String::from)).collect()).unwrap_or_default();
        self.ubol_sites(id, &allow, &[], None);
    }

    /// An extension brought from another PC has its id of this one, or could not come (`App::ext_renamed`).
    pub fn ubol_renamed(&mut self, old: &str, new: Option<&str>) {
        let mut st = load(&self.ext_dir);
        if st["id"] != old {
            return;
        }
        if renamed(&mut st, old, new) {
            store(&self.ext_dir, &st);
        }
        // (its own list of sites stayed on the other PC)
        if let Some(id) = new.filter(|id| self.ext_meta[*id]["on"] != false) {
            self.ubol_allow(id);
        }
    }

    /// uBOL's id when it is in this profile and on (added by Plume or from the store).
    fn ubol_on(&self) -> Option<String> {
        self.exts.iter().find(|e| e["on"] == true && e["store"] == STORE_ID).and_then(|e| e["id"].as_str().map(String::from))
    }

    /// The sites where Plume's shield is off were `was` and are `now`, wherever it was changed: uBOL follows (paused on
    /// the new ones, back to its default on the others), then `Run::reload` is loaded again. Left in place when uBOL is
    /// not there, or off: the caller does it at once.
    pub fn ubol_follow(&mut self, was: &[String], now: &[String]) {
        let (off, on) = changes(was, now);
        let tab = self.ubol_run.reload;
        if let Some(id) = self.ubol_on()
            && self.ubol_sites(&id, &off, &on, tab)
        {
            self.ubol_run.reload = None;
        }
    }

    fn ubol_sites(&mut self, id: &str, off: &[String], on: &[String], reload: Option<u32>) -> bool {
        let hosts = |l: &[String]| l.iter().filter_map(|h| site_host(h)).collect::<Vec<_>>();
        let (off, on) = (hosts(off), hosts(on));
        if off.is_empty() && on.is_empty() {
            return false;
        }
        self.ubol_run.next += 1;
        let (key, p) = (self.ubol_run.next, self.proxy.clone());
        let done = move |app: &mut App| {
            let before = app.ubol_run.views.len();
            app.ubol_run.views.retain(|v| v.0 != key);
            if app.ubol_run.views.len() < before
                && let Some(i) = reload.and_then(|t| app.idx(t))
                && let Some(v) = &app.tabs[i].view
            {
                let _ = v.reload();
            }
        };
        let rect = wry::Rect { position: tao::dpi::PhysicalPosition::new(0, 0).into(), size: tao::dpi::PhysicalSize::new(1u32, 1u32).into() };
        let p2 = p.clone();
        let v = wry::WebViewBuilder::new()
            .with_environment(self.env.clone())
            .with_url(format!("chrome-extension://{id}/popup.html"))
            .with_bounds(rect)
            .with_visible(false)
            .with_initialization_script(sync_js(&off, &on))
            .with_document_title_changed_handler(move |t| {
                if t == DONE {
                    let _ = p2.send_event(Ev::Do(Box::new(done)));
                }
            })
            .build_as_child(&self.window);
        let Ok(v) = v else { return false };
        self.ubol_run.views.push((key, v));
        // never stuck: dropped (and the tab reloaded) after a few seconds anyway
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(5));
            let _ = p.send_event(Ev::Do(Box::new(done)));
        });
        true
    }

    /// For the interface: show the one-time note? and the id of uBOL when it is installed and on (shield menu).
    pub fn ubol_ui(&self) -> Value {
        let note = self.ubol_run.note;
        json!({"note": note, "on": self.ubol_on()})
    }

    /// The note was seen (closed, or its button used): never again.
    pub fn ubol_seen(&mut self) {
        self.ubol_run.note = false;
        let mut st = load(&self.ext_dir);
        if st["note"] == true {
            st["note"] = json!(false);
            store(&self.ext_dir, &st);
        }
        self.push();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inst(id: &str, folder: &str, name: &str) -> Installed {
        Installed { id: id.into(), folder: folder.into(), name: name.into() }
    }
    fn cfg() -> Value {
        json!({"ext": true, "onboarded": true})
    }

    #[test]
    fn new_and_existing_profiles_get_it_once() {
        assert_eq!(plan(&json!({}), true, &cfg(), &[], VERSION), Plan::Install);
        // other extensions that are not ad blockers do not count
        assert_eq!(plan(&json!({}), true, &cfg(), &[inst("a", "eimadpbcbfnmbkopoojfekhnkhdbieeh", "Dark Reader")], VERSION), Plan::Install);
        // first start: wait until the person has chosen a mode
        assert_eq!(plan(&json!({}), true, &json!({"ext": true, "onboarded": false}), &[], VERSION), Plan::Wait);
        // done once: never again (removed, or switched off: still listed but done)
        let done = json!({"done": true, "auto": true, "id": "x", "v": VERSION});
        assert_eq!(plan(&done, true, &cfg(), &[], VERSION), Plan::Skip("done"));
        assert_eq!(plan(&done, true, &cfg(), &[inst("x", FOLDER, "uBlock Origin Lite")], VERSION), Plan::Skip("done"));
    }

    #[test]
    fn only_what_changed_in_the_list_is_passed_on() {
        let l = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        assert_eq!(changes(&l("a.example b.example"), &l("b.example c.example")), (l("c.example"), l("a.example")));
        assert_eq!(changes(&l("a.example"), &l("a.example")), (vec![], vec![]));
        assert_eq!(changes(&l("a.example b.example"), &[]), (vec![], l("a.example b.example")), "the settings reset");
    }

    #[test]
    fn left_alone() {
        assert_eq!(plan(&json!({}), true, &json!({"ext": false, "onboarded": true}), &[], VERSION), Plan::Skip("extensions-off"));
        assert_eq!(plan(&json!({}), false, &json!({"ext": false, "onboarded": true}), &[], VERSION), Plan::Skip("extensions-off"));
        // switched on again but not restarted yet: wait for the restart
        assert_eq!(plan(&json!({}), false, &cfg(), &[], VERSION), Plan::Wait);
        for (folder, name) in [
            (STORE_ID, "uBlock Origin Lite"),
            ("cjpalhdlnbpafiamejdnhcphjbkeiagm", "uBlock Origin"),
            ("zzzz", "AdGuard AdBlocker"),
            ("yyyy", "Adblock Plus - free ad blocker"),
            ("xxxx", "Ghostery Tracker & Ad Blocker"),
        ] {
            assert_eq!(plan(&json!({}), true, &cfg(), &[inst("a", folder, name)], VERSION), Plan::Skip("has-blocker"), "{name}");
        }
    }

    #[test]
    fn a_moved_pin_updates_only_our_copy() {
        let old = json!({"done": true, "auto": true, "id": "x", "v": "2025.1.1"});
        let ours = [inst("x", FOLDER, "uBlock Origin Lite")];
        assert_eq!(plan(&old, true, &cfg(), &ours, VERSION), Plan::Update);
        // removed by the person: nothing
        assert_eq!(plan(&old, true, &cfg(), &[], VERSION), Plan::Skip("done"));
        // staged already, or not added by Plume, or extensions off: nothing
        let mut staged = old.clone();
        staged["next"] = json!(VERSION);
        assert_eq!(plan(&staged, true, &cfg(), &ours, VERSION), Plan::Skip("done"));
        let mut theirs = old.clone();
        theirs["auto"] = json!(false);
        assert_eq!(plan(&theirs, true, &cfg(), &ours, VERSION), Plan::Skip("done"));
        assert_eq!(plan(&old, false, &cfg(), &ours, VERSION), Plan::Skip("done"));
    }

    #[test]
    fn the_copy_of_another_pc_is_followed_or_added_again() {
        let mut st = json!({"done": true, "auto": true, "id": "x", "v": VERSION, "note": false});
        assert!(!renamed(&mut st, "other", None) && !renamed(&mut st, "other", Some("y")) && !renamed(&mut st, "x", Some("x")));
        assert!(renamed(&mut st, "x", Some("y")));
        assert_eq!(st, json!({"done": true, "auto": true, "id": "y", "v": VERSION, "note": false}));
        assert_eq!(plan(&st, true, &cfg(), &[inst("y", FOLDER, "uBlock Origin Lite")], VERSION), Plan::Skip("done"));
        // its folder did not come: added again
        assert!(renamed(&mut st, "y", None));
        assert_eq!(plan(&st, true, &cfg(), &[], VERSION), Plan::Install);
        // removed by the person, or never added: nothing names it, it does not come back
        let mut none = json!({"done": true, "auto": false, "why": "extensions-off"});
        assert!(!renamed(&mut none, "x", None) && none["done"] == true);
    }

    #[test]
    fn only_the_pinned_file_passes() {
        assert!(check(b"anything else", SHA256).is_err());
        assert!(check(b"abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad").is_ok());
        assert!(check(b"abc", "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD").is_ok());
        assert_eq!(pin().url, format!("https://github.com/uBlockOrigin/uBOL-home/releases/download/{VERSION}/uBOLite_{VERSION}.chromium.zip"));
    }

    #[test]
    fn shield_choices_reach_ubol_by_host_name() {
        assert_eq!(site_host("example.com").as_deref(), Some("example.com"));
        assert_eq!(site_host("plain.plume-test.example:9472").as_deref(), Some("plain.plume-test.example"));
        assert_eq!(site_host("[::1]:8080").as_deref(), Some("[::1]"));
        assert_eq!(site_host(""), None);
        assert_eq!(site_host("a'b.com"), None, "never a quote in the script");
        let js = sync_js(&["a.com".into()], &["b.org".into()]);
        assert!(js.contains(r#"for(const h of ["a.com"])await m({what:'setFilteringMode',hostname:h,level:0})"#), "{js}");
        assert!(js.contains(r#"for(const h of ["b.org"])await m({what:'setFilteringMode',hostname:h,level:d})"#), "{js}");
    }

    #[test]
    fn retries_slow_down() {
        if std::env::var("PLUME_UBOL_RETRY_S").is_ok() {
            return;
        }
        assert_eq!([1, 2, 3, 4, 9].map(retry_after), [60, 300, 900, 3600, 3600]);
    }

    #[test]
    fn staged_update_swaps_in_only_our_copy() {
        let root = std::env::temp_dir().join(format!("plume-ubol-stage-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (cur, next) = (root.join(FOLDER), root.join(format!("{FOLDER}.next")));
        fs::create_dir_all(&cur).unwrap();
        fs::create_dir_all(&next).unwrap();
        fs::write(cur.join("manifest.json"), r#"{"version":"1"}"#).unwrap();
        fs::write(next.join("manifest.json"), r#"{"version":"2"}"#).unwrap();
        fs::write(root.join("meta.json"), json!({"x": {"dir": cur}}).to_string()).unwrap();
        store(&root, &json!({"done": true, "auto": true, "id": "x", "v": "1", "next": "2"}));
        apply_staged(&root);
        assert_eq!(ext::manifest(&cur)["version"], "2");
        assert!(!next.exists());
        assert_eq!(load(&root)["v"], "2");
        assert!(load(&root).get("next").is_none());
        // removed in the meantime: the staged copy is thrown away, nothing comes back
        fs::create_dir_all(&next).unwrap();
        fs::write(next.join("manifest.json"), r#"{"version":"3"}"#).unwrap();
        fs::write(root.join("meta.json"), "{}").unwrap();
        let mut st = load(&root);
        st["next"] = json!("3");
        store(&root, &st);
        apply_staged(&root);
        assert_eq!(ext::manifest(&cur)["version"], "2");
        assert!(!next.exists());
        assert_eq!(load(&root)["v"], "2");
        let _ = fs::remove_dir_all(&root);
    }
}
