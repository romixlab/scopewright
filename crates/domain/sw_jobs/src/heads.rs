//! What the head of a result lane says (TL-249): a track that takes an analysis several times has a result lane per
//! run of it, and each head names the settings that set it apart from its siblings, "FFT 1024 · Blackman-Harris". A
//! lane alone says nothing, and one whose siblings differ in nothing says its number. A span analysis's head always
//! names its span, "10 ms – 30 ms", and its siblings' say "whole track" (TL-255).

use crate::filter::filtered;
use crate::offers::{Known, time_words};
use std::collections::BTreeMap;
use sw_api_types::{SessionTime, TimeRange, TrackId, TrackRef};
use sw_session_api::{BurstsSettings, HeatMapSettingsOwned, RateSettingsOwned, ResultLane, Thresholds};
use ww_si::exact_units::prefix::{Micro, Nano};
use ww_si::{Nanos, Rounding};

/// What a result lane over every run whole says beside a span analysis's.
const WHOLE: &str = "whole track";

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

/// A result lane of one kind: its input, its number, its output track, whether it covers a span alone, and its span
/// and settings in words, in the kind's order.
struct Lane {
    input: TrackRef,
    lane: ResultLane,
    output: TrackId,
    spans: bool,
    facets: Vec<String>,
}

/// One part of a result lane: its input, its lane, its output track, its span and its settings in words.
type Part = (TrackRef, ResultLane, TrackId, Option<TimeRange>, Vec<String>);

/// The heads of the result lanes in `known` that have a sibling, another lane of the same kind over the same track, or
/// that cover a span alone.
pub fn of(known: &Known) -> Vec<Head> {
    let mut heads = Vec::new();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let lanes = known
            .spectrograms
            .iter()
            .map(|s| (s.input, s.lane, s.output.track, s.span, spectrogram(s.settings)));
        heads.extend(siblings("spectrogram", lanes));
    }
    let lanes = known.bursts.iter().map(|b| (b.input, b.lane, b.output.track, b.span, bursts(b.settings)));
    heads.extend(siblings("bursts", lanes));
    let lanes = known.rates.iter().map(|r| (r.input, r.lane, r.output.track, r.span, rate(&r.settings)));
    heads.extend(siblings("rate", lanes));
    let lanes = known
        .filters
        .iter()
        .map(|f| (f.input, f.lane, f.output.track, f.span, vec![filtered(&f.settings.filter)]));
    heads.extend(siblings("filter", lanes));
    let lanes = known.heat_maps.iter().map(|h| (h.input, h.lane, h.output.track, h.span, heat_map(&h.settings)));
    heads.extend(siblings("heat map", lanes));
    heads
}

/// The heads of the lanes of `kind` among `parts`, a result per run each, where a track has more than one or one
/// covers a span. The span is the first facet, named wherever a lane of the track has one.
fn siblings(kind: &str, parts: impl Iterator<Item = Part>) -> Vec<Head> {
    let mut by_track: BTreeMap<TrackId, Vec<Lane>> = BTreeMap::new();
    for (input, lane, output, span, facets) in parts {
        let lanes = by_track.entry(input.track).or_default();
        if !lanes.iter().any(|known| known.lane == lane) {
            let over = span.map_or_else(|| WHOLE.to_owned(), span_words);
            let facets = core::iter::once(over).chain(facets).collect();
            lanes.push(Lane { input, lane, output, spans: span.is_some(), facets });
        }
    }
    let mut heads = Vec::new();
    for lanes in by_track.into_values() {
        let spans = lanes.iter().any(|lane| lane.spans);
        if lanes.len() < 2 && !spans {
            continue;
        }
        let differ = |at: usize| lanes.iter().any(|lane| lane.facets.get(at) != lanes.first().and_then(|first| first.facets.get(at)));
        let differing: Vec<usize> = (0..lanes.iter().map(|lane| lane.facets.len()).max().unwrap_or(0))
            .filter(|at| (*at == 0 && spans) || differ(*at))
            .collect();
        heads.extend(lanes.iter().map(|lane| head(kind, (lane, lanes.len() < 2), &differing)));
    }
    heads
}

