//! A take in the panel's words: what a toast says of its marks, and where the device scaled it.

use crate::words;
use eventfull_audio_in::{EventOwned, Gain, Rate, StopCauseOwned, TakeMarkOwned, TakeOwned, VolumeOwned};
use exact_units::Count;
use exact_units::units::Frame;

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

/// Who told a gap: a device that `flagged` it, else its positions, which do not add up.
fn teller(flagged: bool) -> &'static str {
    if flagged {
        "flagged by the device"
    } else {
        "told by the device's positions"
    }
}

/// What a toast says of `mark` in a take at `rate`.
pub fn told(mark: &TakeMarkOwned, rate: Rate) -> Told {
    let at = words::length(mark.at, rate);
    let (what, place) = match &mark.event {
        EventOwned::Discontinuity { lost, flagged, .. } => {
            let what = lost.map_or_else(|| "a gap, its length not told".to_owned(), |lost| many(lost, "frame", "lost"));
            (what, format!("at {at}, {}", teller(*flagged)))
        }
        EventOwned::Overrun { frames: dropped, .. } => (many(*dropped, "frame", "dropped"), format!("at {at}, this PC did not keep up")),
        EventOwned::Stalled { waited } => (format!("no data for {}", words::millis(*waited)), format!("at {at}, the recording goes on")),
        EventOwned::StateChanged { mute: true, .. } => ("the device is muted".to_owned(), format!("from {at}, the take is silent there")),
        EventOwned::StateChanged { volume, .. } => {
            (format!("gain now {}", words::gain(volume.master)), format!("from {at}, changed on the device"))
        }
        EventOwned::EventsLost { count } => (many(*count, "event", "lost"), format!("at {at}, the queue was full")),
        EventOwned::Padding { samples, .. } => (many(*samples, "sample", "with padding bits"), format!("at {at}, the bits are left out")),
        EventOwned::Stopped { cause } => return stopped(cause, &at),
        event => (plain(event).to_owned(), format!("at {at}")),
    };
    Told { what, place, ended: false }
}

/// The words of an `event` that tells no number.
const fn plain(event: &EventOwned) -> &'static str {
    match event {
        EventOwned::Started { .. } => "started",
        EventOwned::StartOffset { .. } => "start offset",
        _ => "a mark this app does not know",
    }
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
