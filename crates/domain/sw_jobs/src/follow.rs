//! What the analyses that follow an events track share (the rate, the filter): a part of a lane begun as a job, a part
//! begun again from a project's recipe, and their results found in a store. Each kind says only how its settings
//! differ on the wire and why its producer refuses.

use crate::analysis::{self, Kind, Recording};
use crate::work::{Host, Reply, settings_refused};
use eventfull_follow::Cause;
use std::sync::Arc;
use sw_analyses_api::ResultLane;
use sw_api_types::{ActorId, RunId, TimeRange, TrackRef};
use sw_capture::TickSpan;
use sw_capture::eventfull_store::Store;
use sw_producers::Recorded;
use sw_producers::edge::Behind;
use sw_producers::follow::Follow;
use sw_session_api::{JobId, SessionError};
use wire_weaver::call::{CallError, Error};
use wire_weaver::shrink_wrap::DeserializeShrinkWrapOwned;

/// An analysis that follows an events track with eventfull producer `Self`.
pub(crate) trait FollowKind: Behind<Settings: DeserializeShrinkWrapOwned, Error: core::error::Error> + Send + 'static {
    /// Its settings on the wire.
    type Wire: Clone + PartialEq + Send + 'static;

    /// Its kind of analysis.
    fn kind() -> &'static Kind<Self::Wire>;

    /// Why the wire's `settings` are refused before a job begins; `None` for settings in range.
    fn refused_settings(settings: &Self::Wire) -> Option<&'static str>;

    /// The name of the events' field `settings` read; `None` for settings that read none.
    fn field(settings: &Self::Wire) -> Option<&str>;

    /// `settings` with the field they read at `path`; as they are where the wire takes no path so long.
    fn with_field(settings: Self::Wire, path: String) -> Self::Wire;

    /// The producer's settings for the wire's `settings`, of the result on lane `lane` that reads `span` of its input
    /// alone.
    fn producer_settings(settings: &Self::Wire, lane: ResultLane, span: Option<TickSpan>) -> Self::Settings;

    /// The wire's settings for those of the producer and the result lane their instance names; `None` for those the
    /// wire refuses.
    fn wire_settings(settings: Self::Settings) -> Option<(ResultLane, Self::Wire)>;

    /// The ticks of its input `settings` read; `None`, all of them.
    fn span(settings: &Self::Settings) -> Option<TickSpan>;

    /// Why its producer refused settings in range on the wire: what the input's clock or span refuses.
    const SETTINGS_REFUSED: &'static str;
}

impl<F: FollowKind> Recording for Follow<F> {
    type Settings = F::Settings;
    type Wire = F::Wire;

    fn recorded(store: &Store, run: RunId) -> Option<Recorded<F::Settings>> {
        Self::of_run(store, run)
    }

    fn read(settings: &F::Settings) -> Option<TickSpan> {
        F::span(settings)
    }

    fn wire(settings: F::Settings) -> Option<(ResultLane, F::Wire)> {
        F::wire_settings(settings)
    }
}

/// Follows `input`'s run alone with `F`, a part of lane `lane` over `span`, in place of a result before.
pub(crate) fn part<F: FollowKind, H: Host>(
    (session, actor): (&Arc<H>, ActorId),
    input: TrackRef,
    (lane, span, settings): (ResultLane, Option<TimeRange>, F::Wire),
) -> Reply<JobId> {
    let unnamed = F::field(&settings) == Some("");
    if let Some(why) = F::refused_settings(&settings).filter(|_| !unnamed) {
        return Err(settings_refused(why));
    }
    let path = F::field(&settings).map(|name| crate::fields::path_of(&**session, input, name)).transpose()?;
    let settings = match path {
        Some(path) => F::with_field(settings, path),
        None => settings,
    };
    if let Some(why) = F::refused_settings(&settings) {
        return Err(settings_refused(why));
    }
    let snapshots = session.snapshots();
    let kind = F::kind();
    analysis::start(kind, (session, actor), (input, (lane, span), settings.clone()), |captures, options, window| {
        let made = F::producer_settings(&settings, lane, window.read);
        let resolve = |version: &_| snapshots.and_then(|resolver| resolver.snapshot(version));
        let follow = Follow::<F>::begin(captures.store(), (input.run, input.track), (&made, options), (window.range, &resolve));
        let follow = follow.map_err(|e| {
            analysis::failed(kind, &e);
            refused::<F>(&e, snapshots.is_some())
        })?;
        let track = follow.track();
        Ok((follow, track))
    })
}

/// Follows again with `F` the part of a lane a project's recipe names: its producer's `settings` in shrink_wrap bytes,
/// over `input`, on the lane they name.
pub(crate) fn again<F: FollowKind, H: Host>(session: (&Arc<H>, ActorId), (input, settings): (TrackRef, &[u8])) -> Reply<JobId> {
    let read_and_wire = (F::span as fn(&_) -> _, F::wire_settings as fn(_) -> _);
    let (lane, span, settings) = analysis::span::of_recipe_settings(&**session.0, (input.run, settings), read_and_wire)?;
    part::<F, H>(session, input, (lane, span, settings))
}

/// The answer to `F`'s producer that did not begin with `error`; `resolving` tells whether the app gave a resolver of API
/// snapshots.
fn refused<F: FollowKind>(error: &F::Error, resolving: bool) -> CallError<SessionError> {
    match F::cause(error) {
        Cause::Input => CallError::Api(SessionError::NotEvents),
        Cause::Settings => settings_refused(F::SETTINGS_REFUSED),
        Cause::Unresolved if !resolving => settings_refused("the filter's field needs API snapshots; none given"),
        Cause::Field | Cause::Unresolved => CallError::Api(SessionError::NoField),
        Cause::Fault => Error::internal(error.to_string()).into(),
    }
}

impl<F: Behind + Send + 'static> crate::analysis::Producer for Follow<F>
where
    F::Settings: DeserializeShrinkWrapOwned,
    F::Error: core::error::Error,
{
    type Error = F::Error;

    fn run(&self) -> RunId {
        Self::run(self)
    }

    fn written(&self) -> u64 {
        Self::written(self)
    }

    fn step(&mut self) -> Result<crate::analysis::Stepped, F::Error> {
        let followed = Self::step(self)?;
        Ok(crate::analysis::Stepped::of(followed.read, followed.sealed))
    }

    /// It shows itself, with the first item it holds.
    fn show(&mut self) -> Result<(), F::Error> {
        Ok(())
    }

    fn finish(self) -> Result<u64, F::Error> {
        Self::finish(self).map(|(_, written)| written)
    }
}
