//! The sound cards of this PC (DEV-19), whichever backend lists them: a card for each capture input, whose Record
//! connects it and asks the app for the Record panel at its input (REC-20). While none is listed, why. A PC no backend
//! serves shows the reason here. A Remote Desktop session says so too: its cards are Remote Audio, not this PC's own
//! (AUD-12).

use crate::Asks;
use crate::guard::Guards;
use crate::list;
use crate::model::Shown;
use crate::sources::{NO_SOUND, SOUND_DENIED};
use egui::{Context, Id, Ui};
use std::collections::BTreeSet;
use sw_across::Across;
use sw_api::sw_api_types::{RoleOwned, SessionId, SourceRefOwned};
use sw_api::sw_devices_api::{DeviceInfoOwned, SOUND_KEY_PREFIX, SoundCardsOwned};
use sw_module_menus::Entry;
use ve_theme::{Tone, UiExt as _};
use ww_api::prelude::MaxLen;

/// The path of a sound card's one stream.
const SOUND_PATH: &str = "samples";

/// Where the input a card's Record asked for waits for its tile, in egui's memory of the frame: [tell_record] takes it
/// in the same one.
fn record_id() -> Id {
    Id::unique("sw_devices_ui::record")
}

/// The input a card's Record asked the Record panel for in a session, for the app, which may draw another window.
#[derive(Default)]
struct Asked(Option<(SessionId, SourceRefOwned)>);

/// Asks for the Record panel at the input of the sound card under `role`.
pub(crate) fn ask_to_record(ctx: &Context, role: RoleOwned) {
    let path = MaxLen::new(SOUND_PATH.to_owned()).expect("seven bytes are within a path's limit");
    ctx.data_mut(|data| data.insert_temp(record_id(), Some(SourceRefOwned { role, path })));
}

/// Gives the app what [ask_to_record] asked in this frame, in the session that `session` names.
pub(crate) fn tell_record(ctx: &Context, session: impl FnOnce() -> Option<SessionId>) {
    let input = ctx.data_mut(|data| data.remove_temp::<Option<SourceRefOwned>>(record_id()).flatten());
    if let Some(asked) = input.and_then(|input| Some((session()?, input))) {
        Across::of(ctx).change(|Asked(held)| *held = Some(asked));
    }
}

/// The input whose Record panel a sound card's Record asked for since the last call, in any window, in a session that
/// `is_own` (REC-20); the app opens the panel at it and records nothing. The card may still be on its way to connected.
pub fn take_record(ctx: &Context, is_own: impl Fn(SessionId) -> bool) -> Option<SourceRefOwned> {
    Across::of(ctx).show(ctx, |Asked(asked)| asked.take_if(|(session, _)| is_own(*session)).map(|(_, input)| input))
}

/// Whether `device` is a sound card's capture input.
pub(crate) fn is_card(device: &DeviceInfoOwned) -> bool {
    device.key.0.starts_with(SOUND_KEY_PREFIX)
}

/// "Sound cards": its notices, then a card for each capture input listed.
pub(crate) fn section(ui: &mut Ui, (shown, entries): (&Shown, &[Entry]), busy: &BTreeSet<String>, asks: &mut Asks) {
    let cards: Vec<&DeviceInfoOwned> = shown.devices.iter().filter(|device| is_card(device)).collect();
    let title = if cards.is_empty() {
        "Sound cards".to_owned()
    } else {
        format!("Sound cards ({})", cards.len())
    };
    ui.section_header(title, "The sound cards of this PC: each capture input is listed as a device");
    notices(ui, shown, &cards);
    list::cards(ui, &cards, (shown, &mut Guards::default(), entries), busy, asks);
}

/// Why a remote session's cards are not this PC's own (AUD-12).
const WHY_REMOTE: &str = "This session runs through a Remote Desktop connection: Windows gives it Remote Audio, not \
                          this PC's own sound cards.";

/// The notices of the group, above its cards.
fn notices(ui: &mut Ui, shown: &Shown, cards: &[&DeviceInfoOwned]) {
    if matches!(shown.sources.sound, SoundCardsOwned::Listed { remote: true, .. }) {
        ve_theme::props::notice(ui, Tone::Warn, WHY_REMOTE);
    }
    if cards.is_empty() {
        ve_theme::props::notice(ui, Tone::Warn, why_none(&shown.sources.sound));
    }
}

/// Why the list holds no sound card.
fn why_none(sound: &SoundCardsOwned) -> String {
    match sound {
        SoundCardsOwned::Listed { backend, .. } => {
            format!(
                "No sound card is listed: {} finds no capture input. Plug one in and it shows here.",
                backend.as_str()
            )
        }
        SoundCardsOwned::Off { why } => format!("No sound card is listed: {}.", why.as_str()),
        SoundCardsOwned::Denied => format!("No sound card is listed: {SOUND_DENIED}."),
        SoundCardsOwned::Unsearched | SoundCardsOwned::Unknown(_) => format!("No sound card is listed: {NO_SOUND}."),
    }
}

#[cfg(test)]
mod tests {
    use super::{ask_to_record, take_record, tell_record};
    use sw_across::Across;
    use sw_api::sw_api_types::{RoleOwned, SessionId};
    use ww_api::prelude::MaxLen;

    #[test]
    fn a_cards_record_reaches_the_window_of_its_session_once() {
        let (across, tile, app) = (Across::default(), egui::Context::default(), egui::Context::default());
        let _windows = [across.join(&tile), across.join(&app)];
        let session = SessionId(3);
        ask_to_record(&tile, RoleOwned(MaxLen::new("audio0".to_owned()).expect("short")));
        tell_record(&tile, || Some(session));
        assert_eq!(take_record(&app, |id| id != session), None, "it waits for the window of its session");
        let asked = take_record(&app, |id| id == session).expect("asked in the other window");
        assert_eq!((asked.role.0.as_str(), asked.path.as_str()), ("audio0", "samples"));
        assert_eq!(take_record(&app, |_| true), None);
    }
}
