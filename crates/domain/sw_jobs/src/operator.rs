//! Operators on a series track (TL-283): a series made of another sample by sample, as an analysis (module `analysis`)
//! whose result is a series lane. Taking one channel is the first; [split] runs it once per channel, so a track of N
//! channels gets N tracks.
//!
//! Any series of numbers takes one: a sound, an ADC, a pair of currents. A result follows a run still recorded until
//! that ends. The channels of one run are read by one job, whatever their number.

use crate::analysis::{self, Entry, Kind, On, Stepped, Window, start_all};
use crate::offer::{OPERATORS, Offer};
use crate::work::{Host, Reply, UNREAD, bounded, settings_refused};
use eventfull_core::ClockSpan;
use eventfull_series_op::{Error as OpError, InputError};
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_api_types::{ActorId, RunId, TimeRange, TrackId, TrackRef};
use sw_capture::eventfull_store::{RunOptions, Store};
use sw_capture::{Captures, TickSpan};
use sw_producers::Recorded;
use sw_producers::operator::{Op, Operator as Running};
use sw_producers::series::Series;
use sw_session_api::{
    JobId, OPERATOR_LABEL_MAX, OPERATORS_MAX, Operator, OperatorInfoOwned, OperatorSettingsOwned, ResultLane, SPLIT_CHANNELS_MAX,
    SessionError,
};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Index};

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
    phase: "copying",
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

impl analysis::Producer for Running {
    type Error = OpError;

    fn run(&self) -> RunId {
        Self::run(self)
    }

    fn written(&self) -> u64 {
        Self::written(self).get()
    }

    fn step(&mut self) -> Result<Stepped, OpError> {
        let read = Self::step(self)?;
        Ok(Stepped::of(read.read, read.held))
    }

    fn show(&mut self) -> Result<(), OpError> {
        Self::show(self).map_err(OpError::Store)
    }

    fn show_over(&mut self, ranges: &[ClockSpan]) -> Result<(), OpError> {
        Self::show_over(self, ranges).map_err(OpError::Store)
    }

    fn finish(self) -> Result<u64, OpError> {
        let written = Self::written(&self).get();
        Self::finish(self).map(|_| written)
    }
}

impl analysis::Recording for Running {
    type Settings = sw_producers::operator::OperatorSettings;
    type Wire = OperatorSettingsOwned;

    fn recorded(store: &Store, run: RunId) -> Option<Recorded<Self::Settings>> {
        Self::of_run(store, run)
    }

    fn read(settings: &Self::Settings) -> Option<TickSpan> {
        settings.span
    }

    fn wire(settings: Self::Settings) -> Option<(ResultLane, OperatorSettingsOwned)> {
        wire(settings)
    }
}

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
    parts(session, input, vec![on]).map(|begun| begun.job)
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
    let known = list(&**session);
    let lanes = channel_lanes(&known, input.track, &read);
    let runs = analysis::lane::runs_of(&KIND, &**session, (input, &[]), None).ok_or_else(analysis::span::uncovered)?;
    begin_lacking((session, actor), input, (&known, &lanes))?;
    for run in runs.into_iter().filter(|run| *run != input.run) {
        if let Err(error) = begin_lacking((session, actor), TrackRef { run, ..input }, (&known, &lanes)) {
            analysis::lane::not_begun(&KIND, &error);
        }
    }
    let known = list(&**session);
    let track = |on: &On<OperatorSettingsOwned>| known.iter().find(|part| part.input == input && part.lane == on.0).map(|part| part.output);
    // a part dropped meanwhile leaves its channel without a track
    let tracks: Option<Vec<TrackRef>> = lanes.iter().map(track).collect();
    let tracks = tracks.ok_or(CallError::Api(SessionError::NotFound))?;
    Ok(MaxLen::new(tracks).expect("at most SPLIT_CHANNELS_MAX channels, checked above"))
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
    let kept = label.char_indices().map(|(at, c)| at + c.len_utf8()).take_while(|&end| end <= room).last();
    let name = label.get(..kept.unwrap_or(0)).unwrap_or_default();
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
    parts(session, input, lacking).map(drop)
}

/// Runs operators over `input`'s run alone as one job, a part of each lane of `on`, in place of the results before.
fn parts<H: Host>(session: (&Arc<H>, ActorId), input: TrackRef, on: Vec<On<OperatorSettingsOwned>>) -> Reply<analysis::Begun> {
    if let Some(why) = on.iter().find_map(|on| on.2.refused()) {
        return Err(settings_refused(why));
    }
    let begin = |captures: &Captures, options: RunOptions, window: Window, on: &On<OperatorSettingsOwned>| {
        let settings = producer(&on.2, (on.0, window.read)).ok_or_else(|| settings_refused(UNREAD))?;
        let running = Running::begin(captures.store(), (input.run, input.track), (&settings, options), window.range);
        let running = running.map_err(|e| refused(&e))?;
        let track = running.track();
        Ok((running, track))
    };
    start_all(&KIND, session, (input, on), begin)
}

