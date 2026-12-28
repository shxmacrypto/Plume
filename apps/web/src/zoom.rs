//! The zoom of each site: chosen once (Ctrl + and −, Ctrl and the wheel, the ⋯ menu), it comes back on every page of the
//! site, in every tab. Ctrl 0 returns to the zoom of all pages (Settings) and forgets it.
//!
//! WebView2: the zoom set by Plume is the view's own and survives a navigation; the one made by the person (keys, wheel)
//! lasts one page and is announced (`ZoomFactorChanged`): it is remembered for the site, then set as the view's own.
use super::*;

/// The steps of Chrome.
const STEPS: [f64; 17] = [0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0];

pub fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.005
}

fn step(z: f64, up: bool) -> f64 {
    if up { STEPS.into_iter().find(|s| *s > z + 0.005).unwrap_or(5.0) } else { STEPS.into_iter().rev().find(|s| *s < z - 0.005).unwrap_or(0.25) }
}

impl App {
    fn zoom_default(&self) -> f64 {
        self.cfg["pageZoom"].as_f64().unwrap_or(1.0).clamp(0.25, 5.0)
    }

    /// The zoom kept for the site of this tab.
    pub fn zoom_of(&self, t: &Tab) -> Option<f64> {
        let h = import::host_of(&t.url);
        (self.cfg["zoomSite"] != false && !h.is_empty()).then(|| self.cfg["zooms"].get(&h).and_then(Value::as_f64)).flatten().map(|z| z.clamp(0.25, 5.0))
    }

    /// The tab `id` shows another site (or a new view): its own zoom.
    pub fn zoom_apply(&mut self, id: u32) {
        let Some(own) = self.every_tab().find(|t| t.id == id).map(|t| self.zoom_of(t)) else { return };
        let z = own.unwrap_or(self.zoom_default());
        let Some(t) = self.tab_mut(id) else { return };
        if let Some(v) = &t.view
            && !same(view_zoom(v), z)
        {
            let _ = v.zoom(z);
        }
        t.zoom = z;
    }

    /// The person chose `z` for the site of tab `i`; None: back to the zoom of all pages.
    pub fn zoom_set(&mut self, i: usize, z: Option<f64>) {
        let d = self.zoom_default();
        let z = z.unwrap_or(d);
        let (host, private) = (import::host_of(&self.tabs[i].url), self.tabs[i].private);
        self.tabs[i].zoom = z;
        if let Some(v) = &self.tabs[i].view {
            let _ = v.zoom(z);
        }
        // InPrivate: for this tab only, nothing is written
        if !private && !host.is_empty() && self.cfg["zoomSite"] != false {
            if !self.cfg["zooms"].is_object() {
                self.cfg["zooms"] = json!({});
            }
            let m = self.cfg["zooms"].as_object_mut().unwrap();
            if same(z, d) {
                m.remove(&host);
            } else {
                m.insert(host.clone(), json!((z * 1000.0).round() / 1000.0));
            }
            for t in self.every_tab_mut().filter(|t| !t.private && import::host_of(&t.url) == host) {
                if let Some(v) = t.view.as_ref().filter(|v| !same(view_zoom(v), z)) {
                    let _ = v.zoom(z);
                }
                t.zoom = z;
            }
            self.save_soon();
        }
        self.push();
    }

    pub fn zoom_step(&mut self, d: f64) {
        let i = self.active;
        let z = (d != 0.0).then(|| step(self.zoom(), d > 0.0));
        self.zoom_set(i, z);
    }

    /// The zoom of a view changed: by the person when it is not the one Plume gave it.
    pub fn zoom_changed(&mut self, id: u32) {
        let Some(t) = self.every_tab().find(|t| t.id == id) else { return };
        let Some(z) = t.view.as_ref().map(view_zoom).filter(|z| !same(*z, t.zoom)) else { return };
        if self.focus_tab(id)
            && let Some(i) = self.idx(id)
        {
            self.zoom_set(i, Some(z));
        }
    }

    /// Setting "Remember the zoom of each site" switched off: the ones kept are forgotten.
    pub fn zoom_forget(&mut self) {
        self.cfg["zooms"] = json!({});
        let z = self.zoom_default();
        for t in self.every_tab_mut() {
            t.zoom = z;
            if let Some(v) = &t.view {
                let _ = v.zoom(z);
            }
        }
    }
}

pub fn view_zoom(v: &WebView) -> f64 {
    let mut z = 1.0;
    let _ = unsafe { v.controller().ZoomFactor(&mut z) };
    z
}

/// Announces the changes of zoom of the tab `id`.
pub fn watch(v: &WebView, id: u32, p: &EventLoopProxy<Ev>) {
    let (p, mut tok) = (p.clone(), 0i64);
    unsafe {
        let _ = v.controller().add_ZoomFactorChanged(
            &webview2_com::ZoomFactorChangedEventHandler::create(Box::new(move |_, _| {
                let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| app.zoom_changed(id))));
                Ok(())
            })),
            &mut tok,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_steps_go_up_and_down_and_stop() {
        assert_eq!((step(1.0, true), step(1.0, false)), (1.1, 0.9));
        assert_eq!((step(1.13, true), step(1.13, false)), (1.25, 1.1), "after the wheel, the nearest step");
        assert_eq!((step(5.0, true), step(0.25, false)), (5.0, 0.25));
        let mut z = 0.25;
        let mut n = 1;
        while z < 5.0 {
            z = step(z, true);
            n += 1;
        }
        assert_eq!(n, STEPS.len());
    }
}
