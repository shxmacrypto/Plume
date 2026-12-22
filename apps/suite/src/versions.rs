//! Each app's own version (since 2.0.0), in the hub.
//!
//! Plume Suite has its version (the release's tag); each app has its own, written in its program's version
//! information. Here:
//! - what is installed: each app's version, read from its program file ([`plume_update::file_version`]);
//! - what the kept installer carries (`PlumeSetup.exe --list` gives each program's version), when it is this Plume
//!   Suite's own installer: after one app was updated alone, the others can be updated from it without a download;
//! - what the latest release brings: its `apps.json` ([`plume_update::catalog`]), read when its tag is newer than this
//!   Plume Suite. Missing (an older release): everything works by the tag alone, as before 2.0.0.
//!
//! An app's menu shows its version; its tile has an Update button when one is waiting ([`offer`]):
//! from the kept installer (`--update music`, no download, Plume Suite stays as it is), or from the new release (its
//! installer downloaded and checked as for "Update everything", then `--update music`: Plume Suite and that app
//! only; Plume Suite restarts). The update line of the list says which apps the release brings ([`brings`]).

use crate::{
    apps::{self, ALL, App, COUNT},
    i18n::fill,
    pages::{repair_core::Listing, tr},
    ui::{Hub, Upd},
};
use plume_ui::Cx;
use plume_update::catalog::Catalog;
use std::{os::windows::process::CommandExt, time::SystemTime};

/// Where an app's update comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The installer kept next to the apps: no download.
    Kept,
    /// The latest release: its installer is downloaded first, and Plume Suite is updated with the app.
    Release,
}

/// An app's update that is waiting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub version: String,
    pub source: Source,
}

/// The update of one app, from the versions installed, in the kept installer and in the latest release (newer than
/// this Plume Suite). The newest wins; the kept installer when it has that one (no download). Never down, and
/// nothing for an app that is not installed or whose version cannot be read.
pub fn offer(installed: Option<&str>, kept: Option<&str>, published: Option<&str>) -> Option<Offer> {
    let have = installed?;
    let newer = |v: &&str| plume_update::newer(v, have);
    let pick = |version: &str, source| Some(Offer { version: version.to_string(), source });
    match (kept.filter(newer), published.filter(newer)) {
        (Some(k), Some(p)) if !plume_update::newer(p, k) => pick(k, Source::Kept),
        (_, Some(p)) => pick(p, Source::Release),
        (Some(k), None) => pick(k, Source::Kept),
        (None, None) => None,
    }
}

/// The installed apps (with a readable version) that the release brings a newer version of, in the order of the
/// cards.
pub fn brings(installed: &[Option<String>; COUNT], catalog: &Catalog) -> Vec<(App, String)> {
    apps::SHOWN
        .iter()
        .filter_map(|&i| {
            let have = installed[i].as_deref()?;
            catalog.newer_for(ALL[i].key(), have).map(|v| (ALL[i], v))
        })
        .collect()
}

/// "Music 1.10.0, Cut 1.9.1": the short names.
pub fn list_line(list: &[(App, String)]) -> String {
    list.iter().map(|(a, v)| format!("{} {v}", a.name().strip_prefix("Plume ").unwrap_or(a.name()))).collect::<Vec<_>>().join(", ")
}

/// The versions of the programs in a listing of the kept installer, in the order of [`ALL`].
pub fn kept_versions(l: &Listing) -> [Option<String>; COUNT] {
    std::array::from_fn(|i| l.get(ALL[i].exe_name()).and_then(|c| c.version.clone()))
}

/// What the hub knows of the versions.
#[derive(Default)]
pub struct State {
    /// Each app's installed version (None: not installed, or no version information).
    pub installed: [Option<String>; COUNT],
    /// What the kept installer carries, when it is this Plume Suite's installer (version information = this one).
    pub kept: [Option<String>; COUNT],
    /// The kept installer as it was when `kept` was read (size, written), and a reading under way.
    kept_of: Option<(u64, SystemTime)>,
    kept_reading: bool,
    /// The latest release, newer than this Plume Suite, and its `apps.json` (None: it has none).
    pub release: Option<(String, Option<Catalog>)>,
    /// The app being updated alone (its card says so).
    pub updating: Option<usize>,
}

/// The kept installer's listing, run without a window (it decompresses and checks what it carries: a second or two).
fn read_kept() -> Option<[Option<String>; COUNT]> {
    let setup = apps::setup();
    // only this Plume Suite's own installer (2.0.0 and later say each program's version)
    if plume_update::file_version(&setup).as_deref() != Some(plume_update::SUITE_VERSION) {
        return None;
    }
    let out = std::process::Command::new(&setup).arg("--list").current_dir(apps::install_dir()).creation_flags(0x0800_0000).output().ok()?;
    let l = Listing::parse(&String::from_utf8_lossy(&out.stdout)).filter(|l| l.intact && l.version == plume_update::SUITE_VERSION)?;
    Some(kept_versions(&l))
}

