//! The parts of the demo's data (SCR-13), made side by side: no scene needs another, so the data script runs once for each,
//! told in its text which one it makes. A run by hand makes them all, one after another.
//!
//! The scenes still come onto the timeline in one order: a part makes its tracks only after those before it made theirs
//! ([Turns]). Where the app has no room for all the runs, the last ones start as others end.

use crate::host::DemoHost;
use core::future::poll_fn;
use core::task::{Poll, Waker};
use std::pin::pin;
use std::sync::{Arc, Mutex};
use sw_api_types::{SessionSpan, SessionTime};
use sw_demo::Take;
use sw_recording::RecordHost;
use sw_script::shipped::DEMO_DATA;
use sw_script::{Follow, NewRun, StartError, Started, Time};
use sw_script_api::{RunProgress, ScriptRunId, ScriptRunOwned, ScriptRunStateOwned};
use sw_session_host::Clock;
use sw_session_host::lock::locked;
use wire_weaver::call::{BoxFuture, Error};
use ww_si::Permille;

/// Longest time the script has to write the data.
const TIME_MAX: SessionSpan = SessionSpan::new(60_000_000_000);
/// How often the job looks how far the runs are, and whether they are to stop.
const TICK: SessionSpan = SessionSpan::new(200_000_000);
/// How many there are.
pub(crate) const PARTS: usize = Take::ALL.len();
/// The line of the script that names what a run makes: every part.
const ALL_PARTS: &str = r#"let parts = ["bits", "sound", "pwm", "can"];"#;

/// The text of the run that makes `take`.
pub(crate) fn text_of(take: Take) -> String {
    let name = match take {
        Take::Bits => "bits",
        Take::Sound => "sound",
        Take::Pwm => "pwm",
        Take::Can => "can",
    };
    DEMO_DATA.text.replacen(ALL_PARTS, &format!("let parts = [\"{name}\"];"), 1)
}

/// The time as the runs of the parts read it: it stands still, so their data begins at one moment.
pub(crate) struct StillTime {
    pub(crate) now: SessionTime,
    pub(crate) clock: Arc<dyn Clock>,
}

impl Time for StillTime {
    fn now(&self) -> SessionTime {
        self.now
    }

    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        self.clock.sleep_until(at)
    }
}

/// Which parts made their tracks, or ended: the next one waits for all before it.
#[derive(Default)]
pub struct Turns(Mutex<Passed>);

#[derive(Default)]
struct Passed {
    parts: [bool; PARTS],
    waiting: Vec<Waker>,
}

impl Turns {
    /// Waits until every part before `part`, from 0, had its turn.
    pub(crate) async fn wait(&self, part: usize) {
        poll_fn(|cx| {
            let mut passed = locked(&self.0);
            if passed.parts.iter().take(part).all(|passed| *passed) {
                return Poll::Ready(());
            }
            if !passed.waiting.iter().any(|waker| waker.will_wake(cx.waker())) {
                passed.waiting.push(cx.waker().clone());
            }
            Poll::Pending
        })
        .await;
    }

    /// `part` had its turn.
    pub(crate) fn pass(&self, part: usize) {
        let waiting = {
            let mut passed = locked(&self.0);
            if let Some(passed) = passed.parts.get_mut(part) {
                *passed = true;
            }
            core::mem::take(&mut passed.waiting)
        };
        waiting.into_iter().for_each(Waker::wake);
    }
}

/// What the runs tell while they go on, and whether they are to stop.
pub(crate) trait Watch {
    /// So much of the work is done.
    fn tell(&mut self, done: Permille<u16>);
    /// Whether the person or an agent cancelled it.
    fn is_cancelled(&self) -> bool;
    /// The run of `part`, from 0, came to its end, while others may still go on: told once.
    fn ended(&mut self, part: usize) -> Result<(), Error>;
}

/// How a run of a part began.
struct Run {
    id: ScriptRunId,
    follow: Option<Follow>,
    /// Whether its end was told.
    has_ended: bool,
}

/// The runs of the parts; those still going are stopped when nobody waits for them any more.
pub(crate) struct Parts<'a, H: DemoHost> {
    process: &'a Arc<H>,
    turns: Arc<Turns>,
    /// Those that started, in the order of the parts.
    runs: Vec<Run>,
}

impl<H: DemoHost> Drop for Parts<'_, H> {
    fn drop(&mut self) {
        for run in &self.runs {
            // one that ended stays as it ended
            let _ = self.process.scripting().runs.stop(run.id);
        }
    }
}

impl<'a, H: DemoHost> Parts<'a, H> {
    pub(crate) fn new(process: &'a Arc<H>, turns: Arc<Turns>) -> Self {
        Self { process, turns, runs: Vec::with_capacity(PARTS) }
    }

