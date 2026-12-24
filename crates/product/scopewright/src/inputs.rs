//! What asks for the Record panel at one input, from outside the panel (REC-20): the toasts of the sound inputs' takes in
//! the main window (DEV-20), a track's menu and a sound card's Record on the Devices page.

use eframe::egui;
use sw_api::sw_api_types::{RoleOwned, SessionId, SourceRefOwned};
use sw_audio_in_ui::TakeToasts;
use ww_api::prelude::MaxLen;

/// The path of a sound card's one stream.
const SOUND_PATH: &str = "samples";

/// The toasts.
pub(crate) struct Inputs {
    toasts: TakeToasts,
}

impl Inputs {
    /// The toasts of the session of `api`.
    pub(crate) fn new(api: sw_panels::Api) -> Self {
        Self { toasts: TakeToasts::new(api) }
    }

    /// Takes what the cards answered.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
        self.toasts.poll(ctx);
    }

    /// Draws the toasts over the window; the input the person asked for in one.
    pub(crate) fn show(&mut self, ctx: &egui::Context) -> Option<SourceRefOwned> {
        sound_input(&self.toasts.show(ctx)?)
    }
}

/// The input a tile of `session`, in any window, asked the Record panel for since the last call: a track's menu, or the
/// Devices page.
pub(crate) fn asked(ctx: &egui::Context, session: SessionId) -> Option<SourceRefOwned> {
    // both are taken, so none waits for a later frame
    let (track, card) = (
        sw_timeline_ui::take_record(ctx, |id| id == session),
        sw_devices_ui::take_record(ctx, |id| id == session),
    );
    track.or(card)
}

/// The input of the sound card under `role`; `None` for a name longer than any role has.
pub(crate) fn sound_input(role: &str) -> Option<SourceRefOwned> {
    Some(SourceRefOwned {
        role: RoleOwned(MaxLen::new(role.to_owned()).ok()?),
        path: MaxLen::new(SOUND_PATH.to_owned()).ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::sound_input;

    #[test]
    fn a_toast_leads_to_the_samples_of_its_card() {
        let input = sound_input("audio0").expect("a short role");
        assert_eq!((input.role.0.as_str(), input.path.as_str()), ("audio0", "samples"));
        assert_eq!(sound_input(&"a".repeat(1_000)), None);
    }
}
