//! The queue between the threads of the program and the one that sends.

use crate::clock::Clock;
use crate::state::{Load, New, Waiting, more};
use crate::{LogError, Mode};
use core::time::Duration;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;
use tokio::sync::Notify;
use ww_si::units::Item;
use ww_si::{Count, Millis, Nanos};

/// How many numbers and texts wait for the app before a call finds the queue full: two million bytes of samples, or 13 s of 20 kHz.
pub const QUEUE_MAX: Count<Item, u64> = Count::new(262_144);

/// How long values that wait for an app that is away keep the thread after the program let go of them.
const LEAVE_WAIT_MAX: Millis<u32> = Millis::new(30_000);

/// Where the connection stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// The app takes values.
    Here,
    /// The app is gone, or refused the program's tracks: nothing goes on until it is there again.
    Away,
}

#[derive(Debug)]
struct State {
    waiting: Waiting,
    phase: Phase,
    /// When the app went away.
    left: Option<Nanos<i64>>,
    /// How many values are on their way; `None` when no call runs.
    sending: Option<Count<Item, u64>>,
    /// The queue was full: values are dropped until half of it is free, so the drops of a slow app make few gaps.
    is_choked: bool,
    /// When the program asked for the end: what waits still goes.
    closing: Option<Nanos<i64>>,
    /// Nothing goes any more.
    is_over: bool,
    /// Why values were lost, the last time any were.
    trouble: Option<String>,
}

/// The queue. Any thread puts values in; one takes them out.
#[derive(Debug)]
pub(crate) struct Queue {
    state: Mutex<State>,
    /// Told when room is made, the connection changes or the queue is empty.
    changed: Condvar,
    /// Wakes the thread that sends.
    wake: Notify,
    /// Told when nothing goes any more, whatever the thread waits for.
    over: Notify,
    clock: Clock,
    mode: Mode,
    max: Count<Item, u64>,
}

/// What the thread that sends does next.
#[derive(Debug)]
pub(crate) enum Next {
    /// Sends these.
    Send(Vec<Load>),
    /// Waits for values.
    Wait,
    /// Ends.
    End,
}

impl Queue {
    pub(crate) fn new(mode: Mode, max: Count<Item, u64>) -> Self {
        Self {
            state: Mutex::new(State {
                waiting: Waiting::default(),
                phase: Phase::Here,
                left: None,
                sending: None,
                is_choked: false,
                closing: None,
                is_over: false,
                trouble: None,
            }),
            changed: Condvar::new(),
            wake: Notify::new(),
            over: Notify::new(),
            clock: Clock::new(),
            mode,
            max,
        }
    }

