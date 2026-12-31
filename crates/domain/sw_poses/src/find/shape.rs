//! Whether a number went there and back, and how far, told from its own noise.

use sw_api_types::{SessionTime, TimeRange};
use sw_poses_api::OtherWhy;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// The range is looked at in this many even steps, so that a fast track and a slow one are judged alike.
const STEPS: usize = 256;
/// Fewer samples than this show no move.
const SAMPLES_MIN: Count<Item, u8> = Count::new(8);
/// A move is at least this many times larger than the scatter of the number.
const OVER_NOISE_MIN: f64 = 8.0;
/// A move is at least this many times larger than all the number did while nothing moved.
const OVER_STILL_MIN: f64 = 3.0;
/// A move is made of at least this many of the smallest steps of the number: a switch has one.
const LEAST_STEPS: f64 = 3.0;
/// The share of the way it turns back by before that counts as a turn.
const TURN_BACK: f64 = 0.2;
/// Most turns of a move there and back: one far out, one where the hand overshoots at the end.
const TURNS_MAX: usize = 2;
/// The largest share of the way that it goes to the other side.
const OTHER_SIDE_MAX: f64 = 0.35;
/// The largest share of the way that is missing at the end.
const NOT_BACK_MAX: f64 = 0.3;
/// The scatter of a normal distribution over its median deviation.
const OF_MEDIAN: f64 = 1.4826;

/// What a number did during the move.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Shape {
    /// Nothing that stands out of its noise.
    Still,
    /// It changed, and not as a joint does.
    Other(OtherWhy),
    /// It went to one side and came back.
    There(Way),
}

/// A way there and back.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Way {
    /// The number before the move.
    pub(super) from: f64,
    /// The number farthest from it.
    pub(super) to: f64,
    /// When it was there.
    pub(super) far_at: SessionTime,
    /// How many times larger than its noise the way is; `None` without noise.
    pub(super) over_noise: Option<f64>,
}

/// How a number scatters on its own.
#[derive(Debug, Clone, Copy)]
struct Noise {
    /// The scatter of one sample.
    scatter: f64,
    /// The smallest step between two samples; 0 where all are equal.
    least_step: f64,
    /// All it did while nothing moved; 0 where that is not known.
    still_span: f64,
}

impl Noise {
    fn of(samples: &[(SessionTime, f64)], still: &[(SessionTime, f64)]) -> Self {
        let own = scatter(samples);
        let steps = samples.windows(2).filter_map(|pair| Some((pair.last()?.1 - pair.first()?.1).abs()));
        let least = steps.filter(|step| *step > 0.0).fold(f64::INFINITY, f64::min);
        let (low, high) = span(still.iter().map(|(_, number)| *number));
        Self {
            scatter: own.max(scatter(still)),
            least_step: if least.is_finite() { least } else { 0.0 },
            still_span: if low <= high { high - low } else { 0.0 },
        }
    }

    /// How far from a level a sample at that level may be by its noise.
    fn level_band(&self) -> f64 {
        4.0 * self.scatter
    }

    /// The same, for a number that goes in steps.
    fn band(&self) -> f64 {
        self.level_band().max(self.least_step)
    }

    fn is_move(&self, way: f64) -> bool {
        let least = (OVER_NOISE_MIN * self.scatter).max(OVER_STILL_MIN * self.still_span);
        // a hair below, for steps that are not exact in binary
        way > 0.0 && way >= least && way >= LEAST_STEPS * self.least_step * 0.999
    }
}

/// The scatter of samples around a smooth line: from how far each is from the middle of its neighbours, so that a move does not
/// count as noise.
fn scatter(samples: &[(SessionTime, f64)]) -> f64 {
    let bends = samples.windows(3).filter_map(|three| {
        let [(_, before), (_, own), (_, after)] = three else { return None };
        Some((before - 2.0 * own + after).abs())
    });
    let mut bends: Vec<f64> = bends.collect();
    bends.sort_by(f64::total_cmp);
    let middle = bends.get(bends.len() / 2).copied().unwrap_or(0.0);
    middle * OF_MEDIAN / 6.0_f64.sqrt()
}

/// The least and the most of `numbers`; the least above the most where there are none.
fn span(numbers: impl Iterator<Item = f64>) -> (f64, f64) {
    numbers.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), number| (low.min(number), high.max(number)))
}

