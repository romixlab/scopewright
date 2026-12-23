//! What happens on the demo's bench, and when. The same start gives the same run.

use ww_si::Millis;

/// Something that happens to the dongle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Act {
    /// A finger presses the button.
    Press,
    /// The finger leaves it.
    Release,
    /// The signal on the header's pin H3 changes its level.
    Flip,
    /// The firmware logs a line.
    Log,
    /// The phone is taken off the plug and put back.
    Replug,
}

/// An act that comes again and again: the times between one and the next, from the first round to the last and over.
struct Beat {
    act: Act,
    next: Millis<u64>,
    gaps: &'static [Millis<u32>],
    turn: usize,
}

/// The acts of the bench, each with its beat.
pub(crate) struct Script {
    beats: [Beat; 5],
}

/// Time between two presses of the button.
const PRESSES: &[Millis<u32>] = &[Millis::new(7_300), Millis::new(11_900), Millis::new(5_600), Millis::new(14_200)];
/// Time between two changes of the pin's level.
const FLIPS: &[Millis<u32>] = &[
    Millis::new(1_700),
    Millis::new(400),
    Millis::new(2_900),
    Millis::new(800),
    Millis::new(1_300),
];
/// Time between two lines of the log.
const LINES: &[Millis<u32>] = &[Millis::new(2_100), Millis::new(3_700), Millis::new(1_000), Millis::new(4_600)];
/// Time between two times the phone is put back.
const REPLUGS: &[Millis<u32>] = &[Millis::new(47_000), Millis::new(61_000)];
/// How long the finger stays on the button: longer than the firmware's debounce.
const HOLD: Millis<u64> = Millis::new(240);
/// The first press.
const FIRST_PRESS: Millis<u64> = Millis::new(4_000);

impl Script {
    /// The bench at its start.
    pub(crate) fn new() -> Self {
        let beat = |act, next, gaps| Beat { act, next, gaps, turn: 0 };
        Self {
            beats: [
                beat(Act::Press, FIRST_PRESS, PRESSES),
                beat(Act::Release, FIRST_PRESS + HOLD, PRESSES),
                beat(Act::Flip, Millis::new(900), FLIPS),
                beat(Act::Log, Millis::new(500), LINES),
                beat(Act::Replug, Millis::new(40_000), REPLUGS),
            ],
        }
    }

    /// The next act up to `until`, and when it happens; each comes once.
    pub(crate) fn next(&mut self, until: Millis<u64>) -> Option<(Millis<u64>, Act)> {
        let beat = self.beats.iter_mut().min_by_key(|beat| beat.next).filter(|beat| beat.next <= until)?;
        let due = (beat.next, beat.act);
        let gap = beat.gaps.get(beat.turn).copied().unwrap_or(HOUR);
        beat.next += Millis::new(u64::from(gap.get()));
        beat.turn = (beat.turn + 1) % beat.gaps.len().max(1);
        Some(due)
    }
}

/// The gap of a beat without gaps.
const HOUR: Millis<u32> = Millis::new(3_600_000);

#[cfg(test)]
mod tests {
    use super::{Act, Script};
    use ww_si::Millis;

    /// The acts of the first two minutes, asked for in steps of `step` ms.
    fn acts(step: usize) -> Vec<(Millis<u64>, Act)> {
        let mut script = Script::new();
        let steps = (step..=120_000).step_by(step);
        steps
            .flat_map(|until| core::iter::from_fn(|| script.next(Millis::new(until as u64))).collect::<Vec<_>>())
            .collect()
    }

    #[test]
    fn the_run_does_not_depend_on_how_often_the_clock_is_read() {
        assert_eq!(acts(50), acts(1_000));
        assert!(acts(50).is_sorted_by_key(|(at, _)| *at));
    }

    #[test]
    fn every_press_is_followed_by_its_release() {
        let button: Vec<Act> = acts(100)
            .into_iter()
            .map(|(_, act)| act)
            .filter(|act| matches!(act, Act::Press | Act::Release))
            .collect();
        assert!(button.len() > 10);
        assert!(button.chunks(2).all(|pair| pair.first() == Some(&Act::Press)));
    }
}
