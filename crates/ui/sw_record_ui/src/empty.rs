//! What the panel says while the session has no input: what to plug in, what works on this system, or which privacy
//! setting is in the way.
//!
//! The panel follows the session's sources, so an input that is plugged in takes the place of this by itself.

use egui::Ui;
use sw_api::sw_devices_api::SoundCardsOwned;
use ve_theme::{EmptyAction, EmptyState};

/// The title of the panel while the session has no input and nothing is in the way.
pub const NO_INPUT: &str = "Plug in a microphone, a sound card or a measuring device.";

/// What happens once one is plugged in.
const APPEARS: &str = "It appears here by itself.";
/// The button that looks for devices further away.
const LOOK: &str = "Look for devices…";
/// What it does.
const LOOK_TIP: &str = "Opens Devices, to add one over the network";

/// The title where no sound card is ever listed: macOS, a browser.
const NOT_HERE: &str = "Sound cards are recorded in the app for Linux and Windows.";
/// What works there.
const NOT_HERE_TEXT: &str = "Measuring devices work here too.";
/// The button that adds one.
const CONNECT: &str = "Connect a device…";
/// What it does.
const CONNECT_TIP: &str = "Opens Devices";

/// The title while the system lists no sound card though the app could record one.
const REFUSED: &str = "The sound cards of this computer cannot be listed.";

/// The title while Windows keeps the inputs from programs.
const DENIED_WINDOWS: &str = "Windows does not let programs use the microphone.";
/// What to turn on there.
const DENIED_WINDOWS_TEXT: &str = "Turn on “Let desktop apps access your microphone”, then come back: the input appears by itself.";
/// The title while another system keeps the inputs from programs.
const DENIED: &str = "The system does not let this program use the sound cards.";
/// What to do there.
const DENIED_TEXT: &str = "Allow it in the system's settings, then come back: the input appears by itself.";
/// The button that opens the setting.
const SETTING: &str = "Open the Windows setting";
/// What it does.
const SETTING_TIP: &str = "Opens Privacy and security, Microphone";
/// Why it is off elsewhere.
const NO_SETTING: &str = "Only Windows has a settings page for this: allow this program the sound cards by hand";

/// Whether this build records sound cards at all.
const RECORDS_SOUND: bool = cfg!(any(target_os = "windows", target_os = "linux"));

/// The id of the button that opens Devices.
const DEVICES_ID: &str = "devices";
/// The id of the button that opens the privacy setting.
const PRIVACY_ID: &str = "privacy";

/// Why the session has no input.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum Nothing {
    /// Nothing is plugged in.
    #[default]
    Unplugged,
    /// A privacy setting of the system keeps the inputs from programs.
    Denied,
    /// No sound card is recorded on this system.
    NotHere,
    /// The system refused to list its sound cards, for this reason.
    Refused(String),
}

impl Nothing {
    /// Why there is no input, from what the hub tells of the sound cards.
    pub(crate) fn of(sound: &SoundCardsOwned) -> Self {
        match sound {
            SoundCardsOwned::Denied => Self::Denied,
            SoundCardsOwned::Off { .. } if !RECORDS_SOUND => Self::NotHere,
            SoundCardsOwned::Off { why } => Self::Refused(why.as_str().to_owned()),
            SoundCardsOwned::Listed { .. } | SoundCardsOwned::Unsearched | SoundCardsOwned::Unknown(_) => Self::Unplugged,
        }
    }
}

/// Where a click in the empty panel leads: outside the panel, so its host opens it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// The Devices page, where a device is found and connected.
    Devices,
    /// The system's privacy setting for the microphone.
    Privacy,
}

/// Draws the panel without an input, which has none because of `why`; where a click leads.
pub(crate) fn empty(ui: &mut Ui, why: &Nothing) -> Option<Way> {
    let look = EmptyAction::new(DEVICES_ID, LOOK, LOOK_TIP);
    let state = match why {
        Nothing::Unplugged => EmptyState::new(NO_INPUT).text(APPEARS).action(look),
        Nothing::Denied => denied(cfg!(target_os = "windows")),
        Nothing::NotHere => {
            let connect = EmptyAction::new(DEVICES_ID, CONNECT, CONNECT_TIP);
            EmptyState::new(NOT_HERE).text(NOT_HERE_TEXT).action(connect)
        }
        Nothing::Refused(why) => EmptyState::new(REFUSED).text(format!("{why}. {NOT_HERE_TEXT}")).action(look),
    };
    match state.show(ui).clicked?.as_str() {
        DEVICES_ID => Some(Way::Devices),
        PRIVACY_ID => Some(Way::Privacy),
        _ => None,
    }
}

