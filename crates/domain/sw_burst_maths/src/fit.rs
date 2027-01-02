//! The least squares fit of decaying exponentials to an envelope, by Levenberg and Marquardt.

use crate::envelope::Envelope;
use crate::matrix::{Square, inverse, times};

/// The most steps of a fit.
const STEPS_MAX: usize = 100;
/// A fit is done when a step makes the residuals smaller by less than this share.
const DONE: f64 = 1e-12;
const DAMPING_FIRST: f64 = 1e-3;
const DAMPING_MIN: f64 = 1e-12;
const DAMPING_MAX: f64 = 1e12;
const DAMPING_STEP: f64 = 10.0;

/// The exponentials of a fit, a height and a rate of each in turn. A rate is per whole length of the envelope.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Fit<const N: usize> {
    pub(crate) found: [f64; N],
    /// The standard errors of the numbers found, from the residuals.
    pub(crate) errors: [f64; N],
    /// The sum of the squared residuals.
    pub(crate) rest: f64,
}

/// What the numbers `of` give at time `at`, and how it changes with each of them.
fn model<const N: usize>(of: &[f64; N], at: f64, noise: f64) -> (f64, [f64; N]) {
    let mut slopes = [0.0; N];
    let mut sum = 0.0;
    for (slope, term) in slopes.chunks_mut(2).zip(of.chunks(2)) {
        if let ([by_height, by_rate], [height, rate]) = (slope, term) {
            let left = libm::exp(-rate * at);
            *by_height = left;
            *by_rate = -height * at * left;
            sum += height * left;
        }
    }
    let value = libm::hypot(sum, noise);
    let share = if value > 0.0 { sum / value } else { 0.0 };
    (value, slopes.map(|slope| slope * share))
}

/// The sum of the squared residuals of the numbers `of`.
fn rest<const N: usize>(over: &Envelope, of: &[f64; N]) -> f64 {
    let points = over.times.iter().zip(&over.heights);
    points.map(|(at, height)| height - model(of, *at, over.noise).0).map(|off| off * off).sum()
}

/// How alike neighbouring residuals of the numbers `of` are: about 0 for noise, towards 1 where the envelope has another form.
pub(crate) fn likeness<const N: usize>(over: &Envelope, of: &[f64; N]) -> f64 {
    let points = over.times.iter().zip(&over.heights);
    neighbours(points.map(|(at, height)| height - model(of, *at, over.noise).0))
}

/// The correlation of each of `values` with the next one; 0 where all are 0.
pub(crate) fn neighbours(values: impl Iterator<Item = f64>) -> f64 {
    let (mut before, mut pairs, mut squares) = (0.0, 0.0, 0.0);
    for value in values {
        pairs += before * value;
        squares += value * value;
        before = value;
    }
    if squares > 0.0 { pairs / squares } else { 0.0 }
}

/// The products of the slopes with each other, and with the residuals.
fn normal<const N: usize>(over: &Envelope, of: &[f64; N]) -> (Square<N>, [f64; N]) {
    let (mut square, mut side) = ([[0.0; N]; N], [0.0; N]);
    for (at, height) in over.times.iter().zip(&over.heights) {
        let (value, slopes) = model(of, *at, over.noise);
        for ((row, side), slope) in square.iter_mut().zip(&mut side).zip(slopes) {
            *side += slope * (height - value);
            for (cell, other) in row.iter_mut().zip(slopes) {
                *cell += slope * other;
            }
        }
    }
    (square, side)
}

/// A step from `of` that does not make the residuals `now` greater, its residuals and the damping it took.
fn step<const N: usize>(over: &Envelope, of: &[f64; N], now: f64, mut damping: f64) -> Option<([f64; N], f64, f64)> {
    let (square, side) = normal(over, of);
    while damping < DAMPING_MAX {
        let mut damped = square;
        for (at, row) in damped.iter_mut().enumerate() {
            if let Some(own) = row.get_mut(at) {
                *own += damping * *own;
            }
        }
        if let Some(back) = inverse(&damped) {
            let by = times(&back, &side);
            let mut next = *of;
            next.iter_mut().zip(by).for_each(|(number, by)| *number += by);
            let then = rest(over, &next);
            if then.is_finite() && then <= now {
                return Some((next, then, damping));
            }
        }
        damping *= DAMPING_STEP;
    }
    None
}

/// The exponentials that fit `over` best, searched from `start`; None where the envelope does not tell them.
pub(crate) fn fit<const N: usize>(over: &Envelope, start: [f64; N]) -> Option<Fit<N>> {
    let free = over.heights.len().checked_sub(N).filter(|free| *free > 0)? as f64;
    let mut found = start;
    let mut left = rest(over, &found);
    let mut damping = DAMPING_FIRST;
    for _ in 0..STEPS_MAX {
        let Some((next, then, took)) = step(over, &found, left, damping) else {
            break;
        };
        let is_done = left - then <= DONE * left;
        (found, left) = (next, then);
        damping = (took / DAMPING_STEP).max(DAMPING_MIN);
        if is_done {
            break;
        }
    }
    let back = inverse(&normal(over, &found).0)?;
    let mut errors = [0.0; N];
    for (at, (error, row)) in errors.iter_mut().zip(&back).enumerate() {
        *error = libm::sqrt(row.get(at).copied().unwrap_or(0.0).max(0.0) * left / free);
    }
    let is_known = left.is_finite() && found.iter().chain(&errors).all(|number| number.is_finite());
    is_known.then_some(Fit { found, errors, rest: left })
}
