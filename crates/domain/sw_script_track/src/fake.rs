//! A [Stage] without an app, with a clock of its own, for the tests of the engine and of what is built on it.

use crate::engine::{Entry, Left, Met};
use crate::follow::{Stage, follow};
use crate::track::{By, NotStarted, Track};
use core::task::{Context, Poll, Waker};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use sw_actors::{Actors, Arrived, Connection, Settings};
use sw_api_types::{EntryRef, SessionTime};
use sw_script_api::ScriptRunId;
use sw_session_host::lock::locked;
use sw_view_api::PlayTold;
use wire_weaver::call::BoxFuture;
use ww_si::Nanos;

/// A caller: the person of an app of its own, the same one each time.
pub(crate) fn somebody() -> Arrived {
    let actors = Actors::new("roman", Settings::default(), SessionTime::default()).expect("a good name");
    actors.arrived(Connection::LOCAL).expect("the person joined")
}

/// What the stage holds and saw.
#[derive(Default)]
struct Seen {
    now: i64,
    entries: Vec<Entry>,
    started: Vec<(EntryRef, i64)>,
    /// Those asked to be made ready, each with the start it is for and the time it was asked first.
    prepared: Vec<((EntryRef, SessionTime), i64)>,
    left: Vec<(Left, i64)>,
    answers: VecDeque<NotStarted>,
    runs: u32,
    is_closed: bool,
    sleepers: Vec<(i64, Waker)>,
}

/// A project with entries, a clock the test moves, and scripts that start at once.
#[derive(Clone, Default)]
pub struct FakeStage(Arc<Mutex<Seen>>);

/// A [FakeStage] with the task that follows its play.
#[derive(Default)]
pub struct FakePlay {
    /// The project.
    pub stage: FakeStage,
    /// How its entries go.
    pub track: Arc<Track>,
    task: Option<BoxFuture<'static, ()>>,
}

impl FakeStage {
    /// Puts `entries` in place of those there.
    pub fn put(&self, entries: &[Entry]) {
        locked(&self.0).entries = entries.to_vec();
    }

    /// Refuses the next start as `why`; several go in their order.
    pub fn refuse(&self, why: NotStarted) {
        locked(&self.0).answers.push_back(why);
    }

    /// Closes the project.
    pub fn close(&self) {
        locked(&self.0).is_closed = true;
    }

    /// The entries started so far, each with the time it was.
    pub fn started(&self) -> Vec<(EntryRef, SessionTime)> {
        locked(&self.0).started.iter().map(|(entry, at)| (*entry, time(*at))).collect()
    }

    /// The entries asked to be made ready so far, each once for a start, with the time it was asked first.
    pub fn prepared(&self) -> Vec<(EntryRef, SessionTime)> {
        let of = |((entry, _), at): &((EntryRef, SessionTime), i64)| (*entry, time(*at));
        locked(&self.0).prepared.iter().map(of).collect()
    }

    /// The stretches left so far, each with the time it was.
    pub fn left(&self) -> Vec<(Left, SessionTime)> {
        locked(&self.0).left.iter().map(|(left, at)| (*left, time(*at))).collect()
    }
}

impl FakePlay {
    /// Tells how the timeline plays, for a person or an agent, and lets the task look.
    pub fn told(&mut self, told: PlayTold, is_agents: bool) {
        let by = By { who: somebody(), is_agents };
        if self.track.told(told, Some(by)) {
            self.task = Some(Box::pin(follow(self.stage.clone(), self.track.clone())));
        }
        self.look();
    }

    /// Moves the clock to `at`, waking the task at each time it waits for on the way.
    pub fn go_to(&mut self, at: SessionTime) {
        loop {
            let next = locked(&self.stage.0).sleepers.iter().map(|(at, _)| *at).min().filter(|next| *next <= at.raw());
            locked(&self.stage.0).now = next.unwrap_or(at.raw());
            let Some(next) = next else { break };
            locked(&self.stage.0).sleepers.retain(|(at, _)| *at > next);
            self.look();
        }
        self.look();
    }

    /// Whether the task still follows play.
    pub fn is_followed(&self) -> bool {
        self.task.is_some()
    }

    fn look(&mut self) {
        let Some(task) = &mut self.task else { return };
        if task.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_ready() {
            self.task = None;
        }
    }
}

impl Stage for FakeStage {
    fn now(&self) -> SessionTime {
        time(locked(&self.0).now)
    }

    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        let (seen, at) = (self.0.clone(), at.raw());
        Box::pin(core::future::poll_fn(move |cx| {
            let mut seen = locked(&seen);
            if seen.now >= at {
                return Poll::Ready(());
            }
            seen.sleepers.retain(|(of, _)| *of != at);
            seen.sleepers.push((at, cx.waker().clone()));
            Poll::Pending
        }))
    }

    fn entries(&self) -> Option<Arc<[Entry]>> {
        let seen = locked(&self.0);
        (!seen.is_closed).then(|| seen.entries.clone().into())
    }

    fn begin(&self, track: &Arc<Track>, met: Met) {
        let how = {
            let mut seen = locked(&self.0);
            match seen.answers.pop_front() {
                Some(why) => Err(why),
                None => {
                    let now = seen.now;
                    seen.started.push((met.entry.entry, now));
                    seen.runs += 1;
                    Ok((ScriptRunId(seen.runs), now))
                }
            }
        };
        if let Ok((run, now)) = how {
            track.joined(&met, sw_api_types::ActorId(u64::from(run.0)), time(now));
        }
        track.began(&met, how.map(|(run, _)| run));
    }

    fn leave(&self, track: &Arc<Track>, left: Left) {
        let mut seen = locked(&self.0);
        let now = seen.now;
        seen.left.push((left, now));
        drop(seen);
        track.stretches.end(left.entry);
    }

    fn prepare(&self, _track: &Arc<Track>, met: Met) {
        let mut seen = locked(&self.0);
        let (of, now) = ((met.entry.entry, met.planned), seen.now);
        if !seen.prepared.iter().any(|(had, _)| *had == of) {
            seen.prepared.push((of, now));
        }
    }

    fn changed(&self) {}
}

fn time(at: i64) -> SessionTime {
    SessionTime::new(Nanos::new(at))
}
