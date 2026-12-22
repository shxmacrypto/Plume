//! Appearance without drawing: the places of the page, what a click on each chooses, and what goes into the
//! settings file (`"theme"`, `"accent"`, `"scale"`, read by every Plume app through `plume_ui::look`).

use plume_ui::{
    Color,
    look::{Accent, Choice, Mode, SCALES, SWATCHES},
};
use serde_json::{Map, Value};

/// The places of the page: the three themes (1 + i), the two named accents, the swatches (20 + i), the sizes
/// (40 + i), the language, and "Back to the defaults".
pub const THEME: u16 = 1;
pub const GLASS: u16 = 5;
/// The feather at the start of Plume Suite (its own key, `crate::splash::KEY`).
pub const SPLASH: u16 = 6;
pub const ACCENT_WINDOWS: u16 = 10;
pub const ACCENT_DEFAULT: u16 = 11;
pub const SWATCH: u16 = 20;
pub const SCALE: u16 = 40;
/// The drop-down of the language (the list itself is the window's, `Id::Lang`).
pub const LANGUAGE: u16 = 52;
pub const DEFAULTS: u16 = 60;

/// The themes in the order of the page.
pub const MODES: [Mode; 3] = [Mode::System, Mode::Light, Mode::Dark];

/// What the hub's settings file chooses.
pub fn read(all: &Map<String, Value>) -> Choice {
    plume_ui::look::parse(&Value::Object(all.clone()).to_string())
}

/// The choice after a click on the place `n` (None: that place chooses nothing).
pub fn chosen(n: u16, c: Choice) -> Option<Choice> {
    let i = n as usize;
    match n {
        THEME..=3 => Some(Choice { mode: MODES[i - THEME as usize], ..c }),
        GLASS => Some(Choice { glass: !c.glass, ..c }),
        ACCENT_WINDOWS => Some(Choice { accent: Accent::Windows, ..c }),
        ACCENT_DEFAULT => Some(Choice { accent: Accent::Default, ..c }),
        _ if (SWATCH..SWATCH + SWATCHES.len() as u16).contains(&n) => Some(Choice { accent: Accent::Color(Color::hex(SWATCHES[i - SWATCH as usize].0)), ..c }),
        _ if (SCALE..SCALE + SCALES.len() as u16).contains(&n) => Some(Choice { scale: SCALES[i - SCALE as usize], ..c }),
        DEFAULTS => Some(Choice::default()),
        _ => None,
    }
}

/// A size as it is written in the file: 1.1, not 1.100000023841858.
pub fn scale_value(s: f32) -> Value {
    serde_json::json!((s as f64 * 100.0).round() / 100.0)
}

/// What to write in the settings file to go from `old` to `new` (only what changed; null removes the key).
pub fn writes(old: Choice, new: Choice) -> Vec<(&'static str, Value)> {
    let mut out = Vec::new();
    if old.mode != new.mode {
        out.push(("theme", Value::from(new.mode.code())));
    }
    if old.accent != new.accent {
        out.push(("accent", new.accent.code().map_or(Value::Null, Value::from)));
    }
    if old.scale != new.scale {
        out.push(("scale", scale_value(new.scale)));
    }
    if old.glass != new.glass {
        // (off is the absence of the key, as before this choice existed)
        out.push(("glass", if new.glass { Value::Bool(true) } else { Value::Null }));
    }
    out
}

/// The place that shows the chosen accent: Windows', Plume's default, or a swatch (a colour of another
/// version, or written by hand: none).
pub fn accent_place(a: Accent) -> Option<u16> {
    match a {
        Accent::Windows => Some(ACCENT_WINDOWS),
        Accent::Default => Some(ACCENT_DEFAULT),
        Accent::Color(c) => SWATCHES.iter().position(|s| Color::hex(s.0) == c).map(|i| SWATCH + i as u16),
    }
}

/// The place of the chosen size (a size that is not one of the page's: none).
pub fn scale_place(s: f32) -> Option<u16> {
    SCALES.iter().position(|v| (v - s).abs() < 0.001).map(|i| SCALE + i as u16)
}

/// A size as the page shows it: "110" (the text around it comes from the translations).
pub fn percent(s: f32) -> String {
    format!("{}", (s * 100.0).round() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_place_chooses_one_thing() {
        let start = Choice::default();
        for (i, m) in MODES.iter().enumerate() {
            assert_eq!(chosen(THEME + i as u16, start), Some(Choice { mode: *m, ..start }));
        }
        assert_eq!(chosen(ACCENT_WINDOWS, start).unwrap().accent, Accent::Windows);
        for (i, (rgb, _)) in SWATCHES.iter().enumerate() {
            let c = chosen(SWATCH + i as u16, start).unwrap();
            assert_eq!((c.mode, c.accent, c.scale), (Mode::System, Accent::Color(Color::hex(*rgb)), 1.0));
            assert_eq!(accent_place(c.accent), Some(SWATCH + i as u16));
        }
        for (i, s) in SCALES.iter().enumerate() {
            assert_eq!(chosen(SCALE + i as u16, start).unwrap().scale, *s);
            assert_eq!(scale_place(*s), Some(SCALE + i as u16));
        }
        let custom = Choice { mode: Mode::Dark, accent: Accent::Color(Color::hex(0x123456)), scale: 1.5, glass: false };
        assert_eq!(chosen(DEFAULTS, custom), Some(Choice::default()));
        assert_eq!(chosen(ACCENT_DEFAULT, custom).unwrap().accent, Accent::Default);
        // not choices
        for n in [0, 4, 9, 12, SWATCH + SWATCHES.len() as u16, SCALE + SCALES.len() as u16, 50, 51, LANGUAGE, 999] {
            assert_eq!(chosen(n, custom), None, "{n}");
        }
        // a colour that is not a swatch shows no swatch as chosen
        assert_eq!(accent_place(custom.accent), None);
        assert_eq!(scale_place(1.3), None);
    }

    #[test]
    fn what_goes_into_the_file() {
        let start = Choice::default();
        let red = Choice { accent: Accent::Color(Color::hex(0xdc2626)), ..start };
        assert_eq!(writes(start, red), vec![("accent", Value::from("#dc2626"))]);
        assert_eq!(writes(red, start), vec![("accent", Value::Null)]);
        let big = Choice { scale: 1.1, mode: Mode::Light, ..start };
        assert_eq!(writes(start, big), vec![("theme", Value::from("light")), ("scale", serde_json::json!(1.1))]);
        assert_eq!(scale_value(1.1).to_string(), "1.1");
        assert_eq!(scale_value(1.25).to_string(), "1.25");
        assert!(writes(big, big).is_empty());
        assert_eq!(percent(1.25), "125");
        assert_eq!(percent(0.9), "90");
    }

    #[test]
    fn written_then_read_back() {
        // the file the page writes is the file every app reads
        let mut all = Map::new();
        all.insert("lang".into(), Value::from("fr"));
        let want = Choice { mode: Mode::Dark, accent: Accent::Windows, scale: 1.25, glass: false };
        for (k, v) in writes(Choice::default(), want) {
            all.insert(k.into(), v);
        }
        assert_eq!(read(&all), want);
        let text = Value::Object(all.clone()).to_string();
        assert!(text.contains(r#""lang":"fr""#) && text.contains(r#""theme":"dark""#) && text.contains(r#""scale":1.25"#), "{text}");
        assert_eq!(plume_ui::lang::chosen_in(&text), Some(plume_ui::lang::Lang::Fr));
        assert_eq!(read(&Map::new()), Choice::default());
    }
}
