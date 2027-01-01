//! The task of a decoder attached (DEC-1): it decodes every run that holds the decoder's inputs, the oldest first, then
//! follows what is recorded.
//!
//! Each run is a job of its own and gets a decoder of its own. A run that got more after it was decoded, such as one the
//! bench continues, is decoded again whole.
//!
//! A decoder written as a script (DEC-6) ends at its next step when it is detached, its job is cancelled or its text
//! changed. With a new text it decodes every run again; what the old one made of a run stays until then. So does one made
//! from a file, once it is attached again with another content or other lanes.

mod added;
mod changed;
mod inputs;
mod keeping;
mod shared;
mod taken_over;

use self::added::counting;
use self::changed::{Next, take_text};
use self::keeping::waits_on;
pub(super) use self::shared::Shared;
use crate::attached::{Decoders, Made, role};
use crate::chain::Origin;
use crate::host::SessionHost;
use crate::scripted::Script;
use futures_channel::oneshot;
use std::sync::{Arc, Weak};
use sw_api_types::{ActorId, RunId, SessionTime};
use sw_capture::{Captures, TrackId};
use sw_decode::{DecodeError, Halt, Pass, Recipe, Source, Stepped, Why};
use sw_items::attached_decoder::AttachedDecoderOwned;
use sw_jobs::{Busy, Ended, Stop};
use sw_session_api::{AttachmentId, ChangeKind, JOB_PHASE_MAX, JobId};
use sw_session_host::calls::cut;
use sw_session_host::host::{blocking, computing};
use ww_si::units::Item;
use ww_si::{Count, Nanos, Permille};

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
    pub(super) id: AttachmentId,
    pub(super) recipe: Recipe,
    /// One for each input.
    pub(super) sources: Vec<Source>,
    /// Where the runs of these come from.
    pub(super) origin: Origin,
    pub(super) actor: ActorId,
    /// The script the decoder is written as, when it is one.
    pub(super) script: Option<Arc<Script>>,
    /// The decoder as it was attached first, when it is made from a file.
    pub(super) made: Option<Made>,
    /// It as its project keeps it.
    pub(super) kept: AttachedDecoderOwned,
    pub(super) shared: Arc<Shared>,
    /// The list it stands on.
    pub(super) listed: Weak<Decoders>,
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
    /// Its output came with the project: it goes once a new pass over the run came to its end.
    is_saved: bool,
    /// Its pass came to its end.
    is_whole: bool,
}

/// How the decoding of a run ended.
enum How {
    Done,
    Failed(String),
    /// Its job was cancelled.
    Cancelled,
    /// The text of the script changed.
    Changed,
    /// The decoder before it dropped the run, as it decodes anew or is detached.
    Withdrawn,
    /// The project moved to another store.
    Moved,
    /// The decoder is detached, or the session is gone.
    Over,
}

/// An attachment as its task knows it.
pub(super) struct Following {
    session: Weak<dyn SessionHost>,
    plan: Plan,
    /// The store the runs in `decoded` lie in, by the count of the session's stores.
    stores: u64,
    decoded: Vec<Decoded>,
    /// What the text before made: of each run it stays until the new text begins on it.
    stale: Vec<Decoded>,
    /// Why the script's text decodes nothing, when no job told it yet.
    untold: Option<String>,
    /// The jobs of this text that did not end done.
    unsettled: Vec<JobId>,
    /// The project may hold what the same decoder made before the project was opened, not yet decoded again.
    may_have_left: bool,
    /// The decoder it reads from is gone, which was told.
    is_orphan: bool,
    /// Why it decodes nothing, while its decoder does not run in this app or its script was not run yet.
    off: Option<String>,
    /// The project opens: the first text of its script made what is saved.
    is_opening: bool,
    /// No tape held its source as the project opened, which was told.
    is_waiting: bool,
}

impl Following {
    pub(super) fn new(session: &Arc<dyn SessionHost>, plan: Plan) -> Self {
        let stores = session.store();
        Self {
            session: Arc::downgrade(session),
            may_have_left: plan.made.is_some(),
            plan,
            stores,
            decoded: Vec::new(),
            stale: Vec::new(),
            untold: None,
            unsettled: Vec::new(),
            is_orphan: false,
            off: None,
            is_opening: false,
            is_waiting: false,
        }
    }

    pub(super) fn plan(&self) -> &Plan {
        &self.plan
    }

    /// `doing` as the phase of a job, led by the attachment's name.
    fn phase(&self, doing: &str) -> String {
        cut(&format!("{}: {doing}", role(self.plan.id)), JOB_PHASE_MAX).to_owned()
    }

