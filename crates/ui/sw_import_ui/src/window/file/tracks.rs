//! A file that goes onto the timeline instead of into the tables: a sound, the signals of a simulation, or
//! the channels of a logic analyzer.

use super::captures::{self, Captures};
use super::readers::Readers;
use super::sound;
use super::waves::{self, Waves};
use egui::Ui;
use eventfull_reader_api::FoundOwned;
use sw_sound::FoundSound;
use ve_theme::Tone;
use ve_theme::props::notice;

/// What the file is.
pub(super) enum Tracks {
    Sound(FoundSound),
    Waves(Waves),
    Captures(Captures),
}

/// How the window speaks of it.
pub(super) struct Words {
    /// The way to take it in, and what that makes.
    pub way: (&'static str, &'static str),
    /// The button, and what it does.
    pub add: (&'static str, &'static str),
    /// Why a program can't give it, without a full stop.
    pub no_program: &'static str,
}

const SOUND: Words = Words {
    way: ("As a sound", "A track of the timeline, which plays"),
    add: ("Add the sound", "Reads the whole file and puts the sound on a track of its own"),
    no_program: "A sound is taken in by a reader of the app alone so far, not by a program",
};
const WAVES: Words = Words {
    way: ("As signals", "A lane of the timeline for each signal, in groups as its scopes"),
    add: ("Add the signals", "Reads the whole file and puts each signal on a lane of its own"),
    no_program: "Signals are taken in by a reader of the app alone so far, not by a program",
};
const CAPTURES: Words = Words {
    way: ("As a capture", "A lane of the timeline for the digital channels, and a curve for each analog one"),
    add: ("Add the capture", "Reads the whole file and puts its channels on lanes of their own"),
    no_program: "A capture is taken in by a reader of the app alone so far, not by a program",
};

/// What goes onto the timeline of what was `found`, or why it can't, without a full stop; `None` for a file of tables.
/// `before` is what the last look found.
pub(super) fn of(found: &FoundOwned, before: Option<&Result<Tracks, String>>) -> Option<Result<Tracks, String>> {
    let before = match before {
        Some(Ok(Tracks::Waves(waves))) => Some(waves),
        _ => None,
    };
    if let Some(waves) = waves::of(found, before) {
        return Some(Ok(Tracks::Waves(waves)));
    }
    match captures::of(found) {
        Some(captures) => Some(Ok(Tracks::Captures(captures))),
        None => sound::of(found).map(|sound| sound.map(Tracks::Sound)),
    }
}

/// How the window speaks of `tracks`.
pub(super) const fn words(tracks: &Result<Tracks, String>) -> &'static Words {
    match tracks {
        Ok(Tracks::Waves(_)) => &WAVES,
        Ok(Tracks::Captures(_)) => &CAPTURES,
        Ok(Tracks::Sound(_)) | Err(_) => &SOUND,
    }
}

/// Draws the `tracks`. Whether the person picked other scopes for the reader chosen of `readers`.
pub(super) fn show(ui: &mut Ui, tracks: &mut Result<Tracks, String>, readers: &mut Readers) -> bool {
    match tracks {
        Ok(Tracks::Sound(sound)) => sound::show(ui, sound),
        Ok(Tracks::Captures(captures)) => captures::show(ui, captures),
        Ok(Tracks::Waves(waves)) => return waves::show(ui, waves, readers),
        Err(why) => {
            notice(ui, Tone::Warn, format!("Its recordings can't be taken in: {why}."));
        }
    }
    false
}