/// The privacy setting is in the way, on `windows` or on a system without a page for it.
fn denied(windows: bool) -> EmptyState {
    let open = EmptyAction::new(PRIVACY_ID, SETTING, SETTING_TIP);
    if windows {
        EmptyState::new(DENIED_WINDOWS).text(DENIED_WINDOWS_TEXT).action(open)
    } else {
        EmptyState::new(DENIED).text(DENIED_TEXT).action(open.disabled_because(NO_SETTING))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CONNECT, DENIED_WINDOWS, LOOK, NO_INPUT, NO_SETTING, NOT_HERE, Nothing, PRIVACY_ID, RECORDS_SOUND, SETTING, Way, denied, empty,
    };
    use egui::{Ui, vec2};
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    use sw_api::sw_devices_api::SoundCardsOwned;
    use ww_api::prelude::MaxLen;

    /// The narrow panel of the States page.
    const NARROW: egui::Vec2 = vec2(344.0, 420.0);

    /// What `draw` shows in the narrow panel, and what it gave back last that was not `None`.
    fn shown<T: 'static>(mut draw: impl FnMut(&mut Ui) -> Option<T> + 'static) -> Harness<'static, Option<T>> {
        let frame = move |ui: &mut Ui, got: &mut Option<T>| {
            if let Some(new) = draw(ui) {
                *got = Some(new);
            }
        };
        let mut h = Harness::builder()
            .with_context_setup(ve_theme::setup)
            .with_size(NARROW)
            .wgpu()
            .build_ui_state(frame, None);
        // the first frames were laid out without the theme
        h.run_steps(3);
        h
    }

    #[test]
    fn without_a_device_the_panel_says_what_to_plug_in_and_leads_to_devices() {
        let mut h = shown(|ui| empty(ui, &Nothing::Unplugged));
        assert!(h.query_by_label(NO_INPUT).is_some(), "it says what to plug in");
        h.snapshot_options("empty_unplugged", &sw_ui_testkit::snapshot_options());
        h.get_by_label(LOOK).click();
        h.run_steps(2);
        assert_eq!(*h.state(), Some(Way::Devices), "the button leads to Devices");
    }

    #[test]
    fn where_no_sound_card_is_recorded_the_panel_says_what_works() {
        let mut h = shown(|ui| empty(ui, &Nothing::NotHere));
        assert!(h.query_by_label(NOT_HERE).is_some(), "it says where sound cards are recorded");
        h.snapshot_options("empty_not_here", &sw_ui_testkit::snapshot_options());
        h.get_by_label(CONNECT).click();
        h.run_steps(2);
        assert_eq!(*h.state(), Some(Way::Devices), "measuring devices are connected in Devices");
    }

    #[test]
    fn a_privacy_setting_in_the_way_is_named_and_opened() {
        let mut h = shown(|ui| denied(true).show(ui).clicked);
        assert!(h.query_by_label(DENIED_WINDOWS).is_some(), "it names the system");
        h.snapshot_options("empty_denied", &sw_ui_testkit::snapshot_options());
        h.get_by_label(SETTING).click();
        h.run_steps(2);
        assert_eq!(h.state().as_deref(), Some(PRIVACY_ID), "the button opens the setting");
    }

    #[test]
    fn a_system_without_a_page_for_the_setting_says_so() {
        let mut h = shown(|ui| denied(false).show(ui).clicked);
        assert!(h.query_by_label(NO_SETTING).is_some(), "the reason stands under the button");
        h.get_by_label(SETTING).click();
        h.run_steps(2);
        assert_eq!(*h.state(), None, "the button is off");
    }

    #[test]
    fn the_reason_comes_from_what_the_hub_tells_of_the_sound_cards() {
        let off = SoundCardsOwned::Off { why: MaxLen::new("no answer".to_owned()).expect("short") };
        let refused = if RECORDS_SOUND {
            Nothing::Refused("no answer".to_owned())
        } else {
            Nothing::NotHere
        };
        assert_eq!(Nothing::of(&off), refused, "a system that lists none says why");
        assert_eq!(Nothing::of(&SoundCardsOwned::Denied), Nothing::Denied, "the setting in the way is told apart");
        assert_eq!(Nothing::of(&SoundCardsOwned::Unsearched), Nothing::Unplugged, "nothing is in the way");
    }
}
