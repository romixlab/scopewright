//! What the head of a result lane says (TL-249): a track that takes an analysis several times has a result lane per
//! run of it, and each head names the settings that set it apart from its siblings, "FFT 1024 · Blackman-Harris". A
//! lane alone says the setting that matters most, "FFT 1024", and one whose siblings differ in nothing its number. A span analysis's head always
//! names its span as the ruler reads it, "20:46:18.1, 1.26 s", and its siblings' say "whole track" (TL-255).

use crate::filter::filtered;
use crate::offers::Known;
use crate::words::{span_words, time_words};
use std::collections::{BTreeMap, BTreeSet};
use sw_analyses_api::{
    BurstGroupsSettings, BurstsSettings, FieldFilterOwned, HeatMapSettingsOwned, Operator, OperatorSettingsOwned, PacketsSettingsOwned,
    ProgrammedInfoOwned, RateSettingsOwned, ResultLane, ScriptedSettingsOwned, Thresholds,
};
use sw_api_types::{TimeRange, TrackId, TrackRef};
use sw_capture::Tick;

/// What a result lane over every run whole says beside a span analysis's.
const WHOLE: &str = "whole track";
/// Most letters a head shows of a packet filter or of the settings given to a script or a program.
const GIVEN_MAX: usize = 60;

/// What the head of a result lane says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    /// The output track whose lane's head it is on.
    pub track: TrackId,
    /// The settings that set it apart, " · " between them.
    pub text: String,
    /// What the lane is: `Spectrogram`.
    pub title: String,
    /// Every setting of the lane, name and value.
    pub rows: Vec<(String, String)>,
    /// How the text came about, a sentence.
    pub note: String,
    /// The span the lane covers alone, and that span in words; `None`: the whole track.
    pub over: Option<(TimeRange, String)>,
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

/// One setting of a lane.
#[derive(Clone, PartialEq, Eq)]
struct Facet {
    /// What it is: `gap`.
    name: &'static str,
    /// What it is set to: `5 ms`.
    value: String,
    /// Both in words, for the head: `gap 5 ms`.
    words: String,
}

impl Facet {
    /// The setting `name`, whose words are its name and `value`.
    fn new(name: &'static str, value: impl Into<String>) -> Self {
        let value = value.into();
        Self { name, words: format!("{name} {value}"), value }
    }

    /// The setting `name` whose `value` says by itself what it is.
    fn plain(name: &'static str, value: impl Into<String>) -> Self {
        let value = value.into();
        Self { name, words: value.clone(), value }
    }
}

/// A lane's settings in words.
struct Said {
    /// The one that matters most, what the lane says alone; empty: nothing.
    brief: String,
    /// All of them, in the kind's order.
    facets: Vec<Facet>,
}

/// A result lane of one kind: its number, its output track, the span it covers alone, if any, with its words, what it says
/// alone, and its span and settings in words, in the kind's order.
struct Lane {
    lane: ResultLane,
    output: TrackId,
    over: Option<(TimeRange, String)>,
    brief: String,
    facets: Vec<Facet>,
}

/// One part of a result lane: its input, its lane, its output track, its span and its settings in words.
type Part = (TrackRef, ResultLane, TrackId, Option<TimeRange>, Said);

