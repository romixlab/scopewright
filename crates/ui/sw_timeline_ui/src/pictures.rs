//! A view as a picture for a report or a bug (TL-61): the window that asks for it, and the copy of the view it draws.
//!
//! A copy is made as the window opens and shares nothing with the view on screen but the store: the view goes on, plays
//! or records, and the picture shows what the person saw. The window draws the copy in an egui context of its own.
//!
//! The view may move to another OS window meanwhile, which has a context and a thread of its own: so a copy keeps no
//! context of a window, and what it drew in is made anew where the context is another.

use eventfull_gpu::GpuLanes;
use sw_export_ui::{PictureFact, PictureRequest, PictureWindow, Readiness};
use sw_panels::{Api, Home};
use ve_theme::menu::LinkButton;
use ve_widget::context::Context;

/// A copy of a view that draws itself off screen; it goes with its view to a window on another thread.
pub(crate) trait Drawing: Send {
    /// Draws the whole of `ui` and says whether it has loaded all it shows. The context of `ui` changes with each
    /// picture; `gpu` makes what draws through the GPU in it.
    fn draw(&mut self, ui: &mut egui::Ui, gpu: &dyn Fn() -> Option<GpuLanes>) -> Readiness;
}

/// Transient: the picture window of a view with the copy it draws. One at a time: it lies over the whole app.
#[derive(Default)]
pub(crate) struct Pictures {
    api: Option<Api>,
    /// The OS window the view is in, whose GPU draws the picture.
    home: Home,
    open: Option<(PictureWindow, Box<dyn Drawing>)>,
}

impl Pictures {
    /// Takes what the window needs from the widgets' context `cx`; `home` is the OS window of the view.
    pub(crate) fn init(&mut self, cx: &Context, home: &Home) {
        self.api = sw_panels::api(cx, home);
        self.home = home.clone();
    }

    /// Opens the window that asks how the picture of `view` is made.
    pub(crate) fn open(&mut self, request: PictureRequest, view: Box<dyn Drawing>) {
        self.open = Some((PictureWindow::new(request), view));
    }

    /// Shows the window, if one is open, in the OS window of `ctx`, where the view just drew.
    pub(crate) fn show(&mut self, ctx: &egui::Context) {
        let (Some((window, view)), Some(api)) = (&mut self.open, &self.api) else {
            return;
        };
        let state = self.home.render_state();
        let open = window.show(ctx, (api, state.as_ref()), &mut |ui, state| {
            let ctx = ui.ctx().clone();
            view.draw(ui, &|| GpuLanes::new(&ctx, Some(state)).ok())
        });
        if !open {
            self.open = None;
        }
    }
}

/// A line of where a picture is from.
pub(crate) fn fact(name: &str, value: impl Into<String>) -> PictureFact {
    PictureFact { name: name.to_owned(), value: value.into() }
}

/// The menu of the view drawn as `view`, which offers its picture; whether that was clicked. `off` says why there is
/// none.
pub(crate) fn menu(view: &egui::Response, off: Option<&str>) -> bool {
    let mut clicked = false;
    let about = "Writes the view as it shows now to a PNG or SVG file: asks the size, the colours and where to.";
    view.context_menu(|ui| {
        if ui.add(LinkButton::new("Picture…").tooltip(about).disabled_because(off)).clicked() {
            clicked = true;
            ui.close();
        }
    });
    clicked
}