/// The head of `lane` of `kind`, alone on its track or not, naming its settings at `differing`.
fn head(kind: &str, (lane, alone): (&Lane, bool), differing: &[usize]) -> Head {
    let named: Vec<&str> = differing.iter().filter_map(|at| lane.facets.get(*at)).map(String::as_str).collect();
    let all = lane.facets.join(", ");
    let number = lane.lane.0.saturating_add(1);
    let (text, hover) = if alone {
        let over = lane.facets.first().map_or(WHOLE, String::as_str);
        let hover = format!("This {kind} reads and shows {over} of the session alone (result lane {number}). Its settings: {all}");
        (named.join(" · "), hover)
    } else if named.is_empty() {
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

/// `span` in words: "10 ms – 30 ms", from the session's zero, each end to the nearest microsecond.
pub(crate) fn span_words(span: TimeRange) -> String {
    format!("{} – {}", at_words(span.start), at_words(span.end))
}

/// `at` in words from the session's zero, to the nearest microsecond: "1.5 s", "-20 ms" before it.
fn at_words(at: SessionTime) -> String {
    let raw = at.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let exact = Nanos::new(raw.unsigned_abs());
    let near = exact.to_rounded::<Micro, u64>(Rounding::NearestAway).and_then(|micros| micros.to::<Nano, u64>());
    format!("{sign}{}", time_words(near.unwrap_or(exact)))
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
    let filter = settings.filter.as_ref().map_or_else(|| "every event".to_owned(), filtered);
    vec![
        format!("window {}", time_words(settings.window)),
        format!("step {}", time_words(settings.step)),
        filter,
    ]
}

/// A heat map's settings in words: its window, its step and its bins.
fn heat_map(settings: &HeatMapSettingsOwned) -> Vec<String> {
    vec![
        format!("window {}", time_words(settings.window)),
        format!("step {}", time_words(settings.step)),
        crate::heat_map::counted(settings),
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
            span: None,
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
    fn a_span_lane_names_its_span_and_its_sibling_the_whole_track() {
        let at = |ms: i64| SessionTime::new(Nanos::new(ms * 1_000_000));
        let span = TimeRange::new(at(10), SessionTime::new(Nanos::new(1_500_000_171))).expect("a range");
        let alone = Known {
            bursts: vec![BurstsInfo { span: Some(span), ..found(0, 2, BurstsSettings::DEFAULT) }],
            ..Known::default()
        };
        let heads: Vec<(TrackId, String)> = of(&alone).into_iter().map(|h| (h.track, h.text)).collect();
        assert_eq!(heads, [(TrackId(2), "10 ms – 1.5 s".to_owned())], "alone, it names its span");
        let beside = Known {
            bursts: vec![
                found(0, 2, BurstsSettings::DEFAULT),
                BurstsInfo { span: Some(span), ..found(1, 3, BurstsSettings::DEFAULT) },
            ],
            ..Known::default()
        };
        let texts: Vec<String> = of(&beside).into_iter().map(|h| h.text).collect();
        assert_eq!(texts, ["whole track", "10 ms – 1.5 s"]);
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

    /// `at_words` rounds to the nearest microsecond, ties away from zero (TL-255): locks the typed rounding `at_words`
    /// moved to, in place of a plain scale constant.
    #[test]
    fn at_words_rounds_to_the_nearest_microsecond_ties_away_from_zero() {
        let at = |ns: i64| SessionTime::new(Nanos::new(ns));
        assert_eq!(at_words(at(1_499)), "1 µs", "below the tie, down");
        assert_eq!(at_words(at(1_500)), "2 µs", "a tie, away from zero");
        assert_eq!(at_words(at(2_500)), "3 µs", "a tie, away from zero");
        assert_eq!(at_words(at(-2_500)), "-3 µs", "a tie before zero, away from zero");
    }
}
