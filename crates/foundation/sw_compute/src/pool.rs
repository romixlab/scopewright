//! The pool: its cores, the line of those that want one, and the threads that run its jobs.

use crate::crew::Crew;
use crate::task::Task;
use crate::turn::{Turn, Waiter, is_computing};
use crate::{THREADS_MAX, Thread, Work, lower_priority};
use core::panic::AssertUnwindSafe;
use core::sync::atomic::{AtomicBool, Ordering};
use exact_units::Count;
use std::collections::VecDeque;
use std::io;
use std::panic::catch_unwind;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

/// Threads kept idle beyond those the cores need, for the next job that gives way.
const SPARES_MAX: u32 = 4;

/// Cores shared by jobs, and the threads that run them at low priority.
///
/// A core is a right to compute: at most [Self::threads] threads have one. They are given in the order they were asked for.
/// Jobs that were not begun when the pool drops never are; its threads end by themselves.
pub struct Pool(Arc<Shared>);

/// A piece of work for a thread of the pool.
pub(crate) enum Job {
    Task(Arc<Task>),
    Once(Box<dyn FnOnce() + Send>),
}

/// Who waits for a core.
enum Waiting {
    Job(Job),
    Thread(Arc<Waiter>),
}

/// What the pool and its threads share.
pub(crate) struct Shared {
    /// Held for a few instructions at a time, never while work runs: wakers of other threads take it too.
    state: Mutex<State>,
    /// Told of each job that got a core, and of a change of size.
    given: Condvar,
    /// Whether somebody waits for a core, or more are in use than the pool has now.
    is_wanted: AtomicBool,
    pub(crate) crew: Crew,
}

struct State {
    /// The cores.
    size: Count<Thread, u32>,
    /// The cores in use; more than `size` for a while after that shrank.
    used: Count<Thread, u32>,
    line: VecDeque<Waiting>,
    /// Jobs with a core that no thread took yet.
    given: VecDeque<Job>,
    /// The threads of the pool.
    workers: Count<Thread, u32>,
    /// Those of them that wait for a core in the middle of a job.
    paused: Count<Thread, u32>,
    is_over: bool,
}

impl State {
    /// The threads that run a job or are free for one: as many as there are cores must be, for no job with a core to wait.
    fn ready(&self) -> u32 {
        self.workers.get().saturating_sub(self.paused.get())
    }
}

/// One more.
fn up(count: &mut Count<Thread, u32>) {
    *count = Count::new(count.get().saturating_add(1));
}

/// One fewer.
fn down(count: &mut Count<Thread, u32>) {
    debug_assert!(count.get() > 0, "what is given back was taken");
    *count = Count::new(count.get().saturating_sub(1));
}

/// The state behind `mutex`; no work runs under it, so nothing poisons it.
pub(crate) fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("no work runs while the pool's state is held")
}

/// A core taken by a thread that helps.
pub(crate) struct Core<'s>(&'s Shared);

impl Drop for Core<'_> {
    fn drop(&mut self) {
        self.0.release();
    }
}

impl Pool {
    /// A pool of `threads`, at least 1 and at most [THREADS_MAX]. They start with the first job.
    pub fn new(threads: Count<Thread, u32>) -> Self {
        Self(Arc::new(Shared {
            state: Mutex::new(State {
                size: within(threads),
                used: Count::new(0),
                line: VecDeque::new(),
                given: VecDeque::new(),
                workers: Count::new(0),
                paused: Count::new(0),
                is_over: false,
            }),
            given: Condvar::new(),
            is_wanted: AtomicBool::new(false),
            crew: Crew::default(),
        }))
    }

    pub(crate) fn shared(&self) -> &Shared {
        &self.0
    }

    /// How many threads compute at once at most.
    pub fn threads(&self) -> Count<Thread, u32> {
        locked(&self.0.state).size
    }

    /// Lets `threads` compute at once from now on, at least 1 and at most [THREADS_MAX]. More begin with what waits at once; of
    /// too many, each stops at its next turn.
    pub fn set_threads(&self, threads: Count<Thread, u32>) {
        {
            let mut state = locked(&self.0.state);
            state.size = within(threads);
            let is_begun = state.workers.get() > 0;
            if !is_begun {
                self.0.give(&mut state);
                return;
            }
        }
        // the threads before the cores, so that no job with a core waits; with fewer of them the jobs wait for those
        self.0.hire().ok();
        self.0.give(&mut locked(&self.0.state));
        // those there are too many of end
        self.0.given.notify_all();
    }

    /// Runs `work` in turns until it is done. Between them it goes on at [next_turn](crate::next_turn) or when it is woken;
    /// while it waits it takes no core.
    ///
    /// # Errors
    ///
    /// When the pool has no thread and the system gives none.
    pub fn spawn(&self, work: Work) -> io::Result<()> {
        self.0.hire()?;
        self.0.line_up(Job::Task(Task::new(&self.0, work)));
        Ok(())
    }

    /// Runs `work` once it is its turn. It lets others go first where it calls [give_way](crate::give_way).
    ///
    /// # Errors
    ///
    /// When the pool has no thread and the system gives none.
    pub fn run(&self, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
        self.0.hire()?;
        self.0.line_up(Job::Once(Box::new(work)));
        Ok(())
    }