/// The `apps.json` of a release newer than this Plume Suite (on the thread of the check).
pub fn fetch_release(tag: &str) -> Option<Catalog> {
    plume_update::catalog::fetch(tag).ok().flatten()
}

impl Hub {
    /// Reads the installed versions again (a few small reads), and the kept installer's when it changed (a thread).
    pub fn versions_refresh(&mut self) {
        for (i, app) in ALL.iter().enumerate() {
            self.versions.installed[i] = if self.installed[i] { plume_update::file_version(&app.exe()) } else { None };
        }
        let setup = apps::setup();
        let now = std::fs::metadata(&setup).ok().and_then(|m| Some((m.len(), m.modified().ok()?)));
        if now == self.versions.kept_of || self.versions.kept_reading || self.installing() {
            return;
        }
        self.versions.kept_reading = true;
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let kept = read_kept();
            sender.send(move |h, cx| {
                if let Some(hub) = h.as_any().downcast_mut::<Hub>() {
                    hub.versions.kept_reading = false;
                    hub.versions.kept_of = now;
                    hub.versions.kept = kept.unwrap_or_default();
                    cx.repaint();
                }
            });
        });
    }

    /// The update waiting for the app `i`, if any.
    pub fn app_offer(&self, i: usize) -> Option<Offer> {
        let v = &self.versions;
        let published = v.release.as_ref().and_then(|(_, c)| c.as_ref()).and_then(|c| c.apps.get(ALL[i].key())).map(|e| e.version.as_str());
        offer(v.installed[i].as_deref(), v.kept[i].as_deref(), published)
    }

    /// The sentence under "Plume Suite 2.0.0 is available": which installed apps it brings. None: its apps.json is
    /// missing (the sentence of before 2.0.0 stays).
    pub fn release_line(&self) -> Option<String> {
        let (_, cat) = self.versions.release.as_ref()?;
        let list = brings(&self.versions.installed, cat.as_ref()?);
        Some(if list.is_empty() {
            tr("Your apps stay as they are: only Plume Suite itself is updated.").to_string()
        } else {
            fill(tr("New versions: {apps}. Open apps take theirs when you restart them."), &[("apps", &list_line(&list))])
        })
    }

    /// The card's Update: that app alone.
    pub fn update_app(&mut self, i: usize, cx: &mut Cx) {
        let Some(o) = self.app_offer(i) else { return };
        if self.installing() {
            return;
        }
        let key = ALL[i].key();
        match o.source {
            // the new release: downloaded and checked like "Update everything", then Plume Suite and this app only
            Source::Release => {
                if matches!(self.upd, Upd::Available(_)) {
                    self.versions.updating = Some(i);
                    self.update_apps(vec![key]);
                }
            }
            Source::Kept => {
                let Some(turn) = apps::installer_turn() else { return };
                self.versions.updating = Some(i);
                cx.repaint();
                let sender = self.win.sender();
                std::thread::spawn(move || {
                    let r = crate::outcome::after(|| match apps::run_setup(&["--update", key])? {
                        0 | plume_update::EXIT_REGISTRATION => Ok(()),
                        code => Err(format!("(code {code})")),
                    });
                    drop(turn);
                    sender.send(move |h, cx| {
                        if let Some(hub) = h.as_any().downcast_mut::<Hub>() {
                            hub.versions.updating = None;
                            hub.refresh();
                            // the app was open: it keeps its old program until it restarts (the "Restart it" line)
                            hub.stale_check();
                            // (an app that could not be written: the card at the top says which one and why)
                            hub.outcome_add();
                            let s = hub.s;
                            let ok = r.is_ok();
                            match r {
                                Ok(()) => {}
                                Err(e) if e == "missing-setup" => hub.say(s.missing_setup.to_string(), cx),
                                Err(e) => hub.say(fill(s.failed, &[("e", &e)]), cx),
                            }
                            hub.next_update(ok, cx);
                            cx.repaint();
                        }
                    });
                });
            }
        }
    }

    /// The update `o` can start now: no installer runs, and (from the release) its download is not under way already.
    pub fn offer_ready(&self, o: &Offer) -> bool {
        !self.installing() && (o.source == Source::Kept || matches!(self.upd, Upd::Available(_)))
    }

    /// Every update the kept installer has, one app after the other.
    pub fn update_kept(&mut self, cx: &mut Cx) {
        if self.installing() {
            return;
        }
        self.updates = self.kept_offers().into_iter().map(|(i, _)| i).collect();
        self.next_update(true, cx);
    }

    /// The next of [`Hub::update_kept`]; after a failure, the others are left for another time.
    fn next_update(&mut self, ok: bool, cx: &mut Cx) {
        if !ok {
            self.updates.clear();
        }
        while self.versions.updating.is_none() && !self.updates.is_empty() {
            let i = self.updates.remove(0);
            self.update_app(i, cx);
        }
    }

    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
    pub fn versions_json(&self) -> serde_json::Value {
        let v = &self.versions;
        serde_json::json!({
            "installed": v.installed,
            "kept": v.kept,
            "kept_reading": v.kept_reading,
            "release": v.release.as_ref().map(|(tag, c)| serde_json::json!({
                "tag": tag,
                "apps": c.as_ref().map(|c| c.apps.iter().map(|(k, e)| (k.clone(), serde_json::Value::from(e.version.clone()))).collect::<serde_json::Map<_, _>>()),
            })),
            "offers": (0..COUNT).map(|i| self.app_offer(i).map(|o| serde_json::json!({ "version": o.version, "source": format!("{:?}", o.source) }))).collect::<Vec<_>>(),
            "line": self.release_line(),
            "updating": v.updating,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_each_card_offers() {
        let o = |v: &str, s| Some(Offer { version: v.into(), source: s });
        // nothing newer anywhere
        assert_eq!(offer(Some("1.9.0"), Some("1.9.0"), Some("1.9.0")), None);
        assert_eq!(offer(Some("1.9.0"), None, None), None);
        // not installed, or its version unreadable: nothing
        assert_eq!(offer(None, Some("1.10.0"), Some("1.11.0")), None);
        // the kept installer has it (an app updated alone before): no download
        assert_eq!(offer(Some("1.9.0"), Some("1.10.0"), None), o("1.10.0", Source::Kept));
        assert_eq!(offer(Some("1.9.0"), Some("1.10.0"), Some("1.10.0")), o("1.10.0", Source::Kept));
        // the release has a newer one than the kept installer: that one, downloaded
        assert_eq!(offer(Some("1.9.0"), Some("1.9.1"), Some("1.10.0")), o("1.10.0", Source::Release));
        assert_eq!(offer(Some("1.9.0"), None, Some("1.9.1")), o("1.9.1", Source::Release));
        // compared as numbers: 1.10.0 after 1.9.9
        assert_eq!(offer(Some("1.9.9"), None, Some("1.10.0")), o("1.10.0", Source::Release));
        // never down: an app newer than both (a test build) is left alone
        assert_eq!(offer(Some("1.11.0"), Some("1.10.0"), Some("1.10.0")), None);
        // a release older than the kept installer (never newer than this suite? still) does not win
        assert_eq!(offer(Some("1.9.0"), Some("1.10.0"), Some("1.9.5")), o("1.10.0", Source::Kept));
    }

    #[test]
    fn what_the_update_line_says() {
        let sha = "b".repeat(64);
        let json = format!(
            r#"{{"format":1,"suite":"2.0.0","apps":{{"web":{{"version":"1.10.0","size":1,"sha256":"{sha}"}},"music":{{"version":"1.9.1","size":1,"sha256":"{sha}"}},"cut":{{"version":"1.9.1","size":1,"sha256":"{sha}"}},"clean":{{"version":"1.9.0","size":1,"sha256":"{sha}"}},"task":{{"version":"1.9.1","size":1,"sha256":"{sha}"}}}}}}"#
        );
        let cat = Catalog::parse(json.as_bytes(), "v2.0.0").unwrap();
        let mut installed: [Option<String>; COUNT] = Default::default();
        for (app, v) in [(App::Web, "1.9.0"), (App::Music, "1.9.0"), (App::Cut, "1.9.1"), (App::Clean, "1.9.0"), (App::Fex, "1.9.0")] {
            installed[app as usize] = Some(v.into());
        }
        // Task is not installed; Cut already has 1.9.1; Clean does not change; FEx is not in the list
        let list = brings(&installed, &cat);
        assert_eq!(list, vec![(App::Web, "1.10.0".into()), (App::Music, "1.9.1".into())]);
        assert_eq!(list_line(&list), "Web 1.10.0, Music 1.9.1");
        assert!(brings(&Default::default(), &cat).is_empty());
    }

    #[test]
    fn the_kept_installers_versions_are_read_from_its_listing() {
        let text = r#"{"version":"2.0.0","intact":true,"files":[{"name":"plume-suite.exe","size":3,"sha256":"ab","version":"2.0.0"},{"name":"plume.exe","size":3,"sha256":"ab","version":"1.10.0"},{"name":"plume-music.exe","size":3,"sha256":"ab","version":"1.9.1"},{"name":"plume-clean.exe","size":3,"sha256":"ab"}]}"#;
        let k = kept_versions(&Listing::parse(text).unwrap());
        assert_eq!(k[App::Web as usize].as_deref(), Some("1.10.0"));
        assert_eq!(k[App::Music as usize].as_deref(), Some("1.9.1"));
        assert_eq!(k[App::Clean as usize], None, "an installer that does not say it: unknown");
        assert_eq!(k[App::Fex as usize], None);
    }
}
