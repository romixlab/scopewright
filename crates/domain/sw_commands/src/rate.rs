//! `session.count_rate`: the events of an events track counted per window as a job (TL-17).
//!
//! The job is an analysis of [crate::analysis]: one result per events track, its run shown over its series track at
//! once, growing as windows close. A filter on a field of a quantity type needs the API snapshot its items' bundle
//! leaves out (a burst's peak is an `exact_units` `Fixed`): the app passes in the resolver that finds them
//! ([crate::Commands::set_snapshots]).

use crate::analysis::{self, Entry, Found, Kind, Reply, Results, Stepped};
use crate::calls::invalid;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::{RunId, TrackRef};
use sw_capture::eventfull_store::Store;
use sw_capture::{Rate, RateError, RateFieldError, RateFilter, RateSettings};
use sw_session_api::{JobId, RATES_MAX, RateFilterOwned, RateInfoOwned, RateSettingsOwned, SessionError};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_snapshots::Resolver;

/// The session's rate results.
pub(crate) type List = Results<RateSettingsOwned>;

/// The rate analysis.
static KIND: Kind<RateSettingsOwned> = Kind {
    path: "session.count_rate",
    phase: "counting",
    task: "sw-rate",
    max: RATES_MAX,
    results: |session| &session.rates,
    found,
};

impl analysis::Producer for Rate {
    type Error = RateError;

    fn run(&self) -> RunId {
        Self::run(self)
    }

    fn written(&self) -> u64 {
        self.windows()
    }

    fn step(&mut self) -> Result<Stepped, RateError> {
        let read = Self::step(self)?;
        Ok(Stepped::of(read.read, read.sealed))
    }

    fn finish(self) -> Result<u64, RateError> {
        Self::finish(self).map(|(_, windows)| windows)
    }
}

/// The rate result run `run` of `store` holds; `None` for another run or settings the wire cannot say.
fn found(store: &Store, run: RunId) -> Option<Found<RateSettingsOwned>> {
    let found = Rate::of_run(store, run)?;
    Some(Found {
        input: TrackRef { run: found.input.0, track: found.input.1 },
        settings: wire(found.settings)?,
        output: found.track,
        written: found.windows,
    })
}

/// Counts the events of `input` with `settings` as a job, in place of a result before; `snapshots` finds the API
/// snapshots a filter's field needs.
pub(crate) fn start(
    session: &Arc<Session>,
    cx: &CallContext,
    (input, settings): (TrackRef, RateSettingsOwned),
    snapshots: Option<&'static Resolver>,
) -> Reply<JobId> {
    if let Some(why) = settings.refused() {
        return Err(invalid(1, why));
    }
    let counted = producer(&settings);
    analysis::start(&KIND, session, cx, (input, settings), |captures, options| {
        let resolve = |version: &_| snapshots.and_then(|resolver| resolver.snapshot(version));
        let rate = Rate::begin(captures.store(), (input.run, input.track), &counted, options, &resolve);
        let rate = rate.map_err(|e| refused(&e, snapshots.is_some()))?;
        let track = rate.track();
        Ok((rate, track))
    })
}

/// The session's rate results, of its store now.
pub(crate) fn list(session: &Session) -> Vec<RateInfoOwned> {
    analysis::list(&KIND, session, info)
}

/// What `session.rates` says of `entry`.
fn info(entry: &Entry<RateSettingsOwned>) -> RateInfoOwned {
    RateInfoOwned {
        input: entry.input,
        settings: entry.settings.clone(),
        job: entry.job,
        windows: Count::new(entry.written),
        output: entry.output,
    }
}

/// Drops the rate of `input`: its job is cancelled and its run hidden.
pub(crate) fn drop_one(session: &Session, input: TrackRef) -> Reply<()> {
    analysis::drop_one(&KIND, session, input)
}

/// Drops the rates of the events tracks of `runs`, the runs of a tape removed.
pub(crate) fn drop_of_runs(session: &Session, runs: &[RunId]) {
    analysis::drop_of_runs(&KIND, session, runs);
}

/// The producer's settings for those of the wire: the whole input.
fn producer(settings: &RateSettingsOwned) -> RateSettings {
    let filter = settings.filter.as_ref().map(|f| RateFilter {
        field: f.field.as_str().to_owned(),
        above: f.above,
        below: f.below,
    });
    RateSettings { window: settings.window, step: settings.step, filter, span: None }
}

/// The wire's settings for those of the producer; `None` for those the wire refuses or cannot say: a span.
fn wire(settings: RateSettings) -> Option<RateSettingsOwned> {
    if settings.span.is_some() {
        return None;
    }
    let filter = match settings.filter {
        Some(f) => Some(RateFilterOwned {
            field: MaxLen::new(f.field).ok()?,
            above: f.above,
            below: f.below,
        }),
        None => None,
    };
    let wire = RateSettingsOwned { window: settings.window, step: settings.step, filter };
    wire.refused().is_none().then_some(wire)
}

/// The answer to a rate that did not begin; `resolving` tells whether the app gave a resolver of snapshots.
fn refused(error: &RateError, resolving: bool) -> CallError<SessionError> {
    analysis::failed(&KIND, error);
    match error {
        RateError::Input(_) => CallError::Api(SessionError::NotEvents),
        RateError::Settings(_) => invalid(1, "window or step out of range at the input's clock"),
        RateError::Field(RateFieldError::Skipped(_)) if !resolving => invalid(1, "the filter's field needs API snapshots; none given"),
        RateError::Field(_) => invalid(1, "the filter's field is not read from the events"),
        other => Error::internal(other.to_string()).into(),
    }
}
