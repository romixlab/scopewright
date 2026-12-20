//! A take in the panel's words: its size, its marks on the take strip, and what a toast says of a mark.

use crate::words;
use eventfull_audio_in::{EventOwned, Gain, Rate, StopCauseOwned, TakeMarkOwned, TakeOwned, VolumeOwned};
use exact_units::Count;
use exact_units::units::{Byte, Frame};

/// The decimal units a size is written in, from a thousand bytes up.
const SIZE_UNITS: [&str; 4] = ["kB", "MB", "GB", "TB"];

/// A size in decimal units with one decimal: `133.9 MB`, `1.2 kB`; whole bytes under a thousand.
pub fn size(stored: Count<Byte, u64>) -> String {
    if stored.get() < 1_000 {
        return format!("{} B", stored.get());
    }
    let mut value = stored.get() as f64 / 1e3;
    let mut unit = 0;
    while value >= 999.95 && unit + 1 < SIZE_UNITS.len() {
        value /= 1e3;
        unit += 1;
    }
    format!("{value:.1} {}", SIZE_UNITS[unit])
}

/// Frames at `rate` as minutes and whole seconds, for the strip: `2:41`.
pub fn minutes(frames: Count<Frame, u64>, rate: Rate) -> String {
    let length = words::length(frames, rate);
    length.split_once('.').map_or_else(|| length.clone(), |(whole, _hundredths)| whole.to_owned())
}

/// What happened at a mark, in a few words for the strip: `gap`, `gain −6 dB`, `device gone`.
pub fn mark_word(event: &EventOwned) -> String {
    match event {
        EventOwned::Discontinuity { .. } => "gap".to_owned(),
        EventOwned::Overrun { .. } => "overrun".to_owned(),
        EventOwned::Stalled { .. } => "stall".to_owned(),
        EventOwned::StateChanged { volume, mute } => state_word(volume, *mute),
        EventOwned::EventsLost { .. } => "events lost".to_owned(),
        EventOwned::Padding { .. } => "padding".to_owned(),
        EventOwned::Stopped { cause } => stop_word(cause).to_owned(),
        EventOwned::Started { .. } => "started".to_owned(),
        EventOwned::StartOffset { .. } => "start offset".to_owned(),
        EventOwned::Unknown(_) => "a newer mark".to_owned(),
    }
}

/// What the device was set to, for the strip.
fn state_word(volume: &VolumeOwned, mute: bool) -> String {
    if mute {
        "muted".to_owned()
    } else {
        format!("gain {}", words::gain(volume.master))
    }
}

/// How a stream ended, for the strip.
fn stop_word(cause: &StopCauseOwned) -> &'static str {
    match cause {
        StopCauseOwned::DeviceGone => "device gone",
        _ => "stopped",
    }
}

/// Where `mark` stands on the strip: whole seconds, hundredths where the stream ended.
pub fn mark_place(mark: &TakeMarkOwned, rate: Rate) -> String {
    match mark.event {
        EventOwned::Stopped { .. } => words::length(mark.at, rate),
        _ => minutes(mark.at, rate),
    }
}

/// The frames of `take` the device scaled or muted after a change it told, as spans from one mark to the next change
/// or the end.
pub fn scaled(take: &TakeOwned) -> Vec<(Count<Frame, u64>, Count<Frame, u64>)> {
    let changes: Vec<_> = take
        .marks
        .iter()
        .filter_map(|mark| match &mark.event {
            EventOwned::StateChanged { volume, mute } => Some((mark.at, *mute || !is_flat(volume))),
            _ => None,
        })
        .collect();
    let ends = changes.iter().skip(1).map(|(at, _)| *at).chain([take.length]);
    changes
        .iter()
        .zip(ends)
        .filter(|((_, scales), _)| *scales)
        .map(|((at, _), end)| (*at, end))
        .collect()
}

/// Whether `volume` passes the samples as they are: 0 dB.
fn is_flat(volume: &VolumeOwned) -> bool {
    let zero = |gain: Gain| gain.get() == 0.0;
    zero(volume.master) && volume.channels.iter().all(|gain| zero(*gain))
}

/// How many marks the take holds and how many older ones went: `2 marks`, `64 marks, 3 older not kept`, `no marks`.
pub fn mark_count(take: &TakeOwned) -> String {
    let held = take.marks.len();
    let kept = match held {
        0 => "no marks".to_owned(),
        1 => "1 mark".to_owned(),
        many => format!("{many} marks"),
    };
    match take.marks_dropped.get() {
        0 => kept,
        older => format!("{kept}, {} older not kept", words::grouped(older)),
    }
}

/// What a toast says of something that happened in a take, to someone looking elsewhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    /// What happened: `960 frames lost`.
    pub what: String,
    /// Where, and what it means: `at 4:00.00, flagged by the device`.
    pub place: String,
    /// Whether it ended the take.
    pub ended: bool,
}

/// What a toast says of `mark` in a take at `rate`.
pub fn told(mark: &TakeMarkOwned, rate: Rate) -> Told {
    let at = words::length(mark.at, rate);
    let (what, place) = match &mark.event {
        EventOwned::Discontinuity { lost, flagged, .. } => {
            let what = lost.map_or_else(|| "a gap, its length not told".to_owned(), |lost| many(lost, "frame", "lost"));
            let by = if *flagged {
                "flagged by the device"
            } else {
                "told by the device's positions"
            };
            (what, format!("at {at}, {by}"))
        }
        EventOwned::Overrun { frames: dropped, .. } => (many(*dropped, "frame", "dropped"), format!("at {at}, this PC did not keep up")),
        EventOwned::Stalled { waited } => (format!("no data for {}", words::millis(*waited)), format!("at {at}, the recording goes on")),
        EventOwned::StateChanged { mute: true, .. } => ("the device is muted".to_owned(), format!("from {at}, the take is silent there")),
        EventOwned::StateChanged { volume, mute: false } => {
            (format!("gain now {}", words::gain(volume.master)), format!("from {at}, changed on the device"))
        }
        EventOwned::EventsLost { count } => (many(*count, "event", "lost"), format!("at {at}, the queue was full")),
        EventOwned::Padding { samples, .. } => (many(*samples, "sample", "with padding bits"), format!("at {at}, the bits are left out")),
        EventOwned::Stopped { cause } => return stopped(cause, &at),
        EventOwned::Started { .. } | EventOwned::StartOffset { .. } | EventOwned::Unknown(_) => {
            (mark_word(&mark.event), format!("at {at}"))
        }
    };
    Told { what, place, ended: false }
}

/// What a toast says of a take that `cause` ended at `at`.
pub(crate) fn stopped(cause: &StopCauseOwned, at: &str) -> Told {
    let what = match cause {
        StopCauseOwned::DeviceGone => "device gone",
        StopCauseOwned::Caller => "stopped",
        StopCauseOwned::Invalidated { .. } => "the system took the device back",
        StopCauseOwned::Failed { .. } | StopCauseOwned::Unknown(_) => "the device failed",
    };
    Told {
        what: what.to_owned(),
        place: format!("recording stopped at {at}, take kept"),
        ended: true,
    }
}

/// `960 frames lost`, `1 event lost`: how many of `one`, and `what` became of them.
fn many<U>(of: Count<U, u64>, one: &str, what: &str) -> String {
    let ending = if of.get() == 1 { "" } else { "s" };
    format!("{} {one}{ending} {what}", words::grouped(of.get()))
}
