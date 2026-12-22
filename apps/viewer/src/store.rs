//! What Plume Viewer keeps between launches: %LOCALAPPDATA%\Plume\Viewer\viewer.json
//! (PLUME_VIEWER_DIR for tests). The permanent password is never stored: only the key derived from it, sealed by
//! Windows for this user (DPAPI).

use crate::crypto;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The relay that puts devices in touch (set at build time by PLUME_VIEWER_RELAY_URL); "relay" in viewer.json replaces it.
pub const RELAY: &str = match option_env!("PLUME_VIEWER_RELAY_URL") {
    Some(u) => u,
    None => "https://plume-viewer.sxhmacrypto.workers.dev",
};

/// A session that ended: which device, when it started (Unix seconds), how long it lasted, and whether it came with the
/// permanent password (else the one-time code).
#[derive(Clone, Debug, PartialEq)]
pub struct Past {
    pub name: String,
    pub at: u64,
    pub secs: u64,
    pub password: bool,
}

/// How many are kept.
const PAST: usize = 20;

pub struct Store {
    /// The 9-digit ID of this PC.
    pub id: String,
    /// Proves to the relay that this PC owns its ID (never shown).
    pub token: String,
    /// Salt of the permanent password, and its key sealed by DPAPI (hex). Empty: no permanent password.
    pub pw_salt: String,
    pub pw_sealed: String,
    /// Starts with Windows, in the background (needed to reach the PC with its password).
    pub autostart: bool,
    pub relay: String,
    /// Until when (Unix seconds) the permanent password needs the person at the PC to accept (`gate::PW_BUDGET`).
    pub guard_until: u64,
    /// A device connected once already: the three steps are not shown by themselves any more.
    pub used: bool,
    /// The last sessions, oldest first. Only on this PC.
    pub history: Vec<Past>,
    /// A connected device may read and replace the copied text without the PC asking first.
    pub clipboard: bool,
    /// The last save failed (disk full, file held by another program): to be tried again.
    pub unsaved: bool,
    /// The file is there but could not be read: this launch goes on with a passing ID, and writes nothing over it.
    held: bool,
}

/// What the file holds. "Not there" is the only answer that means a first start: a file that cannot be read for a moment
/// (an antivirus, a backup) is asked again, and a damaged one is put aside, not thrown away.
enum Read {
    Missing,
    Found(Value),
    Held,
}

fn read(path: &Path) -> Read {
    for turn in 0..10 {
        match std::fs::read(path) {
            Ok(b) => {
                if let Ok(v @ Value::Object(_)) = serde_json::from_slice(&b) {
                    return Read::Found(v);
                }
                let _ = std::fs::rename(path, path.with_extension("bad"));
                return Read::Missing;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Read::Missing,
            Err(_) if turn < 9 => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(_) => {}
        }
    }
    Read::Held
}

pub fn dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PLUME_VIEWER_DIR") {
        return PathBuf::from(d);
    }
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Plume").join("Viewer")
}

fn file() -> PathBuf {
    dir().join("viewer.json")
}

fn past(v: &Value) -> Option<Past> {
    Some(Past {
        name: v["name"].as_str()?.to_string(),
        at: v["at"].as_u64()?,
        secs: v["secs"].as_u64().unwrap_or(0),
        password: v["password"].as_bool().unwrap_or(false),
    })
}

impl Store {
    /// Keeps a session that ended.
    pub fn remember(&mut self, p: Past) {
        self.history.push(p);
        let n = self.history.len();
        self.history.drain(..n.saturating_sub(PAST));
        self.save();
    }

    pub fn load() -> Store {
        let (v, held) = match read(&file()) {
            Read::Found(v) => (v, false),
            Read::Missing => (Value::Null, false),
            Read::Held => (Value::Null, true),
        };
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let mut st = Store {
            id: s("id"),
            token: s("token"),
            pw_salt: s("pw_salt"),
            pw_sealed: s("pw_sealed"),
            autostart: v["autostart"].as_bool().unwrap_or(false),
            relay: s("relay"),
            guard_until: v["guard_until"].as_u64().unwrap_or(0),
            used: v["used"].as_bool().unwrap_or(false),
            history: v["history"].as_array().map(|l| l.iter().filter_map(past).collect()).unwrap_or_default(),
            clipboard: v["clipboard"].as_bool().unwrap_or(false),
            unsaved: false,
            held,
        };
        let fresh = st.id.len() != 9 || !st.id.bytes().all(|b| b.is_ascii_digit()) || st.token.len() < 32;
        if fresh {
            st.id = crypto::new_id();
            st.token = crypto::hex(&crypto::random(24));
            st.save();
        }
        st
    }

