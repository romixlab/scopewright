//! Operators on a series track (TL-283): a series made of another sample by sample, or of two, as an analysis (module
//! `analysis`) whose result is a series lane. Taking one channel is the first; [split] runs it once per channel, so a
//! track of N channels gets N tracks. The others compute ([make]): a sum, a product, an integral.
//!
//! Any series of numbers takes one: a sound, an ADC, a pair of currents. A result follows a run still recorded until
//! that ends. The channels of one run are read by one job, whatever their number. An operator that computes has a job
//! of its own, as it may read what another one writes.

mod inputs;
mod kind;
mod menu;
mod units;

use crate::analysis::{self, Entry, Kind, On, Window, start_all};
use crate::offer::{OPERATORS, Offer, remove};
use crate::offers::Partners;
use crate::work::{Host, Reply, bounded, settings_refused};
use eventfull_series_op::{Error as OpError, InputError};
use kind::Running;
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_analyses_api::{
    OPERATOR_LABEL_MAX, OPERATORS_MAX, Operator, OperatorInfoOwned, OperatorSettingsOwned, ResultLane, SPLIT_CHANNELS_MAX,
};
use sw_api_types::{ActorId, RunId, TimeRange, TrackId, TrackRef};
use sw_capture::Captures;
use sw_capture::eventfull_store::{RunOptions, Store};
use sw_producers::computed::{Computed, SettingsOwned as ComputedSettings};
use sw_producers::operator::OperatorSettings as ChannelSettings;
use sw_producers::series::Series;
use sw_session_api::{JobId, SessionError};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Index};

pub(crate) use kind::{second_read, without_runs};
pub use menu::{SCALE, chosen, is_of_two};

/// The producer of the results that are computed, as a run's record names it; [KIND] names that of the channels.
pub(crate) const COMPUTED: &str = sw_producers::computed::PRODUCER;

/// The id of Operators ▸ Split channels.
pub const SPLIT: &str = "operators.split";
/// What the ids of an operator lane's entries start with.
pub const PREFIX: &str = "operator.";
/// The id of Compute on an operator's lane: the parts of the runs that wait (TL-244).
pub const COMPUTE: &str = "operator.compute";
/// The id of Remove on an operator's lane.
pub const REMOVE: &str = "operator.remove";
/// The name of an operator job's task. It runs as long as a recording it reads.
pub const TASK: &str = "sw-operator";

/// The operators on series tracks.
pub(crate) static KIND: Kind<OperatorSettingsOwned> = Kind {
    path: "session.analyses.start",
    phase: "computing",
    task: TASK,
    producer: eventfull_series_op::PRODUCER,
    max: OPERATORS_MAX,
    results: |work| &work.operators,
    found: analysis::found::<Running>,
    save: |settings| settings.operator.save,
    added: |settings| settings.operator.added,
    reads: |store, input| Series::of(store, (input.run, input.track)).is_some_and(|input| input.held),
    live: true,
};

/// Runs the operator `settings` name over lane `lane` of `input`'s track as jobs of `actor`, a part per run on it
/// (TL-244): the parts it lacks with its own settings, else every part anew. No lane: a new one beside those the track
/// has (TL-249), over `span` alone where one is given (TL-255). The job of `input`'s part.
pub fn start<H: Host>(
    session: (&Arc<H>, ActorId),
    (input, lane, span): (TrackRef, Option<ResultLane>, Option<TimeRange>),
    settings: OperatorSettingsOwned,
) -> Reply<JobId> {
    analysis::lane::start(&KIND, session, (input, (lane, span), settings), part)
}

/// Runs the operator of `on` over `input`'s run alone, a part of its lane, in place of one computed before.
pub(crate) fn part<H: Host>(session: (&Arc<H>, ActorId), input: TrackRef, on: On<OperatorSettingsOwned>) -> Reply<JobId> {
    parts(session, (input, None), vec![on]).map(|begun| begun.job)
}

