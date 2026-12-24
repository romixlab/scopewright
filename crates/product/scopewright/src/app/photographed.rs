//! The app's windows as the pictures of them are taken (AI-33).

use eframe::egui;
use egui::ViewportId;

use super::App;
use crate::pictures::Shown;
use crate::project_window::ProjectWindow;
use crate::window::Window;

impl App {
    /// Takes the pictures asked for since the last frame of the windows as it left them.
    pub(super) fn take_pictures(&mut self, ctx: &egui::Context) {
        // not `shown_windows`: `pictures` is borrowed apart from them
        let main = main_shown(&self.main);
        let windows: Vec<Shown<'_>> = core::iter::once(main).chain(self.windows.iter().map(shown)).collect();
        let commands = self.session.commands();
        let named = |tile| commands.agents().seats().into_iter().find(|seat| seat.tile == tile).map(|seat| seat.name);
        self.pictures.frame(ctx, &windows, &named);
    }

    /// The windows as last drawn, the main one first.
    pub(super) fn shown_windows(&self) -> Vec<Shown<'_>> {
        core::iter::once(main_shown(&self.main)).chain(self.windows.iter().map(shown)).collect()
    }
}

/// The main window with its tiles.
fn main_shown(main: &Window) -> Shown<'_> {
    Shown {
        viewport: ViewportId::ROOT,
        session: main.tabs.current(),
        window: main,
    }
}

/// The project window `own` with its tiles.
fn shown(own: &ProjectWindow) -> Shown<'_> {
    Shown {
        viewport: own.viewport(),
        session: own.session(),
        window: own.window(),
    }
}
