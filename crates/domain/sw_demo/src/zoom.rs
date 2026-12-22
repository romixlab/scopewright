//! Scene 2's camera: it dives into the zoom column of the word, where the word shows again, then into the zoom column
//! of that word, then down to single samples, and comes back out to the whole word.
//!
//! Each leg keeps one point of the screen still and scales the span by the same factor in each moment, eased at both
//! ends, so a zoom over four orders of magnitude reads as one motion.

use crate::bits::{self, SAMPLE_CLOCK, WORD_SAMPLES};
use sw_capture::{Tick, TickSpan};
use ww_si::units::Sample;
use ww_si::{Count, Micros, Nanos};

/// How long scene 2 shows.
pub(crate) const ZOOM: Micros<u32> = Micros::new(8_000_000);

/// The columns of the deepest word the zoom ends on: the gap before the O, its left stroke and two columns of its
/// top and bottom, so each lane steps between dark and lit.
const DEEPEST: (usize, usize) = (13, 17);

/// A place the camera rests on.
#[derive(Clone, Copy)]
enum Stop {
    /// The whole word, as scene 1 ends.
    Word,
    /// The zoom column of the word at this level, 0 the outermost: the word of the level below.
    Column(u32),
    /// A few columns of the deepest word, 7 samples each.
    Samples,
}

/// A glide of the camera: when it starts into the scene, how long it takes, and where it goes from and to.
struct Leg {
    start: Micros<u32>,
    glide: Micros<u32>,
    from: Stop,
    to: Stop,
}

/// The legs in order; between them the camera rests where the last one ended.
const LEGS: [Leg; 4] = [
    Leg {
        start: Micros::new(0),
        glide: Micros::new(2_400_000),
        from: Stop::Word,
        to: Stop::Column(0),
    },
    Leg {
        start: Micros::new(2_800_000),
        glide: Micros::new(2_400_000),
        from: Stop::Column(0),
        to: Stop::Column(1),
    },
    Leg {
        start: Micros::new(5_600_000),
        glide: Micros::new(1_000_000),
        from: Stop::Column(1),
        to: Stop::Samples,
    },
    Leg {
        start: Micros::new(7_000_000),
        glide: Micros::new(1_000_000),
        from: Stop::Samples,
        to: Stop::Word,
    },
];

const _: () = assert!(1_000_000_000 % SAMPLE_CLOCK.get() == 0, "a sample lasts whole ticks");

const _: () = assert!(LEGS[3].start.get() + LEGS[3].glide.get() <= ZOOM.get(), "the legs end inside the scene");

/// The span scene 2 shows `into` it.
pub(crate) fn span_at(into: Micros<u32>) -> TickSpan {
    let leg = LEGS.iter().rev().find(|leg| leg.start <= into).expect("the first leg starts at 0");
    let gone = f64::from(into.get().saturating_sub(leg.start.get()));
    let part = (gone / f64::from(leg.glide.get())).min(1.0);
    let (start, length) = between(ticks_of(leg.from), ticks_of(leg.to), smoothstep(part));
    // Ticks of the word's first 6.1 s, far inside an i64 and exact in an f64.
    #[expect(clippy::cast_possible_truncation, reason = "a tick of the word's span, rounded")]
    let (from, to) = (start.round() as i64, (start + length).round() as i64);
    TickSpan::new(Tick(from), Tick(to.max(from + 1))).expect("a span longer than nothing")
}

/// The span scene 1 fits and scene 2 starts and ends on: the whole word.
pub(crate) fn word_span() -> TickSpan {
    let (start, length) = ticks_of(Stop::Word);
    #[expect(clippy::cast_possible_truncation, reason = "ticks of whole samples, exact in an f64")]
    let (from, to) = (start as i64, (start + length) as i64);
    TickSpan::new(Tick(from), Tick(to)).expect("the word lasts longer than nothing")
}

