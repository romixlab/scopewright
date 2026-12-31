//! [OwnTracks]: what a program holds.

use crate::queue::{QUEUE_MAX, Queue};
use crate::state::New;
use crate::work::work;
use crate::{LINES, LogError, OpenError, Samples, Value};
use core::time::Duration;
use std::sync::Arc;
use std::sync::mpsc::sync_channel;
use sw_api_types::WallTime;
use sw_capture_api::TrackKind;
use sw_client::Options;
use ww_si::units::Item;
use ww_si::{Count, Millis};

/// How long [OwnTracks::open] waits for the app at most.
const OPEN_WAIT_MAX: Millis<u32> = Millis::new(30_000);

/// What a call does when the app is away or slow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// It drops the values and counts them: a loop that controls something never stands still.
    Live,
    /// It waits for the app, at most `wait`, then fails: a test that records misses nothing in silence.
    Record {
        /// The most one call waits.
        wait: Millis<u32>,
    },
}

/// The tracks of a program on the timeline of a running Scopewright, by name. Every method may be called from any thread.
///
/// Names that are new at the same time share a run of the session, 16 at most. The app keeps 32 runs open for its programs and
/// scripts together, so a program names its tracks at its start and not one by one.
///
/// Dropping it ends it as [Self::close] does, without waiting for the rest.
#[derive(Debug)]
pub struct OwnTracks {
    queue: Arc<Queue>,
}

impl OwnTracks {
    /// Connects to the running app as `options` say.
    ///
    /// # Errors
    ///
    /// [OpenError] when no app is there, or it does not take the program.
    pub fn open(options: &Options, mode: Mode) -> Result<Self, OpenError> {
        Self::with_queue(options, mode, QUEUE_MAX)
    }

    /// [Self::open] with a queue that is full at `queue_max` numbers and texts.
    ///
    /// # Errors
    ///
    /// As [Self::open].
    pub fn with_queue(options: &Options, mode: Mode, queue_max: Count<Item, u64>) -> Result<Self, OpenError> {
        let queue = Arc::new(Queue::new(mode, queue_max));
        let (tells, opened) = sync_channel(1);
        let (its, options) = (queue.clone(), options.clone());
        std::thread::Builder::new()
            .name("scopewright".to_owned())
            .spawn(move || work(&its, &options, &tells))
            .map_err(OpenError::Thread)?;
        // the thread ends by itself when nobody waits for its answer
        opened
            .recv_timeout(Duration::from(OPEN_WAIT_MAX))
            .map_err(|_late| OpenError::Slow(OPEN_WAIT_MAX))??;
        Ok(Self { queue })
    }

    /// Puts `value` on the track `name`, at `at` or now. It holds until the next one.
    ///
    /// # Errors
    ///
    /// [LogError] when the value does not fit the track; with [Mode::Record] also when the app does not take it.
    pub fn log(&self, name: &str, value: Value, at: Option<WallTime>) -> Result<(), LogError> {
        self.log_all(vec![(name, value)], at)
    }

    /// Puts each of `values` on the track of its name, all at the same time.
    ///
    /// # Errors
    ///
    /// As [Self::log]; then none of them is taken.
    pub fn log_all(&self, values: Vec<(&str, Value)>, at: Option<WallTime>) -> Result<(), LogError> {
        let new = values.into_iter().map(|(name, value)| (name, New::Value(TrackKind::State, value))).collect();
        self.queue.put(new, self.time(at))
    }

    /// Puts `samples` on the track `name`, the first taken at `at`. Without a time they go on where the last ones ended; the
    /// first of a name, and those after a pause of more than a second, end now.
    ///
    /// # Errors
    ///
    /// As [Self::log].
    pub fn log_samples(&self, name: &str, samples: Samples, at: Option<WallTime>) -> Result<(), LogError> {
        if samples.values.is_empty() {
            return Ok(());
        }
        self.queue.put(vec![(name, New::Samples(samples))], self.time(at))
    }

    /// Puts the line `text` on the track `name`, or on [LINES]. It marks a moment and does not hold.
    ///
    /// # Errors
    ///
    /// As [Self::log].
    pub fn line(&self, name: Option<&str>, text: String, at: Option<WallTime>) -> Result<(), LogError> {
        let new = New::Value(TrackKind::Points, Value::Text(text));
        self.queue.put(vec![(name.unwrap_or(LINES), new)], self.time(at))
    }

    /// `at` on the program's clock.
    fn time(&self, at: Option<WallTime>) -> Option<ww_si::Nanos<i64>> {
        at.map(|at| self.queue.clock().of_date(at))
    }

    /// How many values were dropped since the start.
    pub fn dropped(&self) -> Count<Item, u64> {
        self.queue.dropped()
    }

    /// Why values were dropped, the last time any were.
    pub fn trouble(&self) -> Option<String> {
        self.queue.trouble()
    }

    /// Whether the app takes values now.
    pub fn is_connected(&self) -> bool {
        self.queue.is_here()
    }

    /// Waits until no value waits any more, at most `limit`: whether all that did are on the timeline.
    pub fn flush(&self, limit: Millis<u32>) -> bool {
        self.queue.flush(limit)
    }

    /// Sends what waits, at most for `limit`, and ends the connection: whether all of it went. What did not is counted as
    /// dropped. Later calls are refused.
    pub fn close(&self, limit: Millis<u32>) -> bool {
        self.queue.begin_close();
        let all = self.queue.flush(limit);
        if !all {
            self.queue.end();
        }
        all
    }
}

impl Drop for OwnTracks {
    fn drop(&mut self) {
        self.queue.begin_close();
    }
}
