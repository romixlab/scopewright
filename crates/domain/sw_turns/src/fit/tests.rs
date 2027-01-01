//! Recordings made up by every convention: the one they were made by wins.

use super::*;
use crate::candidates::Part;
use eventfull_orientation::{AngleOrder, SourceOwned};

/// The time from one moment to the next, in seconds.
const STEP: f64 = 0.1;
/// The moments of a recording.
const MOMENTS: u32 = 150;
/// What a sensor at rest measures, in m/s².
const GRAVITY: f64 = 9.81;
/// A short while in seconds, over which a rate is taken.
const SHORT: f64 = 1e-4;

/// Numbers from -1 to 1 that look drawn by lot, the same each time.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.0 >> 8) / f64::from(1_u32 << 23) - 1.0
    }

    fn add<const N: usize>(&mut self, to: [f64; N], most: f64) -> [f64; N] {
        to.map(|number| number + self.next() * most)
    }
}

/// What a thing does: three angles, in radians, at a time in seconds.
type Motion = fn(f64) -> [f64; 3];

/// Tilted far both ways and turned.
fn tumbling(at: f64) -> [f64; 3] {
    [1.0 * (0.9 * at).sin(), 0.8 * (0.7 * at + 1.0).sin(), 1.5 * (0.5 * at + 2.0).sin()]
}

/// Turned on a table.
fn flat(at: f64) -> [f64; 3] {
    [0.0, 0.0, 1.5 * (0.5 * at).sin()]
}

/// Nodding about Y alone.
fn nodding(at: f64) -> [f64; 3] {
    [0.0, 0.9 * (0.7 * at).sin(), 0.0]
}

/// The numbers of a track of `many` that a thing in the motion `angles` tells. Every convention makes a motion of its own of them.
fn numbers(many: usize, angles: [f64; 3]) -> Vec<f64> {
    let turn = Turn::of_angles(AngleOrder::ROLL_PITCH_YAW, angles);
    match many {
        3 => angles.to_vec(),
        4 => turn.parts().to_vec(),
        _ => {
            let [x, y, z] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|axis| turn.turned(axis));
            let ([xx, yx, zx], [xy, yy, zy], [xz, yz, zz]) = (x, y, z);
            // by rows: the columns are the turned axes
            vec![xx, xy, xz, yx, yy, yz, zx, zy, zz]
        }
    }
}

fn asked(many: u32, is_named: bool) -> Asked {
    let part = |channel| Part { source: SourceOwned::channel(channel), name: String::new() };
    Asked { parts: (0..many).map(part).collect(), is_named, has_unit: false }
}

/// A recording of `motion` whose numbers follow `truth`, with noise on all of it.
fn recording(truth: &Candidate, motion: Motion) -> Vec<Moment> {
    let many = truth.picks.len();
    let per = match &truth.of.form {
        eventfull_orientation::FormOwned::Angles { unit: Some(unit), .. } => 1.0 / unit.radians().expect("a known unit"),
        _ => 1.0,
    };
    let said = |at: f64| -> Vec<f64> { numbers(many, motion(at)).into_iter().map(|number| number * per).collect() };
    let pose = |at: f64| truth.pose(&said(at)).expect("a turn");
    let mut noise = Noise(7);
    let moments = (0..MOMENTS).map(|nth| {
        let at = f64::from(nth) * STEP;
        let up = pose(at).back().turned([0.0, 0.0, GRAVITY]);
        let middle = at + STEP / 2.0;
        let rate = axis(pose(middle).back().after(pose(middle + SHORT))).map(|half| 2.0 * half / SHORT);
        Moment {
            numbers: said(at).into_iter().map(|number| number + noise.next() * 0.0005 * per).collect(),
            acceleration: Some(noise.add(up, 0.2)),
            turning: Some(Turning { later: said(at + STEP), rate: noise.add(rate, 0.02) }),
        }
    });
    moments.collect()
}

fn without_gyroscope(mut moments: Vec<Moment>) -> Vec<Moment> {
    moments.iter_mut().for_each(|moment| moment.turning = None);
    moments
}

/// The first of `ranking`, which is sure.
fn winner(ranking: &Ranking) -> &Fit {
    assert_eq!(ranking.doubt, None, "{:?}", ranking.fits.iter().take(3).collect::<Vec<_>>());
    ranking.fits.first().expect("some")
}

#[test]
fn every_order_direction_and_world_is_found_with_and_without_a_gyroscope() {
    for (many, is_named) in [(4, false), (4, true), (9, false), (3, true)] {
        let asked = asked(many, is_named);
        for truth in candidates(&asked) {
            let moments = recording(&truth, tumbling);
            let ranking = rank(&asked, &moments);
            let best = winner(&ranking);
            assert_eq!(best.of, truth.of, "{} was taken for {}", truth.words, best.words);
            assert!(best.error().get() < 5.0, "{}: {best:?}", truth.words);
            assert!(best.turn_error.is_some(), "{}", truth.words);
            let ranking = rank(&asked, &without_gyroscope(moments));
            let best = winner(&ranking);
            assert_eq!((&best.of, best.turn_error), (&truth.of, None), "{} by gravity alone", truth.words);
        }
    }
}

