//! The tries that run or wait to be read, and who may begin one more.

use super::Reply;
use super::room::Memory;
use crate::state::Session;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, Weak};
use sw_actors::Actors;
use sw_api_types::{ActorId, ActorInfoOwned, ActorKind};
use sw_data_api::{StepsErrorOwned, TryAnswerOwned, TryResultOwned};
use sw_session_api::JobId;
use sw_session_host::lock::locked;
use wire_weaver::call::CallError;
use ww_si::Permille;

/// Most tries running or kept in the process. One that ended makes room.
const TRIES_MAX: usize = 16;
/// Most of them that one agent or tool has, its scripts counted with it, and that the scripts of one person have.
const TRIES_OF_ONE_MAX: usize = 4;
/// Most of them that all have who are no person: the rest is kept for the person.
const TRIES_OF_OTHERS_MAX: usize = 12;
const _: () = assert!(TRIES_OF_ONE_MAX < TRIES_OF_OTHERS_MAX, "one agent leaves room for another");
const _: () = assert!(TRIES_OF_OTHERS_MAX < TRIES_MAX, "a part is the person's");

/// What a try came to.
pub(super) type Outcome = Result<TryResultOwned, StepsErrorOwned>;

/// Who began a try.
#[derive(Clone, Copy)]
pub(super) struct Caller {
    pub(super) id: ActorId,
    /// Whose share the try counts to: whoever started it for a script, else itself.
    pub(super) counts_to: ActorId,
    /// A person called by hand: no script.
    pub(super) is_person: bool,
}

impl Caller {
    pub(super) fn of(actors: &Actors, me: &ActorInfoOwned) -> Self {
        Self {
            id: me.id,
            counts_to: actors.acts_for(me.id).unwrap_or(me.id),
            is_person: me.kind == ActorKind::Person,
        }
    }

    /// Whether the tries of both are of one share.
    pub(super) fn shares_with(self, other: Self) -> bool {
        self.counts_to == other.counts_to && self.is_person == other.is_person
    }
}

/// A try that runs or ran as a job.
pub(super) struct Try {
    session: Weak<Session>,
    /// Its job, once it has one.
    job: Option<JobId>,
    caller: Caller,
    /// The call that began it waits for its answer, so that makes no room.
    is_awaited: bool,
    /// What it came to, once it ended.
    outcome: Option<Outcome>,
}

impl Try {
    /// One that is still to begin; the call of `caller` waits for its answer where it `is_awaited`.
    pub(super) fn new(session: &Arc<Session>, caller: Caller, is_awaited: bool) -> Self {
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

    pub(super) fn caller(&self) -> Caller {
        self.caller
    }

    fn is(&self, session: &Session, job: JobId) -> bool {
        self.job == Some(job) && core::ptr::eq(self.session.as_ptr(), session)
    }
}

/// The tries of the process: of those that ended, the one that did first stands first. Their answers are here alone: none is
/// in the project.
#[derive(Default)]
pub(crate) struct Tries {
    all: Mutex<VecDeque<Try>>,
    memory: Arc<Memory>,
}

impl Tries {
    /// The memory their results take while they run.
    pub(super) fn memory(&self) -> Arc<Memory> {
        Arc::clone(&self.memory)
    }

    /// Adds `new`, in the place of one that ended where all are taken; `false` where none may go for it.
    pub(super) fn enter(&self, new: Try) -> bool {
        let mut all = locked(&self.all);
        all.retain(|one| one.session.strong_count() > 0);
        if !makes_room(&mut all, new.caller) {
            return false;
        }
        all.push_back(new);
        true
    }

    pub(super) fn forget(&self, session: &Session, job: JobId) {
        locked(&self.all).retain(|one| !one.is(session, job));
    }

    pub(super) fn ended(&self, session: &Session, job: JobId, outcome: Outcome) {
        let mut all = locked(&self.all);
        let at = all.iter().position(|one| one.is(session, job));
        if let Some(one) = at.and_then(|at| all.remove(at)) {
            // behind those that ended before it, which make room first
            all.push_back(Try { outcome: Some(outcome), ..one });
        }
    }