/// Splits series track `input` into a track per channel, an operator lane each, over every run placed on it, a job per
/// run: a lane that takes a channel already is kept and only the parts it lacks begin. The track of each channel over
/// `input`'s run, in the channels' order.
///
/// # Errors
///
/// [SessionError::NotSeries] for a track an operator does not read, [SessionError::WrongParams] for one with one
/// channel or more than [SPLIT_CHANNELS_MAX]; what the begin of `input`'s own parts answers.
pub fn split<H: Host>((session, actor): (&Arc<H>, ActorId), input: TrackRef) -> Reply<MaxLen<Vec<TrackRef>, SPLIT_CHANNELS_MAX>> {
    let captures = session.tapes().captures().clone();
    let read = Series::of(captures.store(), (input.run, input.track)).filter(|read| read.held);
    let read = read.ok_or(CallError::Api(SessionError::NotSeries))?;
    if !(2..=SPLIT_CHANNELS_MAX as u32).contains(&read.channels.get()) {
        return Err(CallError::Api(SessionError::WrongParams));
    }
    let lanes = channel_lanes(&list(&**session), input.track, &read);
    let tracks = over_runs((session, actor), input, &lanes)?;
    Ok(MaxLen::new(tracks).expect("at most SPLIT_CHANNELS_MAX channels, checked above"))
}

/// Makes a track of series track `input` with `operator` (TL-283), an operator lane over every run placed on it, a job per
/// run: a lane that does this already is kept and only the parts it lacks begin. Its track over `input`'s run.
///
/// # Errors
///
/// [SessionError::NotSeries] for a track an operator does not read; the reason for a second one that does not go with it.
pub fn make<H: Host>((session, actor): (&Arc<H>, ActorId), input: TrackRef, operator: Operator) -> Reply<TrackRef> {
    let captures = session.tapes().captures().clone();
    let known = list(&**session);
    let on = known.iter().filter(|part| part.input.track == input.track);
    let there = on.clone().find(|part| part.span.is_none() && part.settings.operator == operator);
    let lane = there.map_or_else(
        || {
            let next = on.map(|part| part.lane.0.saturating_add(1)).max().unwrap_or(0);
            (ResultLane(next), None, settings_of(&captures, (input.track, operator)))
        },
        |part| (part.lane, None, part.settings.clone()),
    );
    let track = over_runs((session, actor), input, &[lane])?;
    track.first().copied().ok_or(CallError::Api(SessionError::NotFound))
}

/// The settings of `operator` over `track`, its label what it makes of the names of the lanes it reads.
fn settings_of(captures: &Captures, (track, operator): (TrackId, Operator)) -> OperatorSettingsOwned {
    let name = |track| captures.lane_name(track).unwrap_or_else(|| "track".to_owned());
    let (first, second) = (name(track), operator.second().map(name));
    OperatorSettingsOwned {
        operator,
        label: Some(bounded(&label_of(operator, &first, second.as_deref().unwrap_or_default()))),
    }
}

/// What `operator` makes of the lanes named `first` and `second`: "volts × amps", the names cut to fit.
fn label_of(operator: Operator, first: &str, second: &str) -> String {
    let two = |sign: &str| {
        let room = OPERATOR_LABEL_MAX.saturating_sub(sign.len());
        let half = room / 2;
        let first = cut(first, half.max(room.saturating_sub(second.len())));
        format!("{first}{sign}{}", cut(second, room.saturating_sub(first.len())))
    };
    let one = |before: &str, after: &str| {
        let room = OPERATOR_LABEL_MAX.saturating_sub(before.len()).saturating_sub(after.len());
        format!("{before}{}{after}", cut(first, room))
    };
    match operator {
        Operator::Sum(_) => two(" + "),
        Operator::Difference(_) => two(" − "),
        Operator::Product(_) => two(" × "),
        Operator::Ratio(_) => two(" / "),
        Operator::Scale { factor, offset } => one("", &format!(" {}", scale_words(factor, offset))),
        Operator::Absolute => one("|", "|"),
        Operator::Derivative => one("", " · derivative"),
        Operator::Integral => one("", " · integral"),
        Operator::Channel(channel) => one("", &format!(" · channel {}", channel.get().saturating_add(1))),
        Operator::Unknown(_) => one("", ""),
    }
}

