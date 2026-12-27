//! The export windows of a view: the one open last and those whose jobs go on unseen.

use crate::picture::DrawsPicture;
use crate::request::ExportRequest;
use crate::window::ExportWindow;
use egui::Context;
use sw_panels::{Api, Home};

/// Most exports followed at once: past it the oldest goes on without a notice at its end.
const FOLLOWED_MAX: usize = 8;

/// An export window with the copy of the view it draws.
type Open = (ExportWindow, Box<dyn DrawsPicture>);

/// The export windows of a view, the one open last and those whose jobs go on unseen. Transient: nothing of it is saved.
#[derive(Default)]
pub struct ExportWindows(Vec<Open>);

impl ExportWindows {
    /// Opens the window that asks how `request` is exported; `view` draws its pictures.
    pub fn open(&mut self, request: ExportRequest, view: Box<dyn DrawsPicture>) {
        let Some(window) = ExportWindow::new(request) else { return };
        if self.0.len() == FOLLOWED_MAX {
            self.0.remove(0);
        }
        self.0.push((window, view));
    }

    /// Shows the open one in the OS window of `ctx`, which `home` is, and follows the others.
    pub fn show(&mut self, ctx: &Context, (api, home): (&Api, &Home)) {
        if self.0.is_empty() {
            return;
        }
        let state = home.render_state();
        self.0.retain_mut(|(window, view)| window.show(ctx, (api, state.as_ref()), view.as_mut()));
    }
}
