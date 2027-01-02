//! What a file of a logic analyzer holds, for the person to see before it is taken in (FILE-39).

use super::words::{counted, number};
use core::time::Duration;
use egui::Ui;
use eventfull_reader_api::{Amount, FoundOwned, FoundTrackOwned, RecordingOwned};
use eventfull_table_api::ConditionValueOwned;
use sw_items::logic::{LOGIC_LENGTH_CONDITION, LOGIC_RATE_CONDITION};
use ve_theme::Tip;
use ve_theme::props::hint;
use ww_tape::samples::Scalar;
use ww_tape::{ItemsOwned, TrackKindOwned};

/// The channels in a file of a logic analyzer.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Captures {
    /// The digital channels, which share a lane.
    digital: u32,
    /// The analog channels, each a curve.
    analog: u32,
    /// How it was sampled; `None` where the reader does not say it.
    sampled: Option<Sampled>,
}

/// How a capture was sampled.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sampled {
    /// From the first sample to the last, without the pauses.
    length: Duration,
    /// The samples a second.
    rate: f64,
}

impl Sampled {
    /// Over `length`, `rate` times a second; `None` where it can be no rate.
    fn of(length: Duration, rate: f64) -> Option<Self> {
        (rate.is_finite() && rate > 0.0).then_some(Self { length, rate })
    }

    /// As the samples of `track` lie.
    fn of_samples(track: &FoundTrackOwned) -> Option<Self> {
        let (TrackKindOwned::Series(grid), Some(Amount::Stated(samples) | Amount::About(samples))) = (&track.def.kind, track.amount) else {
            return None;
        };
        let (num, den) = grid.period.parts();
        let period = num as f64 / den as f64 * 1e-9;
        Self::of(Duration::try_from_secs_f64(samples as f64 * period).ok()?, period.recip())
    }

    /// As the reader says it of `recording`: a bank of signals holds changes, no samples.
    fn of_conditions(recording: &RecordingOwned) -> Option<Self> {
        let said = |name: &str| {
            let condition = recording.conditions.iter().find(|condition| condition.name == name)?;
            let ConditionValueOwned::Number { value, .. } = condition.value else {
                return None;
            };
            Some(value)
        };
        Self::of(Duration::try_from_secs_f64(said(LOGIC_LENGTH_CONDITION)?).ok()?, said(LOGIC_RATE_CONDITION)?)
    }
}

/// The channels in what was `found`; `None` for a file of another kind. A sound says what it is made of, and its numbers have
/// no unit. A simulation says its scopes, and has signals of several bits.
pub(super) fn of(found: &FoundOwned) -> Option<Captures> {
    let [recording] = found.recordings.as_slice() else {
        return None;
    };
    if recording.about.is_some() || !found.parts.is_empty() {
        return None;
    }
    let mut captures = Captures::default();
    for track in &recording.tracks {
        match (&track.def.kind, &track.def.items) {
            (TrackKindOwned::Series(grid), ItemsOwned::Numbers { element, .. }) if element.scalar() == Scalar::Bool => {
                captures.digital += grid.channels.0;
            }
            (TrackKindOwned::Series(_), ItemsOwned::Numbers { unit: Some(_), .. }) => captures.analog += 1,
            (TrackKindOwned::Levels(bank), _) if bank.signals.iter().all(|signal| signal.width.0 == 1) => {
                captures.digital += bank.signals.len() as u32;
            }
            (TrackKindOwned::Series(_) | TrackKindOwned::Levels(_), _) => return None,
            _ => {}
        }
        captures.sampled = captures.sampled.or_else(|| Sampled::of_samples(track));
    }
    captures.sampled = Sampled::of_conditions(recording).or(captures.sampled);
    (captures.digital + captures.analog > 0).then_some(captures)
}

/// Its channels, length and rate: `8 digital channels and 2 analog channels, 1.5 s, 24000000 samples a second`. The channels
/// alone where the reader says no more.
fn says(captures: &Captures) -> String {
    let kinds = [(captures.digital, "digital channel"), (captures.analog, "analog channel")];
    let kinds = kinds.into_iter().filter(|(many, _)| *many > 0).map(|(many, name)| counted(many.into(), name));
    let kinds = kinds.collect::<Vec<_>>().join(" and ");
    let Some(Sampled { length, rate }) = captures.sampled else {
        return kinds;
    };
    format!("{kinds}, {} s, {} samples a second", number(length.as_secs_f64()), number(rate.round()))
}

