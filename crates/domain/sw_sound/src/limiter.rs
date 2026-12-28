//! The soft limiter of a mix: what goes past full scale is turned down, never cut (FILE-19).
//!
//! It looks [AHEAD] into the sound, so the sound is turned down before a peak and comes up again over [RELEASE] after it.
//! All channels are turned down together, so nothing moves to a side. Sound within full scale passes bit for bit.

use eventfull_sound::SoundShape;
use std::collections::VecDeque;
use ww_si::units::Sample;
use ww_si::{Count, Millis};

/// How far the limiter looks ahead.
const AHEAD: Millis<u32> = Millis::new(2);
/// How long the sound takes to come up from silence to its own loudness.
const RELEASE: Millis<u32> = Millis::new(200);
/// The gain that leaves a sample as it is: gains are whole numbers, so a mean of those that are all this one is exact.
const WHOLE: u32 = 1 << 30;

/// A limiter over interleaved samples. It gives each sample once it took those [Self::ahead] after it.
pub(crate) struct Limiter {
    channels: usize,
    /// The samples it looks ahead.
    ahead: usize,
    /// How much the gain rises a sample.
    rise: u32,
    /// The samples taken and not given yet.
    held: VecDeque<f32>,
    /// The gains the samples ahead need, each with its sample's number: rising, so the first is the lowest.
    needed: VecDeque<(u64, u32)>,
    taken: u64,
    given: u64,
    /// The last `ahead + 1` gains before smoothing, and their sum.
    gains: VecDeque<u32>,
    sum: u64,
}

impl Limiter {
    pub(crate) fn new(shape: SoundShape) -> Self {
        let samples = |time: Millis<u32>| u64::from(shape.rate.get()) * u64::from(time.get()) / 1_000;
        let ahead = usize::try_from(samples(AHEAD)).unwrap_or(usize::MAX).max(1);
        let rise = u64::from(WHOLE) / samples(RELEASE).max(1);
        Self {
            channels: usize::from(shape.channels.get()),
            ahead,
            rise: u32::try_from(rise).unwrap_or(WHOLE).max(1),
            held: VecDeque::new(),
            needed: VecDeque::new(),
            taken: 0,
            given: 0,
            gains: VecDeque::new(),
            sum: 0,
        }
    }

    /// The samples it looks ahead.
    pub(crate) const fn ahead(&self) -> usize {
        self.ahead
    }

    /// The samples it must take before it can give `samples` more.
    pub(crate) fn lacks(&self, samples: Count<Sample, u16>) -> usize {
        let held = self.held.len() / self.channels;
        (usize::from(samples.get()) + self.ahead).saturating_sub(held)
    }

    /// Takes `values` and writes what it can give now to the start of `out`; whether it turned any of that down.
    pub(crate) fn pass(&mut self, values: &[f32], out: &mut [f32]) -> bool {
        let mut room = out.chunks_exact_mut(self.channels);
        let mut is_limited = false;
        for sample in values.chunks_exact(self.channels) {
            self.take(sample);
            if self.taken - self.given > self.ahead as u64
                && let Some(out) = room.next()
            {
                is_limited |= self.give(out);
            }
        }
        is_limited
    }

    fn take(&mut self, sample: &[f32]) {
        let peak = sample.iter().fold(1.0_f32, |peak, value| peak.max(value.abs()));
        // rounded down, so the peak never comes out above full scale; at a peak of 1 it is exact
        let gain = (f64::from(WHOLE) / f64::from(peak)) as u32;
        while self.needed.back().is_some_and(|(_, later)| *later >= gain) {
            self.needed.pop_back();
        }
        self.needed.push_back((self.taken, gain));
        self.held.extend(sample);
        self.taken += 1;
    }

    /// Gives the next sample; whether it is turned down.
    fn give(&mut self, out: &mut [f32]) -> bool {
        while self.needed.front().is_some_and(|(at, _)| *at < self.given) {
            self.needed.pop_front();
        }
        let lowest = self.needed.front().map_or(WHOLE, |(_, gain)| *gain);
        let gain = self.gains.back().map_or(lowest, |last| lowest.min(last.saturating_add(self.rise)));
        self.smooth(gain);
        self.given += 1;
        let count = self.gains.len() as u64;
        let is_whole = self.sum == u64::from(WHOLE) * count;
        let gain = self.sum as f64 / count as f64 / f64::from(WHOLE);
        for (out, value) in out.iter_mut().zip(self.held.drain(..self.channels)) {
            *out = if is_whole { value } else { turned_down(value, gain) };
        }
        !is_whole
    }

