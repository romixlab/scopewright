//! A capture that runs, on a thread of its own.

use crate::{ENDS_MAX, Now, held};
use eventfull_pipeline_host::{Opener, ToOpen};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sw_api_types::SessionId;
use sw_pipelines::{LiveNews, LiveSource, LiveWork};
use sw_recording::RecordHost;
use sw_recording::outside::{OutsidePlace, OutsideTake};
use sw_take::{Asked, TakeThread};
use sw_traffic_api::TrafficRunOwned;

/// How long a stop waits for the last packets. A capture that takes longer comes onto its tape by itself.
const STOP_WAIT_MAX: Duration = Duration::from_secs(1);
/// The name of the thread.
const THREAD: &str = "sw-traffic";

/// What a take records.
pub(crate) struct What {
    pub(crate) source: LiveSource,
    pub(crate) opener: Arc<dyn Opener>,
    pub(crate) settings: String,
    pub(crate) agreed: Vec<ToOpen>,
    pub(crate) by_person: bool,
}

/// A capture that runs. Dropping it ends it.
pub(crate) struct Take(TakeThread);

impl Take {
    /// Records `what` into `place`, and keeps in `now` how the capture of the session stands.
    ///
    /// # Errors
    ///
    /// No thread is left.
    pub(crate) fn begin<H: RecordHost>(
        what: What,
        place: OutsidePlace<H>,
        (now, session): (Arc<Mutex<Now>>, SessionId),
    ) -> std::io::Result<Self> {
        TakeThread::begin(THREAD, move |asked| run(what, &place, Ends { now, session, why: None, asked })).map(Self)
    }
}

impl OutsideTake for Take {
    fn ask_stop(&self) {
        self.0.ask_stop();
    }

    fn stop(self: Box<Self>) {
        self.0.stop_within(STOP_WAIT_MAX);
    }
}

/// What is told as a take ends, also one that panics.
struct Ends {
    now: Arc<Mutex<Now>>,
    session: SessionId,
    /// Why it ended by itself.
    why: Option<String>,
    /// What asks the take to stop; its drop ends the wait of a stop.
    asked: Asked,
}

impl Drop for Ends {
    fn drop(&mut self) {
        held(&self.now).end(self.session, self.why.take());
    }
}

fn run<H: RecordHost>(what: What, place: &OutsidePlace<H>, mut ends: Ends) {
    let What { source, opener, settings, agreed, by_person } = what;
    let work = LiveWork {
        captures: place.captures().clone(),
        nonce: place.nonce(),
        clock: place.clock(),
        settings,
        opener,
        agreed,
        by_person,
    };
    let tell = |news: &LiveNews| {
        if let Some(run) = news.run {
            place.show(run);
        }
        held(&ends.now).tell(ends.session, news);
    };
    let end = source.record(work, &|| ends.asked.to_stop(), &tell);
    place.put(end.wrote);
    ends.why = end.failed;
    // told before the recording of the source ends, which waits for this take
    drop(ends);
    place.ended();
}

impl Now {
    /// The capture `run` of `session` begins.
    pub(crate) fn begin(&mut self, session: SessionId, run: TrafficRunOwned) {
        self.ends.remove(&session.0);
        self.runs.insert(session.0, run);
    }

    fn tell(&mut self, session: SessionId, news: &LiveNews) {
        if let Some(run) = self.runs.get_mut(&session.0) {
            run.is_open = news.is_open;
            run.items = news.items;
            run.lost = news.lost;
            run.is_loss_unknown = news.is_loss_unknown;
        }
    }

    /// The capture of `session` is over, by itself where there is a `why`.
    fn end(&mut self, session: SessionId, why: Option<String>) {
        self.runs.remove(&session.0);
        if let Some(why) = why {
            self.ends.insert(session.0, why);
        }
        while self.ends.len() > ENDS_MAX {
            self.ends.pop_first();
        }
    }
}