    /// Decodes the run of `turn` until it ends, or the decoder is to stop.
    async fn decode(&mut self, turn: Turn, stopped: &mut oneshot::Receiver<()>) -> How {
        let mut decoded = Decoded {
            input: turn.run,
            tracks: turn.tracks.clone(),
            output: None,
            read: None,
            is_saved: false,
            is_whole: false,
        };
        self.end_waiting();
        self.plan.shared.halt.take(Why::Stopped);
        let (how, pass) = match self.begin(&turn).await {
            Ok(pass) => {
                decoded.output = Some(pass.run());
                self.publish(decoded.output);
                self.replace(&turn, false).await;
                self.steps((&turn, pass), &mut decoded, stopped).await
            }
            Err(how) => (how, None),
        };
        if !matches!(how, How::Done) {
            // a script's `finish` is not run for a decoding that was ended
            self.plan.shared.halt.ask(Why::Stopped);
        }
        let how = self.end((&turn, how), pass, &mut decoded, stopped).await;
        if matches!(how, How::Done) {
            decoded.is_whole = true;
            self.replace(&turn, true).await;
            self.drop_left(&turn, &decoded).await;
        } else if matches!(how, How::Withdrawn) {
            // it decodes again what the one before makes anew: nobody ended this
            if let Some(session) = self.session.upgrade() {
                session.work().jobs().forget(turn.job);
                session.note(ChangeKind::Jobs);
            }
        } else {
            self.unsettled.push(turn.job);
            self.plan.shared.set_settled(false);
        }
        self.decoded.push(decoded);
        self.publish(None);
        how
    }

    async fn begin(&self, turn: &Turn) -> Result<Pass, How> {
        let session = self.session.upgrade().ok_or(How::Over)?;
        let nonce = session.tapes().take_nonce();
        let (captures, recipe) = (turn.captures.clone(), self.plan.recipe.clone());
        let (run, tracks) = (turn.run, turn.tracks.clone());
        let counts = Arc::clone(&self.plan.shared.counts);
        let keeps = self.keeps(&*session);
        let pay = self.plan.script.is_some().then(|| counting(self.session.clone()));
        let begun = blocking(&**session.tasks(), TASK, move || {
            let mut pass = Pass::begin(&captures, &recipe, (run, &tracks), nonce)?;
            pass.count_into(counts);
            keeps.tell(&mut pass, (run, &tracks));
            if let Some(pay) = pay {
                pass.pay_with(pay);
            }
            Ok::<_, DecodeError>(pass)
        });
        match begun.await {
            Ok(Ok(pass)) => Ok(pass),
            Ok(Err(error)) => Err(self.stop_of(&*session, turn).unwrap_or_else(|| How::Failed(error.to_string()))),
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
            let Some(session) = self.session.upgrade().filter(|session| !is_over(stopped) && !is_left(&**session)) else {
                return (How::Over, Some(pass));
            };
            if let Some(how) = self.stop_of(&*session, turn) {
                return (how, Some(pass));
            }
            // read before the step: a run that ended is then read to its end
            let grows = self.grows(&*session, turn);
            let now = grows.then(|| Nanos::new(session.clock().now().raw()));
            let stepped = match self.step((&session, turn), (pass, now), stopped).await {
                Ok((back, stepped)) => {
                    pass = back;
                    stepped
                }
                Err(ended) => return ended,
            };
            decoded.read = Some(stepped.read);
            self.tell_progress((&*session, turn), (stepped.done, self.phase(&doing(&stepped, grows))), &mut told);
            if stepped.all && !grows {
                return (How::Done, Some(pass));
            }
            if stepped.all {
                wait(session, stopped).await;
            }
        }
    }

    /// Steps `pass` once, `now` for a run that grows; how the decoding ended when it did, with the pass unless it was
    /// lost.
    async fn step(
        &self,
        (session, turn): (&Arc<dyn SessionHost>, &Turn),
        (mut pass, now): (Pass, Option<Nanos<i64>>),
        stopped: &mut oneshot::Receiver<()>,
    ) -> Result<(Pass, Stepped), (How, Option<Pass>)> {
        let halt = self.plan.shared.halt.clone();
        let stepped = computing(&**session.tasks(), TASK, move || {
            let stepped = step_on(&mut pass, now, &halt);
            (pass, stepped)
        });
        match self.watched(stepped, (session, turn), stopped).await {
            Ok((pass, Ok(stepped))) => Ok((pass, stepped)),
            Ok((pass, Err(error))) => Err((self.failed((&**session, turn), stopped, error.to_string()), Some(pass))),
            Err(error) => Err((How::Failed(error.to_string()), None)),
        }
    }