/// Any number may turn about any axis there: some of all orders, directions, worlds and units.
#[test]
fn angles_without_names_are_told_apart_too() {
    let asked = asked(3, false);
    for truth in candidates(&asked).into_iter().step_by(37) {
        let ranking = rank(&asked, &recording(&truth, tumbling));
        assert_eq!(ranking.fits.first().map(|best| &best.of), Some(&truth.of), "{}", truth.words);
        assert_eq!(ranking.doubt, None, "{}", truth.words);
    }
}

/// Worked out by hand: a sensor on its side, its Y up, a quarter turn about X from level.
#[test]
fn a_sensor_on_its_side_says_that_y_is_up() {
    let usual = candidates(&asked(4, false)).remove(0);
    let half = core::f64::consts::FRAC_1_SQRT_2;
    let moment = Moment {
        numbers: vec![half, half, 0.0, 0.0],
        acceleration: None,
        turning: None,
    };
    assert!(up_error(&usual, &moment, [0.0, GRAVITY, 0.0]) < 1e-9);
    assert!((up_error(&usual, &moment, [0.0, 0.0, GRAVITY]) - PI / 2.0).abs() < 1e-9);
}

#[test]
fn an_untilted_one_cannot_decide_and_says_to_tilt_it() {
    let asked = asked(4, false);
    for truth in candidates(&asked).iter().filter(|one| one.picks == [0, 1, 2, 3]) {
        let ranking = rank(&asked, &recording(truth, flat));
        assert!(matches!(ranking.doubt, Some(Doubt::NeverTilted(_))), "{}: {:?}", truth.words, ranking.doubt);
        assert!(!ranking.fits.is_empty(), "the ranks are told all the same");
        assert!(ranking.doubt.is_some_and(|doubt| doubt.words().contains("Tilt it")));
    }
}

/// Tilted about Y alone, a quaternion with w last, read from world to body with Z down, says the same as the usual one.
#[test]
fn one_axis_alone_leaves_some_that_fit_alike() {
    let asked = asked(4, false);
    let usual = candidates(&asked).remove(0);
    let ranking = rank(&asked, &without_gyroscope(recording(&usual, nodding)));
    assert!(matches!(ranking.doubt, Some(Doubt::Alike(many)) if many.get() >= 2), "{:?}", ranking.doubt);
    assert_eq!(rank(&asked, &recording(&usual, tumbling)).doubt, None, "about two axes it is clear");
}

#[test]
fn without_an_accelerometer_or_with_too_few_moments_it_cannot_decide() {
    let asked = asked(4, false);
    let usual = candidates(&asked).remove(0);
    let mut moments = recording(&usual, tumbling);
    let few = rank(&asked, &moments.iter().take(20).cloned().collect::<Vec<_>>());
    assert!(matches!(few.doubt, Some(Doubt::TooFew(found)) if found.get() <= 20), "{:?}", few.doubt);
    moments.iter_mut().for_each(|moment| moment.acceleration = None);
    let blind = rank(&asked, &moments);
    assert_eq!(blind.doubt, Some(Doubt::NoAccelerometer));
    assert!(blind.fits.iter().all(|fit| fit.up_error.is_none() && fit.turn_error.is_some()));
    let nothing = rank(&asked, &without_gyroscope(moments));
    assert_eq!((nothing.doubt, nothing.fits.len()), (Some(Doubt::NoAccelerometer), 0));
    assert_eq!(rank(&asked, &[]).doubt, Some(Doubt::NoAccelerometer));
}

/// The accelerometer of another sensor, or numbers that are no orientation.
#[test]
fn numbers_that_follow_no_convention_fit_none() {
    let asked = asked(4, false);
    let usual = candidates(&asked).remove(0);
    let mut moments = recording(&usual, tumbling);
    for moment in &mut moments {
        // its X and Y changed over: a mirror, which no turn undoes
        moment.acceleration = moment.acceleration.map(|[x, y, z]| [y, x, z]);
    }
    let ranking = rank(&asked, &moments);
    assert!(matches!(ranking.doubt, Some(Doubt::NoneFits(_))), "{:?}", ranking.doubt);
}

/// A gyroscope at rest says its own error, which is no axis.
#[test]
fn a_gyroscope_that_never_turns_does_not_count() {
    let asked = asked(4, false);
    let usual = candidates(&asked).remove(0);
    let mut moments = recording(&usual, tumbling);
    for moment in &mut moments {
        let numbers = moment.numbers.clone();
        moment.turning = Some(Turning { later: numbers, rate: [0.01, 0.0, 0.0] });
    }
    let ranking = rank(&asked, &moments);
    assert_eq!((ranking.turning, ranking.doubt), (Count::new(0), None));
    assert_eq!(ranking.fits.first().and_then(|fit| fit.turn_error), None);
}
