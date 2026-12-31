//! New versions of the extensions taken from the Chrome Web Store: WebView2 never updates an extension by itself.
//! Asked for in Settings › Extensions (« Check now »), or once a day when `extUpd` is on (off by default).
//!
//! The store is asked with the ids and versions of these extensions only, at the address they were installed from. A new
//! version waits in `extensions\<id>.next`, checked (the hash the store gives, a newer version of the same extension), and
//! takes its place at the next start, before WebView2 opens the profile: same folder, so the same id, settings and
//! on/off state. One that asks for more than the installed one is not prepared: the person is asked, as for a new one.
use super::*;
use std::path::Path;

const DAY: u64 = 86_400_000;

/// Where the store answers. Test builds: a fake store on this PC only.
fn store() -> String {
    #[cfg(feature = "test-hook")]
    if let Ok(u) = std::env::var("PLUME_EXT_STORE_URL")
        && u.starts_with("http://127.0.0.1:")
    {
        return u;
    }
    "https://clients2.google.com/service/update2/crx".into()
}

/// The version of the engine as the store reads it: it only gives what this version can run. (The builds of Edge and of
/// Chrome have other numbers: the first one is the same.)
fn engine() -> &'static str {
    static V: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    V.get_or_init(|| engine_of(&wry::webview_version().unwrap_or_default()))
}

fn engine_of(v: &str) -> String {
    let major = v.split('.').next().and_then(|n| n.parse::<u32>().ok()).filter(|n| *n >= 100).unwrap_or(140);
    format!("{major}.0.9999.0")
}

/// The address of the file of an extension.
pub fn crx_url(id: &str) -> String {
    format!("{}?response=redirect&prodversion={}&acceptformat=crx2,crx3&x=id%3D{id}%26installsource%3Dondemand%26uc", store(), engine())
}

fn ask_url(list: &[(String, String)]) -> String {
    let x: String = list.iter().map(|(id, v)| format!("&x=id%3D{id}%26v%3D{v}%26uc")).collect();
    format!("{}?response=updatecheck&prodversion={}&acceptformat=crx2,crx3{x}", store(), engine())
}

