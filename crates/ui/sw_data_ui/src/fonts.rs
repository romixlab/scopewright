//! The glyph that a power of ten needs and the app's typefaces lack: the raised minus of `10⁻⁶`.

use egui::epaint::text::{FontData, FontInsert, FontPriority, InsertFontFamily};
use egui::{Context, FontFamily};

/// egui's name of its own monospace font, which has that glyph.
const EGUI_MONO: &str = "Hack";
/// The name it is added under.
const RAISED: &str = "sw-raised-minus";

/// Gives the proportional family of `ctx` egui's own monospace font as its last fallback, once; from the next frame on.
pub(crate) fn add_raised_minus(ctx: &Context) {
    let font = ctx.fonts(|fonts| {
        let fonts = &fonts.definitions().font_data;
        let is_added = fonts.contains_key(RAISED);
        fonts.get(EGUI_MONO).filter(|_| !is_added).map(|font| FontData::clone(font))
    });
    if let Some(font) = font {
        let last = InsertFontFamily { family: FontFamily::Proportional, priority: FontPriority::Lowest };
        ctx.add_font(FontInsert::new(RAISED, font, vec![last]));
    }
}
