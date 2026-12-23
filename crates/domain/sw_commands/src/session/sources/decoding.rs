//! The task of a decoder attached (DEC-1): it decodes every run that holds the decoder's inputs, the oldest first, then
//! follows what is recorded.
//!
//! Each run is a job of its own and gets a decoder of its own. A run that got more after it was decoded, such as one the
//! bench continues, is decoded again whole.

use crate::calls::cut;
use crate::host::blocking;
use crate::marks;
use crate::state::Session;
use futures_channel::oneshot;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use sw_api_types::{ActorId, RunId, SessionTime};
use sw_capture::{Captures, TrackId};
use sw_decode::{DecodeError, Pass, Recipe, Source, Stepped, find_inputs, items_held};
use sw_jobs::{Busy, Ended, Stop};
use sw_session_api::{ChangeKind, JOB_PHASE_MAX, JobId};
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// The name of the task, and of its work on the disk.
pub(super) const TASK: &str = "sw-decoder";

/// The command its jobs are of.
const COMMAND: &str = "session.sources.attach_decoder";

/// How long it waits for more to decode.
const LOOK_AGAIN: Nanos<i64> = Nanos::new(250_000_000);

/// How many batches it decodes before it looks whether to stop.
const STEPS_MAX: usize = 32;

/// What an attachment decodes, for whom.
pub(super) struct Plan {
    pub(super) recipe: Recipe,
    /// One for each input.
    pub(super) sources: Vec<Source>,
    pub(super) actor: ActorId,
}

/// A run to decode, with its job.
pub(super) struct Turn {
    captures: Captures,
    run: RunId,
    tracks: Vec<TrackId>,
    job: JobId,
    stop: Stop,
}

impl Turn {
    pub(super) fn job(&self) -> JobId {
        self.job
    }
}

/// A run decoded.
struct Decoded {
    input: RunId,
    tracks: Vec<TrackId>,
    /// The run of what the decoder made of it; `None` when it did not begin.
    output: Option<RunId>,
    /// The items read; `None` for a run the decoder failed on, which it does not try again.
    read: Option<Count<Item, u64>>,
}

/// How the decoding of a run ended.
enum How {
    Done,
    Failed(String),
    /// Its job was cancelled.
    Cancelled,
    /// The project moved to another store.
    Moved,
    /// The decoder is detached, or the session is gone.
    Over,
}

/// An attachment as its task knows it.
pub(super) struct Following {
    session: Weak<Session>,
    plan: Plan,
    /// The store the runs in `decoded` lie in, by the count of the session's stores.
    stores: u64,
    decoded: Vec<Decoded>,
}

/// The store of `session` and the runs of its tapes, by their starts.
pub(super) fn runs(session: &Session) -> (Captures, Vec<RunId>) {
    let tapes = session.tapes();
    let mut runs: Vec<_> = tapes.list().iter().flat_map(|tape| tape.runs()).map(|run| (run.start(), run.id())).collect();
    runs.sort_by_key(|(start, _)| start.raw());
    (tapes.captures().clone(), runs.into_iter().map(|(_, run)| run).collect())
}

impl Following {
    pub(super) fn new(session: &Arc<Session>, plan: Plan) -> Self {
        let stores = session.stores.load(Ordering::Acquire);
        Self {
            session: Arc::downgrade(session),
            plan,
            stores,
            decoded: Vec::new(),
        }
    }

    /// The first run not decoded yet, its job started; `None` when there is none.
    ///
    /// # Errors
    ///
    /// [Busy] when every job of the session runs.
    pub(super) fn next_turn(&self, session: &Session) -> Result<Option<Turn>, Busy> {
        let (captures, runs) = runs(session);
        let known = |run: &RunId| self.decoded.iter().any(|decoded| decoded.input == *run);
        for run in runs.into_iter().filter(|run| !known(run)) {
            let inputs = (&*self.plan.recipe.kind.about.inputs, self.plan.sources.as_slice());
            // a run that does not read, or holds other items under that name, is not one to decode
            let Ok(Some(tracks)) = find_inputs(&captures, run, inputs) else {
                continue;
            };
            let (job, stop) = session.work.jobs().start(COMMAND, self.plan.actor, &self.phase("reading"))?;
            return Ok(Some(Turn { captures, run, tracks, job, stop }));
        }
        Ok(None)
    }

    /// `doing` as the phase of a job, led by the attachment's name.
    fn phase(&self, doing: &str) -> String {
        cut(&format!("{}: {doing}", self.plan.recipe.name), JOB_PHASE_MAX).to_owned()
    }

    /// Forgets the runs decoded that got more since, or are on no tape any more, and drops what was made of them.
    fn forget_changed(&mut self, session: &Session) {
        let (captures, runs) = runs(session);
        let stores = session.stores.load(Ordering::Acquire);
        let moved = core::mem::replace(&mut self.stores, stores) != stores;
        for old in self.decoded.extract_if(.., |old| moved || !runs.contains(&old.input) || has_more(&captures, old)) {
            // in another store the run may never have come along
            if let Err(error) = drop_output(&captures, &old)
                && !moved
            {
                marks::project_failed("cleared of a decoded track", &error);
            }
        }
    }

