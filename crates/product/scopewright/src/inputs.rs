//! The toasts of the sound inputs' takes in the main window, and the way from one to its panel (DEV-20).

use eframe::egui;
use exact_units::units::Frame;
use exact_units::{Count, Index};
use sw_audio_in_ui::{TakeToasts, is_input_of, was_drawn};
use ve_app::Shell;

use crate::pages::Page;

/// Frames a panel has to draw itself once its page shows, before it counts as hidden behind another tab.
const FRAMES_TO_DRAW: Count<Frame, u64> = Count::new(3);

/// The toasts, and the panel being brought to the person.
pub(crate) struct Inputs {
    toasts: TakeToasts,
    /// The role whose page was shown, and the frame its panel must have drawn by.
    bringing: Option<(String, Index<Frame, u64>)>,
}

impl Inputs {
    /// The toasts of the session of `api`.
    pub(crate) fn new(api: sw_panels::Api) -> Self {
        Self { toasts: TakeToasts::new(api), bringing: None }
    }

    /// Takes what the cards answered; why a panel asked for did not open.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) -> Option<String> {
        self.toasts.poll(ctx)
    }

    /// Draws the toasts over the window of `shell`; the page that holds the panel the person asked for. A role without
    /// an open panel gets one on the page shown, and so does one whose panel stays hidden behind another tab.
    // TODO(DEV-22): bring the hidden tab forward once the shell can; a second panel of the role opens until then.
    pub(crate) fn show(&mut self, ctx: &egui::Context, shell: &Shell) -> Option<Page> {
        let frame = Index::<Frame, u64>::new(ctx.cumulative_frame_nr());
        if let Some((role, by)) = self.bringing.take() {
            if frame < by {
                self.bringing = Some((role, by));
                ctx.request_repaint();
            } else if !was_drawn(ctx, &role) {
                self.toasts.open(&role);
            }
        }
        let role = self.toasts.show(ctx)?;
        if was_drawn(ctx, &role) {
            return None;
        }
        let page = Page::ALL
            .into_iter()
            .find(|page| shell.page_widgets(page.key()).any(|widget| is_input_of(widget, &role)));
        if page.is_some() {
            self.bringing = Some((role, frame + FRAMES_TO_DRAW));
        } else {
            self.toasts.open(&role);
        }
        page
    }
}
