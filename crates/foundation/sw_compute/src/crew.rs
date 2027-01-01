//! The threads that help a job with the parts of one piece, on cores nobody else wants.

use crate::pool::{Pool, Shared, locked};
use crate::{Thread, give_way, lower_priority};
use exact_units::Count;
use rayon::{ThreadPool, ThreadPoolBuilder};
use std::sync::{Arc, Mutex};

/// The helping threads, made with the first piece that has parts and again when the pool's size changed. They wait beside
/// the pool's own threads: a core is what a thread needs to compute, and there are only as many as the pool has.
#[derive(Default)]
pub(crate) struct Crew(Mutex<Option<(Count<Thread, u32>, Arc<ThreadPool>)>>);

impl Crew {
    /// `helpers` threads; `None` where the system gives none, and the job's own thread does all parts.
    fn of(&self, helpers: Count<Thread, u32>) -> Option<Arc<ThreadPool>> {
        if let Some((_, threads)) = locked(&self.0).as_ref().filter(|(size, _)| *size == helpers) {
            return Some(Arc::clone(threads));
        }
        let made = ThreadPoolBuilder::new()
            .num_threads(usize::try_from(helpers.get()).ok()?)
            .thread_name(|number| format!("analysis-part-{number}"))
            .start_handler(|_number| lower_priority())
            .build();
        let made = Arc::new(made.ok()?);
        let before = locked(&self.0).replace((helpers, Arc::clone(&made)));
        // its threads end once the pieces they help with are done
        drop(before);
        Some(made)
    }
}

impl Pool {
    /// Does `work` on each of `parts` and returns once all are done: on the calling thread, and on every core of the pool that
    /// no job waits for. Once one does, a thread that helps leaves it its core after the part it is at.
    ///
    /// Which thread does a part is not said, so `work` must not depend on it. The calling thread may be any; one that computes
    /// [gives way](crate::give_way) between two parts.
    ///
    /// # Panics
    ///
    /// When `work` does, once the parts begun are done.
    pub fn for_each<T: Send>(&self, parts: Vec<T>, work: impl Fn(T) + Sync) {
        self.for_each_init(parts, || (), |(), part| work(part));
    }

    /// [Self::for_each], with what `init` makes lent to each part: once per thread, such as a buffer to use again.
    ///
    /// # Panics
    ///
    /// When `init` or `work` does, once the parts begun are done.
    pub fn for_each_init<T: Send, S>(&self, parts: Vec<T>, init: impl Fn() -> S + Sync, work: impl Fn(&mut S, T) + Sync) {
        let threads = self.threads();
        let helpers = parts.len().min(usize::try_from(threads.get()).unwrap_or(usize::MAX)).saturating_sub(1);
        let parts = Mutex::new(parts.into_iter());
        let next = || locked(&parts).next();
        let own = || {
            let mut kept = init();
            while let Some(part) = next() {
                work(&mut kept, part);
                give_way();
            }
        };
        let crew = if helpers == 0 {
            None
        } else {
            self.shared().crew.of(Count::new(threads.get().saturating_sub(1)))
        };
        let Some(crew) = crew else { return own() };
        let (shared, next, init, work) = (self.shared(), &next, &init, &work);
        crew.in_place_scope(|scope| {
            for _ in 0..helpers {
                scope.spawn(move |_| help(shared, next, (init, work)));
            }
            own();
        });
    }
}

/// Does `work` on the parts that `next` gives, while there is a core for it.
fn help<T, S>(shared: &Shared, next: &impl Fn() -> Option<T>, (init, work): (&impl Fn() -> S, &impl Fn(&mut S, T))) {
    let Some(_core) = shared.spare_core() else { return };
    let mut kept = init();
    while !shared.is_wanted() {
        let Some(part) = next() else { return };
        work(&mut kept, part);
    }
}
