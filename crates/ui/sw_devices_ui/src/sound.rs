//! The sound cards of this PC (DEV-19), whichever backend lists them: a card for each capture input, opened as any
//! device and offering its audio input panel (DEV-20). While none is listed, why, and the panel, which says the same
//! and waits for a card. A PC no backend serves shows the reason here. A Remote Desktop session says so too: its
//! cards are Remote Audio, not this PC's own (AUD-12).

use crate::list;
use crate::model::{Command, Open, Shown};
use crate::sources::{NO_SOUND, SOUND_DENIED};
use crate::{Asks, role_key};
use egui::Ui;
use std::collections::BTreeSet;
use sw_api::sw_api_types::{ROLE_MAX, RoleOwned};
use sw_api::sw_devices_api::{DeviceInfoOwned, SOUND_KEY_PREFIX, SoundCardsOwned};
use ve_theme::{ActionButton, Tone, UiExt as _};
use ww_api::prelude::MaxLen;

/// What the role of the audio input panel starts with when no role has a sound card.
const AUDIO_ROLE: &str = "audio";

/// The most numbers tried for a free role of [AUDIO_ROLE].
const AUDIO_ROLES_MAX: usize = 32;

/// Why the button is off while its last request is on its way.
const OPENING: &str = "The audio input panel is being opened";

/// Whether `device` is a sound card's capture input.
pub(crate) fn is_card(device: &DeviceInfoOwned) -> bool {
    device.key.0.starts_with(SOUND_KEY_PREFIX)
}

/// "Sound cards": its notices, then a card for each capture input listed, or the button that opens the audio input
/// panel while none is.
pub(crate) fn section(ui: &mut Ui, shown: &Shown, busy: &BTreeSet<String>, asks: &mut Asks) {
    let cards: Vec<&DeviceInfoOwned> = shown.devices.iter().filter(|device| is_card(device)).collect();
    let title = if cards.is_empty() {
        "Sound cards".to_owned()
    } else {
        format!("Sound cards ({})", cards.len())
    };
    ui.section_header(title, "The sound cards of this PC: each capture input is listed as a device");
    notices(ui, shown, &cards);
    if cards.is_empty() {
        audio_input(ui, shown, busy, asks);
    } else {
        list::cards(ui, &cards, shown, busy, asks);
    }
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

/// The button that opens the audio input panel on a free role, while no card is listed.
fn audio_input(ui: &mut Ui, shown: &Shown, busy: &BTreeSet<String>, asks: &mut Asks) {
    let Some(role) = audio_role(shown) else {
        return;
    };
    let name = role.0.as_str().to_owned();
    let help = format!(
        "Opens the audio input panel of {name}: a sound card's probe, settings, recording and notices. Without a card \
         it says what is missing and waits for one"
    );
    let opening = busy.contains(&role_key(&name));
    let button = ActionButton::new("Audio input…", help).disabled_because(opening.then_some(OPENING));
    if ui.add(button).clicked() {
        let what = format!("Open the audio input of {name}");
        asks.send_role(&name, Command::Open(Open::AudioInput(role)), what);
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

/// The role the panel opens on: the first `audioN` that no device holds, so a role kept waiting for its card is
/// opened again rather than a new one.
fn audio_role(shown: &Shown) -> Option<RoleOwned> {
    let held = |name: &str| shown.roles.iter().any(|binding| binding.role.0.as_str() == name && binding.device.is_some());
    let free = (0..AUDIO_ROLES_MAX).map(|n| format!("{AUDIO_ROLE}{n}")).find(|name| !held(name))?;
    MaxLen::<String, ROLE_MAX>::new(free).ok().map(RoleOwned)
}
