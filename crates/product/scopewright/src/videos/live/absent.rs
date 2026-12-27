//! The web build makes no films: the browser gives no files.

use eframe::{egui, egui_wgpu::RenderState};
use std::sync::Arc;
use sw_api::sw_picture_api::PictureError;
use sw_api::sw_picture_api::video::{ClipEnd, ClipId};
use sw_commands::{Commands, FilmWanted, RenderWanted, Videographer};
use sw_video::ClipTeller;
use wire_weaver::call::BoxFuture;

use super::FilmShown;

/// Why there is no film.
const NO_FILES: &str = "the browser gives no files";

/// The films of the app: none.
pub(crate) struct Films;

impl Films {
    /// With the videographer to give the session's commands.
    pub(crate) fn new(_ctx: &egui::Context, _state: Option<RenderState>, _commands: &Commands) -> (Self, Arc<dyn Videographer>) {
        (Self, Arc::new(NoVideographer))
    }

    /// Once a frame of the main window.
    pub(crate) fn frame(&mut self, _ctx: &egui::Context, _commands: &Commands) {}

    /// The films of the screen.
    pub(crate) fn shown(&self) -> Vec<FilmShown> {
        Vec::new()
    }

    /// Makes the voice of `clip` silence, or heard again.
    pub(crate) fn mute(&self, _clip: ClipId, _is_muted: bool) {}
}

/// Once a frame of every window that has a menu.
pub(crate) fn follow(_ctx: &egui::Context) {}

/// Once a frame of every window of tiles alone.
pub(crate) fn follow_drawn(_ctx: &egui::Context) {}

/// Refuses every film.
struct NoVideographer;

impl Videographer for NoVideographer {
    fn film(&self, _wanted: FilmWanted, teller: ClipTeller) -> BoxFuture<'static, Result<(), PictureError>> {
        teller.failed(NO_FILES);
        Box::pin(async { Err(PictureError::NotDrawn) })
    }

    fn stop(&self, _clip: ClipId, _end: ClipEnd) {}

    fn render(&self, _wanted: RenderWanted, teller: ClipTeller) {
        teller.failed(NO_FILES);
    }
}