    /// Tells the job of `turn` how far it is, and the session's readers when that is not what was `told` last.
    fn tell_progress(
        &self,
        (session, turn): (&dyn SessionHost, &Turn),
        now: (Permille<u16>, String),
        told: &mut Option<(Permille<u16>, String)>,
    ) {
        session.work().jobs().progress(turn.job, now.0, &now.1);
        if told.as_ref() != Some(&now) {
            *told = Some(now);
            session.note(ChangeKind::Jobs);
        }
    }

    /// Waits for `work`, a step of the decoder, and ends a script at its next step once it is to stop.
    async fn watched<T>(
        &self,
        work: impl Future<Output = T>,
        (session, turn): (&Arc<dyn SessionHost>, &Turn),
        stopped: &mut oneshot::Receiver<()>,
    ) -> T {
        let mut work = core::pin::pin!(work);
        // the host ends any other decoder that takes too long
        while self.plan.script.is_some() {
            let done = async { Some(work.as_mut().await) };
            let waited = async {
                wait(Arc::clone(session), stopped).await;
                None
            };
            if let Some(done) = futures_lite::future::or(done, waited).await {
                return done;
            }
            let halt = &self.plan.shared.halt;
            if is_over(stopped) || is_left(&**session) || self.stop_of(&**session, turn).is_some() {
                halt.ask(Why::Stopped);
                break;
            }
        }
        work.await
    }

    /// Why the job of `turn` is to stop now, if it is.
    fn stop_of(&self, session: &dyn SessionHost, turn: &Turn) -> Option<How> {
        if self.plan.shared.halt.is_asked(Why::Detached) {
            return Some(How::Over);
        }
        // asked before the job: a move stops the jobs too
        if session.store() != self.stores {
            return Some(How::Moved);
        }
        if self.plan.shared.halt.is_asked(Why::Changed) {
            return Some(How::Changed);
        }
        if self.is_withdrawn(session, turn.run) {
            return Some(How::Withdrawn);
        }
        turn.stop.asked().then_some(How::Cancelled)
    }

    /// What the failure `error` of the decoder means: a script that was stopped ends with one, and a store that closed
    /// under it is no failure.
    fn failed(&self, (session, turn): (&dyn SessionHost, &Turn), stopped: &mut oneshot::Receiver<()>, error: String) -> How {
        if is_over(stopped) || is_left(session) {
            return How::Over;
        }
        self.stop_of(session, turn).unwrap_or(How::Failed(error))
    }

    /// Closes `pass` and ends the job of `turn` as `how` says; how it ended after that.
    async fn end(&self, (turn, how): (&Turn, How), pass: Option<Pass>, decoded: &mut Decoded, stopped: &mut oneshot::Receiver<()>) -> How {
        let Some(session) = self.session.upgrade() else { return How::Over };
        let finished = match pass {
            Some(mut pass) => {
                if waits_on(&how) {
                    pass.hold_unread();
                }
                // a script's `finish` may not end by itself either
                let finish = blocking(&**session.tasks(), TASK, move || pass.finish().map_err(|error| error.to_string()));
                self.watched(finish, (&session, turn), stopped).await
            }
            None => Ok(Ok(())),
        };
        let finished = finished.unwrap_or_else(|error| Err(error.to_string()));
        let how = match (how, finished) {
            (How::Done, Err(error)) => self.failed((&*session, turn), stopped, error),
            (how, _) => how,
        };
        if matches!(how, How::Failed(_)) {
            decoded.read = None;
        }
        let ended = match &how {
            How::Done => Ended::Done,
            How::Failed(error) => Ended::Failed(error),
            How::Cancelled | How::Changed | How::Withdrawn | How::Moved | How::Over => Ended::Cancelled,
        };
        session.work().jobs().end(turn.job, ended);
        session.note(ChangeKind::Jobs);
        how
    }

    /// Drops every track the decoder made in `session`; the first failure.
    fn drop_all(&self, session: &dyn SessionHost) -> Result<(), String> {
        // in another store the runs may never have come along
        let moved = session.store() != self.stores;
        let captures = session.tapes().captures().clone();
        let mut failed = Ok(());
        for decoded in self.decoded.iter().chain(&self.stale) {
            failed = failed.and(drop_output(&captures, decoded).map_err(|error| error.to_string()));
        }
        if moved { Ok(()) } else { failed }
    }
}

