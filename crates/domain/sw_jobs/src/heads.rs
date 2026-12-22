//! What the head of a result lane says (TL-249): a track that takes an analysis several times has a result lane per
//! run of it, and each head names the settings that set it apart from its siblings, "FFT 1024 · Blackman-Harris". A
//! lane alone says the setting that matters most, "FFT 1024", and one whose siblings differ in nothing its number. A span analysis's head always
//! names its span, "10 ms – 30 ms", and its siblings' say "whole track" (TL-255).

use crate::filter::filtered;
use crate::offers::Known;
use crate::words::{span_words, time_words};
use std::collections::BTreeMap;
use sw_api_types::{TimeRange, TrackId, TrackRef};
use sw_session_api::{
    BurstsSettings, FieldFilterOwned, HeatMapSettingsOwned, Operator, OperatorSettingsOwned, RateSettingsOwned, ResultLane, Thresholds,
};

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

/// The channel switch of a spectrogram lane's head (TL-284): the channel it reads and those it may read instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelSwitch {
    /// The output track whose lane's head it is on.
    pub track: TrackId,
    /// The channel read, from 0.
    pub now: u32,
    /// Every channel offered, from 0, with the id of the lane menu's entry that picks it.
    pub offered: Vec<(u32, String)>,
}

/// The channel switches of the spectrogram lanes in `known` whose series in `store` has several channels.
#[cfg(not(target_arch = "wasm32"))]
pub fn channel_switches(store: &sw_capture::eventfull_store::Store, known: &Known) -> Vec<ChannelSwitch> {
    use crate::spectrogram::{channel_id, channels_listed};
    use sw_producers::series::Series;
    let mut switches: Vec<ChannelSwitch> = Vec::new();
    for found in &known.spectrograms {
        let track = found.output.track;
        // a lane over several runs has a result per run, on one track
        if switches.iter().any(|switch| switch.track == track) {
            continue;
        }
        let now = found.settings.channel;
        let input = Series::of(store, (found.input.run, found.input.track));
        let offered: Vec<_> = channels_listed(input.map(|input| input.channels.get()), now)
            .map(|channel| (channel, channel_id(channel)))
            .collect();
        if !offered.is_empty() {
            switches.push(ChannelSwitch { track, now, offered });
        }
    }
    switches
}

/// A lane's settings in words.
struct Said {
    /// The one that matters most, what the lane says alone; empty: nothing.
    brief: String,
    /// All of them, in the kind's order.
    facets: Vec<String>,
}

/// A result lane of one kind: its input, its number, its output track, whether it covers a span alone, what it says
/// alone, and its span and settings in words, in the kind's order.
struct Lane {
    input: TrackRef,
    lane: ResultLane,
    output: TrackId,
    spans: bool,
    brief: String,
    facets: Vec<String>,
}

/// One part of a result lane: its input, its lane, its output track, its span and its settings in words.
type Part = (TrackRef, ResultLane, TrackId, Option<TimeRange>, Said);

/// The heads of the result lanes in `known`.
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
    let lanes = known.filters.iter().map(|f| (f.input, f.lane, f.output.track, f.span, filter(&f.settings.filter)));
    heads.extend(siblings("filter", lanes));
    let lanes = known.heat_maps.iter().map(|h| (h.input, h.lane, h.output.track, h.span, heat_map(&h.settings)));
    heads.extend(siblings("heat map", lanes));
    let lanes = known.operators.iter().map(|o| (o.input, o.lane, o.output.track, o.span, operator(&o.settings)));
    heads.extend(siblings("operator", lanes));
    heads
}