/// What the number of `samples` did in `range`, where `still` are its samples of a time in which nothing moved.
pub(super) fn shape(samples: &[(SessionTime, f64)], still: &[(SessionTime, f64)], range: TimeRange) -> Shape {
    if samples.len() < usize::from(SAMPLES_MIN.get()) {
        return Shape::Still;
    }
    let noise = Noise::of(samples, still);
    let levels = levels(samples, range);
    let from = level(levels.iter(), noise.level_band());
    let back = level(levels.iter().rev(), noise.level_band());
    let (low, high) = span(levels.iter().copied());
    let (up, down) = (high - from, from - low);
    let is_up = up >= down;
    let (way, other) = if is_up { (up, down) } else { (down, up) };
    if !noise.is_move(way) {
        return Shape::Still;
    }
    let hold = (TURN_BACK * way).max(noise.band());
    if other > (OTHER_SIDE_MAX * way).max(noise.band()) || turns(&levels, hold) > TURNS_MAX {
        return Shape::Other(OtherWhy::BothWays);
    }
    if (back - from).abs() > (NOT_BACK_MAX * way).max(noise.band()) {
        return Shape::Other(OtherWhy::StayedAway);
    }
    let edge = if is_up { high } else { low };
    let far = levels.iter().position(|number| *number == edge).unwrap_or_default();
    let to = around(&levels, (far, edge), noise.level_band());
    let way = (to - from).abs();
    Shape::There(Way {
        from,
        to,
        far_at: step_at(range, far),
        over_noise: (noise.scatter > 0.0).then(|| way / noise.scatter),
    })
}

/// The level around the step `far`, the farthest: the middle of the steps on both sides that stay within `band` of its number
/// `edge`. One step alone is the farthest by its noise.
fn around(levels: &[f64], (far, edge): (usize, f64), band: f64) -> f64 {
    let (before, after) = levels.split_at(far);
    let near = |number: &&f64| (**number - edge).abs() <= band;
    let held = before.iter().rev().take_while(near).chain(after.iter().take_while(near));
    let (sum, count) = held.fold((0.0, 0.0), |(sum, count), number| (sum + number, count + 1.0));
    if count > 0.0 { sum / count } else { edge }
}

/// When the step `nth` of `range` begins.
fn step_at(range: TimeRange, nth: usize) -> SessionTime {
    let (start, end) = (range.start.raw(), range.end.raw());
    let whole = i128::from(end) - i128::from(start);
    let into = whole * i128::try_from(nth).unwrap_or_default() / STEPS as i128;
    SessionTime::new(Nanos::new(start.saturating_add(i64::try_from(into).unwrap_or(i64::MAX))))
}

/// The number over each step of `range`: the middle of its samples there, or the last one before.
fn levels(samples: &[(SessionTime, f64)], range: TimeRange) -> Vec<f64> {
    let mut rest = samples.iter().peekable();
    let mut last = samples.first().map_or(0.0, |(_, number)| *number);
    let mut levels = Vec::with_capacity(STEPS);
    for nth in 1..=STEPS {
        let end = step_at(range, nth);
        let (mut sum, mut count) = (0.0, 0.0);
        while let Some((_, number)) = rest.next_if(|(at, _)| *at < end || nth == STEPS) {
            sum += number;
            count += 1.0;
            last = *number;
        }
        levels.push(if count > 0.0 { sum / count } else { last });
    }
    levels
}

/// The level that `numbers` begin at: the middle of those that stay within `band` of the first.
fn level<'n>(numbers: impl Iterator<Item = &'n f64>, band: f64) -> f64 {
    let mut numbers = numbers.copied();
    let Some(first) = numbers.next() else { return 0.0 };
    let (sum, count) = numbers
        .take_while(|number| (number - first).abs() <= band)
        .fold((first, 1.0), |(sum, count), number| (sum + number, count + 1.0));
    sum / count
}

