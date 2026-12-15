//! "Play on": the list of outputs (the button next to the volume, in the player bar and in "Now playing"), the
//! choice, the Bluetooth devices to connect, Windows' own pages for the rest. The sound side is in audio.rs
//! (`Cmd::Output`), Windows' side in devices.rs.

use super::{App, Menu, MenuAct, with_app};
use crate::{
    audio::Cmd,
    devices::{self, Connected, Out},
    i18n::{fill, tr},
};
use plume_ui::Cx;
use std::time::Duration;

#[derive(Default)]
pub struct Outputs {
    /// The outputs as last listed (their names, for what is said later).
    pub list: Vec<Out>,
    /// A Bluetooth device being connected (its id).
    pub connecting: Option<String>,
    /// A Bluetooth connection that did not work (the device's name): said at the top of the next list.
    pub failed: Option<String>,
    /// Where the list was opened (to open it again after a connection that did not work).
    pub at: (f32, f32),
    /// Tests: the Windows pages that would have been opened.
    pub opened: Vec<String>,
}

/// Windows' Bluetooth page, and its page of devices (casting, docks, other wireless devices): both documented
/// `ms-settings:` pages.
const BT_PAGE: &str = "ms-settings:bluetooth";
const DEVICES_PAGE: &str = "ms-settings:connecteddevices";

impl App {
    /// Opens the list at (x, y).
    pub fn outputs_menu(&mut self, x: f32, y: f32) {
        self.outs.at = (x, y);
        self.outs.list = devices::list();
        let following = self.st.following;
        let now = self.st.output.clone();
        let default = devices::default_id();
        let name_of = |id: &Option<String>| self.outs.list.iter().find(|o| Some(&o.id) == id.as_ref()).map(|o| o.name.clone());
        let mut items: Vec<(String, MenuAct)> = vec![(tr("Play on").into(), MenuAct::Header)];
        let like = match name_of(&default) {
            Some(n) => fill(tr("Like Windows ({name})"), &[&n]),
            None => tr("Like Windows").to_string(),
        };
        items.push((like, MenuAct::Output(None, following)));
        for o in self.outs.list.iter().filter(|o| o.on) {
            items.push((o.name.clone(), MenuAct::Output(Some(o.id.clone()), !following && now.as_deref() == Some(o.id.as_str()))));
        }
        let off: Vec<&Out> = self.outs.list.iter().filter(|o| !o.on).collect();
        if !off.is_empty() || self.outs.failed.is_some() {
            items.push((tr("Bluetooth, not connected").into(), MenuAct::Header));
        }
        if let Some(n) = &self.outs.failed {
            items.push((fill(tr("Could not connect {name}"), &[n]), MenuAct::Header));
            items.push((tr("Open Windows' Bluetooth settings").into(), MenuAct::BtSettings));
        }
        for o in off {
            let label = if self.outs.connecting.as_deref() == Some(o.id.as_str()) {
                fill(tr("Connecting to {name}…"), &[&o.name])
            } else {
                fill(tr("Connect {name}"), &[&o.name])
            };
            items.push((label, MenuAct::BtConnect(o.id.clone(), o.name.clone())));
        }
        items.push((tr("Other devices… (Windows)").into(), MenuAct::OtherDevices));
        // the sleep timer, when its button is not drawn (a narrow window, "Now playing"): its only way in then
        if self.hits.rect_of(|h| *h == super::Hit::Timer).is_none() {
            items.extend(self.sleep_items());
        }
        self.menu = Some(Menu { x, y, items });
        self.menu_sel = None;
    }

    /// Plays to this output from now on (None: Windows' default output), and remembers it.
    pub fn choose_output(&mut self, id: Option<String>, cx: &mut Cx) {
        self.set.output = id.clone().unwrap_or_default();
        self.set.save();
        self.engine.send(Cmd::Output(id));
        cx.repaint();
    }

    fn out_name(&self, id: &str) -> String {
        self.outs.list.iter().find(|o| o.id == id).map(|o| o.name.clone()).unwrap_or_else(|| tr("The chosen output").to_string())
    }

    /// The chosen output went away while playing: the sound is on Windows' output again, and the person is told.
    pub fn output_lost(&mut self, id: String, cx: &mut Cx) {
        if self.set.output == id {
            self.set.output.clear();
            self.set.save();
        }
        let name = self.out_name(&id);
        self.say(fill(tr("{name} is not there any more: the sound is back on Windows' output."), &[&name]), cx);
    }

    /// Asks Windows to connect a paired Bluetooth device; once connected, the sound goes to it.
    pub fn bt_connect(&mut self, id: String, name: String, cx: &mut Cx) {
        if self.outs.connecting.is_some() {
            return;
        }
        self.outs.connecting = Some(id.clone());
        self.outs.failed = None;
        self.say(fill(tr("Connecting to {name}…"), &[&name]), cx);
        let sender = self.win.sender();
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            let conn = devices::connector();
            let r = devices::connect_and_wait(&*conn, &id, &devices::is_active, Duration::from_secs(10), Duration::from_millis(300));
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.bt_done(id, name, r, cx);
                }
            });
        });
    }

    fn bt_done(&mut self, id: String, name: String, r: Connected, cx: &mut Cx) {
        self.outs.connecting = None;
        match r {
            Connected::Yes => {
                self.choose_output(Some(id), cx);
                self.say(fill(tr("Playing on {name}"), &[&name]), cx);
            }
            other => {
                self.note(format!("bluetooth connect {name}: {other:?}"));
                self.outs.failed = Some(name.clone());
                self.say(fill(tr("Could not connect {name}"), &[&name]), cx);
                // the list again, with Windows' Bluetooth settings at hand (unless something else is open)
                if self.menu.is_none() && self.modal.is_none() {
                    let (x, y) = self.outs.at;
                    self.outputs_menu(x, y);
                }
            }
        }
        cx.repaint();
    }

    /// One of Windows' own pages (tests: only noted).
    pub fn open_windows_page(&mut self, uri: &str) {
        if cfg!(feature = "test-hook") && std::env::var_os("PLUME_MUSIC_TEST_PORT").is_some() {
            self.outs.opened.push(uri.to_string());
            return;
        }
        self.win.open(uri);
    }

    pub fn outputs_act(&mut self, a: MenuAct, cx: &mut Cx) {
        match a {
            MenuAct::Output(id, _) => {
                self.outs.failed = None;
                self.choose_output(id, cx);
            }
            MenuAct::BtConnect(id, name) => self.bt_connect(id, name, cx),
            MenuAct::BtSettings => {
                self.outs.failed = None;
                self.open_windows_page(BT_PAGE);
            }
            MenuAct::OtherDevices => self.open_windows_page(DEVICES_PAGE),
            _ => {}
        }
    }
}