    /// Runs each part as `new` makes its run, and waits for their end, which `watch` is told of. They stop when it is
    /// cancelled, after [TIME_MAX], and when one fails.
    pub(crate) async fn run(&mut self, new: impl Fn(usize) -> NewRun, watch: &mut impl Watch) -> Result<(), Error> {
        let clock = RecordHost::clock(&**self.process);
        let until = clock.now() + TIME_MAX;
        loop {
            self.start(&new)?;
            let (going, done) = self.look(watch)?;
            // a cancel holds, also where the last run got to its end before it was stopped
            if watch.is_cancelled() {
                return Err(Error::unavailable("the demo's script was stopped"));
            }
            if going == 0 {
                return Ok(());
            }
            watch.tell(done);
            let now = clock.now();
            if now >= until {
                let seconds = TIME_MAX.get() / 1_000_000_000;
                return Err(Error::unavailable(format!("the demo's script took more than {seconds} s")));
            }
            futures_lite::future::or(clock.sleep_until(now + TICK), self.moved()).await;
        }
    }

    /// Starts the parts not started yet, as far as the app has room for more runs.
    fn start(&mut self, new: &impl Fn(usize) -> NewRun) -> Result<(), Error> {
        let runs = &self.process.scripting().runs;
        while self.runs.len() < PARTS {
            match runs.start(new(self.runs.len())) {
                Ok(Started(id)) => self.runs.push(Run { id, follow: runs.follow(id), has_ended: false }),
                Err(StartError::Full) if self.runs.iter().any(|run| run.follow.is_some()) => return Ok(()),
                Err(error) => return Err(Error::unavailable(error.to_string())),
            }
        }
        Ok(())
    }

    /// How many parts are not at their end, and how much of the work is done; the error of a run that failed. Tells `watch`
    /// of each that ended since the last look.
    fn look(&mut self, watch: &mut impl Watch) -> Result<(usize, Permille<u16>), Error> {
        let (mut ended, mut done) = (0, 0);
        for (part, run) in self.runs.iter_mut().enumerate() {
            let info = self.process.scripting().runs.status(run.id);
            let info = info.ok_or_else(|| Error::internal("a run of the demo's script is gone"))?;
            if info.ended.is_some() {
                if !run.has_ended {
                    outcome(&info).map_err(Error::unavailable)?;
                    (run.follow, run.has_ended) = (None, true);
                    self.turns.pass(part);
                    watch.ended(part)?;
                }
                ended += 1;
                done += 1000;
            } else {
                done += info.progress.map_or(0, |progress| usize::from(part_done(progress).get()));
            }
        }
        let done = u16::try_from(done / PARTS).expect("at most 1000 for each part");
        Ok((PARTS - ended, Permille::new(done)))
    }

    /// Waits until one of the runs moved on.
    async fn moved(&mut self) {
        poll_fn(|cx| {
            for run in &mut self.runs {
                let Some(follow) = &mut run.follow else { continue };
                // what it waits for is kept in `follow`, not in this future
                let event = pin!(follow.next()).poll(cx);
                if let Poll::Ready(event) = event {
                    if event.is_none() {
                        // after its last event the status says that the run ended
                        run.follow = None;
                    }
                    return Poll::Ready(());
                }
            }
            Poll::Pending
        })
        .await;
    }
}

/// How the run `info`, which ended, went.
fn outcome(info: &ScriptRunOwned) -> Result<(), String> {
    match &info.state {
        ScriptRunStateOwned::Done => Ok(()),
        ScriptRunStateOwned::Failed { error } => {
            let line = error.at.map(|at| format!(" at line {}", at.line)).unwrap_or_default();
            Err(format!("the demo's script failed{line}: {}", error.message.as_str()))
        }
        _ => Err("the demo's script was stopped".to_owned()),
    }
}

/// How much of the work `progress` says is done.
fn part_done(progress: RunProgress) -> Permille<u16> {
    let done = progress.done.get().saturating_mul(1000).checked_div(progress.of.get()).unwrap_or(0);
    Permille::new(u16::try_from(done.min(1000)).expect("at most 1000"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_lite::future::{block_on, poll_once};
    use ww_si::Count;

    #[test]
    fn each_part_has_a_text_of_its_own_with_the_same_lines() {
        let texts = Take::ALL.map(text_of);
        for (nth, text) in texts.iter().enumerate() {
            assert!(!text.contains(ALL_PARTS), "part {nth} makes one scene");
            assert_eq!(text.lines().count(), DEMO_DATA.text.lines().count(), "an error names the line of the script");
            assert!(texts.iter().skip(nth + 1).all(|other| other != text));
        }
    }

    #[test]
    fn a_part_waits_for_all_before_it() {
        let turns = Turns::default();
        let may = |part| block_on(poll_once(turns.wait(part))).is_some();
        assert_eq!([may(0), may(1), may(2)], [true, false, false]);
        turns.pass(1);
        assert_eq!([may(1), may(2)], [false, false], "the first has not had its turn");
        turns.pass(0);
        assert_eq!([may(1), may(2), may(3)], [true, true, false]);
    }

    #[test]
    fn the_part_done_is_of_the_whole_and_never_past_it() {
        let part = |done, of| part_done(RunProgress { done: Count::new(done), of: Count::new(of) }).get();
        assert_eq!([part(0, 506), part(253, 506), part(506, 506), part(9, 3), part(1, 0)], [0, 500, 1000, 1000, 0]);
    }
}
