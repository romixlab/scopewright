//! A bench run under way: each step at its time, what ends the run, and what is left behind.

use super::plan::{Act, Step, acts, roles_there};
use super::{Claim, between, failed, is_here, later};
use crate::ahead::{AHEAD_MAX, PREPARED_MAX};
use crate::engine::{Left, LeftWhy, Met};
use crate::entries::EntriesArea;
use crate::host::TrackHost;
use crate::list::{Held, held};
use crate::stage::allowed;
use crate::stretch;
use crate::track::{By, LOOK_EVERY, NotStarted, Track, ended};
use core::future::poll_fn;
use core::pin::pin;
use core::task::{Context, Poll};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use sw_actors::ProjectKey;
use sw_api::Caller;
use sw_api_types::{ActorId, MarkerKind, RunId, SessionTime, TargetOwned};
use sw_script::check::message;
use sw_script_api::{BenchStateOwned, EntryPlace, ScriptEntryStateOwned, ScriptRunId};
use sw_scripts::{Entering, Look, Prepared, ScriptedSession as _};
use sw_session_api::ChangeKind;
use sw_session_host::calls::cut;
use sw_session_host::lock::locked;
use sw_view_api::MARKER_NAME_MAX;
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_si::{Millis, Nanos};

/// To what a marker rounds how late its step was.
const LATE_STEP: Nanos<i64> = Nanos::new(100_000);
/// The name of the work that ends a stretch the run left.
const LEAVE_TASK: &str = "sw-script-bench-leave";

/// The scripts made ready for the next steps, by the place of each in the run.
#[derive(Default)]
struct Ready {
    made: VecDeque<(usize, Option<Prepared>)>,
    making: Option<(usize, BoxFuture<'static, Option<Prepared>>)>,
    /// The first step not asked for yet.
    next: usize,
}

impl Ready {
    /// Whether one was made since.
    fn poll(&mut self, cx: &mut Context<'_>) -> bool {
        let Some((n, making)) = &mut self.making else { return false };
        let Poll::Ready(made) = making.as_mut().poll(cx) else {
            return false;
        };
        self.made.push_back((*n, made));
        self.making = None;
        true
    }

    /// The script made ready for step `n`; `None` where none could be.
    // spirit-level: allow(exact-units-plain-number) a place in the Vec of the steps, used for nothing else
    async fn take(&mut self, n: usize) -> Option<Prepared> {
        self.next = self.next.max(n.saturating_add(1));
        if let Some((_, making)) = self.making.take_if(|(of, _)| *of == n) {
            return making.await;
        }
        let at = self.made.iter().position(|(of, _)| *of == n)?;
        self.made.remove(at)?.1
    }
}

/// Why a step was not sent.
#[derive(Debug)]
enum NotSent {
    /// It would start this much after its time.
    Late(Nanos<i64>),
    /// Another reason, for the person.
    Not(String),
}

impl From<NotStarted> for NotSent {
    fn from(why: NotStarted) -> Self {
        Self::Not(match why {
            NotStarted::Full => "as many scripts run as may".to_owned(),
            NotStarted::Foreign => "nobody agreed to it on this PC".to_owned(),
            NotStarted::Skipped(why) => why.to_string(),
            NotStarted::Left => "the span was left before it started".to_owned(),
            NotStarted::Refused(why) => why,
        })
    }
}

/// A run under way.
pub(super) struct BenchRun<H: TrackHost> {
    pub(super) host: Arc<H>,
    pub(super) session: Arc<H::Session>,
    pub(super) track: Arc<Track>,
    /// Given back once nothing of the run goes on.
    pub(super) claim: Option<Claim>,
    pub(super) project: ProjectKey,
    pub(super) by: By,
    pub(super) api: Caller,
    /// The run of the new recording.
    pub(super) run: RunId,
    /// The start of the span in the new recording.
    pub(super) zero: SessionTime,
    pub(super) late_max: Millis<u32>,
    pub(super) steps: Vec<Step>,
}

impl<H: TrackHost> BenchRun<H> {
    pub(super) async fn go(mut self) {
        let went = match self.send_all().await {
            Ok(()) => self.last_ones().await,
            ended => ended,
        };
        self.wind_down().await;
        let stopped = self.stop_recording().await;
        let state = match (went, stopped) {
            (Err(state), _) => state,
            (Ok(()), Err(why)) => failed(&format!("the recording did not stop: {why}")),
            (Ok(()), Ok(())) => BenchStateOwned::Passed,
        };
        self.track.bench.tell(|told| told.state = state);
        self.claim = None;
        self.session.note(ChangeKind::Scripts);
        self.mark().await;
    }

