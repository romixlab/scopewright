//! The look every window has: a theme or a zoom the person picks in one is that of all. Each window runs in an egui
//! context of its own, which keeps both.

use egui::ThemePreference;
use sw_panels::across::Across;

/// What the person picks of the look.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Look {
    theme: ThemePreference,
    zoom: f32,
}

/// The look last picked, in whichever window.
#[derive(Default, PartialEq)]
struct Picked(Option<Look>);

impl Look {
    fn of(ctx: &egui::Context) -> Self {
        Self {
            theme: ctx.options(|options| options.theme_preference),
            zoom: ctx.zoom_factor(),
        }
    }

    fn give(self, ctx: &egui::Context) {
        ctx.set_theme(self.theme);
        ctx.set_zoom_factor(self.zoom);
    }
}

/// Keeps the look of one window that of the others.
#[derive(Default)]
pub(crate) struct Follows {
    /// The look the window had in its last frame.
    last: Option<Look>,
}

impl Follows {
    /// Tells the other windows a look picked in the window of `ctx` since its last frame, or takes the one picked in
    /// another. Called once a frame of the window.
    pub(crate) fn frame(&mut self, ctx: &egui::Context) {
        let own = Look::of(ctx);
        let across = Across::of(ctx);
        let picked = across.show(ctx, |Picked(look)| *look);
        let is_picked_here = self.last.is_some_and(|last| last != own);
        self.last = match picked {
            Some(look) if !is_picked_here && look != own => {
                look.give(ctx);
                Some(look)
            }
            Some(_) if !is_picked_here => Some(own),
            _ => {
                across.give(Picked(Some(own)));
                Some(own)
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::Follows;
    use egui::{Context, RawInput, ThemePreference};
    use sw_panels::across::Across;

    fn frame(ctx: &Context, follows: &mut Follows) {
        let mut out = ctx.run_ui(RawInput::default(), |ui| follows.frame(ui.ctx()));
        out.textures_delta.clear(); // no painter here
    }

    #[test]
    fn a_theme_picked_in_one_window_is_that_of_the_other() {
        let across = Across::default();
        let windows = [Context::default(), Context::default()];
        let _joined = windows.each_ref().map(|ctx| across.join(ctx));
        let mut follows = [Follows::default(), Follows::default()];
        let mut both = || windows.iter().zip(&mut follows).for_each(|(ctx, follows)| frame(ctx, follows));
        both();
        windows[1].set_theme(ThemePreference::Light);
        both();
        both();
        assert_eq!(windows[0].options(|o| o.theme_preference), ThemePreference::Light);
        windows[0].set_theme(ThemePreference::Dark);
        both();
        both();
        assert_eq!(windows[1].options(|o| o.theme_preference), ThemePreference::Dark, "and back");
    }
}