    /// Notes that no call waits for the try `job` of `session` any more: its answer is kept, to be asked for. `false` where it
    /// ended already.
    pub(super) fn outlasts(&self, session: &Session, job: JobId) -> bool {
        let mut all = locked(&self.all);
        let running = all.iter_mut().find(|one| one.is(session, job) && one.outcome.is_none());
        running.map(|one| one.is_awaited = false).is_some()
    }

    /// Notes that the call which waited for the try `job` of `session` is gone. An answer that is there is nobody's.
    pub(super) fn unawaited(&self, session: &Session, job: JobId) {
        let mut all = locked(&self.all);
        all.retain(|one| !one.is(session, job) || one.outcome.is_none());
        if let Some(one) = all.iter_mut().find(|one| one.is(session, job)) {
            one.is_awaited = false;
        }
    }

    /// What the try `job` of `session` came to, which nobody can ask for afterwards.
    pub(super) fn take(&self, session: &Session, job: JobId) -> Outcome {
        let mut all = locked(&self.all);
        let at = all.iter().position(|one| one.is(session, job));
        let taken = at.and_then(|at| all.remove(at)).and_then(|one| one.outcome);
        taken.unwrap_or(Err(StepsErrorOwned::UnknownTry))
    }

    /// Asks each try to stop whose caller `is_over`: that was stopped or left.
    pub(crate) fn end_those(&self, is_over: impl Fn(ActorId) -> bool) {
        let begun = |one: &Try| Some((one.session.upgrade()?, one.job?, one.caller.id));
        // the callers and the jobs are looked at under no lock of the tries
        let running: Vec<_> = locked(&self.all).iter().filter(|one| one.outcome.is_none()).filter_map(begun).collect();
        for (session, job, _) in running.into_iter().filter(|(.., caller)| is_over(*caller)) {
            session.work.jobs().cancel(job);
        }
    }

    /// Where the try `job` of `session` stands.
    pub(super) fn found(&self, session: &Session, job: JobId) -> Result<TryAnswerOwned, StepsErrorOwned> {
        let outcome = locked(&self.all).iter().find(|one| one.is(session, job)).map(|one| one.outcome.clone());
        match outcome {
            None => Err(StepsErrorOwned::UnknownTry),
            Some(Some(outcome)) => outcome.map(TryAnswerOwned::Made),
            Some(None) => {
                let done = session.work.jobs().get(job).map_or(Permille::new(0), |job| job.done);
                Ok(TryAnswerOwned::Working { job, done })
            }
        }
    }

    /// Where the try `job` of `session` stands, for `me`: a person, or who started it. To anyone else there is none.
    pub(super) fn answer(&self, session: &Session, job: JobId, me: &ActorInfoOwned) -> Reply<TryAnswerOwned> {
        let is_theirs = locked(&self.all).iter().any(|one| one.is(session, job) && one.caller.id == me.id);
        if is_theirs || me.kind == ActorKind::Person {
            self.found(session, job).map_err(CallError::Api)
        } else {
            Err(CallError::Api(StepsErrorOwned::UnknownTry))
        }
    }
}

/// Whether `caller` may begin one more beside `all`, once one that ended went where all places are taken: the first of its own,
/// else the first of another, but never a person's for someone who is none.
fn makes_room(all: &mut VecDeque<Try>, caller: Caller) -> bool {
    let is_own = |one: &Try| one.caller.shares_with(caller);
    let own = all.iter().filter(|one| is_own(one)).count();
    let others = all.iter().filter(|one| !one.caller.is_person).count();
    let is_share_full = !caller.is_person && own >= TRIES_OF_ONE_MAX;
    let is_part_full = !caller.is_person && others >= TRIES_OF_OTHERS_MAX;
    if !is_share_full && !is_part_full && all.len() < TRIES_MAX {
        return true;
    }
    let ended = |may_go: &dyn Fn(&Try) -> bool| all.iter().position(|one| one.outcome.is_some() && !one.is_awaited && may_go(one));
    let of_others = || ended(&|one| !is_share_full && (caller.is_person || !one.caller.is_person));
    let Some(at) = ended(&is_own).or_else(of_others) else {
        return false;
    };
    all.remove(at);
    true
}