    /// Does each act at its time; the state of the run once something ended it.
    async fn send_all(&mut self) -> Result<(), BenchStateOwned> {
        let mut ready = Ready::default();
        for (at, act) in acts(&self.steps) {
            self.wait_until(later(self.zero, at), &mut ready).await?;
            match act {
                Act::Leave(n) => self.leave(n, LeftWhy::Passed),
                Act::Start(n) => {
                    let prepared = ready.take(n).await;
                    self.send(n, prepared).await?;
                }
            }
        }
        Ok(())
    }

    /// Waits for the scripts that still run after the last step.
    async fn last_ones(&mut self) -> Result<(), BenchStateOwned> {
        loop {
            self.look().await?;
            if !self.steps.iter().any(Step::is_alive) {
                return Ok(());
            }
            self.tick(later(self.now(), LOOK_EVERY), &mut Ready::default()).await;
        }
    }

    /// Stops the scripts that run and leaves the stretches the run is in; ready once their `on_end` ran.
    async fn wind_down(&mut self) {
        for n in 0..self.steps.len() {
            self.leave(n, LeftWhy::Over);
        }
        for run in self.steps.iter().filter(|step| step.is_alive()).filter_map(|step| step.run) {
            // false for one that ended and was forgotten since
            let _was_there = self.host.scripting().runs.stop(run);
        }
        loop {
            // what ended the run is known: how the others end changes nothing of it
            let _ended = self.read_runs();
            if !self.steps.iter().any(Step::is_alive) {
                return;
            }
            self.tick(later(self.now(), LOOK_EVERY), &mut Ready::default()).await;
        }
    }

    fn now(&self) -> SessionTime {
        self.host.clock().now()
    }

    /// Waits for `until` while nothing ends the run, and makes the next scripts ready meanwhile.
    async fn wait_until(&mut self, until: SessionTime, ready: &mut Ready) -> Result<(), BenchStateOwned> {
        loop {
            self.look().await?;
            let now = self.now();
            if now >= until {
                return Ok(());
            }
            self.make_ready(now, ready);
            self.tick(until.min(later(now, LOOK_EVERY)), ready).await;
        }
    }

    /// Waits for `until`, a nudge, or a script made ready, whichever comes first.
    async fn tick(&self, until: SessionTime, ready: &mut Ready) {
        let mut time = pin!(self.host.clock().sleep_until(until));
        poll_fn(|cx| {
            if self.track.bench.nudge.poll(cx).is_ready() || ready.poll(cx) {
                return Poll::Ready(());
            }
            time.as_mut().poll(cx)
        })
        .await;
    }

    /// Begins to make the script of the next step ready when it is due soon.
    fn make_ready(&self, now: SessionTime, ready: &mut Ready) {
        if ready.making.is_some() || ready.made.len() >= PREPARED_MAX {
            return;
        }
        let n = ready.next;
        let Some(step) = self.steps.get(n) else { return };
        if later(self.zero, step.planned) > later(now, AHEAD_MAX) {
            return;
        }
        let (host, cx, script) = (Arc::clone(&self.host), self.api.cx(), step.entry.script);
        // one that could not be made ready starts its process when it is due
        let making = async move { EntriesArea::new(&host).scripts().prepare(&cx, script).await.ok() };
        ready.making = Some((n, Box::pin(making)));
        ready.next = n.saturating_add(1);
    }

    /// Whether the run may go on: nobody stopped it, it still records, no script failed, and each device is there.
    async fn look(&mut self) -> Result<(), BenchStateOwned> {
        if self.track.bench.is_stopped() || !self.is_open() {
            return Err(BenchStateOwned::Stopped);
        }
        if !self.records() {
            return Err(failed("the recording ended"));
        }
        self.read_runs()?;
        is_here(&*self.host, self.by).map_err(|why| failed(&why))?;
        let there = roles_there(&self.api).await.map_err(|error| failed(&error.to_string()))?;
        match self.steps.iter().flat_map(|step| &step.roles).find(|role| !there.contains(*role)) {
            Some(role) => Err(failed(&format!("{role} is not connected any more"))),
            None => Ok(()),
        }
    }

    /// Whether the project is still open.
    fn is_open(&self) -> bool {
        !self.session.has_left() && self.session.key() == self.project
    }

    /// Whether the run's own recording goes on.
    fn records(&self) -> bool {
        self.is_open() && self.session.tapes().recording().is_some_and(|(at, _)| at.run == self.run)
    }