    /// Writes the file; false when it could not be (`unsaved` stays set until a later try works).
    pub fn save(&mut self) -> bool {
        self.unsaved = !self.held && !self.write();
        !self.held && !self.unsaved
    }

    /// The file could not be read at the start: whether it can be now (then `load` again).
    pub fn held(&self) -> bool {
        self.held
    }

    fn write(&self) -> bool {
        let v = json!({
            "id": self.id,
            "token": self.token,
            "pw_salt": self.pw_salt,
            "pw_sealed": self.pw_sealed,
            "autostart": self.autostart,
            "relay": self.relay,
            "guard_until": self.guard_until,
            "used": self.used,
            "clipboard": self.clipboard,
            "history": self.history.iter().map(|h| json!({ "name": h.name, "at": h.at, "secs": h.secs, "password": h.password })).collect::<Vec<_>>(),
        });
        let _ = std::fs::create_dir_all(dir());
        let tmp = file().with_extension("tmp");
        // on the disk before it replaces the file: a power cut right after must not leave an empty one (a new ID)
        let write = || -> std::io::Result<()> {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(serde_json::to_string_pretty(&v).unwrap_or_default().as_bytes())?;
            f.sync_all()
        };
        write().is_ok() && std::fs::rename(&tmp, file()).is_ok()
    }

    pub fn relay_url(&self) -> String {
        // tests point to a local relay; a published build only listens to viewer.json (a relay of one's own)
        let test = std::env::var("PLUME_VIEWER_RELAY").ok().filter(|u| cfg!(feature = "test-hook") && !u.is_empty());
        let u = test.unwrap_or_else(|| if self.relay.is_empty() { RELAY.to_string() } else { self.relay.clone() });
        u.trim_end_matches('/').to_string()
    }

    pub fn has_password(&self) -> bool {
        !self.pw_sealed.is_empty() && !self.pw_salt.is_empty()
    }

    /// The key of the permanent password (None: no password, or Windows cannot unseal it).
    pub fn password_key(&self) -> Option<Vec<u8>> {
        if !self.has_password() {
            return None;
        }
        crypto::unprotect(&crypto::unhex(&self.pw_sealed)?)
    }

    pub fn set_password(&mut self, password: Option<&str>) -> bool {
        match password {
            None => {
                self.pw_salt.clear();
                self.pw_sealed.clear();
            }
            Some(p) => {
                let salt = crypto::random(16);
                let key = crypto::password_key(p, &salt);
                let Some(sealed) = crypto::protect(&key) else { return false };
                self.pw_salt = crypto::hex(&salt);
                self.pw_sealed = crypto::hex(&sealed);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_is_read_back_and_a_damaged_one_is_left_out() {
        let ok = json!({ "name": "Pixel 9", "at": 1_760_000_000u64, "secs": 75, "password": true });
        assert_eq!(past(&ok), Some(Past { name: "Pixel 9".into(), at: 1_760_000_000, secs: 75, password: true }));
        // (a file of 1.9 has none of this; a line without a name or a date is not shown)
        assert_eq!(past(&json!({ "name": "Pixel 9" })), None);
        assert_eq!(past(&json!("x")), None);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_a_first_start() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = std::env::temp_dir().join("plume-next").join(format!("viewer-store-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("viewer.json");
        assert!(matches!(read(&f), Read::Missing));
        std::fs::write(&f, r#"{"id":"123456789"}"#).unwrap();
        assert!(matches!(read(&f), Read::Found(v) if v["id"] == "123456789"));
        // another program holds it: not "nothing there"
        let hold = std::fs::OpenOptions::new().read(true).write(true).share_mode(0).open(&f).unwrap();
        assert!(matches!(read(&f), Read::Held));
        drop(hold);
        // damaged: put aside, whole
        std::fs::write(&f, "{\"id\":").unwrap();
        assert!(matches!(read(&f), Read::Missing));
        assert_eq!(std::fs::read_to_string(d.join("viewer.bad")).unwrap(), "{\"id\":");
        let _ = std::fs::remove_dir_all(&d);
    }
}
