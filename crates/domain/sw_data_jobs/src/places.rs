//! The tries that run or wait to be read, and who may begin one more.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, Weak};
use sw_actors::Actors;
use sw_api_types::{ActorId, ActorInfoOwned, ActorKind};
use sw_jobs::{Ended, Work};
use sw_session_api::{ChangeKind, JobId};
use sw_session_host::Tasks;
use sw_session_host::lock::locked;
use sw_step_tries::{Caller, Memory};
use ww_si::Permille;

/// Most tries running or kept in the process. One that ended makes room.
pub const TRIES_MAX: usize = 16;
/// Most of them that one agent or tool has, its scripts counted with it, and that the scripts of one person have.
pub const TRIES_OF_ONE_MAX: usize = 4;
/// Most of them that all have who are no person: the rest is kept for the person.
pub const TRIES_OF_OTHERS_MAX: usize = 12;
const _: () = assert!(TRIES_OF_ONE_MAX < TRIES_OF_OTHERS_MAX, "one agent leaves room for another");
const _: () = assert!(TRIES_OF_OTHERS_MAX < TRIES_MAX, "a part is the person's");

/// The caller that is `me`.
pub fn caller_of(actors: &Actors, me: &ActorInfoOwned) -> Caller {
    Caller {
        id: me.id,
        counts_to: actors.acts_for(me.id).unwrap_or(me.id),
        is_person: me.kind == ActorKind::Person,
    }
}

/// A session whose jobs tries run as.
pub trait JobSession: Send + Sync + 'static {
    /// Its jobs.
    fn work(&self) -> &Work;

    /// Where its work runs.
    fn tasks(&self) -> &Arc<dyn Tasks>;

    /// Tells its callers that `what` changed.
    fn note(&self, what: ChangeKind);
}

/// What a try comes to: a result, or why there is none.
pub trait Came: Clone + Send + 'static {
    /// That of one whose work ended without any, as it panicked.
    fn broke_off() -> Self;

    /// How its job ended. The words of a failure are the app's own: a job's error is read as such.
    fn ended(&self) -> Ended<'static>;
}

/// Where a try stands.
#[derive(Debug, Clone, PartialEq)]
pub enum Stands<T> {
    /// It runs as this job, this much of it done.
    Working(JobId, Permille<u16>),
    /// It ended so.
    Came(T),
}

/// A try that runs or ran as a job.
pub(super) struct Try<S, T> {
    session: Weak<S>,
    /// Its job, once it has one.
    job: Option<JobId>,
    caller: Caller,
    /// The call that began it waits for its answer, so that makes no room.
    is_awaited: bool,
    /// What it came to, once it ended.
    outcome: Option<T>,
}

impl<S: JobSession, T: Came> Try<S, T> {
    /// One that is still to begin; the call of `caller` waits for its answer where it `is_awaited`.
    pub(super) fn new(session: &Arc<S>, caller: Caller, is_awaited: bool) -> Self {
        Self {
            session: Arc::downgrade(session),
            job: None,
            caller,
            is_awaited,
            outcome: None,
        }
    }

    pub(super) fn as_job(self, job: JobId) -> Self {
        Self { job: Some(job), ..self }
    }

    fn is(&self, session: &S, job: JobId) -> bool {
        self.job == Some(job) && core::ptr::eq(self.session.as_ptr(), session)
    }
}

/// The tries of the process: of those that ended, the one that did first stands first. Their answers are here alone: none is
/// in the project.
pub struct Tries<S, T> {
    all: Mutex<VecDeque<Try<S, T>>>,
    memory: Arc<Memory>,
}

impl<S, T> Default for Tries<S, T> {
    fn default() -> Self {
        Self { all: Mutex::default(), memory: Arc::default() }
    }
}

impl<S: JobSession, T: Came> Tries<S, T> {
    /// The memory their results take while they run.
    pub fn memory(&self) -> Arc<Memory> {
        Arc::clone(&self.memory)
    }

    /// Adds `new`, in the place of one that ended where all are taken; `false` where none may go for it.
    pub(super) fn enter(&self, new: Try<S, T>) -> bool {
        let mut all = locked(&self.all);
        all.retain(|one| one.session.strong_count() > 0);
        if !makes_room(&mut all, new.caller) {
            return false;
        }
        all.push_back(new);
        true
    }