    /// Takes `gain` into the mean; the first one stands for all before it.
    fn smooth(&mut self, gain: u32) {
        let count = self.ahead + 1;
        if self.gains.is_empty() {
            self.gains.resize(count, gain);
            self.sum = u64::from(gain) * count as u64;
            return;
        }
        let gone = self.gains.pop_front().map_or(0, u64::from);
        self.gains.push_back(gain);
        self.sum = self.sum - gone + u64::from(gain);
    }
}

/// `value` at `gain`: the last bit may round up past full scale, and a sum too large for a number is silence.
fn turned_down(value: f32, gain: f64) -> f32 {
    let value = (f64::from(value) * gain) as f32;
    if value.is_finite() { value.clamp(-1.0, 1.0) } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::{NonZeroU16, NonZeroU32};

    /// 2 ms ahead are 2 samples, and the gain comes up in 200.
    fn limiter(channels: u16) -> Limiter {
        Limiter::new(SoundShape {
            rate: NonZeroU32::new(1_000).expect("not 0"),
            channels: NonZeroU16::new(channels).expect("not 0"),
        })
    }

    /// What `values` come out as, taken `piece` values at a time.
    fn passed(channels: u16, values: &[f32], piece: usize) -> (Vec<f32>, bool) {
        let mut limiter = limiter(channels);
        let mut given = Vec::new();
        let mut is_limited = false;
        let rest = vec![0.0; limiter.ahead() * usize::from(channels)];
        for piece in values.chunks(piece).chain([rest.as_slice()]) {
            let held = limiter.held.len();
            let ready = (held + piece.len()).saturating_sub(limiter.ahead() * usize::from(channels));
            let mut out = vec![0.0; ready];
            is_limited |= limiter.pass(piece, &mut out);
            given.extend(out);
        }
        (given, is_limited)
    }

    #[test]
    fn sound_within_full_scale_passes_bit_for_bit() {
        let values: Vec<f32> = (0..500_u16).map(|k| f32::from(k % 97) / 97.0 - 0.5).chain([1.0, -1.0, 0.1, -0.3]).collect();
        let (given, is_limited) = passed(1, &values, 7);
        assert!(given.iter().zip(&values).all(|(a, b)| a.to_bits() == b.to_bits()), "not a bit changes");
        assert_eq!(given.len(), values.len(), "none is lost");
        assert!(!is_limited);
    }

    #[test]
    fn a_steady_sum_past_full_scale_comes_out_at_full_scale() {
        // 0.75 and 0.75 are 1.5: turned down to 1
        let (given, is_limited) = passed(1, &[1.5; 40], 9);
        assert!(given.iter().take(37).all(|v| (v - 1.0).abs() < 1e-6 && *v <= 1.0), "{given:?}");
        assert!(is_limited);
    }

    #[test]
    fn a_peak_is_turned_down_before_it_comes_and_never_cut() {
        let mut values = vec![0.5; 300];
        values[20] = 2.0;
        let (given, _) = passed(1, &values, 300);
        assert!(given.iter().all(|v| v.abs() <= 1.0), "nothing goes past full scale");
        assert!((given[20] - 1.0).abs() < 1e-6, "the peak is at full scale: {}", given[20]);
        // the mean over 3 gains goes from 1 over 5/6 and 2/3 to 1/2
        for (at, gain) in [(17, 1.0), (18, 5.0 / 6.0), (19, 2.0 / 3.0)] {
            assert!((given[at] - 0.5 * gain).abs() < 1e-6, "sample {at}: {}", given[at]);
        }
        assert!(given[21..120].windows(2).all(|pair| pair[1] >= pair[0]), "it comes up slowly");
        assert_eq!(given[130], 0.5, "and is its own again: half the way up takes 100 samples");
    }

    #[test]
    fn both_sides_are_turned_down_together() {
        let values: Vec<f32> = std::iter::repeat_n([2.0, 0.5], 20).flatten().collect();
        let (given, _) = passed(2, &values, 10);
        assert!((given[10] - 1.0).abs() < 1e-6, "{given:?}");
        assert!((given[11] - 0.25).abs() < 1e-6, "{given:?}");
    }

    #[test]
    fn pieces_of_any_length_give_the_same() {
        let values: Vec<f32> = (0..400_u16).map(|k| f32::from(k % 37) / 12.0 - 1.4).collect();
        let (whole, _) = passed(1, &values, 400);
        for piece in [1, 2, 3, 64] {
            assert_eq!(passed(1, &values, piece).0, whole, "{piece} at a time");
        }
    }
}