/// Brings the operators' lanes up to the runs on them: the parts a run lacks begin as one job.
pub(crate) fn fill<H: Host>((session, actor): (&Arc<H>, ActorId)) {
    let mut by_input: BTreeMap<(RunId, TrackId), Vec<On<OperatorSettingsOwned>>> = BTreeMap::new();
    for (input, on) in analysis::lane::lacking(&KIND, &**session) {
        by_input.entry((input.run, input.track)).or_default().push(on);
    }
    for ((run, track), on) in by_input {
        let input = TrackRef { run, track };
        let lanes: Vec<ResultLane> = on.iter().map(|on| on.0).collect();
        if let Err(error) = parts((session, actor), input, on) {
            analysis::lane::refused(&KIND, (session, actor), (input, &lanes), &error);
        }
    }
}

/// Makes again, as one job, the parts over `input` that a project's recipes name, each its producer's `settings` in
/// shrink_wrap bytes: the job and the track of each, in their order.
///
/// # Errors
///
/// [settings_refused] for settings this version cannot read; what the begin of a part answers. None is begun then.
pub(crate) fn again<H: Host>(session: (&Arc<H>, ActorId), input: TrackRef, settings: &[&[u8]]) -> Reply<analysis::Begun> {
    let read = |settings: &sw_producers::operator::OperatorSettings| settings.span;
    let on = settings
        .iter()
        .map(|settings| analysis::span::of_recipe_settings(&**session.0, (input.run, settings), (read, wire)));
    parts(session, input, on.collect::<Reply<Vec<_>>>()?)
}

/// The session's operator results, of its store now.
pub fn list<H: Host>(session: &H) -> Vec<OperatorInfoOwned> {
    analysis::list(&KIND, session, info)
}

/// What `session.analyses.list` says of `entry`.
// spirit-level: allow(near-duplicate-fns) each kind's info is its own contract type, the rate's alike in shape
fn info(entry: &Entry<OperatorSettingsOwned>) -> OperatorInfoOwned {
    OperatorInfoOwned {
        input: entry.input,
        lane: entry.lane,
        settings: entry.settings.clone(),
        job: entry.job,
        samples: Count::new(entry.written),
        span: entry.span,
        output: entry.output,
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

/// The producer's settings for the wire's `settings`, of the result on lane `lane` that reads `span` of its input
/// alone; `None` for an operator of a later version.
fn producer(
    settings: &OperatorSettingsOwned,
    (lane, span): (ResultLane, Option<TickSpan>),
) -> Option<sw_producers::operator::OperatorSettings> {
    let Operator::Channel(channel) = settings.operator else {
        return None;
    };
    Some(sw_producers::operator::OperatorSettings {
        op: Op::Channel(channel.get()),
        span,
        instance: lane.0,
        label: settings.label.as_ref().map(|label| label.as_str().to_owned()),
    })
}

/// The lane and the wire's settings for those of the producer; `None` for settings the wire cannot say.
fn wire(settings: sw_producers::operator::OperatorSettings) -> Option<(ResultLane, OperatorSettingsOwned)> {
    let Op::Channel(channel) = settings.op else { return None };
    let wire = OperatorSettingsOwned {
        operator: Operator::Channel(Index::new(channel)),
        label: settings.label.map(MaxLen::new).transpose().ok()?,
    };
    wire.refused().is_none().then_some((ResultLane(settings.instance), wire))
}

/// The answer to an operator that did not begin with `error`.
fn refused(error: &OpError) -> CallError<SessionError> {
    analysis::failed(&KIND, error);
    match error {
        OpError::Input(InputError::Channel { .. }) => settings_refused("the track has no such channel"),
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
/// reason where there is nothing to split or the lane is no series; none for a track the store does not show.
pub(crate) fn operator_entries(store: &Store, track: TrackId, known: &[OperatorInfoOwned]) -> Vec<Offer> {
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
    vec![Offer {
        id: SPLIT.to_owned(),
        label: "Split channels".to_owned(),
        hover,
        off: match &input {
            Some(input) => not_split(store, track, (input, known)),
            None => Some("Only a series has channels: open this menu on a lane that draws samples as a line.".to_owned()),
        },
        menu: vec![OPERATORS.to_owned()],
        checked: None,
    }]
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
    vec![Offer {
        id: REMOVE.to_owned(),
        label: "Remove track".to_owned(),
        hover: "Takes this track off the timeline and out of the project. The lane it was made from stays as it is.".to_owned(),
        off: None,
        menu: Vec::new(),
        checked: None,
    }]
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
    fn a_long_label_is_cut_before_the_channel() {
        let label = labelled(0, 2, &"µ".repeat(OPERATOR_LABEL_MAX));
        assert!(label.ends_with(" · channel 1") && label.len() <= OPERATOR_LABEL_MAX, "{label}");
    }
}