/// Draws the `captures`.
pub(super) fn show(ui: &mut Ui, captures: &Captures) {
    let about = "What the reader finds: the channels, the time from the first sample to the last, and the samples a second. Where \
                 an export has the times of the changes and no rate, it is the rate with a sample at every change";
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
    use eventfull_table_api::ConditionOwned;
    use ww_api::prelude::UNib32;
    use ww_tape::bank::{LevelsDefOwned, SignalDefOwned, SignalLevels};
    use ww_tape::{ClockNum, TrackDefOwned, TrackNum, TrackRepeat, track_key};

    /// What a reader found: `tracks`, sampled for `length_s` at `rate` where it says so.
    fn found(tracks: Vec<FoundTrackOwned>, sampled: Option<(f64, f64)>) -> FoundOwned {
        let condition = |name: &str, value| ConditionOwned {
            name: name.to_owned(),
            value: ConditionValueOwned::Number { value, unit: String::new() },
        };
        let said = |(length, rate)| vec![condition(LOGIC_LENGTH_CONDITION, length), condition(LOGIC_RATE_CONDITION, rate)];
        let recording = RecordingOwned {
            name: "a capture".to_owned(),
            conditions: sampled.map(said).unwrap_or_default(),
            start: None,
            about: None,
            clocks: vec![],
            bundles: vec![],
            tracks,
        };
        FoundOwned { recordings: vec![recording], ..FoundOwned::default() }
    }

    /// A bank of signals, each of so many wires.
    fn bank(widths: &[u32]) -> FoundTrackOwned {
        let signal = |width: &u32| SignalDefOwned {
            width: UNib32(*width),
            levels: SignalLevels::Two,
            type_name: String::new(),
            value_names: UNib32(0),
        };
        let levels = LevelsDefOwned {
            signals: widths.iter().map(signal).collect(),
            scopes: vec![],
            names: vec![],
            value_names: vec![],
            early: 0,
        };
        let def = TrackDefOwned {
            number: TrackNum::new(1),
            key: track_key(0, &[]),
            clock: ClockNum::new(1),
            dimensions: vec![],
            items: ItemsOwned::RawBytes,
            label: "logic:0".to_owned(),
            repeat: TrackRepeat::Stream,
            kind: TrackKindOwned::Levels(levels),
            owner: [0; 32],
            relations: vec![],
            defined_twice: false,
        };
        FoundTrackOwned { def, amount: None }
    }

    #[test]
    fn a_bank_is_told_with_the_rate_and_length_its_reader_says() {
        let captures = of(&found(vec![bank(&[1, 1, 1])], Some((3.5e-6, 2e6)))).expect("a capture");
        assert_eq!(says(&captures), "3 digital channels, 3.5e-6 s, 2000000 samples a second");
    }

    #[test]
    fn a_bank_without_a_rate_is_told_by_its_channels_alone() {
        for sampled in [None, Some((1.0, 0.0)), Some((f64::NAN, 1e6))] {
            let captures = of(&found(vec![bank(&[1, 1])], sampled)).expect("a capture");
            assert_eq!(says(&captures), "2 digital channels");
        }
    }

    #[test]
    fn a_bank_with_vectors_is_of_no_logic_analyzer() {
        assert_eq!(of(&found(vec![bank(&[1, 8])], Some((1.0, 1e6)))), None);
        assert_eq!(of(&found(vec![], None)), None);
    }

    #[test]
    fn a_capture_is_told_by_its_channels_length_and_rate() {
        let captures = Captures {
            digital: 8,
            analog: 1,
            sampled: Sampled::of(Duration::from_millis(1_500), 24e6),
        };
        assert_eq!(says(&captures), "8 digital channels and 1 analog channel, 1.5 s, 24000000 samples a second");
        let curve = Captures { digital: 0, analog: 2, ..captures };
        assert_eq!(says(&curve), "2 analog channels, 1.5 s, 24000000 samples a second");
    }
}
