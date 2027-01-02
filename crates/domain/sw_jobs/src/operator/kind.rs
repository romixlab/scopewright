//! The two producers of the operators' results under one kind of analysis (TL-283): eventfull's, which copies a channel,
//! and this app's, which computes. Each says how its settings read on the wire.

use super::inputs::Input;
use super::{Operator, refused};
use crate::analysis::{self, On, Stepped, Window, unsaved};
use crate::work::{Host, Reply, UNREAD, settings_refused};
use eventfull_core::ClockSpan;
use eventfull_series_op::Error as OpError;
use sw_analyses_api::{OperatorSettingsOwned, ResultLane};
use sw_api_types::{RunId, TrackId, TrackRef};
use sw_capture::eventfull_store::{RunOptions, Store};
use sw_capture::{Captures, TickSpan};
use sw_producers::Recorded;
use sw_producers::computed::{Computed, Op, SettingsOwned};
use sw_producers::operator::{Op as Copied, Operator as Channel, OperatorSettings};
use sw_session_api::SessionError;
use wire_weaver::call::CallError;
use wire_weaver::shrink_wrap::{DeserializeShrinkWrapOwned as _, SerializeShrinkWrapOwned as _};
use ww_api::prelude::MaxLen;
use ww_si::Index;

/// An operator at work.
pub(crate) enum Running {
    /// One that copies a channel.
    Channel(Box<Channel>),
    /// One that computes.
    Computed(Box<Computed>),
}

/// The settings a result's run records.
pub(crate) enum Stored {
    Channel(OperatorSettings),
    Computed(SettingsOwned),
}

impl Running {
    /// Begins the operator of `on` over `input`, its run written with `options`, over `window`. A second track is read in
    /// the run `second` where one is given and there.
    ///
    /// # Errors
    ///
    /// [SessionError::NotSeries] for a first track it does not read; the reason for a second that does not go with it,
    /// and for settings of a later version.
    pub(super) fn begin<H: Host>(
        (session, captures): (&H, &Captures),
        (input, second): (TrackRef, Option<RunId>),
        (on, window): (&On<OperatorSettingsOwned>, Window),
        mut options: RunOptions,
    ) -> Reply<(Self, TrackId)> {
        let (store, at) = (captures.store(), (input.run, input.track));
        let (lane, settings) = (on.0, &on.2);
        if let Operator::Channel(_) = settings.operator {
            let settings = channel(settings, (lane, window.read)).ok_or_else(|| settings_refused(UNREAD))?;
            let running = Channel::begin(store, at, (&settings, options), window.range).map_err(|e| refused(&e))?;
            let track = running.track();
            return Ok((Self::Channel(Box::new(running)), track));
        }
        let first = Input::of(store, input).ok().ok_or(CallError::Api(SessionError::NotSeries))?;
        let second = settings.operator.second().map(|track| first.with(store, track, second)).transpose();
        let second = second.map_err(|why| settings_refused(&why.words()))?;
        let made = first.made(settings.operator, second.as_ref()).map_err(|why| settings_refused(&why.words()))?;
        // a saved run may not read an unsaved one
        if second.as_ref().is_some_and(|second| store.is_unsaved(second.at.run)) {
            options.storage = unsaved(session, captures);
        }
        let settings = SettingsOwned {
            op: computed(settings.operator).ok_or_else(|| settings_refused(UNREAD))?,
            second: second.as_ref().map(Input::other),
            gains: made.gains,
            span: window.read,
            instance: lane.0,
            label: settings.label.as_ref().map(|label| label.as_str().to_owned()),
        };
        let running = Computed::begin(store, at, ((&settings, made.unit), options), window.range).map_err(|e| refused(&e))?;
        let track = running.track();
        Ok((Self::Computed(Box::new(running)), track))
    }
}

impl analysis::Producer for Running {
    type Error = OpError;

    fn run(&self) -> RunId {
        match self {
            Self::Channel(running) => running.run(),
            Self::Computed(running) => running.run(),
        }
    }

    fn written(&self) -> u64 {
        match self {
            Self::Channel(running) => running.written().get(),
            Self::Computed(running) => running.written().get(),
        }
    }

    fn second(&self) -> Option<TrackRef> {
        match self {
            Self::Channel(_) => None,
            Self::Computed(running) => running.second().map(|(run, track)| TrackRef { run, track }),
        }
    }

    fn step(&mut self) -> Result<Stepped, OpError> {
        let read = match self {
            Self::Channel(running) => running.step()?,
            Self::Computed(running) => running.step()?,
        };
        Ok(Stepped::of(read.read, read.held))
    }

    fn show(&mut self) -> Result<(), OpError> {
        let shown = match self {
            Self::Channel(running) => running.show(),
            Self::Computed(running) => running.show(),
        };
        shown.map_err(OpError::Store)
    }

    fn show_over(&mut self, ranges: &[ClockSpan]) -> Result<(), OpError> {
        let shown = match self {
            Self::Channel(running) => running.show_over(ranges),
            Self::Computed(running) => running.show_over(ranges),
        };
        shown.map_err(OpError::Store)
    }

