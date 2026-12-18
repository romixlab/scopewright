//! What the head of a result lane says (TL-249): a track that takes an analysis several times has a result lane per
//! run of it, and each head names the settings that set it apart from its siblings, "FFT 1024 · Blackman-Harris". A
//! lane alone, or one whose siblings differ in nothing, says its number.

use crate::offers::{Known, time_words};
use std::collections::BTreeMap;
use sw_api_types::{TrackId, TrackRef};
use sw_session_api::{BurstsSettings, RateSettingsOwned, ResultLane, Thresholds};

/// What the head of a result lane says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    /// The output track whose lane's head it is on.
    pub track: TrackId,
    /// The settings that set it apart, " · " between them.
    pub text: String,
    /// What the text is, and every setting of the lane.
    pub hover: String,
}

/// A result lane of one kind: its input, its number, its output track and its settings in words, in the kind's order.
struct Lane {
    input: TrackRef,
    lane: ResultLane,
    output: TrackId,
    facets: Vec<String>,
}

/// The heads of the result lanes in `known` that have a sibling: another lane of the same kind over the same track.
pub fn of(known: &Known) -> Vec<Head> {
    let mut heads = Vec::new();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let lanes = known.spectrograms.iter().map(|s| (s.input, s.lane, s.output.track, spectrogram(s.settings)));
        heads.extend(siblings("spectrogram", lanes));
    }
    let lanes = known.bursts.iter().map(|b| (b.input, b.lane, b.output.track, bursts(b.settings)));
    heads.extend(siblings("bursts", lanes));
    let lanes = known.rates.iter().map(|r| (r.input, r.lane, r.output.track, rate(&r.settings)));
    heads.extend(siblings("rate", lanes));
    heads
}

/// The heads of the lanes of `kind` among `parts`, a result per run each, where a track has more than one.
fn siblings(kind: &str, parts: impl Iterator<Item = (TrackRef, ResultLane, TrackId, Vec<String>)>) -> Vec<Head> {
    let mut by_track: BTreeMap<TrackId, Vec<Lane>> = BTreeMap::new();
    for (input, lane, output, facets) in parts {
        let lanes = by_track.entry(input.track).or_default();
        if !lanes.iter().any(|known| known.lane == lane) {
            lanes.push(Lane { input, lane, output, facets });
        }
    }
    let mut heads = Vec::new();
    for lanes in by_track.into_values().filter(|lanes| lanes.len() > 1) {
        let differ = |at: usize| lanes.iter().any(|lane| lane.facets.get(at) != lanes.first().and_then(|first| first.facets.get(at)));
        let differing: Vec<usize> = (0..lanes.iter().map(|lane| lane.facets.len()).max().unwrap_or(0))
            .filter(|at| differ(*at))
            .collect();
        heads.extend(lanes.iter().map(|lane| head(kind, lane, &differing)));
    }
    heads
}

/// The head of `lane` of `kind`, naming its settings at `differing`.
fn head(kind: &str, lane: &Lane, differing: &[usize]) -> Head {
    let named: Vec<&str> = differing.iter().filter_map(|at| lane.facets.get(*at)).map(String::as_str).collect();
    let all = lane.facets.join(", ");
    let number = lane.lane.0.saturating_add(1);
    let (text, hover) = if named.is_empty() {
        let text = format!("#{number}");
        (
            text,
            format!(
                "Result lane {number} of the {kind} of track {}, with the same settings as the others: {all}",
                lane.input.track.0
            ),
        )
    } else {
        let hover = format!("What sets this {kind} apart from the others of its track (result lane {number}). Its settings: {all}");
        (named.join(" · "), hover)
    };
    Head { track: lane.output, text, hover }
}

