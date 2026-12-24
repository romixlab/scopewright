//! The sound cards of this PC (DEV-19), whichever backend lists them: a card for each capture input, whose Record
//! connects it and asks the app for the Record panel at its input (REC-20). While none is listed, why. A PC no backend
//! serves shows the reason here. A Remote Desktop session says so too: its cards are Remote Audio, not this PC's own
//! (AUD-12).

use crate::Asks;
use crate::list;
use crate::model::Shown;
use crate::sources::{NO_SOUND, SOUND_DENIED};
use egui::{Context, Id, Ui};
use std::collections::BTreeSet;
use sw_api::sw_api_types::{RoleOwned, SourceRefOwned};
use sw_api::sw_devices_api::{DeviceInfoOwned, SOUND_KEY_PREFIX, SoundCardsOwned};
use ve_theme::{Tone, UiExt as _};
use ww_api::prelude::MaxLen;

/// The path of a sound card's one stream.
const SOUND_PATH: &str = "samples";

/// Where the input a card's Record asked for waits for the window `ctx` draws, in egui's memory.
fn record_id(ctx: &Context) -> Id {
    Id::new("sw_devices_ui::record").with(ctx.viewport_id())
}

/// Asks the window `ctx` draws to open the Record panel at the input of the sound card under `role`.
pub(crate) fn ask_to_record(ctx: &Context, role: RoleOwned) {
    let path = MaxLen::new(SOUND_PATH.to_owned()).expect("seven bytes are within a path's limit");
    let id = record_id(ctx);
    ctx.data_mut(|data| data.insert_temp(id, Some(SourceRefOwned { role, path })));
    // the window drew the panel's place before the tiles
    ctx.request_repaint();
}

/// The input whose Record panel a sound card's Record asked the window `ctx` draws for since the last call (REC-20); the
/// app opens the panel at it and records nothing. The card may still be on its way to connected.
pub fn take_record(ctx: &Context) -> Option<SourceRefOwned> {
    let id = record_id(ctx);
    ctx.data_mut(|data| data.remove_temp::<Option<SourceRefOwned>>(id).flatten())
}

/// Whether `device` is a sound card's capture input.
pub(crate) fn is_card(device: &DeviceInfoOwned) -> bool {
    device.key.0.starts_with(SOUND_KEY_PREFIX)
}

/// "Sound cards": its notices, then a card for each capture input listed.
pub(crate) fn section(ui: &mut Ui, shown: &Shown, busy: &BTreeSet<String>, asks: &mut Asks) {
    let cards: Vec<&DeviceInfoOwned> = shown.devices.iter().filter(|device| is_card(device)).collect();
    let title = if cards.is_empty() {
        "Sound cards".to_owned()
    } else {
        format!("Sound cards ({})", cards.len())
    };
    ui.section_header(title, "The sound cards of this PC: each capture input is listed as a device");
    notices(ui, shown, &cards);
    list::cards(ui, &cards, shown, busy, asks);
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