    pub(crate) fn clock(&self) -> &Clock {
        &self.clock
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes `new`, each with the name of its track, at the time `given` or now: all of them or none.
    ///
    /// With [Mode::Live] it returns at once, with [Mode::Record] once there is room or the limit passed.
    pub(crate) fn put(&self, new: Vec<(&str, New)>, given: Option<Nanos<i64>>) -> Result<(), LogError> {
        let now = self.clock.now();
        let mut state = match self.mode {
            Mode::Live => self.lock(),
            Mode::Record { wait } => self.room(wait)?,
        };
        if state.closing.is_some() {
            return Err(LogError::Closed);
        }
        let mut places = Vec::with_capacity(new.len());
        for (name, new) in &new {
            let nth = state.waiting.track(name, new)?;
            given.map_or(Ok(()), |at| state.waiting.goes_after(nth, at))?;
            places.push(nth);
        }
        let kept = state.takes(self.max);
        for (nth, (_, new)) in places.into_iter().zip(new) {
            state.waiting.put(nth, new, (given, now), kept)?;
        }
        drop(state);
        self.wake.notify_one();
        Ok(())
    }

    /// Waits until the app is there and the queue has room, at most `wait`.
    fn room(&self, wait: Millis<u32>) -> Result<MutexGuard<'_, State>, LogError> {
        let until = Instant::now() + Duration::from(wait);
        let mut state = self.lock();
        loop {
            if state.closing.is_some() {
                return Err(LogError::Closed);
            }
            if let Some(why) = &state.trouble {
                return Err(LogError::Lost(why.clone()));
            }
            if state.phase == Phase::Here && state.waiting.has_room(self.max) {
                return Ok(state);
            }
            let Some(left) = until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) else {
                return Err(LogError::Waited(wait));
            };
            state = self.changed.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// What to send next. The caller tells with [Self::sent] when that is done.
    pub(crate) fn next(&self) -> Next {
        let mut state = self.lock();
        if state.is_over {
            return Next::End;
        }
        let loads = state.waiting.take();
        if !loads.is_empty() {
            state.sending = Some(loads.iter().fold(Count::new(0), |all, load| more(all, load.values())));
            return Next::Send(loads);
        }
        if state.closing.is_some() { Next::End } else { Next::Wait }
    }

    /// The loads of the last [Self::next] are sent, dropped or back in the queue.
    pub(crate) fn sent(&self) {
        self.lock().sending = None;
        self.changed.notify_all();
    }

    /// Returns when something was put in, or the program ends.
    pub(crate) async fn woken(&self) {
        self.wake.notified().await;
    }

    /// Returns when nothing goes any more.
    pub(crate) async fn ended(&self) {
        self.over.notified().await;
    }

    /// Puts back what did not reach the app; it goes first the next time.
    pub(crate) fn put_back(&self, load: Load) {
        let mut state = self.lock();
        if !state.is_over {
            state.waiting.put_back(load);
        }
    }

    /// Counts `load` as dropped, because of `why`.
    pub(crate) fn drop_load(&self, load: &Load, why: String) {
        let mut state = self.lock();
        // once it is over, all on its way was counted
        if !state.is_over {
            state.waiting.drop_load(load);
            state.trouble = Some(why);
        }
    }

    /// The app is gone: with [Mode::Live] what waits is dropped, as all that comes until [Self::back].
    pub(crate) fn away(&self, why: &str) {
        let now = self.clock.now();
        let mut state = self.lock();
        state.phase = Phase::Away;
        state.left = Some(now);
        if self.mode == Mode::Live {
            state.waiting.drop_all();
            state.trouble = Some(why.to_owned());
        }
        drop(state);
        self.changed.notify_all();
    }

    /// The app is there again, its session since `zero` on the program's clock: each track says what it misses, and a
    /// line how long the app was away.
    pub(crate) fn back(&self, zero: Nanos<i64>) {
        let now = self.clock.now();
        let mut state = self.lock();
        state.phase = Phase::Here;
        state.waiting.tell_all(zero);
        let away = state.left.take().map_or(0, |left| now.get().saturating_sub(left.get()));
        let text = format!("connected again: Scopewright was away for {} s", away.saturating_add(500_000_000) / 1_000_000_000);
        if let Err(error) = state.waiting.say(text, now)
            && self.mode == Mode::Live
        {
            // the program has a track of numbers under the name of the lines, or no name left; no value is lost, so a
            // recording goes on
            state.trouble = Some(format!("the gap has no line: {error}"));
        }
        drop(state);
        self.changed.notify_all();
    }

    /// Whether the program asked for the end.
    pub(crate) fn is_closing(&self) -> bool {
        self.lock().closing.is_some()
    }

    /// Whether nothing is worth another look for the app: the program is done, and no recorded value waits, or for too long.
    pub(crate) fn gives_up(&self) -> bool {
        let state = self.lock();
        let Some(closing) = state.closing else { return state.is_over };
        let waited = self.clock.now().get().saturating_sub(closing.get());
        let is_late = waited > i64::from(LEAVE_WAIT_MAX.get()) * 1_000_000;
        state.is_over || self.mode == Mode::Live || state.waiting.held.get() == 0 || is_late
    }

    /// How many values were dropped since the start.
    pub(crate) fn dropped(&self) -> Count<Item, u64> {
        self.lock().waiting.dropped
    }

    /// Why values were lost, the last time any were.
    pub(crate) fn trouble(&self) -> Option<String> {
        self.lock().trouble.clone()
    }

    /// Whether the app takes values now.
    pub(crate) fn is_here(&self) -> bool {
        self.lock().phase == Phase::Here
    }

    /// Waits until nothing waits any more, at most `limit`: whether all that did is on the timeline.
    pub(crate) fn flush(&self, limit: Millis<u32>) -> bool {
        self.wake.notify_one();
        let until = Instant::now() + Duration::from(limit);
        let mut state = self.lock();
        let dropped = state.waiting.dropped;
        while state.sending.is_some() || state.waiting.held.get() > 0 {
            let Some(left) = until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) else {
                return false;
            };
            state = self.changed.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        state.waiting.dropped == dropped
    }

    /// Takes no more; what waits still goes, and each track says what it misses.
    pub(crate) fn begin_close(&self) {
        let now = self.clock.now();
        let mut state = self.lock();
        if state.closing.is_none() {
            state.closing = Some(now);
            state.waiting.tell_all(Nanos::new(i64::MIN));
        }
        drop(state);
        self.changed.notify_all();
        self.wake.notify_one();
    }

    /// Ends it: what still waits or is on its way is dropped.
    pub(crate) fn end(&self) {
        let now = self.clock.now();
        let mut state = self.lock();
        state.is_over = true;
        state.closing.get_or_insert(now);
        state.phase = Phase::Away;
        state.waiting.drop_all();
        if let Some(lost) = state.sending.take() {
            state.waiting.dropped = more(state.waiting.dropped, lost);
        }
        drop(state);
        self.changed.notify_all();
        self.over.notify_one();
        self.wake.notify_one();
    }
}

impl State {
    /// Whether more is kept, not dropped.
    fn takes(&mut self, max: Count<Item, u64>) -> bool {
        if self.phase == Phase::Away {
            return false;
        }
        let half = Count::new(max.get() / 2);
        self.is_choked = !self.waiting.has_room(if self.is_choked { half } else { max });
        if self.is_choked {
            self.trouble = Some("Scopewright takes values slower than the program logs them".to_owned());
        }
        !self.is_choked
    }
}

#[cfg(test)]
mod tests {
    use super::{Next, Queue};
    use crate::state::New;
    use crate::{LINES, LogError, Mode, Value};
    use sw_capture_api::TrackKind;
    use ww_si::{Count, Millis};

