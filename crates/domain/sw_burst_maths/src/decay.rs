//! How a burst decays after its peak.

use crate::envelope::Envelope;
use crate::fit::{Fit, fit, likeness};
use exact_units::Count;
use exact_units::units::Sample;

/// The fewest blocks of an envelope a decay is read from.
const BLOCKS_MIN: usize = 6;
/// The fewest samples after the peak.
const SAMPLES_MIN: Count<Sample, u8> = Count::new(12);
/// A number found stands this many times above its error, or it is not there.
const SURE: f64 = 3.0;
/// The least fall over the whole length, as a rate: a height that ends above three quarters of its start is steady.
const FALL_MIN: f64 = 0.3;
/// The least share of the envelope's changes the decay explains.
const QUALITY_MIN: f64 = 0.7;
/// Below this share, what is left must look like noise: a tone that stops leaves as little as a decay under noise does.
const QUALITY_CLEAR: f64 = 0.9;
/// The most that neighbouring residuals are alike where they are noise.
const LIKENESS_MAX: f64 = 0.5;
/// A burst that is gone after a small part of its samples is fitted over that part: the greatest rate without it.
const RATE_MAX: f64 = 16.0;
/// How many decay times that part is long.
const SPAN: f64 = 8.0;
/// How often a part is taken of a part.
const SHORTER_MAX: usize = 4;
/// Heights below this share of the highest square do not count in the first guess.
const GUESS_MIN: f64 = 0.02;
/// The least ratio of the two rates of a decay with two.
const APART_MIN: f64 = 1.5;

/// How many exponentials a decay may have.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Terms {
    /// One.
    #[default]
    One,
    /// A second one where the envelope clearly has it.
    UpToTwo,
}

/// One exponential of a decay, `height·exp(-t/tau)` from the peak on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Term {
    /// Its height at the peak: the amplitude of a ring.
    pub height: f64,
    /// The time to 1/e of its height, in samples.
    pub tau: f64,
    /// The standard error of that time.
    pub tau_error: f64,
}

/// The decay of a burst.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Decay {
    /// The exponential, the faster one of two.
    pub first: Term,
    /// The slower one, where there are two.
    pub second: Option<Term>,
    /// The share of the envelope's changes the decay explains, 1 for all: R squared.
    pub quality: f64,
}

/// Why a burst has no decay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoDecay {
    /// Nothing stands out of the noise.
    Silent,
    /// Too few samples or periods after the peak.
    Short,
    /// The envelope stays as high, rises, or falls too little to tell.
    Steady,
    /// The envelope falls in another way than an exponential does.
    Irregular,
}

impl NoDecay {
    /// The reason in a few words.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Silent => "nothing above the noise",
            Self::Short => "too short after its peak",
            Self::Steady => "does not decay",
            Self::Irregular => "no exponential decay",
        }
    }
}

/// The decay of `after`, the samples from the peak on without their level.
pub(crate) fn decay(after: &[f64], (ring, noise): (Option<f64>, f64), terms: Terms) -> Result<Decay, NoDecay> {
    let (over, one) = while_there(after, ring, noise)?;
    let ([_, rate], [_, error]) = (one.found, one.errors);
    if rate <= SURE * error || rate < FALL_MIN {
        return Err(NoDecay::Steady);
    }
    let two = if terms == Terms::UpToTwo { double(&over, &one) } else { None };
    let (first, second, rest, alike) = match two {
        Some((fast, slow, two)) => (fast, Some(slow), two.rest, likeness(&over, &two.found)),
        None => ([one.found, one.errors], None, one.rest, likeness(&over, &one.found)),
    };
    let quality = 1.0 - rest / over.spread();
    if quality.is_nan() || quality < QUALITY_MIN || (quality < QUALITY_CLEAR && alike > LIKENESS_MAX) {
        return Err(NoDecay::Irregular);
    }
    Ok(Decay {
        first: term(&over, first),
        second: second.map(|slow| term(&over, slow)),
        quality,
    })
}

/// The envelope of `after` over the part in which the burst is not gone yet, and the exponential fitted to it.
fn while_there(after: &[f64], ring: Option<f64>, noise: f64) -> Result<(Envelope, Fit<2>), NoDecay> {
    let mut long = after;
    let (mut over, mut one) = single(long, ring, noise)?;
    for _ in 0..SHORTER_MAX {
        let [_, rate] = one.found;
        let part = libm::ceil(over.long / rate * SPAN) as usize;
        let Some(shorter) = long.get(..part).filter(|part| rate > RATE_MAX && part.len() >= usize::from(SAMPLES_MIN.get())) else {
            break;
        };
        let Ok(next) = single(shorter, ring, noise) else { break };
        long = shorter;
        (over, one) = next;
    }
    Ok((over, one))
}

