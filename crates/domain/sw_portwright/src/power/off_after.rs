//! The time after which the plug goes off by itself, `plug.vbus_off_after` (PWR-1), counted down here.
//!
//! The dongle counts, and says the time left only when it is set, renewed or over. An observer that joins later can get
//! an older value again, so the time that passed is counted from when the dongle took the value, on the dongle's clock.
//! [Countdown] follows that clock with the newest reading of the meter, which comes twice a second.

use core::time::Duration;
use sw_tree::typed::Value;
use wire_weaver::call::Error;
use ww_si::units::Item;
use ww_si::{Count, Millis, Second};

/// How far a value may be from what the last one counts down to and still be the same countdown said again.
const SAME_WITHIN: Duration = Duration::from_millis(50);

/// How much older than the dongle's clock as it is known a value may come: later on its way, not from another clock.
const LATE_MAX: Duration = Duration::from_millis(1_000);

/// One value of the property.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Said {
    /// The time left; `None` for never.
    left: Option<Millis<u32>>,
    /// When the dongle took it, since its start, where it says so.
    at: Option<Duration>,
    /// Which value it is, so that the same one said anew is a new one.
    number: Count<Item, u32>,
}

impl Said {
    /// Whether `next` is this countdown, said again later.
    fn goes_on_as(&self, next: &Self) -> bool {
        let (Some(left), Some(next_left)) = (self.left, next.left) else {
            return false;
        };
        let (Some(at), Some(next_at)) = (self.at, next.at) else {
            return false;
        };
        let expected = duration(left).saturating_sub(next_at.saturating_sub(at));
        expected.abs_diff(duration(next_left)) <= SAME_WITHIN
    }
}

/// What the dongle last said of the time after which the plug goes off.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OffAfter {
    said: Option<Said>,
    /// The time that was set, in whole seconds.
    set: Option<Millis<u32>>,
    /// The dongle's clock at its newest value, since its start.
    newest: Option<Duration>,
}

impl OffAfter {
    /// Learns that the dongle took a value at `at`, on its clock.
    pub(super) fn beat(&mut self, at: Option<Second>) {
        self.newest = at.and_then(since_start).or(self.newest);
    }

    /// Takes a value of `plug.vbus_off_after`.
    pub(super) fn take(&mut self, value: &Value) -> Result<(), Error> {
        let left = value.read()?;
        let at = value.at.and_then(since_start);
        let number = self.said.map_or(0, |said| said.number.get().wrapping_add(1));
        let said = Said { left, at, number: Count::new(number) };
        if !self.said.is_some_and(|known| known.goes_on_as(&said)) {
            self.set = left.map(as_set);
        }
        self.newest = self.newest.max(at);
        self.said = Some(said);
        Ok(())
    }

    /// Whether the dongle has said it.
    pub fn is_read(&self) -> bool {
        self.said.is_some()
    }

    /// The time that was set, which a renewal sets again; `None` while none runs. Where the countdown ran before the
    /// dongle was first asked, it is what was left then.
    pub fn set(&self) -> Option<Millis<u32>> {
        self.set
    }
}

/// The dongle's clock, as one of its values told it.
#[derive(Debug, Clone, Copy)]
struct Clock {
    /// The time on the dongle's clock.
    device: Duration,
    /// The time on the window's clock when it was read.
    window: Duration,
}

impl Clock {
    /// The dongle's time when the window's clock says `now`.
    fn at(&self, now: Duration) -> Duration {
        self.device.saturating_add(now.saturating_sub(self.window))
    }
}

/// Counts an [OffAfter] down on the clock of a window.
#[derive(Debug, Clone, Default)]
pub struct Countdown {
    clock: Option<Clock>,
    /// The newest time of the dongle that `clock` has seen.
    newest: Option<Duration>,
    /// The last value, and when it was first seen: for a dongle that does not say when it took one.
    came: Option<(Said, Duration)>,
}

impl Countdown {
    /// The time left when the window's clock says `now`; `None` while no countdown runs. At its end it stays at zero
    /// until the dongle says that the plug is off.
    pub fn left(&mut self, off_after: &OffAfter, now: Duration) -> Option<Duration> {
        self.follow(off_after.newest, now);
        let said = off_after.said?;
        let came = match self.came {
            Some((known, came)) if known == said => came,
            _ => now,
        };
        self.came = Some((said, came));
        let passed = match (said.at, self.clock) {
            (Some(at), Some(clock)) => clock.at(now).saturating_sub(at),
            _ => now.saturating_sub(came),
        };
        Some(duration(said.left?).saturating_sub(passed))
    }

    /// Sets the dongle's clock by its `newest` time, which came by `now`. One that is a little behind the clock was only
    /// longer on its way; one far behind is of a dongle that started again.
    fn follow(&mut self, newest: Option<Duration>, now: Duration) {
        if newest == self.newest {
            return;
        }
        self.newest = newest;
        let Some(newest) = newest else { return };
        let behind = self.clock.map(|clock| clock.at(now).saturating_sub(newest));
        if !behind.is_some_and(|behind| !behind.is_zero() && behind <= LATE_MAX) {
            self.clock = Some(Clock { device: newest, window: now });
        }
    }
}

/// `left` as a clock shows it, a started second as a whole one: `0:09`, `4:32`, `1:00:00`.
pub fn clock_text(left: Duration) -> String {
    let whole = rounded_up(left).as_secs();
    let (rest, second) = (whole / 60, whole % 60);
    let (hour, minute) = (rest / 60, rest % 60);
    if hour > 0 {
        format!("{hour}:{minute:02}:{second:02}")
    } else {
        format!("{minute}:{second:02}")
    }
}

