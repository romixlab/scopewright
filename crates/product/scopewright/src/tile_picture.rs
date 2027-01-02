//! File, Export a tile as a picture… (FILE-41): a tile of the window, or all of it, as an SVG or a PNG.

use eframe::egui;
use sw_panels::Api;
use sw_scene_ui::picture_ask::PictureAsk;
use sw_session_ui::Notice;
use ve_basics::actions::{Action, Fired};
use ve_theme::Tone;

/// The File menu's entry.
const OPEN: &str = "picture.export";

/// The File menu's entry, which the palette shows too.
pub(crate) fn action() -> Action {
    Action::new(OPEN, "Export a tile as a picture…")
        .group("File")
        .order(13)
        .help("Write a tile of this window, or the whole window, to an SVG or PNG file for a page, a report or a manual")
}

/// The dialog of one window and what it has to say.
pub(crate) struct TilePicture(PictureAsk);

impl TilePicture {
    pub(crate) fn new(api: Api) -> Self {
        Self(PictureAsk::new(api))
    }

    /// Opens the dialog when `fired` is its action; whether it was.
    pub(crate) fn fire(&mut self, ctx: &egui::Context, fired: &Fired) -> bool {
        if fired.id != OPEN {
            return false;
        }
        self.0.open();
        // this frame drew the windows as they were
        ctx.request_repaint();
        true
    }

    /// Draws the dialog; the files written and those that were not.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) -> Vec<Notice> {
        let said = self.0.poll(ctx).into_iter();
        said.map(|said| match said {
            Ok(text) => Notice::new(Tone::Good, text),
            Err(text) => Notice::new(Tone::Warn, text),
        })
        .collect()
    }
}
