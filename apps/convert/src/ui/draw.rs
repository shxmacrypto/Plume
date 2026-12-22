//! Plume Convert's own icons.

use plume_ui::icons::{Icon, Part};

/// Plume Convert's icons (16 × 16, round strokes like Plume's).
pub mod ic {
    use super::*;
    use Part::{C, P, R};

    macro_rules! icons {
        ($($id:ident = [$($part:expr),+ $(,)?];)+) => {
            $(pub const $id: Icon = Icon { name: concat!("convert_", stringify!($id)), vb: 16.0, parts: &[$($part),+] };)+
        };
    }

    icons! {
        PHONE = [R(4.5, 1.5, 7.0, 13.0, 1.8), P("M7 12h2")];
        CHAT = [P("M3 3.5h10v7H7.5L4.5 13v-2.5H3z"), P("M6 7h.01M8 7h.01M10 7h.01")];
        SHRINK = [P("M2.5 6.5h4v-4M13.5 9.5h-4v4M6.5 6.5 2.5 2.5M9.5 9.5l4 4")];
        NOTE = [P("M6 12V3.5l7-1.5v8.5"), C(4.3, 12.0, 1.7), C(11.3, 10.5, 1.7)];
        GIF = [R(1.5, 3.5, 13.0, 9.0, 2.0), P("M6 6.5H4.8v3H6V8.3M8 6.5v3M10.3 9.5v-3h1.9M10.3 8h1.5")];
        IMAGE = [R(2.0, 3.0, 12.0, 10.0, 2.0), C(6.0, 6.5, 1.2), P("m2.5 11.5 3.5-3.5 3 3 2-2 2.5 2.5")];
        FRAMES = [R(2.0, 2.0, 5.0, 5.0, 1.2), R(9.0, 2.0, 5.0, 5.0, 1.2), R(2.0, 9.0, 5.0, 5.0, 1.2), R(9.0, 9.0, 5.0, 5.0, 1.2)];
        SCISSORS = [C(4.5, 4.5, 2.0), C(4.5, 11.5, 2.0), P("M6.2 5.7 13.5 12M6.2 10.3 13.5 4")];
        MUTE = [P("M2.5 6h2.5L8.5 3v10L5 10H2.5z"), P("m11 6 3.5 4M14.5 6 11 10")];
        ROTATE = [P("M3 8a5 5 0 1 0 1.5-3.6M3 2.5v3h3")];
        SLIDERS = [P("M2.5 4.5h3.2M8.9 4.5h4.6M2.5 11.5h6.6M12.3 11.5h1.2"), C(7.3, 4.5, 1.6), C(10.7, 11.5, 1.6)];
        DROP = [P("M8 2.5v7.5M5 7l3 3 3-3M2.5 10.5v2a1.5 1.5 0 0 0 1.5 1.5h8a1.5 1.5 0 0 0 1.5-1.5v-2")];
        CONVERT = [P("M3 5.5h9.5M10 3l2.5 2.5L10 8M13 10.5H3.5M6 8l-2.5 2.5L6 13")];
        VIDEO = [R(1.5, 3.5, 9.5, 9.0, 2.0), P("m11 7 3.5-2v6L11 9")];
    }
}
