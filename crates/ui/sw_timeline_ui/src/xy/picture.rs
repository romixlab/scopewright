//! The XY view as a picture (TL-61): its menu's entry, and the window that asks for it.

use super::XyWidget;
use crate::pictures::{Path, menu};
use sw_capture::Captures;
use sw_commands::Commands;

impl XyWidget {
    /// Offers the picture of the view just drawn in its menu (TL-61), and shows the window that asks for it.
    pub(super) fn picture(&mut self, ctx: &egui::Context, (commands, captures): (&Commands, &Captures)) {
        let drawn = self.shown.as_ref().and_then(|shown| Some((&shown.view, &shown.response.as_ref()?.response)));
        if let Some((view, response)) = drawn {
            let off = view.path().is_none().then_some("The view shows no path yet");
            let size = response.rect.size();
            if menu(response, off)
                && let Some(path) = Path::of(ctx, captures.clock(), (view, size))
            {
                let project = self.follow.owner(commands).map_or_else(|| commands.session_name(), |owner| owner.name);
                self.pictures.open(path.request(&project, size), Box::new(path));
            }
        }
        self.pictures.show(ctx);
    }
}