    fn put(queue: &Queue, number: f64) -> Result<(), LogError> {
        queue.put(vec![("x", New::Value(TrackKind::State, Value::Number(number)))], None)
    }

    #[test]
    fn a_full_queue_drops_live_values_until_half_of_it_is_free() {
        let queue = Queue::new(Mode::Live, Count::new(4));
        for number in 0..6 {
            put(&queue, f64::from(number)).expect("a live call takes it or drops it");
        }
        assert_eq!(queue.dropped().get(), 2);
        assert!(queue.trouble().is_some());
        let Next::Send(loads) = queue.next() else { panic!("values wait") };
        assert_eq!(loads[0].pieces.len(), 4);
        put(&queue, 6.0).expect("taken");
        assert_eq!(queue.dropped().get(), 2, "there is room again");
    }

    #[test]
    fn a_recording_call_waits_for_room_and_then_fails() {
        let wait = Millis::new(10);
        let queue = Queue::new(Mode::Record { wait }, Count::new(1));
        put(&queue, 1.0).expect("there is room");
        assert_eq!(put(&queue, 2.0), Err(LogError::Waited(wait)));
        assert_eq!(queue.dropped().get(), 0, "it was refused, not dropped");
        assert!(matches!(queue.next(), Next::Send(_)));
        put(&queue, 2.0).expect("there is room again");
    }

    #[test]
    fn a_recording_call_waits_for_the_app_and_keeps_what_waited() {
        let wait = Millis::new(10);
        let queue = Queue::new(Mode::Record { wait }, Count::new(8));
        put(&queue, 1.0).expect("there is room");
        queue.away("it closed");
        assert_eq!(put(&queue, 2.0), Err(LogError::Waited(wait)));
        queue.back(ww_si::Nanos::new(0));
        put(&queue, 2.0).expect("the app is there");
        let Next::Send(loads) = queue.next() else { panic!("values wait") };
        let waited = loads.iter().find(|load| load.head.name == "x").expect("the values");
        assert_eq!(waited.pieces.len(), 2);
        assert!(loads.iter().any(|load| load.head.name == LINES), "a line tells of the gap");
    }

    #[test]
    fn live_values_are_dropped_while_the_app_is_away_and_told_when_it_is_back() {
        let queue = Queue::new(Mode::Live, Count::new(8));
        put(&queue, 1.0).expect("taken");
        queue.away("it closed");
        put(&queue, 2.0).expect("dropped");
        assert_eq!(queue.dropped().get(), 2);
        assert!(!queue.is_here());
        queue.back(ww_si::Nanos::new(0));
        let Next::Send(loads) = queue.next() else {
            panic!("the note waits")
        };
        assert_eq!(loads.len(), 2, "one on the track, one on the lines");
        assert_eq!(queue.dropped().get(), 2, "a note is no value");
    }

    #[test]
    fn a_flush_does_not_wait_longer_than_told() {
        let queue = Queue::new(Mode::Live, Count::new(8));
        assert!(queue.flush(Millis::new(1)), "nothing waits");
        put(&queue, 1.0).expect("taken");
        assert!(!queue.flush(Millis::new(10)), "nobody sends");
        assert!(matches!(queue.next(), Next::Send(_)));
        queue.end();
        assert_eq!(queue.dropped().get(), 1, "it was on its way, and nobody knows");
    }

    #[test]
    fn a_value_after_the_end_is_refused() {
        let queue = Queue::new(Mode::Live, Count::new(8));
        queue.begin_close();
        assert_eq!(put(&queue, 1.0), Err(LogError::Closed));
        assert!(matches!(queue.next(), Next::End));
    }

    #[test]
    fn a_recording_goes_on_where_the_gap_has_no_line() {
        let wait = Millis::new(0);
        let queue = Queue::new(Mode::Record { wait }, Count::new(4));
        let number = || vec![(LINES, New::Value(TrackKind::State, Value::Number(1.0)))];
        queue.put(number(), None).expect("room");
        queue.away("gone");
        queue.back(ww_si::Nanos::new(0));
        assert_eq!(queue.put(number(), None), Ok(()), "no value was lost");
        assert_eq!(queue.trouble(), None);
    }
}