/// Decodes run after run for `following`, from `turn` on, until it is `stopped`; tells `done` once its tracks are gone.
pub(super) async fn follow(
    following: Following,
    turn: Option<Turn>,
    (mut stopped, done): (oneshot::Receiver<()>, oneshot::Sender<Result<(), String>>),
) {
    if let Some(session) = following.session.upgrade() {
        following.wait_for_it(&*session, false);
    }
    let dropped = match decode_all(following, turn, &mut stopped).await {
        Ok(following) => close(following).await,
        Err(error) => Err(error),
    };
    // nobody waits once the session is gone
    done.send(dropped).ok();
}

/// Decodes run after run for `following`, from `turn` on, until it is `stopped`, its script or its session is gone.
///
/// # Errors
///
/// When its work was lost, and `following` with it.
async fn decode_all(mut following: Following, mut turn: Option<Turn>, stopped: &mut oneshot::Receiver<()>) -> Result<Following, String> {
    // a job cancelled ends the decoding: what is made stays until the decoder is detached, or its text changes
    let mut rests = false;
    while !is_over(stopped) {
        if let Some(turn) = turn.take() {
            let how = following.decode(turn, stopped).await;
            rests = matches!(how, How::Cancelled);
            continue;
        }
        let Some(session) = following.session.upgrade().filter(|session| !is_left(&**session)) else {
            break;
        };
        if following.plan.shared.halt.take(Why::Changed) {
            let next;
            (following, next) = take_text(following, &*session).await?;
            if matches!(next, Next::Ends) {
                following.forgotten();
                break;
            }
            following.forget_jobs(&*session);
            following.is_orphan = false;
            // one that is off still looks whether its runs are there
            rests = matches!(next, Next::Rests) && following.off.is_none();
            session.note(ChangeKind::Sources);
        }
        following.tell(&*session);
        // a job cancelled keeps what it made, but not what was made of items that are gone
        rests &= !following.is_outdated(&*session);
        following.wait_for_it(&*session, rests);
        if !rests {
            (following, turn) = look(following, &session).await?;
        }
        if turn.is_none() {
            wait(session, stopped).await;
        }
    }
    Ok(following)
}

/// Drops the tracks `following` made, unless its session is gone.
async fn close(following: Following) -> Result<(), String> {
    let Some(session) = following.session.upgrade() else {
        return Ok(());
    };
    following.wait_for_it(&*session, true);
    let held = Arc::clone(&session);
    let dropped = blocking(&**session.tasks(), TASK, move || following.drop_all(&*held)).await;
    session.note(ChangeKind::Sources);
    dropped.unwrap_or_else(|error| Err(error.to_string()))
}

/// Looks at the inputs in `session` for the next run to decode.
async fn look(mut following: Following, session: &Arc<dyn SessionHost>) -> Result<(Following, Option<Turn>), String> {
    let held = Arc::clone(session);
    let looked = blocking(&**session.tasks(), TASK, move || {
        following.note_source(&*held);
        following.forget_changed(&*held);
        let next = match following.next_turn(&*held) {
            Ok(Some(turn)) => Some(turn),
            Ok(None) => {
                following.drop_replaced(&*held);
                None
            }
            // the next look tries again
            Err(Busy) => None,
        };
        (following, next)
    });
    looked.await.map_err(|error| error.to_string())
}

/// Steps `pass` until it read all there is or `halt` is asked, [STEPS_MAX] times at most.
fn step_on(pass: &mut Pass, grows: Option<Nanos<i64>>, halt: &Halt) -> Result<Stepped, DecodeError> {
    let mut stepped = pass.step(grows)?;
    for _ in 1..STEPS_MAX {
        if stepped.all || halt.is_any() {
            break;
        }
        // the analyses get their turns (PLAT-88)
        sw_compute::give_way();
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

/// Whether the session closed.
fn is_left(session: &dyn SessionHost) -> bool {
    session.has_left()
}

/// Whether the attachment was dropped.
fn is_over(stopped: &mut oneshot::Receiver<()>) -> bool {
    !matches!(stopped.try_recv(), Ok(None))
}

/// Waits a while, or until the attachment is dropped; holds no `session` meanwhile.
async fn wait(session: Arc<dyn SessionHost>, stopped: &mut oneshot::Receiver<()>) {
    let at = SessionTime::new(Nanos::new(session.clock().now().raw().saturating_add(LOOK_AGAIN.get())));
    let slept = session.clock().sleep_until(at);
    drop(session);
    let told = async {
        // sent or dropped, it is over either way: [is_over] tells
        stopped.await.ok();
    };
    futures_lite::future::or(told, slept).await;
}

/// Drops the run of what was made of `decoded`.
fn drop_output(captures: &Captures, decoded: &Decoded) -> Result<(), sw_capture::CaptureError> {
    decoded.output.map_or(Ok(()), |output| captures.drop_run(output))
}

#[cfg(test)]
mod tests {
    use super::*;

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