/// A version as the store writes them: numbers and dots.
fn plain(v: &str) -> bool {
    !v.is_empty() && v.len() < 40 && v.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

fn newer(a: &str, b: &str) -> bool {
    let n = |v: &str| {
        let mut l: Vec<u64> = v.split('.').map(|p| p.parse().unwrap_or(0)).collect();
        while l.last() == Some(&0) {
            l.pop();
        }
        l
    };
    n(a) > n(b)
}

/// What the store says: (id, version, SHA-256) of each extension that has a new version.
fn answer(xml: &str) -> Vec<(String, String, String)> {
    let attr =
        |tag: &str, name: &str| tag.split_once(&format!(" {name}=\"")).and_then(|(_, r)| r.split_once('"')).map(|(v, _)| v.to_string()).unwrap_or_default();
    xml.split("<app ")
        .skip(1)
        .filter_map(|app| {
            let app = format!(" {app}");
            let id = attr(app.split('>').next()?, "appid");
            let up = app.split_once("<updatecheck")?.1.split('>').next()?;
            let (v, sha) = (attr(up, "version"), attr(up, "hash_sha256"));
            (attr(up, "status") == "ok" && ext::store_id(&id).as_deref() == Some(&id) && plain(&v) && sha.len() == 64).then_some((id, v, sha))
        })
        .collect()
}

/// `new` may do or read something `old` may not.
fn wider(old: &Value, new: &Value) -> bool {
    let names = |m: &Value| -> Vec<String> {
        m["permissions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p.as_str())
            .filter(|p| !p.contains("://") && *p != "<all_urls>")
            .map(String::from)
            .collect()
    };
    let ((oa, oh), (na, nh)) = (guard::ext_hosts(old), guard::ext_hosts(new));
    let had = names(old);
    names(new).iter().any(|p| !had.contains(p)) || (na && !oa) || (!oa && nh.iter().any(|h| !oh.iter().any(|o| h == o || h.ends_with(&format!(".{o}")))))
}

#[derive(Debug, PartialEq)]
enum Got {
    /// waits for the next start
    Ready,
    /// it asks for more: the person decides
    Ask,
}

/// The downloaded file, checked and unpacked in `root\<id>.next`.
fn stage(root: &Path, id: &str, sha: &str, data: &[u8]) -> Res<Got> {
    if plume_update::sha256_hex(data) != sha.to_lowercase() {
        return Err("not the file of the store".into());
    }
    let part = ext::unpack(data, root, &format!("{id}.upd"))?;
    let (old, new) = (ext::manifest(&root.join(id)), ext::manifest(&part));
    // (another key would give it another id, without its settings)
    let same = new["key"] == old["key"] && newer(&str_of(&new["version"]), &str_of(&old["version"]));
    let next = root.join(format!("{id}.next"));
    let r = if !same {
        Err("not a newer version".into())
    } else if wider(&old, &new) {
        Ok(Got::Ask)
    } else {
        let _ = std::fs::remove_dir_all(&next);
        ext::settle(&part, &next, std::time::Duration::from_secs(5)).map(|_| Got::Ready).map_err(|e| e.to_string())
    };
    let _ = std::fs::remove_dir_all(&part);
    r
}

/// At start, after `ext::recover` and before WebView2: the versions that wait take the place of the installed ones.
pub fn apply_staged(root: &Path) {
    let Ok(rd) = std::fs::read_dir(root) else { return };
    let mut meta = Value::Null;
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.ends_with(".upd.part") {
            let _ = std::fs::remove_dir_all(e.path());
        }
        let Some(id) = n.strip_suffix(".next").filter(|s| ext::store_id(s).as_deref() == Some(*s)) else { continue };
        let (cur, old) = (root.join(id), root.join(format!("{id}.old")));
        // removed since, or installed again with a newer one: what waited goes
        let ver = |d: &Path| str_of(&ext::manifest(d)["version"]);
        if cur.join("manifest.json").is_file() && newer(&ver(&e.path()), &ver(&cur)) && std::fs::rename(&cur, &old).is_ok() {
            if std::fs::rename(e.path(), &cur).is_err() {
                let _ = std::fs::rename(&old, &cur);
                continue; // (a file in use: at the next start)
            }
            let _ = std::fs::remove_dir_all(&old);
            if meta.is_null() {
                meta = ext::load_meta(root);
            }
            // its icon, its window and its options page may be others
            let info = ext::manifest_info(&cur);
            for m in meta.as_object_mut().into_iter().flat_map(|o| o.values_mut()).filter(|m| m["dir"].as_str().map(Path::new) == Some(cur.as_path())) {
                for (k, v) in info.as_object().into_iter().flatten() {
                    m[k] = v.clone();
                }
            }
        }
        let _ = std::fs::remove_dir_all(e.path());
    }
    if !meta.is_null() {
        store::write(&root.join("meta.json"), meta.to_string().as_bytes());
    }
}

/// Where a check is, for the page of the extensions.
#[derive(Default)]
pub struct Check {
    busy: bool,
    ready: Vec<String>,
    pub ask: Vec<String>,
    /// how the last one ended: "" (none yet), "ok", "err"
    end: &'static str,
}

impl App {
    pub fn extupd_ui(&self) -> Value {
        let c = &self.ext_upd;
        json!({"busy": c.busy, "ready": c.ready, "ask": c.ask, "end": c.end})
    }

    /// Every minute: the daily check, when it is on.
    pub fn extupd_tick(&mut self) {
        let last = self.cfg["extUpdAt"].as_u64().unwrap_or(0);
        if self.cfg["extUpd"] == true && self.cfg["onboarded"] == true && now_ms().abs_diff(last) > DAY {
            self.extupd_check();
        }
    }

    /// Asks the store and prepares what it has. The end comes back to the interface with the list (`push_exts`).
    pub fn extupd_check(&mut self) {
        if self.ext_upd.busy || !self.ext_on {
            return;
        }
        self.cfg["extUpdAt"] = json!(now_ms());
        let root = self.ext_dir.clone();
        // what came from the store, still where it was put (the uBlock Origin Lite that Plume adds has its own way, ubol.rs)
        let list: Vec<(String, String)> = self
            .ext_meta
            .as_object()
            .into_iter()
            .flat_map(|o| o.values())
            .filter(|m| m["auto"] != true)
            .filter_map(|m| m["store"].as_str().filter(|s| ext::store_id(s).as_deref() == Some(*s)))
            .map(|id| (id.to_string(), str_of(&ext::manifest(&root.join(id))["version"])))
            .filter(|(_, v)| plain(v))
            .collect();
        if list.is_empty() {
            self.ext_upd = Check { end: "ok", ..Default::default() };
            return self.push_exts();
        }
        self.ext_upd.busy = true;
        self.push_exts();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let mut c = Check { end: "ok", ..Default::default() };
            match plume_update::http_get(&ask_url(&list)) {
                Ok(xml) => {
                    for (id, v, sha) in answer(&String::from_utf8_lossy(&xml)) {
                        if !list.iter().any(|(i, had)| *i == id && newer(&v, had)) {
                            continue;
                        }
                        // (already there from an earlier check)
                        let waits = ext::manifest(&root.join(format!("{id}.next")))["version"] == v.as_str();
                        match if waits { Ok(Got::Ready) } else { plume_update::http_get(&crx_url(&id)).and_then(|d| stage(&root, &id, &sha, &d)) } {
                            Ok(Got::Ready) => c.ready.push(id),
                            Ok(Got::Ask) => c.ask.push(id),
                            Err(_) => c.end = "err",
                        }
                    }
                }
                Err(_) => c.end = "err",
            }
            let _ = proxy.send_event(Ev::Do(Box::new(move |app: &mut App| {
                app.ext_upd = c;
                app.push_exts();
            })));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "eimadpbcbfnmbkopoojfekhnkhdbieeh";

    #[test]
    fn versions() {
        assert!(newer("1.10", "1.9.9") && newer("2", "1.99") && newer("1.0.0.1", "1"));
        assert!(!newer("1.0", "1") && !newer("1.9", "1.10") && !newer("", "0"));
        assert!(plain("4.9.135") && !plain("") && !plain("1&x=2") && !plain("1.0-beta"));
        // the store is asked for what this engine runs, not for what a Chrome of 2025 ran
        assert_eq!((engine_of("159.0.3650.80"), engine_of("")), ("159.0.9999.0".into(), "140.0.9999.0".into()));
        assert!(crx_url(ID).contains(&format!("&prodversion={}&", engine())));
        assert!(ask_url(&[(ID.into(), "1.2".into())]).ends_with(&format!("&x=id%3D{ID}%26v%3D1.2%26uc")));
    }

    #[test]
    fn what_the_store_answers() {
        let sha = "0b".repeat(32);
        let xml = format!(
            r#"<?xml version="1.0"?><gupdate protocol="2.0"><daystart elapsed_days="1"/><app appid="{ID}" cohort="1::" cohortname="" status="ok"><updatecheck _esbAllowlist="true" codebase="https://x/{ID}.crx" fp="1.0" hash_sha256="{sha}" protected="0" size="9" status="ok" version="4.9.135"/></app><app appid="ddkjiahejlhfcafbddmgiahcphecmpfh" status="ok"><updatecheck status="noupdate"/></app><app appid="aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" status="error-unknownApplication"/></gupdate>"#
        );
        assert_eq!(answer(&xml), [(ID.to_string(), "4.9.135".to_string(), sha.clone())]);
        for bad in ["", "<app ", "<app appid=\"", &xml.replace("4.9.135", "../x"), &xml.replace(&sha, "00"), &xml.replace(ID, "x")] {
            assert!(answer(bad).is_empty(), "{bad}");
        }
    }

    #[test]
    fn more_rights_are_asked() {
        let m = |p: Value, h: Value| json!({"permissions": p, "host_permissions": h});
        let old = m(json!(["storage", "https://a.example/*"]), json!([]));
        assert!(!wider(&old, &m(json!(["storage"]), json!(["https://a.example/x"]))));
        assert!(!wider(&old, &m(json!([]), json!(["https://sub.a.example/*"]))));
        assert!(wider(&old, &m(json!(["storage", "tabs"]), json!([]))));
        assert!(wider(&old, &m(json!(["storage"]), json!(["https://b.example/*"]))));
        assert!(wider(&old, &m(json!(["storage"]), json!(["<all_urls>"]))));
        assert!(!wider(&m(json!([]), json!(["<all_urls>"])), &m(json!([]), json!(["*://*/*", "https://b.example/*"]))));
    }

    /// A zip with one stored file `manifest.json`.
    fn zip(manifest: &str) -> Vec<u8> {
        let (name, d) = (b"manifest.json", manifest.as_bytes());
        let mut crc = !0u32;
        for b in d {
            crc ^= *b as u32;
            for _ in 0..8 {
                crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        let mid: Vec<u8> = [
            &20u16.to_le_bytes()[..],
            &[0; 8],
            &(!crc).to_le_bytes(),
            &(d.len() as u32).to_le_bytes(),
            &(d.len() as u32).to_le_bytes(),
            &(name.len() as u16).to_le_bytes(),
            &[0; 2],
        ]
        .concat();
        let local: Vec<u8> = [&b"PK\x03\x04"[..], &mid, name, d].concat();
        let dir: Vec<u8> = [&b"PK\x01\x02"[..], &[20, 0], &mid, &[0; 14], name].concat();
        let end: Vec<u8> =
            [&b"PK\x05\x06"[..], &[0; 4], &[1, 0, 1, 0], &(dir.len() as u32).to_le_bytes(), &(local.len() as u32).to_le_bytes(), &[0; 2]].concat();
        [local, dir, end].concat()
    }

    #[test]
    fn a_new_version_waits_then_takes_the_place() {
        let root = std::env::temp_dir().join(format!("plume-extupd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(ID)).unwrap();
        let text = |v: &str, p: &str| format!(r#"{{"manifest_version":3,"name":"T","version":"{v}","permissions":[{p}]}}"#);
        std::fs::write(root.join(ID).join("manifest.json"), text("1.0", "\"storage\"")).unwrap();
        std::fs::write(root.join("meta.json"), json!({"abc": {"dir": root.join(ID), "store": ID, "popup": "old.html"}}).to_string()).unwrap();
        let put = |m: &str| {
            let z = zip(m);
            stage(&root, ID, &plume_update::sha256_hex(&z), &z)
        };
        let ver = |d: &str| str_of(&ext::manifest(&root.join(d))["version"]);
        assert!(stage(&root, ID, &"0".repeat(64), &zip(&text("2.0", ""))).is_err(), "another file than the store's");
        for (m, why) in [(text("1.0", ""), "the same"), (text("0.9", ""), "older"), (r#"{"version":"3.0","key":"AAAA"}"#.into(), "another key")] {
            assert_eq!(put(&m), Err("not a newer version".into()), "{why}");
        }
        assert_eq!(put(&text("2.0", "\"storage\",\"tabs\"")), Ok(Got::Ask));
        assert!(!root.join(format!("{ID}.next")).exists() && !root.join(format!("{ID}.upd.part")).exists());
        assert_eq!(put(&text("2.0", "\"storage\"")), Ok(Got::Ready));
        assert_eq!((ver(ID), ver(&format!("{ID}.next"))), ("1.0".into(), "2.0".into()), "nothing moves while the engine runs");
        // a download cut short, then the next start
        std::fs::create_dir_all(root.join(format!("{ID}.upd.part"))).unwrap();
        ext::recover(&root);
        apply_staged(&root);
        assert_eq!(ver(ID), "2.0");
        assert_eq!(ext::load_meta(&root)["abc"]["popup"], "");
        assert_eq!(std::fs::read_dir(&root).unwrap().filter(|e| e.as_ref().unwrap().path().is_dir()).count(), 1);
        // removed while a version waited: nothing comes back
        assert_eq!(put(&text("3.0", "\"storage\"")), Ok(Got::Ready));
        std::fs::remove_dir_all(root.join(ID)).unwrap();
        apply_staged(&root);
        assert!(!root.join(ID).exists() && !root.join(format!("{ID}.next")).exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
