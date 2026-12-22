//! Ressources graphiques du processus : fabriques Direct2D / DirectWrite / WIC, polices, formats de texte.
//! Elles ne dépendent d'aucune fenêtre (les brosses et images, elles, appartiennent à un `Canvas`).

use std::{cell::RefCell, collections::HashMap, path::PathBuf};
use windows::{
    Win32::{
        Graphics::{
            Direct2D::{
                D2D1_CAP_STYLE_ROUND, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_LINE_JOIN_ROUND, D2D1_STROKE_STYLE_PROPERTIES, D2D1CreateFactory, ID2D1Factory,
                ID2D1PathGeometry, ID2D1StrokeStyle,
            },
            DirectWrite::{
                DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteFactory5,
                IDWriteFontCollection, IDWriteTextFormat,
            },
            Gdi::{AddFontResourceExW, FR_PRIVATE},
            Imaging::{CLSID_WICImagingFactory, IWICImagingFactory},
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
    core::{BOOL, HSTRING, Interface, PCWSTR, Result, w},
};

/// Inter (SIL Open Font License 1.1, voir assets/fonts/OFL.txt) : la police de l'interface de toutes les apps Plume.
/// Un seul fichier, posé par l'installeur à côté des programmes (pas une copie dans chaque exe : 0,86 Mo de moins par appli).
pub const FONT_FILE: &str = "InterVariable.ttf";

/// La police du dépôt, pour un programme lancé depuis target\ (essais). Pas dans les versions publiées (build.ps1 pose
/// PLUME_RELEASE) : le chemin du dépôt, avec le nom de l'utilisateur, ne doit pas partir dans les exe.
const REPO_FONT: Option<&str> = match option_env!("PLUME_RELEASE") {
    Some(_) => None,
    None => Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/fonts/InterVariable.ttf")),
};

/// Où trouver Inter : à côté du programme (installé), sinon dans le dépôt (programme lancé depuis target\, essais).
pub fn font_path() -> Option<PathBuf> {
    let here = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join(FONT_FILE)));
    here.into_iter().chain(REPO_FONT.map(PathBuf::from)).find(|p| p.is_file())
}

/// Les styles de texte de l'interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Font {
    /// Texte courant, 13 px.
    Body,
    /// Texte courant en demi-gras (onglet actif, titres de lignes).
    BodyBold,
    /// Texte secondaire, 12 px (en-têtes de colonnes, barre d'état).
    Small,
    SmallBold,
    /// Titres, 15 px demi-gras.
    Title,
    /// Grand titre d'une page, 17 px demi-gras.
    Large,
    /// Titre principal d'une fenêtre, 24 px gras.
    Hero,
    /// Symboles de fenêtre (Segoe Fluent Icons), 10 px.
    Glyph,
}

impl Font {
    /// (police de symboles ?, taille en DIP, graisse)
    fn spec(self) -> (bool, f32, i32) {
        match self {
            Font::Body => (false, 13.0, 400),
            Font::BodyBold => (false, 13.0, 600),
            Font::Small => (false, 12.0, 400),
            Font::SmallBold => (false, 12.0, 600),
            Font::Title => (false, 15.0, 600),
            Font::Large => (false, 17.0, 600),
            Font::Hero => (false, 24.0, 700),
            Font::Glyph => (true, 10.0, 400),
        }
    }
    pub fn size(self) -> f32 {
        self.spec().1
    }
}

pub struct Gfx {
    pub d2d: ID2D1Factory,
    pub dw: IDWriteFactory,
    pub wic: IWICImagingFactory,
    /// Traits à bouts et angles arrondis, comme les icônes de Plume.
    pub round: ID2D1StrokeStyle,
    /// Inter, livrée avec l'app (sinon, si Windows ne peut pas la charger : « Segoe UI Variable Text », puis « Segoe UI »).
    pub ui_font: &'static str,
    /// Les polices livrées avec l'app (Inter), à donner à DirectWrite avec `ui_font` : voir [`Gfx::fonts_for`].
    pub ui_fonts: Option<IDWriteFontCollection>,
    /// La même police pour les champs de saisie Win32 (GDI), qui la nomment autrement.
    pub edit_font: &'static str,
    /// « Segoe Fluent Icons » (Windows 11), sinon « Segoe MDL2 Assets ».
    pub glyph_font: &'static str,
    formats: RefCell<HashMap<Font, IDWriteTextFormat>>,
    pub(super) icons: RefCell<HashMap<&'static str, ID2D1PathGeometry>>,
}

fn has_font(fonts: &IDWriteFontCollection, family: PCWSTR) -> bool {
    let (mut index, mut exists) = (0u32, BOOL(0));
    unsafe { fonts.FindFamilyName(family, &mut index, &mut exists).is_ok() && exists.as_bool() }
}

/// Inter, chargée depuis son fichier : pour DirectWrite (une collection à part, rien n'est installé dans Windows) et pour
/// les champs de saisie Win32 (GDI, réservée à ce processus). `None` sans le fichier, ou si Windows ne sait pas la charger.
/// Rend (collection, nom pour DirectWrite, nom pour GDI) : DirectWrite range la police variable sous « Inter Variable Text »
/// (ses 18 épaisseurs), GDI aussi, en régulier seulement.
fn bundled(dw: &IDWriteFactory) -> Option<(IDWriteFontCollection, &'static str, &'static str)> {
    unsafe {
        let f5: IDWriteFactory5 = dw.cast().ok()?;
        let path = HSTRING::from(font_path()?.as_os_str());
        let file = dw.CreateFontFileReference(&path, None).ok()?;
        let builder = f5.CreateFontSetBuilder().ok()?;
        builder.AddFontFile(&file).ok()?;
        let fonts: IDWriteFontCollection = f5.CreateFontCollectionFromFontSet(&builder.CreateFontSet().ok()?).ok()?.cast().ok()?;
        let name = ["Inter Variable Text", "Inter Variable", "Inter"].into_iter().find(|n| has_font(&fonts, PCWSTR(HSTRING::from(*n).as_ptr())))?;
        let gdi = AddFontResourceExW(&path, FR_PRIVATE, None);
        Some((fonts, name, if gdi == 0 { "Segoe UI" } else { "Inter Variable Text" }))
    }
}