    /// Reads how the scripts go; an error of one, and a stop by hand, end the run.
    fn read_runs(&mut self) -> Result<(), BenchStateOwned> {
        let mut result = Ok(());
        for (n, step) in self.steps.iter_mut().enumerate() {
            let Some(run) = step.run.filter(|_| !step.is_over) else {
                continue;
            };
            // one that is forgotten ended
            let status = self.host.scripting().runs.status(run);
            let state = status.map_or(ScriptEntryStateOwned::Ran(run), |status| ended(run, status));
            // any other goes on: it runs, or its `on_end` does
            let (is_over, why) = match &state {
                ScriptEntryStateOwned::Ran(_) => (true, None),
                ScriptEntryStateOwned::Failed { error, .. } => (true, Some(failed(&format!("{}: {}", step.name, error.message.as_str())))),
                ScriptEntryStateOwned::Stopped(_) => (true, (!step.is_left).then_some(BenchStateOwned::Stopped)),
                _ => (false, None),
            };
            step.is_over = is_over;
            self.track.bench.tell(|told| {
                if let Some(told) = told.steps.get_mut(n) {
                    told.state = state;
                }
            });
            if is_over {
                self.session.note(ChangeKind::Scripts);
            }
            if let (Some(why), Ok(())) = (why, &result) {
                result = Err(why);
            }
        }
        result
    }

    /// Starts step `n`, and ends the run when that failed or came too late.
    // spirit-level: allow(exact-units-plain-number) a place in the Vec of the steps, used for nothing else
    async fn send(&mut self, n: usize, prepared: Option<Prepared>) -> Result<(), BenchStateOwned> {
        let Some(step) = self.steps.get(n) else { return Ok(()) };
        let (entry, name) = (step.entry, step.name.clone());
        let met = Met { entry, planned: later(self.zero, step.planned), speed: 1 };
        let sent = match prepared {
            Some(prepared) => self.let_go(&met, prepared),
            None => self.enter(&met).await,
        };
        let (late, state, ended) = match sent {
            Ok((run, at)) => {
                if let Some(step) = self.steps.get_mut(n) {
                    (step.run, step.started) = (Some(run), Some(at));
                }
                self.track.began(&met, Ok(run));
                let late = between(met.planned, at);
                let ended = self.is_late(late).then_some(BenchStateOwned::Late { entry: entry.entry });
                (Some(late), ScriptEntryStateOwned::Running(run), ended)
            }
            Err(why) => {
                let (why, ended) = match why {
                    NotSent::Late(late) => (format!("its time was {late:#} ago"), BenchStateOwned::Late { entry: entry.entry }),
                    NotSent::Not(why) => {
                        let ended = failed(&format!("{name} did not start: {why}"));
                        (why, ended)
                    }
                };
                self.track.began(&met, Err(NotStarted::Refused(why.clone())));
                (None, ScriptEntryStateOwned::Refused { why: message(&why) }, Some(ended))
            }
        };
        self.track.bench.tell(|told| {
            if let Some(step) = told.steps.get_mut(n) {
                (step.late, step.state) = (late, state);
            }
        });
        self.session.note(ChangeKind::Scripts);
        ended.map_or(Ok(()), Err)
    }

    /// Lets the script that stands ready for `met` run; its run and when it began.
    fn let_go(&self, met: &Met, prepared: Prepared) -> Result<(ScriptRunId, SessionTime), NotSent> {
        self.may(met, prepared.look())?;
        let at = self.joined(met, prepared.actor());
        let run = prepared.go().map_err(|error| NotSent::Not(error.to_string()))?;
        Ok((run, at))
    }

    /// Starts the script of `met`, for which none stands ready; its run and when it began.
    async fn enter(&self, met: &Met) -> Result<(ScriptRunId, SessionTime), NotSent> {
        let (refused, began) = (Mutex::new(None), Mutex::new(None));
        let may = |look: &Look| match self.may(met, look) {
            Ok(()) => true,
            Err(why) => {
                *locked(&refused) = Some(why);
                false
            }
        };
        let joined = |actor| *locked(&began) = Some(self.joined(met, actor));
        let entering = Entering { may: Some(Box::new(may)), seen: None, joined: Box::new(joined) };
        let area = EntriesArea::new(&self.host);
        let entered = area.scripts().enter(&self.api.cx(), met.entry.script, entering).await;
        let run = entered.map_err(|error| {
            let why = locked(&refused).take();
            why.unwrap_or_else(|| NotSent::Not(error.to_string()))
        })?;
        let at = locked(&began).take();
        Ok((run, at.unwrap_or_else(|| self.now())))
    }

