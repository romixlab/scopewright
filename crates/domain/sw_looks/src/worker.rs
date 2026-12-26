//! The thread of a look: it makes the look, asks it one batch after another, and ends once nobody asked for a while.

use crate::values::of_items;
use eventfull_view::decode::{ShowAsk, ShowHost, ShowReply, ShowWhat};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use sw_script::{Fault, Go, Look};
use sw_session_host::lock::locked;
use ww_si::{Count, Secs};

/// How long a look waits for the next question before its thread and its process end. A lane that scrolls asks often.
const IDLE_MAX: Secs<u32> = Secs::new(30);

/// Whether a look goes on, asked while it runs.
type GoOn = Arc<dyn Fn() -> Go + Send + Sync>;

/// Makes the look, which runs while what it is given says so. It may take as long as a process takes to start.
pub(crate) type Make = Box<dyn Fn(GoOn) -> Result<Box<dyn Look>, Fault> + Send + Sync>;

/// A look with its questions.
pub(crate) struct Worker(Arc<Work>);

struct Work {
    make: Make,
    asked: Mutex<Asked>,
    /// Told of each question, and of the end.
    moved: Condvar,
    is_stopped: AtomicBool,
}

/// The questions that wait: one of each track at most, as a lane asks the next once it has the answer.
#[derive(Default)]
struct Asked {
    waiting: VecDeque<(ShowAsk, ShowReply)>,
    /// Whether a thread answers them.
    is_served: bool,
}

impl Worker {
    pub(crate) fn new(make: Make) -> Self {
        Self(Arc::new(Work {
            make,
            asked: Mutex::default(),
            moved: Condvar::new(),
            is_stopped: AtomicBool::new(false),
        }))
    }

    /// Ends the look, in the middle of a batch too. What it is asked from then on fails.
    pub(crate) fn stop(&self) {
        self.0.is_stopped.store(true, Ordering::Release);
        // a thread between its look at the flag and its wait holds the lock
        drop(locked(&self.0.asked));
        self.0.moved.notify_all();
    }
}

impl ShowHost for Worker {
    fn ask(&self, ask: ShowAsk, reply: ShowReply) {
        let is_served = {
            let mut asked = locked(&self.0.asked);
            asked.waiting.push_back((ask, reply));
            core::mem::replace(&mut asked.is_served, true)
        };
        self.0.moved.notify_all();
        if is_served {
            return;
        }
        let work = Arc::clone(&self.0);
        let thread = std::thread::Builder::new().name("look".to_owned());
        if let Err(error) = thread.spawn(move || work.serve()) {
            let waiting = {
                let mut asked = locked(&self.0.asked);
                asked.is_served = false;
                core::mem::take(&mut asked.waiting)
            };
            for (_, reply) in waiting {
                reply.failed(format!("the look did not start: {error}"));
            }
        }
    }
}

impl Work {
    /// Answers what is asked until nobody asks.
    fn serve(self: Arc<Self>) {
        let mut look = None;
        while let Some((ask, reply)) = self.next() {
            self.answer(&mut look, &ask, reply);
        }
    }

    /// The next question; `None` once none came for [IDLE_MAX], or it was stopped. The thread ends then.
    fn next(&self) -> Option<(ShowAsk, ShowReply)> {
        let mut asked = locked(&self.asked);
        loop {
            if let Some(next) = asked.waiting.pop_front() {
                return Some(next);
            }
            if self.is_stopped.load(Ordering::Acquire) {
                asked.is_served = false;
                return None;
            }
            let idle_max = Duration::from_secs(u64::from(IDLE_MAX.get()));
            let (held, waited) = self.moved.wait_timeout(asked, idle_max).expect("nothing panics while it holds the questions");
            asked = held;
            if waited.timed_out() && asked.waiting.is_empty() {
                asked.is_served = false;
                return None;
            }
        }
    }

    /// Answers `ask` by `look`, made first where there is none. A look that failed is let go: the next track gets a new one.
    fn answer(self: &Arc<Self>, look: &mut Option<Box<dyn Look>>, ask: &ShowAsk, reply: ShowReply) {
        let made = match look.take() {
            Some(made) => Ok(made),
            None => (self.make)(self.go()),
        };
        let answered = made.and_then(|mut made| {
            let answer = answer_of(&mut *made, ask)?;
            *look = Some(made);
            Ok(answer)
        });
        match answered {
            Ok(Answer::Items(shown)) => reply.items(shown),
            Ok(Answer::Summary(summary)) => reply.summary(summary),
            Err(fault) => reply.failed(fault.to_string()),
        }
    }

    /// Whether the look goes on: until it is stopped.
    fn go(self: &Arc<Self>) -> GoOn {
        let work = Arc::clone(self);
        Arc::new(move || if work.is_stopped.load(Ordering::Acquire) { Go::End } else { Go::On })
    }
}

enum Answer {
    Items(eventfull_show_api::ShownBatchOwned),
    Summary(eventfull_show_api::SummaryOwned),
}

/// What `look` says to `ask`.
fn answer_of(look: &mut dyn Look, ask: &ShowAsk) -> Result<Answer, Fault> {
    match &ask.what {
        ShowWhat::Items(batch) => look.show(of_items(&ask.of, &batch.items)).map(Answer::Items),
        ShowWhat::Summary(group) => {
            let first = of_items(&ask.of, &group.first.items);
            look.summary(first, Count::new(group.count)).map(Answer::Summary)
        }
    }
}
