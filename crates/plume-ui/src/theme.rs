//! Le thème de Plume : les mêmes couleurs que le navigateur (src/ui/style.css), en sombre et en clair.

use super::geom::Color;

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool,
    /// Fond des panneaux et fond de la fenêtre.
    pub bg: Color,
    pub bg2: Color,
    /// Dégradé de l'en-tête (haut, bas).
    pub hdr1: Color,
    pub hdr2: Color,
    pub card: Color,
    pub solid: Color,
    pub solid2: Color,
    /// Remplissages translucides : champs, pastilles, survol.
    pub fill: Color,
    pub fill2: Color,
    pub hover: Color,
    /// Textes, du plus marqué au plus discret.
    pub t1: Color,
    pub t2: Color,
    pub t3: Color,
    pub t4: Color,
    pub accent: Color,
    pub green: Color,
    pub red: Color,
    pub orange: Color,
    /// Filets de séparation et liseré des surfaces.
    pub sep: Color,
    pub ring: Color,
    /// Ligne d'ombre sous l'en-tête.
    pub edge: Color,
    /// Survol du bouton Fermer de la fenêtre.
    pub close_hover: Color,
}

impl Theme {
    pub fn dark() -> Theme {
        Theme {
            dark: true,
            bg: Color::hex(0x1c1c1e),
            bg2: Color::hex(0x141416),
            hdr1: Color::hex(0x262628),
            hdr2: Color::hex(0x1e1e20),
            card: Color::hexa(0x242426, 0.94),
            solid: Color::hex(0x2c2c2e),
            solid2: Color::hex(0x3a3a3c),
            fill: Color::hexa(0x767680, 0.24),
            fill2: Color::hexa(0x767680, 0.34),
            hover: Color::hexa(0x767680, 0.16),
            t1: Color::hex(0xffffff),
            t2: Color::hexa(0xebebf5, 0.74),
            t3: Color::hexa(0xebebf5, 0.56),
            t4: Color::hexa(0xebebf5, 0.32),
            accent: Color::hex(0x0a84ff),
            green: Color::hex(0x30d158),
            red: Color::hex(0xff453a),
            orange: Color::hex(0xff9f0a),
            sep: Color::hexa(0xffffff, 0.08),
            ring: Color::hexa(0xffffff, 0.08),
            edge: Color::hexa(0x000000, 0.4),
            close_hover: Color::hex(0xc42b1c),
        }
    }

    pub fn light() -> Theme {
        Theme {
            dark: false,
            bg: Color::hex(0xf2f2f7),
            bg2: Color::hex(0xe9e9ee),
            hdr1: Color::hex(0xf7f7f9),
            hdr2: Color::hex(0xececf0),
            card: Color::hexa(0xffffff, 0.96),
            solid: Color::hex(0xffffff),
            solid2: Color::hex(0xe5e5ea),
            fill: Color::hexa(0x767680, 0.12),
            fill2: Color::hexa(0x767680, 0.2),
            hover: Color::hexa(0x767680, 0.1),
            t1: Color::hex(0x000000),
            t2: Color::hexa(0x3c3c43, 0.85),
            t3: Color::hexa(0x3c3c43, 0.62),
            t4: Color::hexa(0x3c3c43, 0.36),
            accent: Color::hex(0x007aff),
            green: Color::hex(0x248a3d),
            red: Color::hex(0xd70015),
            orange: Color::hex(0xc93400),
            sep: Color::hexa(0x000000, 0.1),
            ring: Color::hexa(0x000000, 0.08),
            edge: Color::hexa(0x000000, 0.12),
            close_hover: Color::hex(0xc42b1c),
        }
    }

    pub fn new(dark: bool, accent: Option<Color>) -> Theme {
        let glass = super::look::glass();
        let mut t = match (glass, dark) {
            (true, _) => Theme::glass(dark),
            (false, true) => Theme::dark(),
            (false, false) => Theme::light(),
        };
        if let Some(a) = accent {
            t.accent = a;
        }
        if glass {
            // (the soft background behind the glass takes this app's colour)
            super::glass::set_ambient(dark, t.accent);
        }
        t
    }

    /// The theme when Glass is chosen in Plume Suite. Its background and surface colours are marks: a canvas that
    /// draws for glass knows them (`glass_class`) and puts the soft background or a pane of glass in their place.
    /// Drawn as plain colours (a canvas without glass, a colour an app mixed itself) they still read right.
    pub fn glass(dark: bool) -> Theme {
        if dark {
            Theme {
                bg: Color::hex(0x101014),
                bg2: Color::hex(0x0d0d11),
                hdr1: Color::hex(0x131318),
                hdr2: Color::hex(0x0f0f13),
                card: Color::hexa(0x17171d, 0.42),
                solid: Color::hexa(0x23232b, 0.62),
                solid2: Color::hexa(0x3b3b46, 0.62),
                sep: Color::hexa(0xffffff, 0.1),
                ring: Color::hexa(0xffffff, 0.14),
                ..Theme::dark()
            }
        } else {
            Theme {
                bg: Color::hex(0xeef0f6),
                bg2: Color::hex(0xe5e8f0),
                hdr1: Color::hex(0xf1f3f8),
                hdr2: Color::hex(0xe9ecf3),
                card: Color::hexa(0xffffff, 0.46),
                solid: Color::hexa(0xffffff, 0.68),
                solid2: Color::hexa(0xe7e9f1, 0.74),
                sep: Color::hexa(0x000000, 0.09),
                ring: Color::hexa(0xffffff, 0.55),
                ..Theme::light()
            }
        }
    }