    fn finish(self) -> Result<u64, OpError> {
        let written = analysis::Producer::written(&self);
        match self {
            Self::Channel(running) => running.finish().map(drop)?,
            Self::Computed(running) => running.finish().map(drop)?,
        }
        Ok(written)
    }
}

impl analysis::Recording for Running {
    type Settings = Stored;
    type Wire = OperatorSettingsOwned;

    fn recorded(store: &Store, run: RunId) -> Option<Recorded<Stored>> {
        if let Some(found) = Channel::of_run(store, run) {
            let Recorded { input, track, written, settings } = found;
            return Some(Recorded { input, track, written, settings: Stored::Channel(settings) });
        }
        let Recorded { input, track, written, settings } = Computed::of_run(store, run)?;
        Some(Recorded { input, track, written, settings: Stored::Computed(settings) })
    }

    fn read(settings: &Stored) -> Option<TickSpan> {
        match settings {
            Stored::Channel(settings) => settings.span,
            Stored::Computed(settings) => settings.span,
        }
    }

    fn wire(settings: Stored) -> Option<(ResultLane, OperatorSettingsOwned)> {
        match settings {
            Stored::Channel(settings) => channel_wire(settings),
            Stored::Computed(settings) => computed_wire(settings),
        }
    }
}

/// The settings of eventfull's producer for the wire's `settings`, of the result on lane `lane` that reads `span` of its
/// input alone; `None` for an operator that computes.
fn channel(settings: &OperatorSettingsOwned, (lane, span): (ResultLane, Option<TickSpan>)) -> Option<OperatorSettings> {
    let Operator::Channel(channel) = settings.operator else {
        return None;
    };
    Some(OperatorSettings {
        op: Copied::Channel(channel.get()),
        span,
        instance: lane.0,
        label: settings.label.as_ref().map(|label| label.as_str().to_owned()),
    })
}

/// The lane and the wire's settings for those of eventfull's producer; `None` for settings the wire cannot say.
pub(super) fn channel_wire(settings: OperatorSettings) -> Option<(ResultLane, OperatorSettingsOwned)> {
    let Copied::Channel(channel) = settings.op else { return None };
    wire(Operator::Channel(Index::new(channel)), settings.label, settings.instance)
}

/// The lane and the wire's settings for those of a computed result; `None` for settings the wire cannot say.
// spirit-level: allow(function-complexity) one arm per operator, a split would scatter them
pub(super) fn computed_wire(settings: SettingsOwned) -> Option<(ResultLane, OperatorSettingsOwned)> {
    let second = settings.second.map(|second| second.track);
    let operator = match settings.op {
        Op::Sum => Operator::Sum(second?),
        Op::Difference => Operator::Difference(second?),
        Op::Product => Operator::Product(second?),
        Op::Ratio => Operator::Ratio(second?),
        Op::Scale { factor, offset } => Operator::Scale { factor, offset },
        Op::Absolute => Operator::Absolute,
        Op::Derivative => Operator::Derivative,
        Op::Integral => Operator::Integral,
        Op::Unknown(_) => return None,
    };
    wire(operator, settings.label, settings.instance)
}

/// The lane `instance` and the wire's settings of `operator`, its track labelled `label`.
fn wire(operator: Operator, label: Option<String>, instance: u32) -> Option<(ResultLane, OperatorSettingsOwned)> {
    let label = label.map(MaxLen::new).transpose().ok()?;
    let wire = OperatorSettingsOwned { operator, label };
    wire.refused().is_none().then_some((ResultLane(instance), wire))
}

/// What the producer that computes makes for `operator`; `None` for one it does not know.
const fn computed(operator: Operator) -> Option<Op> {
    Some(match operator {
        Operator::Sum(_) => Op::Sum,
        Operator::Difference(_) => Op::Difference,
        Operator::Product(_) => Op::Product,
        Operator::Ratio(_) => Op::Ratio,
        Operator::Scale { factor, offset } => Op::Scale { factor, offset },
        Operator::Absolute => Op::Absolute,
        Operator::Derivative => Op::Derivative,
        Operator::Integral => Op::Integral,
        Operator::Channel(_) | Operator::Unknown(_) => return None,
    })
}

/// The run of the second track that the recipe with a computed result's `settings`, in shrink_wrap bytes, read; `None` for
/// an operator of one.
pub(crate) fn second_read(settings: &[u8]) -> Option<RunId> {
    Some(SettingsOwned::from_ww_bytes_owned(settings).ok()?.second?.run)
}

/// The `settings` of a computed result, in shrink_wrap bytes, without the run its second track was read in, which changes
/// while they stay the same; `None` for those that do not read.
pub(crate) fn without_runs(settings: &[u8]) -> Option<Vec<u8>> {
    let mut settings = SettingsOwned::from_ww_bytes_owned(settings).ok()?;
    if let Some(second) = &mut settings.second {
        second.run = RunId { record: [0; 16], nonce: 0 };
    }
    settings.to_ww_bytes_owned().ok()
}