/// The zoom column scene 2 dives into first, marked as scene 1 ends.
pub(crate) fn target_span() -> TickSpan {
    let (start, length) = ticks_of(Stop::Column(0));
    #[expect(clippy::cast_possible_truncation, reason = "ticks of whole samples, exact in an f64")]
    let (from, to) = (start as i64, (start + length) as i64);
    TickSpan::new(Tick(from), Tick(to)).expect("a column lasts longer than nothing")
}

/// Where `stop` starts and how long it lasts, in ticks of the scene's clock, one a nanosecond.
fn ticks_of(stop: Stop) -> (f64, f64) {
    let (start, samples) = match stop {
        Stop::Word => (Count::new(0), WORD_SAMPLES),
        Stop::Column(level) => bits::zoom_column(level),
        Stop::Samples => bits::deepest_columns(DEEPEST.0, DEEPEST.1),
    };
    // At most the word's 6.1 s: below 2^53 ticks, exact in an f64.
    #[expect(clippy::cast_precision_loss, reason = "ticks of the word's span, below 2^53")]
    let out = (ticks(start).get() as f64, ticks(samples).get() as f64);
    out
}

/// The time `samples` take at the bit clock: as many ticks, one a nanosecond.
fn ticks(samples: Count<Sample, u64>) -> Nanos<u64> {
    Nanos::new(samples.get() * (1_000_000_000 / u64::from(SAMPLE_CLOCK.get())))
}

/// The span `eased` of the way, 0 to 1, from `from` to `to`, each a start and a length: the length on a log scale,
/// and the one point both spans put at the same place of the screen held still.
pub(crate) fn between((s0, l0): (f64, f64), (s1, l1): (f64, f64), eased: f64) -> (f64, f64) {
    let length = l0 * (l1 / l0).powf(eased);
    if (l0 - l1).abs() < f64::EPSILON * l0 {
        return (s0 + (s1 - s0) * eased, length);
    }
    // The still point sits `share` of the way across both spans.
    let share = (s1 - s0) / (l0 - l1);
    let still = s0 + share * l0;
    (still - share * length, length)
}

/// `part` of the way, 0 to 1, slow at both ends.
pub(crate) fn smoothstep(part: f64) -> f64 {
    part * part * (3.0 - 2.0 * part)
}

#[cfg(test)]
mod tests {
    use super::{LEGS, Stop, ZOOM, between, span_at, ticks_of};
    use ww_si::Micros;

    /// The span as start and length in whole ticks.
    fn rounded((start, length): (f64, f64)) -> (i64, i64) {
        #[expect(clippy::cast_possible_truncation, reason = "test ticks")]
        let out = (start.round() as i64, length.round() as i64);
        out
    }

    #[test]
    fn each_leg_ends_on_its_stop_and_rests_there() {
        for leg in &LEGS {
            let arrived = Micros::new(leg.start.get() + leg.glide.get());
            let span = span_at(arrived);
            let (start, length) = rounded(ticks_of(leg.to));
            assert_eq!((span.start().0, span.end().0 - span.start().0), (start, length));
        }
        assert_eq!(span_at(Micros::new(0)), span_at(ZOOM), "the scene starts and ends on the whole word");
    }

    #[test]
    fn the_deepest_stop_shows_four_columns_of_seven_samples() {
        let (_, length) = rounded(ticks_of(Stop::Samples));
        assert_eq!(length, 28 * 2_000, "28 samples of 2 µs");
    }

    #[test]
    fn a_leg_holds_the_point_both_spans_share_still() {
        let (from, to) = (ticks_of(Stop::Word), ticks_of(Stop::Column(0)));
        let share = (to.0 - from.0) / (from.1 - to.1);
        let still = from.0 + share * from.1;
        for eased in [0.25, 0.5, 0.75] {
            let (start, length) = between(from, to, eased);
            let at = (still - start) / length;
            assert!((at - share).abs() < 1e-9, "the still point at {at}, not {share}");
            assert!(length < from.1 && length > to.1, "the span between the two");
        }
    }
}
