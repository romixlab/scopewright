//! What a file of a logic analyzer holds, for the person to see before it is taken in (FILE-39).

use super::words::{counted, number};
use egui::Ui;
use eventfull_reader_api::{Amount, FoundOwned, FoundTrackOwned};
use ve_theme::Tip;
use ve_theme::props::hint;
use ww_si::Nanos;
use ww_tape::samples::Scalar;
use ww_tape::{GridDefOwned, ItemsOwned, TrackKindOwned};

/// The channels in a file of a logic analyzer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Captures {
    /// The digital channels, which share a lane.
    digital: u32,
    /// The analog channels, each a curve.
    analog: u32,
    /// From the first sample to the last, without the pauses.
    length: Nanos<u64>,
    /// The samples a second.
    rate: f64,
}

/// The channels in what was `found`; `None` for a file of another kind. A sound says what it is made of, and its numbers have
/// no unit.
pub(super) fn of(found: &FoundOwned) -> Option<Captures> {
    let [recording] = found.recordings.as_slice() else {
        return None;
    };
    if recording.about.is_some() || !found.parts.is_empty() {
        return None;
    }
    let (mut digital, mut analog, mut shape) = (0, 0, None);
    for (track, grid) in recording.tracks.iter().filter_map(|track| Some((track, series(track)?))) {
        match &track.def.items {
            ItemsOwned::Numbers { element, .. } if element.scalar() == Scalar::Bool => digital += grid.channels.0,
            ItemsOwned::Numbers { unit: Some(_), .. } => analog += 1,
            _ => return None,
        }
        shape = shape.or(track.amount.map(|amount| (amount, grid)));
    }
    let (amount, grid) = shape?;
    let (Amount::Stated(samples) | Amount::About(samples)) = amount else {
        return None;
    };
    let (num, den) = grid.period.parts();
    let period = num as f64 / den as f64 * 1e-9;
    Some(Captures {
        digital,
        analog,
        length: Nanos::new((samples as f64 * period * 1e9).round() as u64),
        rate: period.recip(),
    })
}

fn series(track: &FoundTrackOwned) -> Option<&GridDefOwned> {
    match &track.def.kind {
        TrackKindOwned::Series(grid) => Some(grid),
        _ => None,
    }
}

/// Its channels, length and rate: `8 digital channels and 2 analog channels, 1.5 s, 24000000 samples a second`.
fn says(captures: &Captures) -> String {
    let kinds = [(captures.digital, "digital channel"), (captures.analog, "analog channel")];
    let kinds = kinds.into_iter().filter(|(many, _)| *many > 0).map(|(many, name)| counted(many.into(), name));
    let length = captures.length.get() as f64 / 1e9;
    let kinds = kinds.collect::<Vec<_>>().join(" and ");
    format!("{kinds}, {} s, {} samples a second", number(length), number(captures.rate.round()))
}

/// Draws the `captures`.
pub(super) fn show(ui: &mut Ui, captures: &Captures) {
    let about = "What the reader finds: the channels, the time from the first sample to the last, and the samples a second";
    Tip::new("The capture").text(about).show(ui.strong("The file is a capture of a logic analyzer"));
    ui.label(says(captures));
    if captures.digital > 0 {
        hint(ui, "The digital channels share a lane, which protocol decoders read.");
    }
    if captures.analog > 0 {
        hint(ui, "Each analog channel is a curve in volts.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_capture_is_told_by_its_channels_length_and_rate() {
        let captures = Captures {
            digital: 8,
            analog: 1,
            length: Nanos::new(1_500_000_000),
            rate: 24e6,
        };
        assert_eq!(says(&captures), "8 digital channels and 1 analog channel, 1.5 s, 24000000 samples a second");
        let curve = Captures { digital: 0, analog: 2, ..captures };
        assert_eq!(says(&curve), "2 analog channels, 1.5 s, 24000000 samples a second");
    }
}
