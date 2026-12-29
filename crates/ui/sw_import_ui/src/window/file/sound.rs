//! A file that is a sound: what the reader found, for the person to judge the settings by (FILE-23).

use super::words::{clause, counted, length, number};
use egui::Ui;
use eventfull_reader_api::FoundOwned;
use sw_sound::{FoundSound, Stored};
use ve_theme::props::{hint, notice};
use ve_theme::{Tip, Tone};

/// The sound in what was `found`, or why it can't be taken in, without a full stop; `None` for a file of tables.
pub(super) fn of(found: &FoundOwned) -> Option<Result<FoundSound, String>> {
    let is_sound = found.parts.is_empty() && !found.recordings.is_empty();
    is_sound.then(|| FoundSound::of(found).map_err(|error| clause(&error.to_string())))
}

/// Its length, rate, channels and kind of number: `3.5 s, 48000 Hz, 2 channels, 16-bit`.
fn says(sound: &FoundSound) -> String {
    let shape = sound.shape();
    let length = sound.samples().map_or_else(
        || "of a length the file does not say".to_owned(),
        |samples| {
            // a thousandth of a second is more than a person judges by
            let thousandths = (samples.get() as f64 * 1e3 / f64::from(shape.rate.get())).round();
            format!("{} s", number(thousandths / 1e3))
        },
    );
    let stored = match sound.stored() {
        Stored::I16 => "16-bit",
        Stored::I32 => "32-bit",
        Stored::F32 => "32-bit float",
        Stored::F64 => "64-bit float",
    };
    let channels = counted(u64::from(shape.channels.get()), "channel");
    format!("{length}, {} Hz, {channels}, {stored}", shape.rate)
}

/// Draws the `sound`.
pub(super) fn show(ui: &mut Ui, sound: &Result<FoundSound, String>) {
    match sound {
        Ok(sound) => {
            let about = "What the reader finds with these settings: its length, samples a second, channels, and how the project \
                         stores a sample";
            Tip::new("The sound").text(about).show(ui.strong("The file is a sound"));
            ui.label(says(sound));
            hint(ui, "It goes on a track of its own on the timeline, from now on.");
        }
        Err(why) => {
            notice(ui, Tone::Warn, format!("Its recordings can't be taken in: {why}."));
        }
    }
}

/// Says that the recordings of `found` stay out, where tables are taken in.
pub(super) fn beside_ui(ui: &mut Ui, found: &FoundOwned) {
    if !found.parts.is_empty() && !found.recordings.is_empty() {
        let recordings = counted(length(&found.recordings), "recording");
        notice(
            ui,
            Tone::Warn,
            format!("Left out: {recordings}. So far tables are taken in from a file that holds both."),
        );
    }
}
