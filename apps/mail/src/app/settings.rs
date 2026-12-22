//! Les réglages de Plume Mail : thème, langue, place de la fenêtre. Sans réglage propre, le thème et la langue
//! sont ceux du navigateur Plume, pour que toute la suite ait le même visage.

use super::i18n::Lang;
use plume_ui::{Color, window::Placement};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Le délai pour annuler un envoi, sans réglage.
const UNDO_SEND: u32 = 5;
/// The same for messages deleted, archived or moved.
const UNDO_MOVE: u32 = 6;

#[derive(Clone, Debug)]
pub struct Settings {
    /// Le dossier de Plume Mail (celui de la boîte gardée).
    pub dir: PathBuf,
    /// « auto », « en » ou « fr ».
    pub lang: String,
    /// « system », « dark » ou « light ».
    pub theme: String,
    pub accent: Option<Color>,
    /// Réglé dans Plume Mail même (sinon la valeur suit celle du navigateur Plume).
    pub own_lang: bool,
    pub own_theme: bool,
    pub win: Option<Placement>,
    /// Les messages d'une même conversation sont regroupés dans la liste.
    pub threads: bool,
    /// Combien de secondes un message envoyé attend sur ce PC, le temps de l'annuler (0 : il part tout de suite).
    pub undo_send: u32,
    /// How many seconds a deleted, archived or moved message can come back (0: the server is told at once). No row for it
    /// in the settings.
    pub undo_move: u32,
    /// A Windows notification when mail comes in; it names the sender and the subject.
    pub notices: bool,
    pub notice_names: bool,
    /// Closing the window leaves Plume Mail near the clock, receiving mail.
    pub tray: bool,
}

/// Sombre ou non sans réglage propre : le choix de Plume Suite (Apparence), sinon du navigateur, sinon de Windows.
pub fn system_dark() -> bool {
    plume_ui::look::dark("system")
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(std::fs::read_to_string(path).ok()?.trim_start_matches('\u{feff}')).ok()
}

impl Settings {
    /// `dir` : le dossier de Plume Mail ; `test` : dossier d'essai, où rien n'est repris du navigateur Plume.
    pub fn load(dir: PathBuf, test: bool) -> Settings {
        let mut s = Settings {
            dir,
            lang: "auto".into(),
            theme: "system".into(),
            accent: None,
            own_lang: false,
            own_theme: false,
            win: None,
            threads: true,
            undo_send: UNDO_SEND,
            undo_move: UNDO_MOVE,
            notices: true,
            notice_names: true,
            tray: false,
        };
        if !test
            && let Some(base) = std::env::var_os("LOCALAPPDATA")
            && let Some(plume) = read_json(&Path::new(&base).join("Plume").join("plume.json"))
            && let Some(cfg) = plume.get("cfg")
        {
            s.apply_look(cfg);
            // la langue et le thème suivent Plume ; l'accent reste celui de Plume Mail (la couleur de son icône)
            s.accent = None;
        }
        if let Some(v) = read_json(&s.file()) {
            s.apply_look(&v);
            s.own_lang = v.get("lang").is_some();
            s.own_theme = v.get("theme").is_some();
            s.threads = v.get("threads").and_then(Value::as_bool).unwrap_or(true);
            s.undo_send = v.get("undo_send").and_then(Value::as_u64).map_or(UNDO_SEND, |d| d.min(60) as u32);
            s.undo_move = v.get("undo_move").and_then(Value::as_u64).map_or(UNDO_MOVE, |d| d.min(60) as u32);
            let flag = |k: &str, or: bool| v.get(k).and_then(Value::as_bool).unwrap_or(or);
            (s.notices, s.notice_names, s.tray) = (flag("notices", true), flag("notice_names", true), flag("tray", false));
            if let Some(w) = v.get("win") {
                let i = |k: &str| w.get(k).and_then(Value::as_i64).map(|x| x as i32);
                if let (Some(x), Some(y), Some(ww), Some(h)) = (i("x"), i("y"), i("w"), i("h")) {
                    s.win = Some(Placement { x, y, w: ww, h, maximized: w.get("max").and_then(Value::as_bool).unwrap_or(false) });
                }
            }
        }
        s
    }

    fn apply_look(&mut self, v: &Value) {
        if let Some(l) = v.get("lang").and_then(Value::as_str) {
            self.lang = l.to_string();
        }
        if let Some(t) = v.get("theme").and_then(Value::as_str)
            && matches!(t, "system" | "dark" | "light")
        {
            self.theme = t.to_string();
        }
        if let Some(a) = v.get("accent").and_then(Value::as_str) {
            self.accent = Color::parse(a);
        }
    }

    fn file(&self) -> PathBuf {
        self.dir.join("settings.json")
    }

    pub fn language(&self) -> Lang {
        Lang::parse(&self.lang)
    }

    /// L'accent : celui choisi dans ses réglages, sinon dans Plume Suite (Apparence), sinon le rose de son icône.
    pub fn accent_color(&self) -> Color {
        let own = Color::hex(if self.dark() { 0xff375f } else { 0xff2d55 });
        self.accent.unwrap_or_else(|| plume_ui::look::accent(Some(own)).unwrap_or(own))
    }

    /// Son propre thème, sinon celui de Plume Suite, du navigateur ou de Windows (`plume_ui::look`).
    pub fn dark(&self) -> bool {
        match (self.own_theme, self.theme.as_str()) {
            (true, "dark") => true,
            (true, "light") => false,
            _ => system_dark(),
        }
    }

    pub fn save(&self) {
        let mut v = json!({});
        if self.own_lang {
            v["lang"] = json!(self.lang);
        }
        if self.own_theme {
            v["theme"] = json!(self.theme);
        }
        if !self.threads {
            v["threads"] = json!(false);
        }
        if self.undo_send != UNDO_SEND {
            v["undo_send"] = json!(self.undo_send);
        }
        if self.undo_move != UNDO_MOVE {
            v["undo_move"] = json!(self.undo_move);
        }
        for (key, now, usual) in [("notices", self.notices, true), ("notice_names", self.notice_names, true), ("tray", self.tray, false)] {
            if now != usual {
                v[key] = json!(now);
            }
        }
        if let Some(w) = self.win {
            v["win"] = json!({ "x": w.x, "y": w.y, "w": w.w, "h": w.h, "max": w.maximized });
        }
        let _ = std::fs::create_dir_all(&self.dir);
        let tmp = self.dir.join("settings.json.tmp");
        if std::fs::write(&tmp, serde_json::to_string_pretty(&v).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, self.file());
        }
    }
}
