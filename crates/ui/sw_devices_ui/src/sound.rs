//! The sound cards of this PC while none is listed (DEV-19): why, and the audio input panel (DEV-20), which says the
//! same and waits for a card. A PC no backend serves shows the reason here.

use crate::model::{Command, Open, Shown};
use crate::sources::NO_SOUND;
use crate::{Asks, role_key};
use egui::Ui;
use std::collections::BTreeSet;
use sw_api::sw_api_types::{ROLE_MAX, RoleOwned};
use sw_api::sw_devices_api::{SOUND_KEY_PREFIX, SoundCardsOwned};
use ve_theme::{ActionButton, Tone, UiExt as _};
use ww_api::prelude::MaxLen;

/// What the role of the audio input panel starts with when no role has a sound card.
const AUDIO_ROLE: &str = "audio";

/// The most numbers tried for a free role of [AUDIO_ROLE].
const AUDIO_ROLES_MAX: usize = 32;

/// Why the button is off while its last request is on its way.
const OPENING: &str = "The audio input panel is being opened";

/// "Sound cards", while the list holds none: why none is listed, and the button that opens the audio input panel.
pub(crate) fn section(ui: &mut Ui, shown: &Shown, busy: &BTreeSet<String>, asks: &mut Asks) {
    if shown.devices.iter().any(|device| device.key.0.starts_with(SOUND_KEY_PREFIX)) {
        return;
    }
    ui.section_header("Sound cards", "The sound cards of this PC: each capture input is listed as a device");
    ve_theme::props::notice(ui, Tone::Warn, why_none(&shown.sources.sound));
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
        SoundCardsOwned::Listed { backend } => {
            format!(
                "No sound card is listed: {} finds no capture input. Plug one in and it shows here.",
                backend.as_str()
            )
        }
        SoundCardsOwned::Off { why } => format!("No sound card is listed: {}.", why.as_str()),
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