/// How long [clock_text] of `left` stays as it is; `None` at zero, where it stays for good.
pub fn next_change(left: Duration) -> Option<Duration> {
    let next = rounded_up(left).checked_sub(Duration::from_secs(1))?;
    Some(left.saturating_sub(next))
}

/// `left` in whole seconds, a started one counted.
fn rounded_up(left: Duration) -> Duration {
    Duration::from_secs(left.as_secs().saturating_add(u64::from(left.subsec_nanos() > 0)))
}

/// `time` in the type of the clocks.
pub fn duration(time: Millis<u32>) -> Duration {
    Duration::from_millis(time.get().into())
}

/// `left` in whole seconds, a started one counted: the dongle says a time a few milliseconds after it was set.
fn as_set(left: Millis<u32>) -> Millis<u32> {
    Millis::new(left.get().div_ceil(1_000).saturating_mul(1_000))
}

/// The time `at` of the dongle's clock; `None` for one that is no time since a start.
fn since_start(at: Second) -> Option<Duration> {
    Duration::try_from_secs_f64(at.to_f64()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    fn secs(secs: u64) -> Duration {
        Duration::from_secs(secs)
    }

    /// The dongle says at `at` seconds of its clock that `left` is left.
    fn say(off_after: &mut OffAfter, at: Option<f64>, left: Option<u32>) {
        let value = Value::of("plug.vbus_off_after", at.map(Second::base), &left.map(Millis::<u32>::new));
        off_after.take(&value.expect("a value")).expect("a value of the right type");
    }

    #[test]
    fn it_counts_down_on_the_clock_of_the_window() {
        let (mut off_after, mut countdown) = (OffAfter::default(), Countdown::default());
        assert_eq!(countdown.left(&off_after, secs(10)), None);
        assert!(!off_after.is_read());
        say(&mut off_after, Some(100.0), Some(300_000));
        assert_eq!(countdown.left(&off_after, secs(10)), Some(secs(300)));
        assert_eq!(countdown.left(&off_after, secs(38)), Some(secs(272)));
        assert_eq!(countdown.left(&off_after, secs(900)), Some(Duration::ZERO), "it waits at zero for the dongle");
        say(&mut off_after, Some(400.0), None);
        assert_eq!(countdown.left(&off_after, secs(901)), None);
        assert!(off_after.is_read() && off_after.set().is_none());
    }

    #[test]
    fn a_value_said_long_ago_has_run_on() {
        let (mut off_after, mut countdown) = (OffAfter::default(), Countdown::default());
        say(&mut off_after, Some(100.0), Some(300_000));
        off_after.beat(Some(Second::base(220.0)));
        assert_eq!(countdown.left(&off_after, secs(5)), Some(secs(180)), "two minutes passed on the dongle");
        assert_eq!(off_after.set(), Some(Millis::new(300_000)));
    }

    #[test]
    fn a_reading_that_was_late_moves_nothing() {
        let (mut off_after, mut countdown) = (OffAfter::default(), Countdown::default());
        say(&mut off_after, Some(100.0), Some(300_000));
        assert_eq!(countdown.left(&off_after, secs(10)), Some(secs(300)));
        off_after.beat(Some(Second::base(100.5)));
        assert_eq!(countdown.left(&off_after, secs(11)), Some(secs(299)), "it does not jump back");
        off_after.beat(Some(Second::base(103.0)));
        assert_eq!(countdown.left(&off_after, secs(12)), Some(secs(297)), "the dongle's clock is ahead");
    }

    #[test]
    fn a_dongle_that_started_again_has_its_own_clock() {
        let (mut off_after, mut countdown) = (OffAfter::default(), Countdown::default());
        off_after.beat(Some(Second::base(5_000.0)));
        assert_eq!(countdown.left(&off_after, secs(10)), None);
        off_after.beat(Some(Second::base(2.0)));
        say(&mut off_after, Some(2.0), Some(60_000));
        assert_eq!(countdown.left(&off_after, secs(20)), Some(secs(60)));
    }

    #[test]
    fn a_dongle_that_says_no_time_counts_from_when_it_came() {
        let (mut off_after, mut countdown) = (OffAfter::default(), Countdown::default());
        say(&mut off_after, None, Some(60_000));
        assert_eq!(countdown.left(&off_after, secs(10)), Some(secs(60)));
        assert_eq!(countdown.left(&off_after, secs(30)), Some(secs(40)));
        say(&mut off_after, None, Some(60_000));
        assert_eq!(countdown.left(&off_after, secs(31)), Some(secs(60)), "the same time said anew is a renewal");
    }

    #[test]
    fn the_time_that_was_set_outlives_a_repeat_and_not_a_new_one() {
        let mut off_after = OffAfter::default();
        say(&mut off_after, Some(100.0), Some(299_998));
        assert_eq!(off_after.set(), Some(Millis::new(300_000)), "a whole second was set");
        say(&mut off_after, Some(160.0), Some(239_998));
        assert_eq!(off_after.set(), Some(Millis::new(300_000)), "the same countdown");
        say(&mut off_after, Some(161.0), Some(60_000));
        assert_eq!(off_after.set(), Some(Millis::new(60_000)), "a shorter one was set");
    }

    #[test]
    fn a_clock_shows_a_started_second() {
        let shown = [
            (0, "0:00"),
            (1, "0:01"),
            (8_001, "0:09"),
            (272_000, "4:32"),
            (3_600_000, "1:00:00"),
            (86_400_000, "24:00:00"),
        ];
        for (millis, text) in shown {
            assert_eq!(clock_text(Duration::from_millis(millis)), text);
        }
        assert_eq!(next_change(Duration::from_millis(8_001)), Some(Duration::from_millis(1)));
        assert_eq!(next_change(secs(9)), Some(SECOND));
        assert_eq!(next_change(Duration::ZERO), None);
    }
}
