//! Ward's hierarchy: the two bunches whose join adds least to the spread inside bunches are joined, until one is left.
//!
//! Made by the chain of nearest neighbours, which takes a time that grows with the square of the points. Of equal
//! neighbours the earliest counts, so the hierarchy depends on the points and their order alone.

use alloc::vec;
use alloc::vec::Vec;
use exact_units::Count;
use exact_units::units::Item;

/// A bunch of points: one point, or two bunches joined.
#[derive(Debug, Clone)]
pub(crate) struct Bunch {
    centre: Vec<f64>,
    /// How many points.
    pub(crate) size: Count<Item, u32>,
    pub(crate) halves: Option<[usize; 2]>,
    /// What the join added to the squared distances from the centre.
    pub(crate) cost: f64,
}

/// All bunches: the points in their order, then each join after its halves.
pub(crate) struct Tree {
    bunches: Vec<Bunch>,
}

/// The weighted square of the distance from `a` to `b`, the same bits both ways round.
pub(crate) fn squared(a: &[f64], b: &[f64], weights: &[f64]) -> f64 {
    a.iter().zip(b).zip(weights).map(|((a, b), weight)| (a - b) * (a - b) * weight).sum()
}

impl Tree {
    /// The hierarchy of `points`.
    pub(crate) fn of(points: &[&[f64]], weights: &[f64]) -> Self {
        let single = |point: &&[f64]| Bunch {
            centre: point.to_vec(),
            size: Count::new(1),
            halves: None,
            cost: 0.0,
        };
        let mut tree = Self { bunches: points.iter().map(single).collect() };
        // the bunches not joined yet, rising
        let mut open: Vec<usize> = (0..points.len()).collect();
        let mut chain: Vec<usize> = Vec::new();
        while open.len() > 1 {
            let Some(last) = chain.last().copied() else {
                chain.extend(open.first());
                continue;
            };
            let before = chain.iter().rev().nth(1).copied();
            let Some((next, cost)) = tree.nearest(last, before, &open, weights) else {
                break;
            };
            if before == Some(next) {
                chain.truncate(chain.len().saturating_sub(2));
                let joined = tree.join([next.min(last), next.max(last)], cost);
                open.retain(|bunch| *bunch != next && *bunch != last);
                open.push(joined);
            } else if chain.contains(&next) {
                // a rounding after a join led back: the chain begins again
                chain.clear();
            } else {
                chain.push(next);
            }
        }
        tree
    }

    pub(crate) fn get(&self, at: usize) -> Option<&Bunch> {
        self.bunches.get(at)
    }

    /// The bunch of all points; None without points.
    pub(crate) fn root(&self) -> Option<usize> {
        self.bunches.len().checked_sub(1)
    }

    /// The points of bunch `at`, rising.
    pub(crate) fn points(&self, at: usize) -> Vec<usize> {
        let (mut left, mut points) = (vec![at], Vec::new());
        while let Some(at) = left.pop() {
            match self.get(at).and_then(|bunch| bunch.halves) {
                Some(halves) => left.extend(halves),
                None => points.push(at),
            }
        }
        points.sort_unstable();
        points
    }

    /// The bunch of `open` that costs `of` least to join, `before` where it is as near as the nearest.
    fn nearest(&self, of: usize, before: Option<usize>, open: &[usize], weights: &[f64]) -> Option<(usize, f64)> {
        let own = self.get(of)?;
        let cost = |other: usize| {
            let other = self.get(other)?;
            let (a, b) = (f64::from(own.size.get()), f64::from(other.size.get()));
            Some(squared(&own.centre, &other.centre, weights) * (a * b / (a + b)))
        };
        let mut best = before.and_then(|before| Some((before, cost(before)?)));
        for other in open.iter().copied().filter(|other| *other != of) {
            let Some(cost) = cost(other) else { continue };
            if best.is_none_or(|(_, least)| cost < least) {
                best = Some((other, cost));
            }
        }
        best
    }

    /// Joins two bunches; the place of the one they make.
    fn join(&mut self, halves: [usize; 2], cost: f64) -> usize {
        let [a, b] = halves.map(|half| self.get(half).cloned());
        if let (Some(a), Some(b)) = (a, b) {
            let (many_a, many_b) = (f64::from(a.size.get()), f64::from(b.size.get()));
            let middle = |(x, y): (&f64, &f64)| (x * many_a + y * many_b) / (many_a + many_b);
            self.bunches.push(Bunch {
                centre: a.centre.iter().zip(&b.centre).map(middle).collect(),
                size: a.size.saturating_add(b.size),
                halves: Some(halves),
                cost,
            });
        }
        self.bunches.len().saturating_sub(1)
    }
}