/// The heads of the lanes of `kind` among `parts`, a result per run each. The span is the first facet, named wherever a lane of the track has one.
fn siblings(kind: &str, parts: impl Iterator<Item = Part>) -> Vec<Head> {
    let mut by_track: BTreeMap<TrackId, Vec<Lane>> = BTreeMap::new();
    for (input, lane, output, span, Said { brief, facets }) in parts {
        let lanes = by_track.entry(input.track).or_default();
        if !lanes.iter().any(|known| known.lane == lane) {
            let over = span.map_or_else(|| WHOLE.to_owned(), span_words);
            let facets = core::iter::once(over).chain(facets).collect();
            lanes.push(Lane { input, lane, output, spans: span.is_some(), brief, facets });
        }
    }
    let mut heads = Vec::new();
    for lanes in by_track.into_values() {
        let spans = lanes.iter().any(|lane| lane.spans);
        if let ([lane], false) = (lanes.as_slice(), spans) {
            heads.extend(alone(kind, lane));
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

/// The head of `lane` of `kind`, the only one of its track, over every run whole; none where it has nothing to say.
fn alone(kind: &str, lane: &Lane) -> Option<Head> {
    let hover = format!("The settings of this {kind}: {}", lane.facets.join(", "));
    (!lane.brief.is_empty()).then(|| Head { track: lane.output, text: lane.brief.clone(), hover })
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

/// A spectrogram's settings in words: its FFT size, window, overlap, engine and channel.
#[cfg(not(target_arch = "wasm32"))]
fn spectrogram(settings: sw_session_api::SpectrogramSettings) -> Said {
    use crate::spectrogram::{ENGINES, OVERLAPS, WINDOWS};
    let fft = settings.fft.get();
    let eighths = settings.overlap.get().saturating_mul(8) / fft.max(1);
    let overlap = match OVERLAPS.iter().find(|(at, _)| *at == eighths && settings.overlap.get() == fft / 8 * eighths) {
        Some((_, name)) => format!("overlap {name}"),
        None => format!("overlap {} points", settings.overlap.get()),
    };
    let window = WINDOWS.iter().find(|w| w.0 == settings.window).map_or("window ?", |w| w.1);
    let engine = ENGINES.iter().find(|e| e.0 == settings.engine).map_or("engine ?", |e| e.1);
    let channel = format!("channel {}", settings.channel.saturating_add(1));
    let brief = format!("FFT {fft}");
    Said {
        facets: vec![brief.clone(), window.to_owned(), overlap, engine.to_owned(), channel],
        brief,
    }
}

/// Bursts' settings in words: the channel, the envelope and background, the criteria, the gap, the longest burst and
/// the centroid's FFT.
fn bursts(settings: BurstsSettings) -> Said {
    let criterion = |name: &str, thresholds: Option<Thresholds>| match thresholds {
        Some(t) => format!("{name} {}/{}", crate::bursts::db(t.on.get()), crate::bursts::db(t.off.get())),
        None => format!("no {name}"),
    };
    let brief = match (settings.level, settings.ratio) {
        (Some(level), _) => format!("over {}FS", crate::bursts::db(level.on.get())),
        (None, Some(ratio)) => format!("{} over background", crate::bursts::db(ratio.on.get())),
        (None, None) => String::new(),
    };
    let facets = vec![
        format!("channel {}", settings.channel),
        format!("envelope {}", crate::bursts::time(settings.short)),
        format!("background {}", crate::bursts::time(settings.long)),
        criterion("level", settings.level),
        criterion("ratio", settings.ratio),
        format!("gap {}", crate::bursts::time(settings.gap)),
        format!("longest {}", crate::bursts::time(settings.longest)),
        format!("centroid FFT {}", settings.fft.get()),
    ];
    Said { brief, facets }
}

/// A rate's settings in words: its window, its step and its filter.
fn rate(settings: &RateSettingsOwned) -> Said {
    let filter = settings.filter.as_ref().map_or_else(|| "every event".to_owned(), filtered);
    let window = time_words(settings.window);
    Said {
        brief: format!("per {window}"),
        facets: vec![format!("window {window}"), format!("step {}", time_words(settings.step)), filter],
    }
}

/// A filter's settings in words: what it passes.
fn filter(settings: &FieldFilterOwned) -> Said {
    let brief = filtered(settings);
    Said { facets: vec![brief.clone()], brief }
}

/// A heat map's settings in words: its window, its step and its bins.
fn heat_map(settings: &HeatMapSettingsOwned) -> Said {
    let window = time_words(settings.window);
    let facets = vec![
        format!("window {window}"),
        format!("step {}", time_words(settings.step)),
        crate::heat_map::counted(settings),
        if settings.low_end_on_top {
            "lowest bin on top"
        } else {
            "lowest bin at the bottom"
        }
        .to_owned(),
    ];
    let brief = format!("{} per {window}", settings.field.as_str());
    Said { brief, facets }
}

/// An operator's settings in words: what it takes.
fn operator(settings: &OperatorSettingsOwned) -> Said {
    let brief = match settings.operator {
        Operator::Channel(channel) => format!("channel {}", channel.get().saturating_add(1)),
        Operator::Unknown(_) => return Said { brief: String::new(), facets: Vec::new() },
    };
    Said { facets: vec![brief.clone()], brief }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::{RunId, SessionTime};
    use sw_session_api::{BurstsInfo, JobId};
    use ww_si::{Count, Nanos};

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
    fn a_lane_alone_says_the_setting_that_matters_most() {
        let known = Known {
            bursts: vec![found(0, 2, BurstsSettings::DEFAULT)],
            ..Known::default()
        };
        let heads = of(&known);
        let [head] = heads.as_slice() else { panic!("one head: {heads:?}") };
        assert_eq!((head.track, head.text.as_str()), (TrackId(2), "over -70 dBFS"));
        assert!(head.hover.contains("gap 5 ms"), "every setting on hover: {}", head.hover);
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
}
