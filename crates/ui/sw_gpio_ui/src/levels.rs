//! The levels of a bank on their way to the live values.

use crate::rows::item_name;
use egui::Context;
use std::collections::BTreeMap;
use sw_capture::Tick;
use sw_device_panels::DevicePanel;
use sw_gpio::bank::{Bank, PinIndex, Reading};
use sw_live::{Feeder, OwnValue};
use ve_device::State;

/// The longest time between two frames of a panel in view, 1 s: it is drawn as often as its levels are read, and more often
/// while a lane moves.
const UNSEEN_MAX: Tick = Tick(1_000_000_000);

/// What the live values were given of one pin.
#[derive(Default)]
struct Given {
    /// The newest reading seen, which is not given again.
    last: Option<Reading>,
    /// Whether its value goes on: a level was given, and no gap since.
    goes_on: bool,
}

/// A frame that drew the panel.
#[derive(Clone, Copy)]
struct Drawn {
    /// Its number in its window: one that is not the next tells of frames without the panel.
    frame: u64,
    /// When it was, on the session's clock.
    at: Tick,
}

impl Drawn {
    /// Whether it is known when what came between this frame and `next` did: the panel was in view, and a reading wakes its
    /// window. A window that nobody sees may draw no frame at all, so a long time without one is not known either.
    fn leads_to(self, next: Self) -> bool {
        let is_next = self.frame == next.frame || self.frame.checked_add(1) == Some(next.frame);
        is_next && next.at.0.saturating_sub(self.at.0) <= UNSEEN_MAX.0
    }
}

/// The levels of a bank on their way to the live values: each reading once, and a gap where a pin has no level or nobody
/// knows when it was read.
#[derive(Default)]
pub(crate) struct Levels {
    given: BTreeMap<PinIndex, Given>,
    /// The last frame.
    drawn: Option<Drawn>,
}

impl Levels {
    /// Gives the live values what `device` read since the last frame, before the rows are drawn in the window of `ctx`. A
    /// device says no time with a level, so a reading stands at its arrival. A lost link is a gap of the feeder's own.
    pub fn give(&mut self, ctx: &Context, device: &DevicePanel<Bank>) {
        let now = Drawn {
            frame: ctx.cumulative_frame_nr(),
            at: Tick(device.lanes().commands().now().raw()),
        };
        let path = device.place().path.as_str();
        if device.state() != State::Ready {
            return self.skip(device.model(), now);
        }
        let Some(mut feeder) = device.feeder() else { return };
        let failed = |at| device.missing(&item_name(path, at, "input_level")).is_some();
        self.take((path, device.model()), failed, now, &mut feeder);
    }

    /// Passes over what `bank` read, in the frame `now` without a link: it is old once the link is back.
    fn skip(&mut self, bank: &Bank, now: Drawn) {
        self.drawn = Some(now);
        for (at, pin) in &bank.pins {
            self.given.insert(*at, Given { last: pin.reading().cloned(), goes_on: false });
        }
    }

