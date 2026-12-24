//! How a source's next recording is laid out on tracks (TL-296): its words wherever a source shows, and its layout in a
//! few of them.

use sw_api::sw_session_api::{SourceTakesOwned, TakeLayoutOwned, TakeSpread};

/// The segment that gives each channel a track.
pub const TRACK_EACH: &str = "A track each";
/// The segment that goes on the last recording's tracks.
pub const SAME_TRACKS: &str = "Same tracks";
/// The segment that begins new tracks.
pub const NEW_TRACKS: &str = "New tracks";

/// The heading over the rows.
pub const TRACKS: &str = "Tracks";

/// The layout in a few words: `ch 1 2 · one track`.
pub fn take_layout_summary(takes: &SourceTakesOwned) -> String {
    let tracks = match takes.layout.spread {
        TakeSpread::Apart => "a track each",
        TakeSpread::Together | TakeSpread::Unknown(_) => "one track",
    };
    let count = takes.channels.map_or(0, |count| count.get());
    let on: Vec<String> = (0..count)
        .filter(|channel| !is_off(&takes.layout, *channel))
        .map(|channel| number(channel).to_string())
        .collect();
    if on.is_empty() {
        tracks.to_owned()
    } else {
        format!("ch {} · {tracks}", on.join(" "))
    }
}

/// The number a person knows `channel`, counted from 0, by.
fn number(channel: u16) -> u32 {
    u32::from(channel).saturating_add(1)
}

/// Whether `layout` leaves out `channel`, counted from 0.
fn is_off(layout: &TakeLayoutOwned, channel: u16) -> bool {
    layout.off.iter().any(|off| off.get() == channel)
}