    pub(super) fn forget(&self, session: &S, job: JobId) {
        locked(&self.all).retain(|one| !one.is(session, job));
    }

    pub(super) fn ended(&self, session: &S, job: JobId, outcome: T) {
        let mut all = locked(&self.all);
        let at = all.iter().position(|one| one.is(session, job));
        if let Some(one) = at.and_then(|at| all.remove(at)) {
            // behind those that ended before it, which make room first
            all.push_back(Try { outcome: Some(outcome), ..one });
        }
    }

    /// Notes that no call waits for the try `job` of `session` any more: its answer is kept, to be asked for. `false` where it
    /// ended already.
    pub(super) fn outlasts(&self, session: &S, job: JobId) -> bool {
        let mut all = locked(&self.all);
        let running = all.iter_mut().find(|one| one.is(session, job) && one.outcome.is_none());
        running.map(|one| one.is_awaited = false).is_some()
    }

    /// Notes that the call which waited for the try `job` of `session` is gone. An answer that is there is nobody's.
    pub(super) fn unawaited(&self, session: &S, job: JobId) {
        let mut all = locked(&self.all);
        all.retain(|one| !one.is(session, job) || one.outcome.is_none());
        if let Some(one) = all.iter_mut().find(|one| one.is(session, job)) {
            one.is_awaited = false;
        }
    }

    /// What the try `job` of `session` came to, which nobody can ask for afterwards.
    pub(super) fn take(&self, session: &S, job: JobId) -> Option<T> {
        let mut all = locked(&self.all);
        let at = all.iter().position(|one| one.is(session, job));
        at.and_then(|at| all.remove(at)).and_then(|one| one.outcome)
    }

    /// Asks each try to stop whose caller `is_over`: that was stopped or left.
    pub fn end_those(&self, is_over: impl Fn(ActorId) -> bool) {
        let begun = |one: &Try<S, T>| Some((one.session.upgrade()?, one.job?, one.caller.id));
        // the callers and the jobs are looked at under no lock of the tries
        let running: Vec<_> = locked(&self.all).iter().filter(|one| one.outcome.is_none()).filter_map(begun).collect();
        for (session, job, _) in running.into_iter().filter(|(.., caller)| is_over(*caller)) {
            session.work().jobs().cancel(job);
        }
    }

    /// Where the try `job` of `session` stands; `None` for one that is not kept.
    pub(super) fn found(&self, session: &S, job: JobId) -> Option<Stands<T>> {
        let outcome = locked(&self.all).iter().find(|one| one.is(session, job)).map(|one| one.outcome.clone())?;
        Some(outcome.map_or_else(
            || {
                let done = session.work().jobs().get(job).map_or(Permille::new(0), |job| job.done);
                Stands::Working(job, done)
            },
            Stands::Came,
        ))
    }

    /// Where the try `job` of `session` stands, for `me`: a person, or who started it. To anyone else there is none.
    pub fn answer(&self, session: &S, job: JobId, me: &ActorInfoOwned) -> Option<Stands<T>> {
        let is_theirs = locked(&self.all).iter().any(|one| one.is(session, job) && one.caller.id == me.id);
        (is_theirs || me.kind == ActorKind::Person).then(|| self.found(session, job))?
    }
}

/// Whether `caller` may begin one more beside `all`, once one that ended went where all places are taken: the first of its own,
/// else the first of another, but never a person's for someone who is none.
fn makes_room<S, T>(all: &mut VecDeque<Try<S, T>>, caller: Caller) -> bool {
    let is_own = |one: &Try<S, T>| one.caller.shares_with(caller);
    let own = all.iter().filter(|one| is_own(one)).count();
    let others = all.iter().filter(|one| !one.caller.is_person).count();
    let is_share_full = !caller.is_person && own >= TRIES_OF_ONE_MAX;
    let is_part_full = !caller.is_person && others >= TRIES_OF_OTHERS_MAX;
    if !is_share_full && !is_part_full && all.len() < TRIES_MAX {
        return true;
    }
    let ended = |may_go: &dyn Fn(&Try<S, T>) -> bool| all.iter().position(|one| one.outcome.is_some() && !one.is_awaited && may_go(one));
    let of_others = || ended(&|one| !is_share_full && (caller.is_person || !one.caller.is_person));
    let Some(at) = ended(&is_own).or_else(of_others) else {
        return false;
    };
    all.remove(at);
    true
}