    /// Gives `feeder` what is new in the bank at `path` in the frame `now`; `failed` says whether the last reading of a pin
    /// did. What came while the panel was not drawn has no known time: a gap from the frame before stands there, up to the
    /// next reading.
    fn take(&mut self, (path, bank): (&str, &Bank), failed: impl Fn(PinIndex) -> bool, now: Drawn, feeder: &mut Feeder) {
        let last = self.drawn.replace(now).filter(|last| !last.leads_to(now));
        // a level given in that frame stays
        let unseen = last.map(|last| Tick(last.at.0.saturating_add(1)));
        // another firmware may have other pins
        self.given.retain(|at, _| bank.pins.contains_key(at));
        for (at, pin) in &bank.pins {
            let given = self.given.entry(*at).or_default();
            let level = pin.level().filter(|_| unseen.is_none() && !failed(*at));
            let is_new = given.last.as_ref() != pin.reading();
            if is_new {
                given.last = pin.reading().cloned();
            }
            match level {
                Some(level) if is_new => {
                    feeder.put(&item_name(path, *at, "level"), OwnValue::Level(level.is_high()), now.at);
                    given.goes_on = true;
                }
                None if given.goes_on => {
                    feeder.miss(&item_name(path, *at, "level"), unseen.unwrap_or(now.at));
                    given.goes_on = false;
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Bank, Drawn, Feeder, Levels, PinIndex, Tick};
    use sw_capture::TickSpan;
    use sw_live::{Live, LiveItem};
    use sw_session_clock::SessionClock;
    use sw_tree::live::Model as _;
    use sw_tree::typed::Value;
    use ww_gpio::{Level, Mode};
    use ww_si::{Count, Millis};

    const PATH: &str = "gpio[1]";
    const ROLE: &str = "portwright0";

    /// The third pin of a bank whose levels go to live values of their own, at the times a test says.
    struct Bench {
        live: Live,
        feeder: Feeder,
        bank: Bank,
        levels: Levels,
        /// The number of the window's last frame.
        frames: u64,
    }

    impl Bench {
        /// The pin is an input, not read yet.
        fn new() -> Self {
            let live = Live::new(Count::new(1 << 20), SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
            let feeder = live.follow(ROLE, Millis::new(500));
            let mut bench = Self {
                live,
                feeder,
                bank: Bank::default(),
                levels: Levels::default(),
                frames: 0,
            };
            bench.set(Mode::Input);
            bench
        }

        fn set(&mut self, mode: Mode) {
            let value = Value::of("gpio[1].pin[3].mode", None, &mode).expect("a mode encodes");
            self.bank.take(&value).expect("a mode");
        }

        /// A round finds `level`, and it comes at `at`.
        fn read(&mut self, level: Level, at: Tick) {
            let value = Value::of("gpio[1].pin[3].input_level", None, &level).expect("a level encodes");
            self.bank.take(&value).expect("a level");
            self.frame(at);
        }

        /// The window's next frame, which draws the panel at `at`.
        fn next(&mut self, at: Tick) -> Drawn {
            self.frames += 1;
            Drawn { frame: self.frames, at }
        }

        /// A frame at `at`; without a reading before it, nothing came.
        fn frame(&mut self, at: Tick) {
            let now = self.next(at);
            self.levels.take((PATH, &self.bank), |_| false, now, &mut self.feeder);
        }

        /// A frame at `at` after the reading of the pin failed.
        fn fail(&mut self, at: Tick) {
            let now = self.next(at);
            self.levels.take((PATH, &self.bank), |pin: PinIndex| pin.get() == 3, now, &mut self.feeder);
        }

        /// A frame at `at` while the link is down.
        fn unlinked(&mut self, at: Tick) {
            let now = self.next(at);
            self.levels.skip(&self.bank, now);
        }

        /// The window draws `count` frames without the panel: another tab lies over it.
        fn hide(&mut self, count: u64) {
            self.frames += count;
        }

        /// The times and the bytes of the levels on the pin's track, and its gaps.
        fn track(&self) -> (Vec<(Tick, Vec<u8>)>, Vec<TickSpan>) {
            let lane = self.live.track(&item()).expect("the pin has a track");
            let (run, store) = (lane.run.expect("the lane names its run"), self.live.captures().store());
            let snapshot = store.snapshot().expect("the store reads");
            let track = snapshot.runs.get(&run).and_then(|run| run.tracks.get(&lane.track)).expect("the track is there");
            let read = track.items(None, store.cache()).expect("the track reads");
            let items = read.items.iter().map(|item| (Tick(item.start), item.payload.to_vec())).collect();
            (items, store.gaps(run, lane.track))
        }

        /// The level known at `at`, as the track encodes it; `None` before the first one and in a gap. A level equal to the
        /// one before it is no item of its own: that one goes on, after a gap too.
        fn known(&self, at: Tick) -> Option<Vec<u8>> {
            let (items, gaps) = self.track();
            let lane = self.live.track(&item()).expect("the pin has a track");
            let store = self.live.captures().store();
            let open = store.open_gap(lane.run.expect("the lane names its run"), lane.track);
            if gaps.iter().any(|gap| gap.start() <= at && at < gap.end()) || open.is_some_and(|from| from <= at) {
                return None;
            }
            items.into_iter().rev().find(|(from, _)| *from <= at).map(|(_, level)| level)
        }

        /// When the panel was last drawn, in milliseconds; 0 before that.
        fn drawn_at(&self) -> i64 {
            self.levels.drawn.map_or(0, |last| last.at.0 / 1_000_000)
        }

        fn times(&self) -> Vec<Tick> {
            self.track().0.into_iter().map(|(at, _)| at).collect()
        }
    }

    /// The level of the pin in the live values.
    fn item() -> LiveItem {
        LiveItem { role: ROLE.to_owned(), name: "gpio[1].pin[3].level".to_owned() }
    }

    /// `ms` after the session's start.
    fn at(ms: i64) -> Tick {
        Tick(ms * 1_000_000)
    }

    #[test]
    fn each_reading_is_given_once_at_its_arrival_a_late_round_included() {
        let mut bench = Bench::new();
        let arrivals = [at(500), at(1_000), at(2_900), at(3_400)];
        // the track notes changes alone, so each round finds another level
        let levels = [Level::High, Level::Low, Level::High, Level::Low];
        for (arrival, level) in arrivals.into_iter().zip(levels) {
            // the panel is in view and drawn while it waits
            while bench.drawn_at() + 100 < arrival.0 / 1_000_000 {
                bench.frame(at(bench.drawn_at() + 100));
            }
            bench.read(level, arrival);
        }
        assert_eq!(bench.times(), arrivals, "a frame without a reading gives nothing");
    }

    #[test]
    fn a_level_that_never_changes_is_one_line_from_its_first_reading() {
        let mut bench = Bench::new();
        bench.frame(at(100));
        for round in 1..=4 {
            bench.read(Level::High, at(500 * round));
        }
        let (items, gaps) = bench.track();
        assert_eq!(items.first().map(|(at, _)| *at), Some(at(500)), "nothing before it");
        assert!(items.iter().all(|(_, level)| *level == items[0].1), "one level: {items:?}");
        assert!(gaps.is_empty(), "no gap: {gaps:?}");
    }

    #[test]
    fn a_high_and_a_low_are_two_levels() {
        let mut bench = Bench::new();
        bench.read(Level::High, at(500));
        bench.read(Level::Low, at(1_000));
        let (items, _) = bench.track();
        assert_eq!(items.len(), 2);
        assert_ne!(items[0].1, items[1].1);
    }

    #[test]
    fn a_pin_switched_off_and_on_again_has_a_gap() {
        let mut bench = Bench::new();
        bench.read(Level::High, at(500));
        bench.set(Mode::Analog);
        bench.read(Level::Low, at(1_000));
        bench.read(Level::Low, at(1_500));
        bench.set(Mode::Input);
        bench.frame(at(1_600));
        bench.read(Level::High, at(2_000));
        // a reading of a pin that is off is no level, also not later
        assert_known_around(&bench, (at(1_000), at(2_000)));
    }

    #[test]
    fn a_reading_that_failed_leaves_a_gap_until_the_next_one() {
        let mut bench = Bench::new();
        bench.read(Level::High, at(500));
        bench.fail(at(1_000));
        bench.fail(at(1_500));
        bench.read(Level::High, at(2_000));
        assert_known_around(&bench, (at(1_000), at(2_000)));
    }

    #[test]
    fn a_level_that_came_while_the_panel_was_hidden_gets_no_time() {
        let mut bench = Bench::new();
        bench.read(Level::High, at(500));
        bench.frame(at(600));
        bench.hide(5);
        bench.read(Level::Low, at(900));
        bench.frame(at(1_000));
        bench.read(Level::Low, at(1_400));
        let (_, gaps) = bench.track();
        assert_eq!(bench.times(), [at(500), at(1_400)], "the one that came unseen is not given, also not later");
        assert_has_gap(&gaps, (at(600), at(1_400)));
    }

    #[test]
    fn a_window_that_drew_nothing_for_long_knows_no_arrival() {
        let mut bench = Bench::new();
        bench.read(Level::High, at(500));
        bench.read(Level::High, at(60_000));
        bench.read(Level::High, at(60_500));
        assert_known_around(&bench, (Tick(at(500).0 + 1), at(60_500)));
    }

    #[test]
    fn a_level_from_before_the_link_was_lost_is_not_given_after_it() {
        let mut bench = Bench::new();
        bench.read(Level::High, at(500));
        let last = Value::of("gpio[1].pin[3].input_level", None, &Level::Low).expect("a level encodes");
        bench.bank.take(&last).expect("a level");
        bench.unlinked(at(1_000));
        bench.frame(at(1_500));
        bench.read(Level::High, at(2_000));
        assert_eq!(bench.times(), [at(500)], "the low that came with the loss is on no track");
        assert_eq!(bench.known(at(2_000)), bench.known(at(500)));
    }

    /// The same level is known before `from` and from `to` on, and nothing between them.
    fn assert_known_around(bench: &Bench, (from, to): (Tick, Tick)) {
        let level = bench.known(at(500));
        assert!(level.is_some(), "the first reading is known");
        assert_eq!(bench.known(Tick(from.0 - 1)), level, "it goes on until then");
        for unknown in [from, Tick(from.0 + (to.0 - from.0) / 2), Tick(to.0 - 1)] {
            assert_eq!(bench.known(unknown), None, "nothing is known at {unknown:?}");
        }
        assert_eq!(bench.known(to), level);
        assert_has_gap(&bench.track().1, (from, to));
    }

    /// One gap covers the time between `from` and `to` and does not reach past `to`.
    fn assert_has_gap(gaps: &[TickSpan], (from, to): (Tick, Tick)) {
        let [gap] = gaps else { panic!("one gap, not {gaps:?}") };
        assert!(gap.start() <= Tick(from.0 + 1), "it starts late: {gap:?}");
        assert!(gap.end() > from, "it ends early: {gap:?}");
        assert!(gap.end() <= to, "it covers the next reading: {gap:?}");
    }
}