/// A spectrogram's settings in words: its FFT size, window, overlap and engine.
#[cfg(not(target_arch = "wasm32"))]
fn spectrogram(settings: sw_session_api::SpectrogramSettings) -> Vec<String> {
    use crate::spectrogram::{ENGINES, OVERLAPS, WINDOWS};
    let fft = settings.fft.get();
    let eighths = settings.overlap.get().saturating_mul(8) / fft.max(1);
    let overlap = match OVERLAPS.iter().find(|(at, _)| *at == eighths && settings.overlap.get() == fft / 8 * eighths) {
        Some((_, name)) => format!("overlap {name}"),
        None => format!("overlap {} points", settings.overlap.get()),
    };
    let window = WINDOWS.iter().find(|w| w.0 == settings.window).map_or("window ?", |w| w.1);
    let engine = ENGINES.iter().find(|e| e.0 == settings.engine).map_or("engine ?", |e| e.1);
    vec![format!("FFT {fft}"), window.to_owned(), overlap, engine.to_owned()]
}

/// Bursts' settings in words: the channel, the envelope and background, the criteria, the gap, the longest burst and
/// the centroid's FFT.
fn bursts(settings: BurstsSettings) -> Vec<String> {
    let criterion = |name: &str, thresholds: Option<Thresholds>| match thresholds {
        Some(t) => format!("{name} {}/{}", crate::bursts::db(t.on.get()), crate::bursts::db(t.off.get())),
        None => format!("no {name}"),
    };
    vec![
        format!("channel {}", settings.channel),
        format!("envelope {}", crate::bursts::time(settings.short)),
        format!("background {}", crate::bursts::time(settings.long)),
        criterion("level", settings.level),
        criterion("ratio", settings.ratio),
        format!("gap {}", crate::bursts::time(settings.gap)),
        format!("longest {}", crate::bursts::time(settings.longest)),
        format!("centroid FFT {}", settings.fft.get()),
    ]
}

/// A rate's settings in words: its window, its step and its filter.
fn rate(settings: &RateSettingsOwned) -> Vec<String> {
    let filter = match &settings.filter {
        None => "every event".to_owned(),
        Some(f) => {
            let above = f.above.map(|v| format!(" over {v}")).unwrap_or_default();
            let below = f.below.map(|v| format!(" under {v}")).unwrap_or_default();
            format!("{}{above}{below}", f.field.as_str())
        }
    };
    vec![
        format!("window {}", time_words(settings.window)),
        format!("step {}", time_words(settings.step)),
        filter,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::RunId;
    use sw_session_api::{BurstsInfo, JobId};
    use ww_si::Count;

    /// Bursts on lane `lane` of track 1 with `settings`, written to track `output`.
    fn found(lane: u32, output: u64, settings: BurstsSettings) -> BurstsInfo {
        let input = TrackRef { run: RunId { record: [1; 16], nonce: 1 }, track: TrackId(1) };
        BurstsInfo {
            input,
            lane: ResultLane(lane),
            settings,
            job: Some(JobId(0)),
            found: Count::new(0),
            output: TrackRef { track: TrackId(output), ..input },
        }
    }

    #[test]
    fn a_lane_alone_says_nothing() {
        let known = Known {
            bursts: vec![found(0, 2, BurstsSettings::DEFAULT)],
            ..Known::default()
        };
        assert_eq!(of(&known), []);
    }

    #[test]
    fn siblings_name_only_what_differs() {
        let other = BurstsSettings { channel: 1, ..BurstsSettings::DEFAULT };
        let known = Known {
            bursts: vec![found(0, 2, BurstsSettings::DEFAULT), found(1, 3, other)],
            ..Known::default()
        };
        let heads: Vec<(TrackId, String)> = of(&known).into_iter().map(|h| (h.track, h.text)).collect();
        assert_eq!(heads, [(TrackId(2), "channel 0".to_owned()), (TrackId(3), "channel 1".to_owned())]);
    }

    #[test]
    fn siblings_that_differ_in_nothing_say_their_number() {
        let known = Known {
            bursts: vec![found(0, 2, BurstsSettings::DEFAULT), found(1, 3, BurstsSettings::DEFAULT)],
            ..Known::default()
        };
        let texts: Vec<String> = of(&known).into_iter().map(|h| h.text).collect();
        assert_eq!(texts, ["#1", "#2"]);
    }
}
