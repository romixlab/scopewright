//! Signals made by formula, with noise that is the same on every run.

use core::f64::consts::TAU;

/// Numbers that look like chance and come from a seed.
pub struct Chance(u64);

impl Chance {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// Evenly in 0 to 1.
    pub fn even(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) as f64 / 18_446_744_073_709_551_616.0
    }

    /// Normally about 0 with a spread of 1: the sum of twelve even numbers.
    pub fn normal(&mut self) -> f64 {
        (0..12).map(|_| self.even()).sum::<f64>() - 6.0
    }

    pub fn noise(&mut self, samples: usize, spread: f64) -> Vec<f64> {
        (0..samples).map(|_| self.normal() * spread).collect()
    }
}

/// `height(sample)` times a sine of `ring` periods a sample, or alone without one.
pub fn burst(samples: usize, ring: Option<f64>, height: impl Fn(f64) -> f64) -> Vec<f64> {
    let wave = |at: f64| ring.map_or(1.0, |ring| (TAU * ring * at + 0.3).cos());
    (0..samples).map(|at| at as f64).map(|at| height(at) * wave(at)).collect()
}

/// `values` with noise and a level of `level`.
pub fn noisy(values: &[f64], chance: &mut Chance, (spread, level): (f64, f64)) -> Vec<f64> {
    values.iter().map(|v| v + level + chance.normal() * spread).collect()
}