/// The heads of the result lanes in `known`; `wall_zero` is the UTC of session time 0 where the ruler reads dates, `None`
/// where it reads session time.
pub fn of(known: &Known, wall_zero: Option<Tick>) -> Vec<Head> {
    let mut heads = Vec::new();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let lanes = known
            .spectrograms
            .iter()
            .map(|s| (s.input, s.lane, s.output.track, s.span, spectrogram(s.settings)));
        heads.extend(siblings(("spectrogram", wall_zero), lanes));
    }
    let lanes = known.bursts.iter().map(|b| (b.input, b.lane, b.output.track, b.span, bursts(b.settings)));
    heads.extend(siblings(("bursts", wall_zero), lanes));
    let lanes = known.rates.iter().map(|r| (r.input, r.lane, r.output.track, r.span, rate(&r.settings)));
    heads.extend(siblings(("rate", wall_zero), lanes));
    let lanes = known.filters.iter().map(|f| (f.input, f.lane, f.output.track, f.span, filter(&f.settings.filter)));
    heads.extend(siblings(("filter", wall_zero), lanes));
    let lanes = known.heat_maps.iter().map(|h| (h.input, h.lane, h.output.track, h.span, heat_map(&h.settings)));
    heads.extend(siblings(("heat map", wall_zero), lanes));
    let lanes = known.packets.iter().map(|p| (p.input, p.lane, p.output.track, p.span, packets(&p.settings)));
    heads.extend(siblings(("packet lane", wall_zero), lanes));
    let lanes = known
        .burst_groups
        .iter()
        .map(|b| (b.input, b.lane, b.output.track, b.span, burst_groups(&b.settings)));
    heads.extend(siblings(("burst groups", wall_zero), lanes));
    let lanes = known.operators.iter().map(|o| (o.input, o.lane, o.output.track, o.span, operator(&o.settings)));
    heads.extend(siblings(("operator", wall_zero), lanes));
    let lanes = known.scripted.iter().map(|s| (s.input, s.lane, s.output.track, s.span, script(known, &s.settings)));
    let scripts = siblings(("script", wall_zero), lanes);
    heads.extend(scripts.into_iter().flat_map(|head| of_result(known, head)));
    let lanes = known.programmed.iter().map(|p| (p.input, p.lane, p.output.track, p.span, program(known, p)));
    let programs = siblings(("program", wall_zero), lanes);
    heads.extend(programs.into_iter().flat_map(|head| of_result(known, head)));
    heads
}

/// The head of the first track of a script's or a program's result, then the same for each other track of it, over every run.
fn of_result(known: &Known, first: Head) -> Vec<Head> {
    let scripted = known.scripted.iter().filter(|part| part.output.track == first.track);
    let programmed = known.programmed.iter().filter(|part| part.output.track == first.track);
    let more = scripted.flat_map(|part| part.more.iter()).chain(programmed.flat_map(|part| part.more.iter()));
    let others: BTreeSet<TrackId> = more.map(|track| track.track).collect();
    let others = others.into_iter().map(|track| Head { track, ..first.clone() }).collect::<Vec<_>>();
    core::iter::once(first).chain(others).collect()
}

/// The heads of the lanes of `kind` among `parts`, a result per run each. The span is the first facet, named wherever a lane of the track has one.
fn siblings((kind, wall_zero): (&str, Option<Tick>), parts: impl Iterator<Item = Part>) -> Vec<Head> {
    let mut by_track: BTreeMap<TrackId, Vec<Lane>> = BTreeMap::new();
    for (input, lane, output, span, Said { brief, facets }) in parts {
        let lanes = by_track.entry(input.track).or_default();
        if !lanes.iter().any(|known| known.lane == lane) {
            let over = span.map(|span| (span, span_words(span, wall_zero)));
            let reads = over.as_ref().map_or(WHOLE, |(_, words)| words.as_str());
            let facets = core::iter::once(Facet::plain("reads", reads)).chain(facets).collect();
            lanes.push(Lane { lane, output, over, brief, facets });
        }
    }
    let mut heads = Vec::new();
    for lanes in by_track.into_values() {
        let spans = lanes.iter().any(|lane| lane.over.is_some());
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
    (!lane.brief.is_empty()).then(|| told(kind, lane, lane.brief.clone(), String::new()))
}

/// The head of `lane` of `kind`, alone on its track or not, naming its settings at `differing`.
fn head(kind: &str, (lane, alone): (&Lane, bool), differing: &[usize]) -> Head {
    let named: Vec<&str> = differing.iter().filter_map(|at| lane.facets.get(*at)).map(|f| f.words.as_str()).collect();
    let number = lane.lane.0.saturating_add(1);
    let (text, note) = if alone {
        let over = lane.facets.first().map_or(WHOLE, |f| f.words.as_str());
        (named.join(" · "), format!("It reads and shows {over} alone."))
    } else if named.is_empty() {
        (format!("#{number}"), "Another lane of this track has the same settings.".to_owned())
    } else {
        (
            named.join(" · "),
            format!("The head names what sets this {kind} apart from the others of its track."),
        )
    };
    let mut head = told(kind, lane, text, note);
    head.rows.push(("result lane".to_owned(), number.to_string()));
    head
}

/// The head of `lane` of `kind` that says `text`, with all its settings and `note` on its card.
fn told(kind: &str, lane: &Lane, text: String, note: String) -> Head {
    let mut letters = kind.chars();
    let title = letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect());
    let rows = lane.facets.iter().map(|f| (f.name.to_owned(), f.value.clone())).collect();
    Head {
        track: lane.output,
        text,
        title,
        rows,
        note,
        over: lane.over.clone(),
    }
}

