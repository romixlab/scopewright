//! Each burst in the group it is nearest to, in units of that group's spread.

use crate::features::{Points, mean_and_spread};
use crate::tree::squared;
use alloc::vec;
use alloc::vec::Vec;
use exact_units::IndexFrom1;
use exact_units::units::Item;

/// The least spread of a group on an axis, against that of all bursts: a group of equal bursts is no point.
const SPREAD_MIN: f64 = 0.05;
/// How often the groups are measured and the bursts placed again.
const ROUNDS: usize = 2;

/// The group of a burst.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// The number of the group: 1 has the most bursts.
    pub group: IndexFrom1<Item, u8>,
    /// How far the burst lies from the middle of the group, in units of the group's spread: about 1 for most.
    pub distance: f64,
}

/// A group as it is measured.
struct Measure {
    centre: Vec<f64>,
    /// The weight of each axis over the square of the group's spread on it.
    scale: Vec<f64>,
}

/// The place of a burst among the groups, and its distance.
type Near = Option<(usize, f64)>;

impl Measure {
    fn of(members: &[&[f64]], weights: &[f64]) -> Self {
        let axis = |axis: usize| members.iter().filter_map(move |point| point.get(axis).copied());
        let (centre, spread): (Vec<f64>, Vec<f64>) = (0..weights.len()).map(|at| mean_and_spread(axis(at))).unzip();
        let all: f64 = weights.iter().sum();
        let scale = spread.iter().zip(weights).map(|(spread, weight)| {
            let spread = spread.max(SPREAD_MIN);
            weight / (spread * spread * all)
        });
        Self { centre, scale: scale.collect() }
    }

    fn distance(&self, point: &[f64]) -> f64 {
        libm::sqrt(squared(point, &self.centre, &self.scale))
    }
}

/// Places every point with the groups that begin as `groups`, places in `all.points`. A point farther than `reach`
/// from each is in none; a group with fewer than `least` is none. The answer is by burst, of `bursts` bursts.
pub(crate) fn place(all: &Points, groups: &[Vec<usize>], (reach, least): (f64, usize), bursts: usize) -> Vec<Option<Placed>> {
    let point = |at: &usize| all.points.get(*at).map(|(_, point)| point.as_slice());
    let mut members: Vec<Vec<usize>> = groups.to_vec();
    let mut near: Vec<Near> = vec![None; all.points.len()];
    for _ in 0..ROUNDS {
        members.retain(|group| group.len() >= least);
        let measures = members
            .iter()
            .map(|group| Measure::of(&group.iter().filter_map(point).collect::<Vec<_>>(), &all.weights));
        let measures: Vec<Measure> = measures.collect();
        near = all.points.iter().map(|(_, point)| nearest(&measures, point, reach)).collect();
        members = (0..measures.len()).map(|group| those_in(&near, group)).collect();
    }
    let number = numbers(&members, least);
    let mut placed = vec![None; bursts];
    for ((burst, _), near) in all.points.iter().zip(near) {
        let Some((group, distance)) = near else { continue };
        let Some(Some(group)) = number.get(group).copied() else { continue };
        if let Some(own) = placed.get_mut(*burst) {
            *own = Some(Placed { group, distance });
        }
    }
    placed
}

/// The nearest group within reach, the first of equal ones.
fn nearest(measures: &[Measure], point: &[f64], reach: f64) -> Near {
    let mut best: Near = None;
    for (at, measure) in measures.iter().enumerate() {
        let distance = measure.distance(point);
        if distance <= reach && best.is_none_or(|(_, least)| distance < least) {
            best = Some((at, distance));
        }
    }
    best
}

fn those_in(near: &[Near], group: usize) -> Vec<usize> {
    let own = near.iter().enumerate().filter(|(_, near)| near.is_some_and(|(at, _)| at == group));
    own.map(|(at, _)| at).collect()
}

/// The number of each group, by its size and then by its first burst; None for one that is too small.
fn numbers(members: &[Vec<usize>], least: usize) -> Vec<Option<IndexFrom1<Item, u8>>> {
    let mut order: Vec<usize> = (0..members.len()).filter(|at| members.get(*at).is_some_and(|group| group.len() >= least)).collect();
    order.sort_by_key(|at| members.get(*at).map(|group| (core::cmp::Reverse(group.len()), group.first().copied())));
    let mut numbers = vec![None; members.len()];
    for (at, number) in order.into_iter().zip(1_u8..) {
        if let Some(own) = numbers.get_mut(at) {
            *own = IndexFrom1::try_new(number).ok();
        }
    }
    numbers
}