/// The envelope of `after` and the exponential fitted to it.
fn single(after: &[f64], ring: Option<f64>, noise: f64) -> Result<(Envelope, Fit<2>), NoDecay> {
    if after.len() < usize::from(SAMPLES_MIN.get()) {
        return Err(NoDecay::Short);
    }
    let over = Envelope::of(after, ring, noise);
    if over.heights.len() < BLOCKS_MIN {
        return Err(NoDecay::Short);
    }
    let start = guess(&over).ok_or(NoDecay::Silent)?;
    let one = fit(&over, start).ok_or(NoDecay::Irregular)?;
    Ok((over, one))
}

/// A height and a rate to start from: the line through the logarithms of the heights without the noise.
fn guess(over: &Envelope) -> Option<[f64; 2]> {
    let squares = || over.heights.iter().map(|height| height * height - over.noise * over.noise);
    let most = squares().fold(0.0_f64, f64::max);
    if most <= 0.0 {
        return None;
    }
    // the weight of a logarithm is the square it came from
    let points = || over.times.iter().zip(squares()).filter(|(_, square)| *square > GUESS_MIN * most);
    let weight: f64 = points().map(|(_, square)| square).sum();
    let height = |square: f64| 0.5 * libm::log(square);
    let middle = points().map(|(at, square)| square * at).sum::<f64>() / weight;
    let level = points().map(|(_, square)| square * height(square)).sum::<f64>() / weight;
    let wide: f64 = points().map(|(at, square)| square * (at - middle) * (at - middle)).sum();
    let fall: f64 = points().map(|(at, square)| square * (at - middle) * (height(square) - level)).sum();
    let slope = if wide > 0.0 { fall / wide } else { 0.0 };
    Some([libm::exp(level - slope * middle), -slope])
}

/// A height and a rate, then the errors of both.
type Found = [[f64; 2]; 2];

/// Two exponentials in the place of `one`, the faster first, and their fit; None where one is enough.
fn double(over: &Envelope, one: &Fit<2>) -> Option<(Found, Found, Fit<4>)> {
    let blocks = over.heights.len();
    let tries = [blocks / 4, blocks / 2].into_iter().filter_map(|cut| from_tail(over, one, cut));
    // of equal ones the first
    let two = tries.reduce(|best, next| if next.rest < best.rest { next } else { best })?;
    let [height, rate, other_height, other_rate] = two.found;
    let [height_error, rate_error, other_height_error, other_rate_error] = two.errors;
    let a = [[height, rate], [height_error, rate_error]];
    let b = [[other_height, other_rate], [other_height_error, other_rate_error]];
    let (fast, slow) = if rate > other_rate { (a, b) } else { (b, a) };
    let is_sure = two.found.iter().zip(&two.errors).all(|(number, error)| *number > SURE * error);
    let ([[_, quick], _], [[_, slower], _]) = (fast, slow);
    // two more numbers must be worth it, by the information criterion of Bayes with a margin of 10
    let many = blocks as f64;
    let gain = many * libm::log(one.rest / two.rest.max(f64::MIN_POSITIVE));
    let is_better = gain > 2.0 * libm::log(many) + 10.0;
    (is_sure && is_better && quick > APART_MIN * slower).then_some((fast, slow, two))
}

/// Two exponentials searched from the one that fits the blocks after `cut`, and what it leaves of those before.
fn from_tail(over: &Envelope, one: &Fit<2>, cut: usize) -> Option<Fit<4>> {
    let [height, rate] = one.found;
    let tail = fit(&over.tail(cut), [height, rate / 2.0])?;
    let [slow_height, slow_rate] = tail.found;
    let (first, at) = (over.heights.first()?, over.times.get(cut)?);
    if slow_height <= 0.0 {
        return None;
    }
    let left = (first - slow_height).max(1e-3 * height.abs());
    fit(over, [left, (4.0 * rate).max(2.0 / at), slow_height, slow_rate])
}

/// The exponential `found`, in samples.
fn term(over: &Envelope, [[height, rate], [_, error]]: Found) -> Term {
    // the RMS over a block of a falling height is above the height in its middle
    let fall = rate * over.block();
    let raised = if fall > 1e-6 { libm::sqrt(libm::sinh(fall) / fall) } else { 1.0 };
    Term {
        height: height / raised,
        tau: over.long / rate,
        tau_error: over.long * error / (rate * rate),
    }
}