/// A spectrogram's settings in words: its FFT size, window, overlap, engine and channel.
#[cfg(not(target_arch = "wasm32"))]
fn spectrogram(settings: sw_analyses_api::SpectrogramSettings) -> Said {
    use crate::spectrogram::{ENGINES, OVERLAPS, WINDOWS};
    let fft = settings.fft.get();
    let eighths = settings.overlap.get().saturating_mul(8) / fft.max(1);
    let overlap = match OVERLAPS.iter().find(|(at, _)| *at == eighths && settings.overlap.get() == fft / 8 * eighths) {
        Some((_, name)) => (*name).to_string(),
        None => format!("{} points", settings.overlap.get()),
    };
    let window = WINDOWS.iter().find(|w| w.0 == settings.window).map_or("window ?", |w| w.1);
    let engine = ENGINES.iter().find(|e| e.0 == settings.engine).map_or("engine ?", |e| e.1);
    let channel = settings.channel.saturating_add(1).to_string();
    let brief = format!("FFT {fft}");
    Said {
        facets: vec![
            Facet::new("FFT", fft.to_string()),
            Facet::plain("window", window),
            Facet::new("overlap", overlap),
            Facet::plain("engine", engine),
            Facet::new("channel", channel),
        ],
        brief,
    }
}

/// Bursts' settings in words: the channel, the envelope and background, the criteria, the gap, the longest burst and
/// the centroid's FFT.
fn bursts(settings: BurstsSettings) -> Said {
    let criterion = |name: &'static str, thresholds: Option<Thresholds>| match thresholds {
        Some(t) => Facet::new(name, format!("{}/{}", crate::bursts::db(t.on.get()), crate::bursts::db(t.off.get()))),
        None => Facet { name, value: "off".to_owned(), words: format!("no {name}") },
    };
    let brief = match (settings.level, settings.ratio) {
        (Some(level), _) => format!("over {}FS", crate::bursts::db(level.on.get())),
        (None, Some(ratio)) => format!("{} over background", crate::bursts::db(ratio.on.get())),
        (None, None) => String::new(),
    };
    let facets = vec![
        Facet::new("channel", settings.channel.to_string()),
        Facet::new("envelope", crate::bursts::time(settings.short)),
        Facet::new("background", crate::bursts::time(settings.long)),
        criterion("level", settings.level),
        criterion("ratio", settings.ratio),
        Facet::new("gap", crate::bursts::time(settings.gap)),
        Facet::new("longest", crate::bursts::time(settings.longest)),
        Facet::new("centroid FFT", settings.fft.get().to_string()),
    ];
    Said { brief, facets }
}

/// A rate's settings in words: its window, its step and its filter.
fn rate(settings: &RateSettingsOwned) -> Said {
    let filter = settings.filter.as_ref().map_or_else(|| "every event".to_owned(), filtered);
    let window = time_words(settings.window);
    Said {
        brief: format!("per {window}"),
        facets: vec![
            Facet::new("window", window),
            Facet::new("step", time_words(settings.step)),
            Facet::plain("counts", filter),
        ],
    }
}

/// A filter's settings in words: what it passes.
fn filter(settings: &FieldFilterOwned) -> Said {
    let brief = filtered(settings);
    Said { facets: vec![Facet::plain("passes", brief.clone())], brief }
}

/// A packet lane's settings in words: the filter its packets pass.
fn packets(settings: &PacketsSettingsOwned) -> Said {
    let brief = clipped(&settings.filter, GIVEN_MAX);
    Said { facets: vec![Facet::plain("passes", brief.clone())], brief }
}