/// What a scale does to a value, in a few signs: "× 2.5 + 1", "− 3".
pub(crate) fn scale_words(factor: f64, offset: f64) -> String {
    let sign = if offset < 0.0 { "−" } else { "+" };
    let (times, more) = (format!("× {factor}"), format!("{sign} {}", offset.abs()));
    if offset == 0.0 {
        times
    } else if factor == 1.0 {
        more
    } else {
        format!("{times} {more}")
    }
}

/// As much of `name` as `room` bytes hold, whole characters only.
fn cut(name: &str, room: usize) -> &str {
    name.get(..name.floor_char_boundary(room)).unwrap_or_default()
}

/// Begins what each of `lanes` lacks over every run on `input`'s track, `input`'s own first, whose refusal begins none:
/// the track of each lane over `input`'s run, in their order.
fn over_runs<H: Host>((session, actor): (&Arc<H>, ActorId), input: TrackRef, lanes: &[On<OperatorSettingsOwned>]) -> Reply<Vec<TrackRef>> {
    let known = list(&**session);
    let runs = analysis::lane::runs_of(&KIND, &**session, (input, &[]), None).ok_or_else(analysis::span::uncovered)?;
    begin_lacking((session, actor), input, (&known, lanes))?;
    for run in runs.into_iter().filter(|run| *run != input.run) {
        if let Err(error) = begin_lacking((session, actor), TrackRef { run, ..input }, (&known, lanes)) {
            analysis::lane::not_begun(&KIND, &error);
        }
    }
    let known = list(&**session);
    let track = |on: &On<OperatorSettingsOwned>| known.iter().find(|part| part.input == input && part.lane == on.0).map(|part| part.output);
    // a part dropped meanwhile leaves its lane without a track
    let tracks: Option<Vec<TrackRef>> = lanes.iter().map(track).collect();
    tracks.ok_or(CallError::Api(SessionError::NotFound))
}

/// The lane of each channel of `track`, read as `read`, in the channels' order: the one `known` holds over every run
/// whole, else a new one.
fn channel_lanes(known: &[OperatorInfoOwned], track: TrackId, read: &Series) -> Vec<On<OperatorSettingsOwned>> {
    let on: Vec<&OperatorInfoOwned> = known.iter().filter(|part| part.input.track == track).collect();
    let mut next = on.iter().map(|part| part.lane.0.saturating_add(1)).max().unwrap_or(0);
    let channels = (0..read.channels.get()).map(Index::new);
    channels
        .map(|channel| {
            let there = on.iter().find(|part| takes(part, channel));
            there.map_or_else(
                || {
                    let lane = ResultLane(next);
                    next = next.saturating_add(1);
                    (lane, None, channel_settings((channel, read.channels), &read.label))
                },
                |part| (part.lane, None, part.settings.clone()),
            )
        })
        .collect()
}

/// Whether `part` is of a lane that takes channel `channel` of every run whole.
fn takes(part: &OperatorInfoOwned, channel: Index<Item, u32>) -> bool {
    part.span.is_none() && part.settings.operator == Operator::Channel(channel)
}

/// The settings that take channel `channel` of the `of` a track labelled `label` has: "Mic · channel 1", the label cut to
/// fit. The numbers are as wide as the last, "channel 01" of 16, as lanes sort by their label.
fn channel_settings((channel, of): (Index<Item, u32>, Count<Item, u32>), label: &str) -> OperatorSettingsOwned {
    let width = of.get().to_string().len();
    let number = format!(" · channel {:0width$}", channel.get().saturating_add(1));
    let room = OPERATOR_LABEL_MAX.saturating_sub(number.len());
    let name = cut(label, room);
    OperatorSettingsOwned {
        operator: Operator::Channel(channel),
        label: Some(bounded(&format!("{name}{number}"))),
    }
}

