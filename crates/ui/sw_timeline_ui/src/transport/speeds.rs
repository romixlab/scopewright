//! The speeds of the bottom bar's menu: whole ones each way, those below real time, and one step slower.

use super::State;
use eventfull_timeline::input::keys_label;
use eventfull_view::{SlowPlay, Speed};
use exact_units::Ratio64;
use ve_theme::transport::{KeyText, SpeedEntry, SpeedList};

/// The speeds the menu offers each way up to the top speed, in times real time; the top speed joins them.
const SPEED_STEPS: [u8; 7] = [1, 2, 4, 8, 16, 32, 64];
/// Those below real time, as how many times slower each is.
const SLOW_STEPS: [u64; 11] = [
    2,
    5,
    10,
    100,
    1_000,
    10_000,
    100_000,
    1_000_000,
    10_000_000,
    100_000_000,
    1_000_000_000,
];
/// The entry that goes one step slower.
const SLOWER: &str = "Slower";
/// Why there is no slower speed.
const SLOWEST: &str = "1 ns of data per second is the slowest";
/// Why what plays has no speed below real time.
const REFUSED: &str = "what sounds here plays no slower than real time";

/// What the menu shows, and the speed of each entry.
#[derive(Debug, Clone)]
pub(super) struct Speeds {
    list: SpeedList,
    picks: Vec<Option<Speed>>,
}

impl Speeds {
    /// The speeds `state` can play at; those it cannot say why.
    pub(super) fn of(ctx: &egui::Context, state: &State) -> Self {
        let now = state.playing.unwrap_or(Speed::FORWARD);
        let refused = (state.slow == SlowPlay::Refused).then_some(REFUSED);
        let entry = |speed: Speed, group, off: Option<&str>| {
            let words = KeyText::default().off_because(off);
            let picked = speed == now;
            (SpeedEntry { text: speed.to_string(), picked, group, words }, Some(speed))
        };
        let (slower, why) = slower(now, state.slow);
        let words = KeyText::new("One step slower the same way: below real time at 1/2, 1/5, 1/10 and on, down to 1 ns of data per second")
            .key(keys_label(ctx, &["transport.slower"]).unwrap_or_default())
            .off_because(why);
        let step = SpeedEntry { text: SLOWER.to_owned(), picked: false, group: 2, words };
        let (entries, picks) = whole(state.top, false)
            .map(|speed| entry(speed, 0, None))
            .chain(whole(state.top, true).map(|speed| entry(speed, 1, None)))
            .chain([(step, slower)])
            .chain(slow().map(|speed| entry(speed, 2, refused)))
            .unzip();
        // as wide at every slow speed, and no wider than it needs at a whole one
        let slow_room = slow().filter(|_| now.whole().is_none());
        let room_for = whole(state.top, false).chain(whole(state.top, true)).chain(slow_room);
        let list = SpeedList {
            now: now.to_string(),
            lit: now != Speed::FORWARD,
            room_for: room_for.map(|speed| speed.to_string()).collect(),
            entries,
        };
        Self { list, picks }
    }

    /// What the widget shows.
    pub(super) const fn list(&self) -> &SpeedList {
        &self.list
    }

    /// The speed of the entry at `at`.
    pub(super) fn at(&self, at: usize) -> Option<Speed> {
        self.picks.get(at).copied().flatten()
    }
}

/// The speed one step below `now`, else why there is none.
fn slower(now: Speed, slow: SlowPlay) -> (Option<Speed>, Option<&'static str>) {
    match now.slower() {
        None => (None, Some(SLOWEST)),
        Some(next) if next.whole().is_none() && slow == SlowPlay::Refused => (None, Some(REFUSED)),
        next => (next, None),
    }
}

/// The whole speeds up to `top` times real time, backward where `reverse`.
fn whole(top: u8, reverse: bool) -> impl Iterator<Item = Speed> {
    let steps = SPEED_STEPS.into_iter().filter(move |&step| step < top).chain([top]);
    let speed = move |step| Speed::new(i8::try_from(step).ok()?).map(|speed| if reverse { speed.turned() } else { speed });
    steps.filter_map(speed)
}

/// The speeds below real time.
fn slow() -> impl Iterator<Item = Speed> {
    SLOW_STEPS.into_iter().filter_map(|times| Speed::of(Ratio64::new(1, times)?, false).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speeds(playing: Option<Speed>, slow: SlowPlay) -> Speeds {
        let state = State { playing, slow, top: 8, ..State::off("none") };
        Speeds::of(&egui::Context::default(), &state)
    }

    fn entry<'a>(speeds: &'a Speeds, text: &str) -> (&'a SpeedEntry, Option<Speed>) {
        let at = speeds.list.entries.iter().position(|entry| entry.text == text).expect("offered");
        (&speeds.list.entries[at], speeds.at(at))
    }

    #[test]
    fn whole_speeds_come_first_and_slower_than_real_time_after() {
        let speeds = speeds(None, SlowPlay::Plays);
        let picks: Vec<Option<i8>> = speeds.picks.iter().take(8).map(|pick| pick.and_then(Speed::whole)).collect();
        assert_eq!(picks, [1, 2, 4, 8, -1, -2, -4, -8].map(Some));
        let half = Speed::FORWARD.slower().expect("below real time");
        assert_eq!(entry(&speeds, SLOWER).1, Some(half));
        assert_eq!(entry(&speeds, &half.to_string()).1, Some(half));
        assert_eq!(speeds.picks.last().copied().flatten(), Some(Speed::SLOWEST));
        assert!(speeds.list.entries.iter().all(|entry| entry.words.off.is_none()));
        assert!(!speeds.list.lit, "real time is the usual speed");
    }

    #[test]
    fn what_plays_whole_speeds_alone_says_why_the_others_are_off() {
        let at_one = speeds(None, SlowPlay::Refused);
        let off = at_one.list.entries.iter().filter(|entry| entry.words.off.as_deref() == Some(REFUSED));
        assert_eq!(off.count(), 1 + SLOW_STEPS.len());
        let at_two = speeds(Speed::new(2), SlowPlay::Refused);
        assert_eq!(entry(&at_two, SLOWER).1, Some(Speed::FORWARD), "a whole speed is below it");
    }

    #[test]
    fn the_slowest_speed_has_none_below_it() {
        let slowest = speeds(Some(Speed::SLOWEST), SlowPlay::Plays);
        let (step, pick) = entry(&slowest, SLOWER);
        assert_eq!((step.words.off.as_deref(), pick), (Some(SLOWEST), None));
        assert!(slowest.list.lit);
        assert_eq!(slowest.list.now, Speed::SLOWEST.to_string());
    }
}