    /// Decodes the run of `turn` until it ends, or the decoder is to stop.
    async fn decode(&mut self, turn: Turn, stopped: &mut oneshot::Receiver<()>) -> How {
        let mut decoded = Decoded {
            input: turn.run,
            tracks: turn.tracks.clone(),
            output: None,
            read: None,
        };
        let (how, pass) = match self.begin(&turn).await {
            Ok(pass) => {
                decoded.output = Some(pass.run());
                self.steps((&turn, pass), &mut decoded, stopped).await
            }
            Err(how) => (how, None),
        };
        let how = self.end((&turn, how), pass, &mut decoded).await;
        self.decoded.push(decoded);
        how
    }

    async fn begin(&self, turn: &Turn) -> Result<Pass, How> {
        let session = self.session.upgrade().ok_or(How::Over)?;
        let nonce = session.tapes().take_nonce();
        let (captures, recipe) = (turn.captures.clone(), self.plan.recipe.clone());
        let (run, tracks) = (turn.run, turn.tracks.clone());
        let begun = blocking(&*session.tasks, TASK, move || Pass::begin(&captures, &recipe, (run, &tracks), nonce)).await;
        match begun {
            Ok(Ok(pass)) => Ok(pass),
            Ok(Err(error)) => Err(How::Failed(error.to_string())),
            Err(error) => Err(How::Failed(error.to_string())),
        }
    }

    /// Steps `pass` until its run ended and is read, or it is to stop; gives the pass back unless it was lost.
    async fn steps(
        &self,
        (turn, mut pass): (&Turn, Pass),
        decoded: &mut Decoded,
        stopped: &mut oneshot::Receiver<()>,
    ) -> (How, Option<Pass>) {
        let mut told = None;
        loop {
            let Some(session) = self.session.upgrade().filter(|_| !is_over(stopped)) else {
                return (How::Over, Some(pass));
            };
            if let Some(how) = self.stop_of(&session, turn) {
                return (how, Some(pass));
            }
            // read before the step: a run that ended is then read to its end
            let grows = turn.captures.store().is_written(turn.run) && session.tapes().grows(turn.run);
            let now = grows.then(|| Nanos::new(session.clock.now().raw()));
            let stepped = blocking(&*session.tasks, TASK, move || {
                let stepped = step_on(&mut pass, now);
                (pass, stepped)
            });
            let stepped = match stepped.await {
                Ok((back, Ok(stepped))) => {
                    pass = back;
                    stepped
                }
                Ok((back, Err(error))) => return (self.failed(&session, turn, &error), Some(back)),
                Err(error) => return (How::Failed(error.to_string()), None),
            };
            decoded.read = Some(stepped.read);
            let phase = self.phase(&doing(&stepped, grows));
            session.work.jobs().progress(turn.job, stepped.done, &phase);
            let now = Some((stepped.done, phase));
            if told != now {
                told = now;
                session.note(ChangeKind::Jobs);
            }
            if stepped.all && !grows {
                return (How::Done, Some(pass));
            }
            if stepped.all {
                wait(session, stopped).await;
            }
        }
    }

    /// Why the job of `turn` is to stop now, if it is.
    fn stop_of(&self, session: &Session, turn: &Turn) -> Option<How> {
        // asked first: a move stops the jobs too
        if session.stores.load(Ordering::Acquire) != self.stores {
            return Some(How::Moved);
        }
        turn.stop.asked().then_some(How::Cancelled)
    }

    /// What the failure `error` of a step means: a store that closed under it is no failure.
    fn failed(&self, session: &Session, turn: &Turn, error: &DecodeError) -> How {
        self.stop_of(session, turn).unwrap_or_else(|| How::Failed(error.to_string()))
    }

    /// Closes `pass` and ends the job of `turn` as `how` says; how it ended after that.
    async fn end(&self, (turn, how): (&Turn, How), pass: Option<Pass>, decoded: &mut Decoded) -> How {
        let Some(session) = self.session.upgrade() else { return How::Over };
        let finished = match pass {
            Some(pass) => blocking(&*session.tasks, TASK, move || pass.finish().map_err(|error| error.to_string())).await,
            None => Ok(Ok(())),
        };
        let finished = finished.unwrap_or_else(|error| Err(error.to_string()));
        let how = match (how, finished) {
            (How::Done, Err(error)) => How::Failed(error),
            (how, _) => how,
        };
        if matches!(how, How::Failed(_)) {
            decoded.read = None;
        }
        let ended = match &how {
            How::Done => Ended::Done,
            How::Failed(error) => Ended::Failed(error),
            How::Cancelled | How::Moved | How::Over => Ended::Cancelled,
        };
        session.work.jobs().end(turn.job, ended);
        session.note(ChangeKind::Jobs);
        how
    }