/// Begins, as one job, the parts over `input` that the `lanes` lack among `known`, of the channels its run holds.
fn begin_lacking<H: Host>(
    session: (&Arc<H>, ActorId),
    input: TrackRef,
    (known, lanes): (&[OperatorInfoOwned], &[On<OperatorSettingsOwned>]),
) -> Reply<()> {
    let has = |lane: ResultLane| known.iter().any(|part| part.input == input && part.lane == lane);
    let lacking: Vec<_> = lanes.iter().filter(|on| !has(on.0)).cloned().collect();
    if lacking.is_empty() {
        return Ok(());
    }
    parts(session, (input, None), lacking).map(drop)
}

/// Runs operators over `input`'s run alone as one job, a part of each lane of `on`, in place of the results before. An
/// operator of two tracks reads the second in the run `second` where that is given and there.
fn parts<H: Host>(
    session: (&Arc<H>, ActorId),
    (input, second): (TrackRef, Option<RunId>),
    on: Vec<On<OperatorSettingsOwned>>,
) -> Reply<analysis::Begun> {
    if let Some(why) = on.iter().find_map(|on| on.2.refused()) {
        return Err(settings_refused(why));
    }
    let begin = |captures: &Captures, options: RunOptions, window: Window, on: &On<OperatorSettingsOwned>| {
        Running::begin((&**session.0, captures), (input, second), (on, window), options)
    };
    start_all(&KIND, session, (input, on), begin)
}

/// Brings the operators' lanes up to the runs on them: the channels a run lacks begin as one job, each other part as its
/// own, after what it reads beside its run. One whose second track has no run there yet waits for the next time.
pub(crate) fn fill<H: Host>(session: (&Arc<H>, ActorId)) {
    let mut channels: BTreeMap<(RunId, TrackId), Vec<On<OperatorSettingsOwned>>> = BTreeMap::new();
    let mut computed = Vec::new();
    for (input, on) in analysis::lane::lacking(&KIND, &**session.0) {
        if matches!(on.2.operator, Operator::Channel(_)) {
            channels.entry((input.run, input.track)).or_default().push(on);
        } else {
            computed.push((input, on));
        }
    }
    for ((run, track), on) in channels {
        begin_part(session, TrackRef { run, track }, on);
    }
    // one may read what another writes: again while some begin
    loop {
        let captures = session.0.tapes().captures().clone();
        let is_ready = |(input, on): &mut (TrackRef, On<OperatorSettingsOwned>)| {
            let second = on.2.operator.second();
            second.is_none_or(|second| crate::series::beside(captures.store(), *input, second).is_some())
        };
        let ready: Vec<_> = computed.extract_if(.., is_ready).collect();
        if ready.is_empty() {
            return;
        }
        for (input, on) in ready {
            begin_part(session, input, vec![on]);
        }
    }
}

/// Begins the parts of the lanes `on` over `input` as one job; a refusal is said on those lanes.
fn begin_part<H: Host>(session: (&Arc<H>, ActorId), input: TrackRef, on: Vec<On<OperatorSettingsOwned>>) {
    let lanes: Vec<ResultLane> = on.iter().map(|on| on.0).collect();
    if let Err(error) = parts(session, (input, None), on) {
        analysis::lane::refused(&KIND, session, (input, &lanes), &error);
    }
}

/// Makes again, as one job, the parts over `input` that a project's recipes of `producer` name, each its `settings` in
/// shrink_wrap bytes: the job and the track of each, in their order. A second track is read in the run `second` where
/// one is given and there.
///
/// # Errors
///
/// [settings_refused] for settings this version cannot read; what the begin of a part answers. None is begun then.
pub(crate) fn again<H: Host>(
    session: (&Arc<H>, ActorId),
    (input, second): (TrackRef, Option<RunId>),
    (producer, settings): (&str, &[&[u8]]),
) -> Reply<analysis::Begun> {
    let on = settings.iter().map(|settings| {
        let of = (input.run, *settings);
        if producer == COMPUTED {
            analysis::span::of_recipe_settings(&**session.0, of, (|settings: &ComputedSettings| settings.span, kind::computed_wire))
        } else {
            analysis::span::of_recipe_settings(&**session.0, of, (|settings: &ChannelSettings| settings.span, kind::channel_wire))
        }
    });
    parts(session, (input, second), on.collect::<Reply<Vec<_>>>()?)
}