    /// For a person who chose a contrast theme in Windows: a plain ground, words and edges that stand out of it.
    pub fn contrasted(dark: bool, accent: Option<Color>) -> Theme {
        let t = if dark { Theme::dark() } else { Theme::light() };
        let (ink, ground) = (t.t1, Color::hex(if dark { 0x000000 } else { 0xffffff }));
        Theme {
            bg: ground,
            bg2: ground,
            card: ground,
            fill: t.fill.fade(1.7),
            fill2: t.fill2.fade(1.9),
            t2: ink.fade(0.92),
            t3: ink.fade(0.82),
            t4: ink.fade(0.62),
            sep: ink.fade(0.55),
            ring: ink.fade(0.6),
            accent: accent.unwrap_or(t.accent),
            ..t
        }
    }

    /// Fond d'une ligne sélectionnée (fenêtre active ou non).
    pub fn selection(&self, active: bool) -> Color {
        if active { self.accent.fade(if self.dark { 0.34 } else { 0.22 }) } else { self.fill }
    }
}

/// What a colour of the glass theme stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassClass {
    /// The window's background: the soft coloured background shows there.
    Back,
    /// A card or a panel: a pane of glass.
    Card,
    /// A menu, a dialog, a field, a button: a more frosted pane.
    Solid,
}

/// The class of a colour when it is one of the glass theme's marks (dark or light).
pub fn glass_class(c: Color) -> Option<GlassClass> {
    for dark in [true, false] {
        let t = Theme::glass(dark);
        if c == t.bg || c == t.bg2 || c == t.hdr1 || c == t.hdr2 {
            return Some(GlassClass::Back);
        }
        if c == t.card {
            return Some(GlassClass::Card);
        }
        if c == t.solid || c == t.solid2 {
            return Some(GlassClass::Solid);
        }
        // an opaque colour an app mixed from two background colours (Calendar's light sidebar: `bg2.mix(bg, 0.4)`)
        // is a background too: it lies on the line between them (and only there: a field's colour that merely falls
        // near the backgrounds is not one)
        let backs = [t.bg, t.bg2, t.hdr1, t.hdr2];
        if c.a >= 1.0 {
            for (i, a) in backs.iter().enumerate() {
                for b in &backs[i + 1..] {
                    let d = [b.r - a.r, b.g - a.g, b.b - a.b];
                    let len = d.iter().map(|v| v * v).sum::<f32>();
                    if len < 1e-9 {
                        continue;
                    }
                    let k = ((c.r - a.r) * d[0] + (c.g - a.g) * d[1] + (c.b - a.b) * d[2]) / len;
                    let near = (0.0..=1.0).contains(&k)
                        && [(c.r, a.r, d[0]), (c.g, a.g, d[1]), (c.b, a.b, d[2])].iter().all(|(v, o, dd)| (v - (o + dd * k)).abs() < 0.6 / 255.0);
                    if near {
                        return Some(GlassClass::Back);
                    }
                }
            }
        }
    }
    None
}

/// Mesures communes de l'interface, en DIP (reprises de Plume).
pub mod m {
    /// Bande des onglets (barre de titre).
    pub const TITLE_H: f32 = 42.0;
    /// Barre d'outils : navigation, adresse, recherche.
    pub const BAR_H: f32 = 44.0;
    pub const TAB_H: f32 = 30.0;
    pub const TAB_W: f32 = 232.0;
    pub const TAB_MIN_W: f32 = 72.0;
    pub const TAB_R: f32 = 9.0;
    /// Boutons de la barre d'outils.
    pub const NB_W: f32 = 34.0;
    pub const NB_H: f32 = 30.0;
    pub const NB_R: f32 = 8.0;
    /// Champ d'adresse et de recherche.
    pub const FIELD_H: f32 = 32.0;
    pub const FIELD_R: f32 = 10.0;
    /// Boutons de fenêtre (réduire, agrandir, fermer).
    pub const CAPTION_W: f32 = 46.0;
    pub const ROW_H: f32 = 30.0;
    pub const ROW_R: f32 = 7.0;
    pub const HEADER_H: f32 = 30.0;
    pub const STATUS_H: f32 = 28.0;
    pub const NAV_ROW_H: f32 = 30.0;
    pub const ICON: f32 = 16.0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marks_of_the_glass_theme() {
        for dark in [true, false] {
            let t = Theme::glass(dark);
            for b in [t.bg, t.bg2, t.hdr1, t.hdr2] {
                assert_eq!(glass_class(b), Some(GlassClass::Back));
            }
            assert_eq!(glass_class(t.card), Some(GlassClass::Card));
            assert_eq!((glass_class(t.solid), glass_class(t.solid2)), (Some(GlassClass::Solid), Some(GlassClass::Solid)));
            // a background an app mixed from two others is a background too
            assert_eq!(glass_class(t.bg2.mix(t.bg, 0.4)), Some(GlassClass::Back));
            // the rest is drawn as it is: text, the accent, a translucent fill, the plain themes' backgrounds
            // (Calendar's field: a translucent fill laid on the frosted colour, near the backgrounds but not one)
            for other in [t.t1, t.t2, t.accent, t.fill, t.sep, t.fill.over(t.solid), t.fill.over(t.hdr2), Color::hex(0x202020), Color::hex(0xffffff)] {
                assert_eq!(glass_class(other), None, "{other:?}");
            }
        }
        assert_eq!(glass_class(Theme::dark().bg), None);
        assert_eq!(glass_class(Theme::light().bg), None);
    }
}