/// How often the way turns back by more than `hold`.
fn turns(levels: &[f64], hold: f64) -> usize {
    let Some(first) = levels.first().copied() else { return 0 };
    let (mut low, mut high) = (first, first);
    let mut goes_up = None;
    let mut turns = 0;
    for number in levels.iter().copied() {
        low = low.min(number);
        high = high.max(number);
        let is_up = goes_up != Some(true) && number > low + hold;
        let is_down = goes_up != Some(false) && number < high - hold;
        if is_up || is_down {
            turns += usize::from(goes_up.is_some());
            goes_up = Some(is_up);
            // the way back is measured from the farthest of this way
            (low, high) = (number, number);
        }
    }
    turns
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: i64 = 1_000_000_000;

    fn at(second: f64) -> SessionTime {
        #[expect(clippy::cast_possible_truncation, reason = "some seconds in nanoseconds")]
        SessionTime::new(Nanos::new((second * 1e9) as i64))
    }

    fn ten_seconds() -> TimeRange {
        TimeRange::new(at(0.0), at(10.0)).unwrap()
    }

    /// 1,000 samples of `number` over ten seconds.
    fn told(number: impl Fn(f64) -> f64) -> Vec<(SessionTime, f64)> {
        let seconds = (0..1_000).map(|nth| f64::from(nth) / 100.0);
        seconds.map(|second| (at(second), number(second))).collect()
    }

    /// 0 for two seconds, up to 1 in two, held for two, back in two, 0 again.
    fn there_and_back(second: f64) -> f64 {
        ((second - 2.0) / 2.0).clamp(0.0, 1.0) - ((second - 6.0) / 2.0).clamp(0.0, 1.0)
    }

    /// A made-up noise of -1 to 1, the same in each run.
    fn hiss(second: f64) -> f64 {
        let wild = (second * 7_919.0).sin() * 43_758.545;
        2.0 * (wild - wild.floor()) - 1.0
    }

    fn way(shape: Shape) -> Way {
        match shape {
            Shape::There(way) => way,
            other => panic!("no way there and back: {other:?}"),
        }
    }

    #[test]
    fn a_way_there_and_back_is_measured() {
        let found = way(shape(&told(|second| 5.0 - 40.0 * there_and_back(second)), &[], ten_seconds()));
        assert!((found.from - 5.0).abs() < 1e-9, "it began at {}", found.from);
        assert!((found.to + 35.0).abs() < 0.2, "it went to {}", found.to);
        let far = found.far_at.raw();
        assert!((3 * SECOND..=6 * SECOND + SECOND / 10).contains(&far), "it was there at {far}");
        assert_eq!(found.over_noise, None, "it has no noise");
    }

    #[test]
    fn a_way_is_found_in_noise() {
        let found = way(shape(&told(|second| there_and_back(second) + 0.04 * hiss(second)), &[], ten_seconds()));
        assert!((found.to - found.from - 1.0).abs() < 0.05, "from {} to {}", found.from, found.to);
        assert!(found.over_noise.is_some_and(|times| times > 20.0), "{:?}", found.over_noise);
    }

    #[test]
    fn noise_and_a_switch_are_no_move() {
        assert_eq!(shape(&told(hiss), &[], ten_seconds()), Shape::Still);
        assert_eq!(shape(&told(|_| 3.0), &[], ten_seconds()), Shape::Still);
        let switch = told(|second| if (3.0..6.0).contains(&second) { 1.0 } else { 0.0 });
        assert_eq!(shape(&switch, &[], ten_seconds()), Shape::Still);
        assert_eq!(shape(&[(at(1.0), 0.0), (at(2.0), 9.0)], &[], ten_seconds()), Shape::Still, "two samples");
    }

    #[test]
    fn what_a_number_does_while_nothing_moves_is_no_move() {
        let drifts = |second: f64| 0.2 * there_and_back(second);
        assert!(matches!(shape(&told(drifts), &[], ten_seconds()), Shape::There(_)));
        assert_eq!(shape(&told(drifts), &told(drifts), ten_seconds()), Shape::Still);
    }

    #[test]
    fn a_speed_and_a_clock_are_no_position() {
        let speed = |second: f64| match second {
            2.0..4.0 => 0.5,
            6.0..8.0 => -0.5,
            _ => 0.0,
        };
        let speed = told(|second| speed(second) + 0.01 * hiss(second));
        assert_eq!(shape(&speed, &[], ten_seconds()), Shape::Other(OtherWhy::BothWays));
        let waves = told(|second| 1.0 - (3.0 * second).cos());
        assert_eq!(shape(&waves, &[], ten_seconds()), Shape::Other(OtherWhy::BothWays));
        assert_eq!(shape(&told(|second| second), &[], ten_seconds()), Shape::Other(OtherWhy::StayedAway));
    }
}