/// The session's operator results, of its store now.
pub fn list<H: Host>(session: &H) -> Vec<OperatorInfoOwned> {
    let captures = session.tapes().captures().clone();
    analysis::list(&KIND, session, |entry| info(captures.store(), entry))
}

/// What `session.analyses.list` says of `entry` of `store`.
// spirit-level: allow(near-duplicate-fns) each kind's info is its own contract type, the rate's alike in shape
fn info(store: &Store, entry: &Entry<OperatorSettingsOwned>) -> OperatorInfoOwned {
    let second = entry.settings.operator.second().and_then(|second| {
        let read = Computed::of_run(store, entry.output.run).and_then(|made| made.settings.second);
        inputs::second_now(store, entry.input, (second, read.map(|read| read.run)))
    });
    OperatorInfoOwned {
        input: entry.input,
        lane: entry.lane,
        settings: entry.settings.clone(),
        job: entry.job,
        samples: Count::new(entry.written),
        span: entry.span,
        output: entry.output,
        second,
    }
}

/// Drops operator lane `lane` of `input`'s track, every part: their jobs are cancelled and their runs hidden.
pub fn drop_one<H: Host>(session: &H, (input, lane): (TrackRef, ResultLane)) -> Reply<()> {
    analysis::drop_one(&KIND, session, (input, lane))
}

/// Drops the operators of the series tracks of `runs`, the runs of a tape removed.
pub(crate) fn drop_of_runs<H: Host>(session: &H, runs: &[RunId]) {
    analysis::drop_of_runs(&KIND, session, runs);
}

/// The answer to an operator that did not begin with `error`.
fn refused(error: &OpError) -> CallError<SessionError> {
    analysis::failed(&KIND, error);
    match error {
        OpError::Input(InputError::Channel { .. }) => settings_refused("the track has no such channel"),
        OpError::Input(InputError::Places) => settings_refused("the track's clock counts no time"),
        OpError::Input(_) => CallError::Api(SessionError::NotSeries),
        OpError::Settings(_) => settings_refused("the operator, its span or its label is out of range"),
        other => Error::internal(other.to_string()).into(),
    }
}

/// The run of series track `track` an operator reads first, and what it reads there; `None` for a track that is no
/// series of numbers.
fn series_in(store: &Store, track: TrackId) -> Option<(TrackRef, Series)> {
    let runs = analysis::runs_over(store, track).into_iter();
    let mut inputs = runs.filter_map(|run| Some((TrackRef { run, track }, Series::of(store, (run, track))?)));
    let first = inputs.next()?;
    if first.1.held {
        Some(first)
    } else {
        inputs.find(|(_, input)| input.held).or(Some(first))
    }
}

/// The series track `track` of a run the store shows, as Split channels takes it; `None` for a track that is no series
/// of numbers.
pub fn series_of(store: &Store, track: TrackId) -> Option<TrackRef> {
    series_in(store, track).map(|(input, _)| input)
}

/// The Operators entries of the lane of `track`, given the session's operators `known`: Split channels, off with the
/// reason where there is nothing to split or the lane is no series, and those that compute, those of two tracks as
/// `partners` says; none for a track the store does not show.
pub(crate) fn operator_entries(captures: &Captures, (track, partners): (TrackId, Partners), known: &[OperatorInfoOwned]) -> Vec<Offer> {
    let store = captures.store();
    if analysis::runs_over(store, track).is_empty() {
        return Vec::new();
    }
    let input = series_in(store, track).map(|(_, input)| input);
    let hover = match input.as_ref().map_or(0, |input| input.channels.get()) {
        0 | 1 => "Makes a track of each channel of this lane, where it has several.".to_owned(),
        channels => format!(
            "Makes {channels} tracks of this lane, one per channel, saved with the project. They follow a recording as it \
             grows. A channel that has its track already keeps it."
        ),
    };
    let split = Offer {
        id: SPLIT.to_owned(),
        label: "Split channels".to_owned(),
        hover,
        off: match &input {
            Some(input) => not_split(store, track, (input, known)),
            None => Some("Only a series has channels: open this menu on a lane that draws samples as a line.".to_owned()),
        },
        menu: vec![OPERATORS.to_owned()],
        checked: None,
    };
    core::iter::once(split).chain(menu::entries(captures, (track, partners), known)).collect()
}