    /// Drops every track the decoder made in `session`; the first failure.
    fn drop_all(&self, session: &Session) -> Result<(), String> {
        // in another store the runs may never have come along
        let moved = session.stores.load(Ordering::Acquire) != self.stores;
        let captures = session.tapes().captures().clone();
        let mut failed = Ok(());
        for decoded in &self.decoded {
            failed = failed.and(drop_output(&captures, decoded).map_err(|error| error.to_string()));
        }
        if moved { Ok(()) } else { failed }
    }
}

/// Decodes run after run for `following`, from `turn` on, until it is `stopped`; tells `done` once its tracks are gone.
pub(super) async fn follow(
    mut following: Following,
    mut turn: Option<Turn>,
    (mut stopped, done): (oneshot::Receiver<()>, oneshot::Sender<Result<(), String>>),
) {
    // a job cancelled ends the decoding: what is made stays until the decoder is detached
    let mut cancelled = false;
    while !is_over(&mut stopped) {
        if let Some(turn) = turn.take() {
            cancelled = matches!(following.decode(turn, &mut stopped).await, How::Cancelled);
            continue;
        }
        let Some(session) = following.session.upgrade() else { break };
        if session.left.load(Ordering::Acquire) {
            break;
        }
        if !cancelled {
            match look(following, &session).await {
                Ok((back, next)) => (following, turn) = (back, next),
                Err(error) => {
                    done.send(Err(error)).ok();
                    return;
                }
            }
        }
        if turn.is_none() {
            wait(session, &mut stopped).await;
        }
    }
    let dropped = match following.session.upgrade() {
        Some(session) => {
            let held = Arc::clone(&session);
            let dropped = blocking(&*session.tasks, TASK, move || following.drop_all(&held)).await;
            dropped.unwrap_or_else(|error| Err(error.to_string()))
        }
        None => Ok(()),
    };
    // nobody waits once the session is gone
    done.send(dropped).ok();
}

/// Looks at the tapes of `session` for the next run to decode.
async fn look(mut following: Following, session: &Arc<Session>) -> Result<(Following, Option<Turn>), String> {
    let held = Arc::clone(session);
    let looked = blocking(&*session.tasks, TASK, move || {
        following.forget_changed(&held);
        // with every job of the session running, the next look tries again
        let next = following.next_turn(&held).unwrap_or(None);
        (following, next)
    });
    looked.await.map_err(|error| error.to_string())
}

/// Steps `pass` until it read all there is, [STEPS_MAX] times at most.
fn step_on(pass: &mut Pass, grows: Option<Nanos<i64>>) -> Result<Stepped, DecodeError> {
    let mut stepped = pass.step(grows)?;
    for _ in 1..STEPS_MAX {
        if stepped.all {
            break;
        }
        stepped = pass.step(grows)?;
    }
    Ok(stepped)
}

/// What the job does after `stepped`: "following live, 2 items not read".
fn doing(stepped: &Stepped, grows: bool) -> String {
    let doing = if stepped.all && grows { "following live" } else { "reading" };
    match stepped.refused.get() {
        0 => doing.to_owned(),
        1 => format!("{doing}, 1 item not read"),
        n => format!("{doing}, {n} items not read"),
    }
}

/// Whether the attachment was dropped.
fn is_over(stopped: &mut oneshot::Receiver<()>) -> bool {
    !matches!(stopped.try_recv(), Ok(None))
}

/// Waits a while, or until the attachment is dropped; holds no `session` meanwhile.
async fn wait(session: Arc<Session>, stopped: &mut oneshot::Receiver<()>) {
    let at = SessionTime::new(Nanos::new(session.clock.now().raw().saturating_add(LOOK_AGAIN.get())));
    let slept = session.clock.sleep_until(at);
    drop(session);
    let told = async {
        // sent or dropped, it is over either way: [is_over] tells
        stopped.await.ok();
    };
    futures_lite::future::or(told, slept).await;
}

/// Whether the run of `old`, still written, holds more than was read of it.
fn has_more(captures: &Captures, old: &Decoded) -> bool {
    let held = items_held(captures, old.input, &old.tracks);
    old.read.is_some_and(|read| matches!(held, Ok(Some(held)) if held > read))
}

/// Drops the run of what was made of `decoded`.
fn drop_output(captures: &Captures, decoded: &Decoded) -> Result<(), sw_capture::CaptureError> {
    decoded.output.map_or(Ok(()), |output| captures.drop_run(output))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_si::Permille;

    fn stepped(all: bool, refused: u64) -> Stepped {
        Stepped {
            all,
            done: Permille::new(1_000),
            read: Count::new(9),
            refused: Count::new(refused),
        }
    }

    #[test]
    fn the_phase_says_what_it_does_and_what_it_could_not_read() {
        assert_eq!(doing(&stepped(false, 0), true), "reading");
        assert_eq!(doing(&stepped(true, 0), true), "following live");
        assert_eq!(doing(&stepped(true, 1), true), "following live, 1 item not read");
        assert_eq!(doing(&stepped(true, 2), false), "reading, 2 items not read");
    }

    #[test]
    fn a_dropped_attachment_ends_its_task() {
        let (stop, mut stopped) = oneshot::channel();
        assert!(!is_over(&mut stopped), "attached");
        drop(stop);
        assert!(is_over(&mut stopped), "detached");
    }
}