impl Gfx {
    /// À appeler sur le fil de l'interface, COM initialisé.
    pub fn new() -> Result<Gfx> {
        super::crash::watch();
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let round = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    ..Default::default()
                },
                None,
            )?;
            let mut fonts = None;
            dw.GetSystemFontCollection(&mut fonts, false)?;
            let fonts = fonts.expect("polices du système");
            let (ui_fonts, ui_font, edit_font) = match bundled(&dw) {
                Some((c, name, gdi)) => (Some(c), name, gdi),
                None if has_font(&fonts, w!("Segoe UI Variable Text")) => (None, "Segoe UI Variable Text", "Segoe UI Variable Text"),
                None => (None, "Segoe UI", "Segoe UI"),
            };
            let glyph_font = if has_font(&fonts, w!("Segoe Fluent Icons")) { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" };
            Ok(Gfx { d2d, dw, wic, round, ui_font, ui_fonts, edit_font, glyph_font, formats: Default::default(), icons: Default::default() })
        }
    }

    /// La collection où DirectWrite doit chercher `family` : celle des polices livrées pour la police de l'interface,
    /// celle de Windows (`None`) pour toutes les autres.
    pub fn fonts_for(&self, family: &str) -> Option<&IDWriteFontCollection> {
        if family == self.ui_font { self.ui_fonts.as_ref() } else { None }
    }

    /// Format DirectWrite d'un style : une ligne, centrée en hauteur, coupée par « … » si elle dépasse.
    pub fn format(&self, font: Font) -> IDWriteTextFormat {
        if let Some(f) = self.formats.borrow().get(&font) {
            return f.clone();
        }
        let (glyph, size, weight) = font.spec();
        let name = if glyph { self.glyph_font } else { self.ui_font };
        let family: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        let f = unsafe {
            let f = self
                .dw
                .CreateTextFormat(
                    PCWSTR(family.as_ptr()),
                    self.fonts_for(name),
                    DWRITE_FONT_WEIGHT(weight),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!(""),
                )
                .expect("format de texte");
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            if !glyph && let Ok(sign) = self.dw.CreateEllipsisTrimmingSign(&f) {
                let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sign);
            }
            f
        };
        self.formats.borrow_mut().insert(font, f.clone());
        f
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

    /// Largeur d'un texte dans un style.
    fn width(g: &Gfx, font: Font, text: &str) -> f32 {
        let t: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let l = g.dw.CreateTextLayout(&t, &g.format(font), 10_000.0, 100.0).unwrap();
            let mut m = Default::default();
            l.GetMetrics(&mut m).unwrap();
            m.widthIncludingTrailingWhitespace
        }
    }

    #[test]
    fn the_interface_font_is_the_bundled_inter_with_its_weights() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let g = Gfx::new().unwrap();
        assert!(g.ui_font.starts_with("Inter"), "{}", g.ui_font);
        assert!(g.ui_fonts.is_some());
        // the edit boxes (GDI) find it too
        unsafe {
            use windows::Win32::Graphics::Gdi::{
                CreateCompatibleDC, CreateFontW, DeleteDC, DeleteObject, FONT_CHARSET, FONT_CLIP_PRECISION, FONT_OUTPUT_PRECISION, FONT_QUALITY, GetTextFaceW,
                SelectObject,
            };
            let dc = CreateCompatibleDC(None);
            let f = CreateFontW(
                -13,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                FONT_CHARSET(1),
                FONT_OUTPUT_PRECISION(0),
                FONT_CLIP_PRECISION(0),
                FONT_QUALITY(5),
                0,
                &HSTRING::from(g.edit_font),
            );
            let old = SelectObject(dc, f.into());
            let mut face = [0u16; 64];
            let n = GetTextFaceW(dc, Some(&mut face)) as usize;
            SelectObject(dc, old);
            let _ = DeleteObject(f.into());
            let _ = DeleteDC(dc);
            let face = String::from_utf16_lossy(&face[..n.saturating_sub(1)]);
            assert_eq!(face, g.edit_font);
        }
        // the format really uses Inter (not a silent fallback), and the semibold is a real heavier face
        let f = g.format(Font::BodyBold);
        let mut name = [0u16; 64];
        unsafe { f.GetFontFamilyName(&mut name).unwrap() };
        assert!(String::from_utf16_lossy(&name).starts_with("Inter"));
        let text = "Plume Music, every song you love";
        // real faces for each weight the apps use (400 to 700), not bold simulated by Windows
        unsafe {
            let fam = g.ui_fonts.as_ref().unwrap().GetFontFamily(0).unwrap();
            let real: Vec<i32> =
                (0..fam.GetFontCount()).map(|j| fam.GetFont(j).unwrap()).filter(|f| f.GetSimulations().0 == 0).map(|f| f.GetWeight().0).collect();
            assert!([400, 500, 600, 700].iter().all(|w| real.contains(w)), "{real:?}");
        }
        assert!(width(&g, Font::BodyBold, text) > width(&g, Font::Body, text) * 1.01);
        assert!(width(&g, Font::Body, text) > 100.0);
    }
}