/// Why `track`, read as `input`, is not split now; `None` when it can be.
fn not_split(store: &Store, track: TrackId, (input, known): (&Series, &[OperatorInfoOwned])) -> Option<String> {
    let channels = input.channels;
    if channels <= Count::new(1) {
        return Some("This lane has one channel: nothing to split.".to_owned());
    }
    if !input.held {
        return Some(
            "Its samples are in a media file beside the project: only a lane whose samples the project holds is split.".to_owned(),
        );
    }
    if channels.get() > SPLIT_CHANNELS_MAX as u32 {
        return Some(format!("It has {} channels: at most {SPLIT_CHANNELS_MAX} are split.", channels.get()));
    }
    let parts: Vec<&OperatorInfoOwned> = known.iter().filter(|part| part.input.track == track).collect();
    let runs = analysis::lane::runs(&KIND, store, track);
    let whole = |channel| runs.iter().all(|run| parts.iter().any(|part| part.input.run == *run && takes(part, channel)));
    let split = (0..channels.get()).map(Index::new).all(whole);
    split.then(|| "Each channel has its track already. Remove one from its own menu to make it again.".to_owned())
}

/// An operator lane's own entry beside Compute: Remove.
pub(crate) fn settings_entries() -> Vec<Offer> {
    const HOVER: &str = "Takes this track off the timeline and out of the project. The lane it was made from stays as it is.";
    vec![remove(REMOVE, ("Remove track", HOVER))]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The label of channel `channel` of the `of` a track labelled `label` has.
    fn labelled(channel: u32, of: u32, label: &str) -> String {
        let settings = channel_settings((Index::new(channel), Count::new(of)), label);
        settings.label.expect("labelled").as_str().to_owned()
    }

    #[test]
    fn channels_sort_by_their_label_in_their_order() {
        assert_eq!(labelled(1, 4, "adc"), "adc · channel 2");
        let labels: Vec<String> = (0..16).map(|channel| labelled(channel, 16, "adc")).collect();
        assert!(labels.is_sorted(), "{labels:?}");
    }

    #[test]
    fn a_track_of_two_is_named_after_both() {
        let of = |operator, first: &str, second: &str| label_of(operator, first, second);
        let other = TrackId(2);
        assert_eq!(of(Operator::Product(other), "volts", "amps"), "volts × amps");
        assert_eq!(of(Operator::Integral, "amps", ""), "amps · integral");
        assert_eq!(of(Operator::Absolute, "amps", ""), "|amps|");
        let scaled = |factor, offset| of(Operator::Scale { factor, offset }, "adc", "");
        assert_eq!([scaled(2.5, 0.0), scaled(2.5, -1.0), scaled(1.0, 3.0)], ["adc × 2.5", "adc × 2.5 − 1", "adc + 3"]);
        let long = of(Operator::Product(other), &"µ".repeat(OPERATOR_LABEL_MAX), &"é".repeat(OPERATOR_LABEL_MAX));
        assert!(long.len() <= OPERATOR_LABEL_MAX, "{long}");
        assert!(long.contains('µ') && long.contains(" × ") && long.contains('é'), "both are named: {long}");
    }

    #[test]
    fn a_long_label_is_cut_before_the_channel() {
        let label = labelled(0, 2, &"µ".repeat(OPERATOR_LABEL_MAX));
        assert!(label.ends_with(" · channel 1") && label.len() <= OPERATOR_LABEL_MAX, "{label}");
    }
}