/// The settings of grouped bursts in words: what they are compared by, the number of groups and the fit.
fn burst_groups(settings: &BurstGroupsSettings) -> Said {
    let by = crate::burst_groups::compared_words(settings);
    let proposed = || "as many as lie apart".to_owned();
    let facets = vec![
        Facet::plain("compares", by.clone()),
        Facet::new("groups", settings.groups.map_or_else(proposed, |groups| groups.get().to_string())),
        Facet::new(
            "smallest",
            settings.least.map_or_else(|| "3, or 1 in 50".to_owned(), |least| least.get().to_string()),
        ),
        Facet::new("farthest", crate::burst_groups::reach_words(settings.reach.get())),
        Facet::new(
            "decay",
            if settings.second {
                "one or two exponentials"
            } else {
                "one exponential"
            },
        ),
    ];
    Said { brief: format!("by {by}"), facets }
}

/// A heat map's settings in words: its window, its step and its bins.
fn heat_map(settings: &HeatMapSettingsOwned) -> Said {
    let window = time_words(settings.window);
    let low_end = if settings.low_end_on_top { "on top" } else { "at the bottom" };
    let facets = vec![
        Facet::new("window", window.clone()),
        Facet::new("step", time_words(settings.step)),
        Facet::plain("counts", crate::heat_map::counted(settings)),
        Facet::new("lowest bin", low_end),
    ];
    let brief = format!("{} per {window}", settings.field.as_str());
    Said { brief, facets }
}

/// An operator's settings in words: what it makes. An integral says where it starts.
fn operator(settings: &OperatorSettingsOwned) -> Said {
    let brief = match settings.operator {
        Operator::Channel(channel) => format!("channel {}", channel.get().saturating_add(1)),
        Operator::Sum(_) => "sum of two tracks".to_owned(),
        Operator::Difference(_) => "difference of two tracks".to_owned(),
        Operator::Product(_) => "product of two tracks".to_owned(),
        Operator::Ratio(_) => "ratio of two tracks".to_owned(),
        Operator::Scale { factor, offset } => crate::operator::scale_words(factor, offset),
        Operator::Absolute => "absolute value".to_owned(),
        Operator::Derivative => "change per second".to_owned(),
        Operator::Integral => "integral, at 0 anew after a gap".to_owned(),
        Operator::Unknown(_) => return Said { brief: String::new(), facets: Vec::new() },
    };
    Said { facets: vec![Facet::plain("takes", brief.clone())], brief }
}

/// A script lane's settings in words: the script's name, and what replaces its own settings.
fn script(known: &Known, settings: &ScriptedSettingsOwned) -> Said {
    let found = known.analysis_scripts.iter().find(|script| script.script == settings.script);
    let brief = match found {
        None => "a removed script".to_owned(),
        Some(script) if script.is_old => format!("{}, a script from an older version", script.name.as_str()),
        Some(script) => script.name.as_str().to_owned(),
    };
    Said {
        facets: vec![Facet::plain("script", brief.clone()), given(settings.settings.as_str())],
        brief,
    }
}

/// The settings `json` given to a script or a program, cut to what a head shows.
fn given(json: &str) -> Facet {
    let json = if json.is_empty() { "its own" } else { json };
    Facet::new("settings", clipped(json, GIVEN_MAX))
}

/// `text`, cut to `chars_max` characters with … after them.
pub fn clipped(text: &str, chars_max: usize) -> String {
    let mut words: String = text.chars().take(chars_max).collect();
    if words.len() < text.len() {
        words.push('…');
    }
    words
}