    /// Whether the script of `met`, which is as `look` says, may start now: in time, and as the person agreed to.
    fn may(&self, met: &Met, look: &Look) -> Result<(), NotSent> {
        is_here(&*self.host, self.by).map_err(NotSent::Not)?;
        let late = between(met.planned, self.now());
        if self.is_late(late) {
            return Err(NotSent::Late(late));
        }
        let found = held::<H>(&self.session).into_iter().find(|held| held.shown.id == met.entry.entry);
        let is_same = |held: &Held| held.shown.entry.is_on && held.place == Some(met.entry.place) && held.script() == met.entry.script;
        let entry = found.filter(is_same).ok_or_else(|| NotSent::Not("it is another by now".to_owned()))?;
        let area = EntriesArea::new(&self.host);
        allowed(&area, &self.session, (self.by, met), (&entry, look)).map_err(NotSent::from)
    }

    /// Notes that the script's actor `actor` begins for `met`; when that is.
    fn joined(&self, met: &Met, actor: ActorId) -> SessionTime {
        let now = self.now();
        self.track.joined(met, actor, now);
        if !self.by.is_agents {
            self.host.let_move(&self.session, actor);
        }
        if matches!(met.entry.place, EntryPlace::Stretch(_)) {
            self.host.tour_began(&self.session, met.entry.entry, actor);
        }
        now
    }

    fn is_late(&self, late: Nanos<i64>) -> bool {
        late.get() > i64::from(self.late_max.get()).saturating_mul(1_000_000)
    }

    /// Leaves the stretch of step `n` if the run is in it: its script stops, and what it changed of the tiles is put back.
    // spirit-level: allow(exact-units-plain-number) a place in the Vec of the steps, used for nothing else
    fn leave(&mut self, n: usize, why: LeftWhy) {
        let Some(step) = self.steps.get_mut(n) else { return };
        if step.until.is_none() || step.is_left || step.run.is_none() {
            return;
        }
        step.is_left = true;
        if let Some(run) = step.run.filter(|_| !step.is_over) {
            // false for one that ended and was forgotten since
            let _was_there = self.host.scripting().runs.stop(run);
        }
        let left = Left { entry: step.entry.entry, why };
        let (host, session, track) = (Arc::clone(&self.host), Arc::clone(&self.session), Arc::clone(&self.track));
        let work = async move { stretch::leave(&host, &session, &track, left).await };
        if self.host.tasks().spawn(LEAVE_TASK, Box::pin(work)).is_err() {
            self.host.tour_ended(&self.session, left.entry);
        }
    }

    /// Stops the run's own recording, if it still goes on.
    async fn stop_recording(&self) -> Result<(), String> {
        if !self.records() {
            return Ok(());
        }
        // without them it goes on, as any recording of theirs does
        is_here(&*self.host, self.by)?;
        let stopped = self.api.capture().stop(&self.api.cx(), None).await;
        stopped.map(drop).map_err(|error| error.to_string())
    }

    /// Puts a marker where each step started. It comes last: a marker of an agent's may ask the person, and no step waits
    /// for that.
    async fn mark(&self) {
        for step in &self.steps {
            let Some(at) = step.started.filter(|_| self.is_open() && is_here(&*self.host, self.by).is_ok()) else {
                continue;
            };
            let name = marker(&step.name, step.planned, between(later(self.zero, step.planned), at));
            // the report has the same times: a marker that was refused loses none
            self.api.view().mark(&self.api.cx(), TargetOwned::Time(at), name, MarkerKind::Flag).await.ok();
        }
    }
}

/// The name of the marker of a step: its script, and its planned time from the start of the span with how late it was.
fn marker(name: &str, planned: Nanos<i64>, late: Nanos<i64>) -> MaxLen<String, MARKER_NAME_MAX> {
    let step = LATE_STEP.get();
    let late = Nanos::<i64>::new(late.get().saturating_add(step / 2) / step * step);
    let times = format!(" at {planned:#}, {late:#} late");
    let name = cut(name, MARKER_NAME_MAX.saturating_sub(times.len()));
    let whole = format!("{name}{times}");
    MaxLen::new(cut(&whole, MARKER_NAME_MAX).to_owned()).expect("cut at the limit")
}

#[cfg(test)]
mod tests {
    use super::marker;
    use sw_view_api::MARKER_NAME_MAX;
    use ww_si::Nanos;

    #[test]
    fn a_marker_says_both_times_also_after_a_long_name() {
        let long = "ä".repeat(MARKER_NAME_MAX);
        let name = marker(&long, Nanos::new(1_000_000_000), Nanos::new(3_120_000));
        assert!(name.len() <= MARKER_NAME_MAX);
        let ends = marker("", Nanos::new(1_000_000_000), Nanos::new(3_100_000));
        assert!(name.starts_with('ä') && name.ends_with(ends.as_str()), "{:?}", name.as_str());
    }
}