    /// Waits until the calling thread has a core, and takes it until the answer drops: for work that needs a thread of its own.
    /// That thread calls [lower_priority] as it starts. Within another turn it is part of that one.
    pub fn enter(&self) -> Turn {
        if is_computing() {
            return Turn::within();
        }
        let waiter = Waiter::here();
        {
            let mut state = locked(&self.0.state);
            state.line.push_back(Waiting::Thread(Arc::clone(&waiter)));
            self.0.give(&mut state);
        }
        waiter.wait();
        Turn::begin(Arc::clone(&self.0), false)
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        let gone = {
            let mut state = locked(&self.0.state);
            state.is_over = true;
            // a thread that waits for its turn still gets it
            let (jobs, threads) = core::mem::take(&mut state.line)
                .into_iter()
                .partition::<VecDeque<_>, _>(|waiting| matches!(waiting, Waiting::Job(_)));
            state.line = threads;
            jobs
        };
        self.0.given.notify_all();
        // dropping a job may run code of its own
        drop(gone);
    }
}

impl Shared {
    /// Whether the cores are wanted by others than have them.
    pub(crate) fn is_wanted(&self) -> bool {
        self.is_wanted.load(Ordering::Acquire)
    }

    /// Gives the free cores to the first in line.
    fn give(&self, state: &mut State) {
        while state.used < state.size {
            let Some(first) = state.line.pop_front() else { break };
            up(&mut state.used);
            match first {
                Waiting::Job(job) => {
                    state.given.push_back(job);
                    self.given.notify_one();
                }
                Waiting::Thread(waiter) => waiter.grant(),
            }
        }
        self.is_wanted.store(!state.line.is_empty() || state.used > state.size, Ordering::Release);
    }

    /// Puts `job` at the end of the line. One for a pool that is over is dropped.
    pub(crate) fn line_up(&self, job: Job) {
        let refused = {
            let mut state = locked(&self.state);
            if state.is_over {
                Some(job)
            } else {
                state.line.push_back(Waiting::Job(job));
                self.give(&mut state);
                None
            }
        };
        drop(refused);
    }

    /// Gives back a core.
    pub(crate) fn release(&self) {
        let mut state = locked(&self.state);
        down(&mut state.used);
        self.give(&mut state);
    }

    /// A core that is free and that nobody waits for.
    pub(crate) fn spare_core(&self) -> Option<Core<'_>> {
        let mut state = locked(&self.state);
        if !state.line.is_empty() || state.used >= state.size {
            return None;
        }
        up(&mut state.used);
        Some(Core(self))
    }

    /// Goes to the end of the line with the core of the calling thread, of the pool where it `is_worker`, and waits for the next.
    pub(crate) fn pause(self: &Arc<Self>, is_worker: bool) {
        // without a thread to work in its place, a job with its core would wait for this one
        if is_worker && self.stand_in().is_err() {
            return;
        }
        let waiter = Waiter::here();
        {
            let mut state = locked(&self.state);
            state.line.push_back(Waiting::Thread(Arc::clone(&waiter)));
            down(&mut state.used);
            self.give(&mut state);
        }
        waiter.wait();
        if is_worker {
            down(&mut locked(&self.state).paused);
        }
    }

    /// Counts the calling thread of the pool as paused, once enough others are ready.
    fn stand_in(self: &Arc<Self>) -> io::Result<()> {
        loop {
            {
                let mut state = locked(&self.state);
                if state.ready() > state.size.get() {
                    up(&mut state.paused);
                    return Ok(());
                }
                up(&mut state.workers);
            }
            self.start()?;
        }
    }

    /// Starts threads until there is one per core.
    fn hire(self: &Arc<Self>) -> io::Result<()> {
        loop {
            {
                let mut state = locked(&self.state);
                if state.ready() >= state.size.get() {
                    return Ok(());
                }
                up(&mut state.workers);
            }
            if let Err(error) = self.start() {
                // those there are do the work of the missing ones
                let has_some = locked(&self.state).ready() > 0;
                return if has_some { Ok(()) } else { Err(error) };
            }
        }
    }

    /// Starts a thread that is counted already, or takes it off the count.
    fn start(self: &Arc<Self>) -> io::Result<()> {
        let shared = Arc::clone(self);
        let started = std::thread::Builder::new().name("analysis".to_owned()).spawn(move || shared.serve());
        if started.is_err() {
            down(&mut locked(&self.state).workers);
        }
        // it ends by itself, so nothing joins it
        started.map(drop)
    }

    /// A thread of the pool: runs the jobs that got a core.
    fn serve(self: Arc<Self>) {
        lower_priority();
        while let Some(job) = self.next() {
            let _turn = Turn::begin(Arc::clone(&self), true);
            let run = || match job {
                Job::Task(task) => task.turn(),
                Job::Once(work) => work(),
            };
            // the panic is told where it happened, and who waits for an answer sees that none comes: the thread goes on
            drop(catch_unwind(AssertUnwindSafe(run)));
        }
    }

    /// The next job with a core; `None` once this thread is to end.
    fn next(&self) -> Option<Job> {
        let mut state = locked(&self.state);
        loop {
            if let Some(job) = state.given.pop_front() {
                return Some(job);
            }
            if state.is_over || state.ready() > state.size.get().saturating_add(SPARES_MAX) {
                down(&mut state.workers);
                return None;
            }
            state = self.given.wait(state).expect("no work runs while the pool's state is held");
        }
    }
}

/// `threads` as a pool takes them.
fn within(threads: Count<Thread, u32>) -> Count<Thread, u32> {
    Count::new(threads.get().clamp(1, THREADS_MAX.get()))
}