/// A program lane's settings in words: the name of the decoder or analysis, what replaces its own settings, and which
/// version of the program made it.
fn program(known: &Known, found: &ProgrammedInfoOwned) -> Said {
    let (program, pipeline) = (found.settings.program.as_str(), found.settings.pipeline.as_str());
    let source = known.programs.iter().find(|source| source.program == program && source.pipeline == pipeline);
    let brief = source.map_or_else(|| pipeline.to_owned(), |source| source.label.clone());
    let version = match found.version.as_str() {
        "" => "none yet",
        version => version,
    };
    Said {
        facets: vec![
            Facet::plain("runs", brief.clone()),
            Facet::plain("program", program),
            given(found.settings.settings.as_str()),
            Facet::new("version", version),
        ],
        brief,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_analyses_api::{BurstsInfo, ScriptedInfoOwned};
    use sw_api_types::{RunId, SessionTime};
    use sw_script_api::{ScriptId, ScriptInfoOwned, ScriptRevision, ScriptUse};
    use sw_session_api::JobId;
    use ww_api::prelude::MaxLen;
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
        let heads = of(&known, None);
        let [head] = heads.as_slice() else { panic!("one head: {heads:?}") };
        assert_eq!((head.track, head.text.as_str()), (TrackId(2), "over -70 dBFS"));
        assert_eq!(head.title, "Bursts");
        assert!(
            head.rows.contains(&("gap".to_owned(), "5 ms".to_owned())),
            "every setting on the card: {:?}",
            head.rows
        );
    }

    #[test]
    fn siblings_name_only_what_differs() {
        let other = BurstsSettings { channel: 1, ..BurstsSettings::DEFAULT };
        let known = Known {
            bursts: vec![found(0, 2, BurstsSettings::DEFAULT), found(1, 3, other)],
            ..Known::default()
        };
        let heads: Vec<(TrackId, String)> = of(&known, None).into_iter().map(|h| (h.track, h.text)).collect();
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
        let heads: Vec<(TrackId, String)> = of(&alone, None).into_iter().map(|h| (h.track, h.text)).collect();
        assert_eq!(heads, [(TrackId(2), "00:00:00.0, 1.49 s".to_owned())], "alone, it names its span");
        let beside = Known {
            bursts: vec![
                found(0, 2, BurstsSettings::DEFAULT),
                BurstsInfo { span: Some(span), ..found(1, 3, BurstsSettings::DEFAULT) },
            ],
            ..Known::default()
        };
        let texts: Vec<String> = of(&beside, None).into_iter().map(|h| h.text).collect();
        assert_eq!(texts, ["whole track", "00:00:00.0, 1.49 s"]);
    }

    #[test]
    fn siblings_that_differ_in_nothing_say_their_number() {
        let known = Known {
            bursts: vec![found(0, 2, BurstsSettings::DEFAULT), found(1, 3, BurstsSettings::DEFAULT)],
            ..Known::default()
        };
        let texts: Vec<String> = of(&known, None).into_iter().map(|h| h.text).collect();
        assert_eq!(texts, ["#1", "#2"]);
    }

    #[test]
    fn every_track_of_a_scripts_result_has_the_head_of_the_first() {
        let input = TrackRef { run: RunId { record: [1; 16], nonce: 1 }, track: TrackId(1) };
        let on = |nonce: u64, track: u64| TrackRef { run: RunId { record: [2; 16], nonce }, track: TrackId(track) };
        // two recordings of the lane, the second with a track more
        let part = |nonce: u64, more: &[u64]| ScriptedInfoOwned {
            input,
            lane: ResultLane(0),
            settings: ScriptedSettingsOwned {
                script: ScriptId(1),
                settings: MaxLen::new(String::new()).expect("none"),
            },
            revision: ScriptRevision(1),
            job: None,
            written: Count::new(3),
            span: None,
            output: on(nonce, 2),
            more: MaxLen::new(more.iter().map(|track| on(nonce, *track)).collect()).expect("few"),
        };
        let mut known = Known {
            scripted: vec![part(3, &[4]), part(4, &[4, 5])],
            ..Known::default()
        };
        let heads = of(&known, None);
        let tracks: Vec<TrackId> = heads.iter().map(|head| head.track).collect();
        assert_eq!(tracks, [TrackId(2), TrackId(4), TrackId(5)], "one each");
        assert!(heads.iter().all(|head| head.text == "a removed script" && !head.rows.is_empty()), "{heads:?}");

        known.analysis_scripts = vec![ScriptInfoOwned {
            script: ScriptId(1),
            name: MaxLen::new("level".to_owned()).expect("short"),
            used_as: ScriptUse::Analysis,
            revision: ScriptRevision(1),
            changed_by: None,
            waits: true,
            is_old: true,
        }];
        let heads = of(&known, None);
        assert!(heads.iter().all(|head| head.text == "level, a script from an older version"), "{heads:?}");
    }
}
