//! The hierarchy cut into groups: into as many as asked for, or as many as lie clearly apart.

use crate::features::mean_and_spread;
use crate::tree::{Bunch, Tree};
use alloc::vec;
use alloc::vec::Vec;

/// How many times their spread two large groups lie apart at least.
const APART_MIN: f64 = 4.0;
/// How much more few bursts need: a small bunch of one kind falls into two halves by chance.
const APART_FEW: f64 = 10.0;
/// What an axis more adds to that, as a share.
const APART_AXIS: f64 = 0.25;

/// The cuts of a hierarchy into one group, two and so on, each the bunches that are its groups.
pub(crate) struct Cuts<'t> {
    tree: &'t Tree,
    least: usize,
    cuts: Vec<Vec<usize>>,
}

impl<'t> Cuts<'t> {
    /// The cuts of `tree` into at most `most` groups of `least` points at least. No cut where there are fewer points.
    pub(crate) fn of(tree: &'t Tree, least: usize, most: usize) -> Self {
        let mut this = Self { tree, least, cuts: Vec::new() };
        let Some(root) = tree.root().filter(|root| this.size(*root) >= least) else {
            return this;
        };
        let mut groups = vec![this.settled(root)];
        while this.cuts.len() < most {
            let next = this.dearest(&groups);
            this.cuts.push(groups.clone());
            let Some((at, halves)) = next else { break };
            groups.splice(at..=at, halves.map(|half| this.settled(half)));
        }
        this
    }

    /// The groups of the cut into `wanted`, or into as many as there can be.
    pub(crate) fn into_groups(&self, wanted: usize) -> Vec<Vec<usize>> {
        let cut = self.cuts.get(wanted.saturating_sub(1)).or(self.cuts.last());
        cut.map(|cut| self.members(cut)).unwrap_or_default()
    }

    /// The groups of the finest cut in which every two lie clearly apart.
    pub(crate) fn proposed(&self, points: &[&[f64]], weights: &[f64]) -> Vec<Vec<usize>> {
        let apart = |groups: &[Vec<usize>]| {
            let mut pairs = groups.iter().enumerate().flat_map(|(at, a)| groups.iter().skip(at + 1).map(move |b| [a, b]));
            pairs.all(|pair| is_apart(pair, points, weights))
        };
        let mut finer = self.cuts.iter().skip(1).rev().map(|cut| self.members(cut));
        finer.find(|groups| apart(groups)).unwrap_or_else(|| self.into_groups(1))
    }

    fn members(&self, cut: &[usize]) -> Vec<Vec<usize>> {
        cut.iter().map(|bunch| self.tree.points(*bunch)).collect()
    }

    fn size(&self, at: usize) -> usize {
        self.tree.get(at).map_or(0, |bunch| bunch.size.get() as usize)
    }

    /// The halves of bunch `at` where both are large enough to be groups.
    fn halves(&self, at: usize) -> Option<[usize; 2]> {
        let halves = self.tree.get(at)?.halves?;
        halves.iter().all(|half| self.size(*half) >= self.least).then_some(halves)
    }

    /// Bunch `at` without the small side branches at its top: points far from all others join last.
    fn settled(&self, mut at: usize) -> usize {
        while let Some(Bunch { halves: Some(halves), .. }) = self.tree.get(at) {
            let mut large = halves.iter().copied().filter(|half| self.size(*half) >= self.least);
            match (large.next(), large.next()) {
                (Some(one), None) => at = one,
                _ => break,
            }
        }
        at
    }

    /// The place in `groups` of the one that is best cut in two, and its halves.
    fn dearest(&self, groups: &[usize]) -> Option<(usize, [usize; 2])> {
        let mut best: Option<(f64, usize, [usize; 2])> = None;
        for (at, group) in groups.iter().enumerate() {
            let Some(halves) = self.halves(*group) else { continue };
            let cost = self.tree.get(*group).map_or(0.0, |bunch| bunch.cost);
            if best.is_none_or(|(most, ..)| cost > most) {
                best = Some((cost, at, halves));
            }
        }
        best.map(|(_, at, halves)| (at, halves))
    }
}

/// Whether two groups lie clearly apart: the distance of their centres against their spread along the line between.
fn is_apart(pair: [&Vec<usize>; 2], points: &[&[f64]], weights: &[f64]) -> bool {
    let axes = weights.len();
    let of = |group: &Vec<usize>, axis: usize| -> Vec<f64> { group.iter().filter_map(|at| points.get(*at)?.get(axis).copied()).collect() };
    let centre = |group: &Vec<usize>| -> Vec<f64> { (0..axes).map(|axis| mean_and_spread(of(group, axis).into_iter()).0).collect() };
    let [a, b] = pair.map(centre);
    let line: Vec<f64> = a.iter().zip(&b).zip(weights).map(|((a, b), weight)| (a - b) * weight).collect();
    let far: f64 = line.iter().zip(a.iter().zip(&b)).map(|(line, (a, b))| line * (a - b)).sum();
    let squares = |group: &Vec<usize>| -> f64 {
        let along = group
            .iter()
            .filter_map(|at| Some(points.get(*at)?.iter().zip(&line).map(|(v, by)| v * by).sum::<f64>()));
        let along: Vec<f64> = along.collect();
        let (_, spread) = mean_and_spread(along.iter().copied());
        spread * spread * (along.len().max(1) - 1) as f64
    };
    let many: usize = pair.iter().map(|group| group.len()).sum();
    let spread = libm::sqrt(pair.map(squares).iter().sum::<f64>() / (many.max(3) - 2) as f64);
    let counted: f64 = weights.iter().sum();
    let few = APART_FEW * (1.0 + APART_AXIS * counted) / many.max(1) as f64;
    // the line is as long as the distance, and so is the spread along it larger by it
    far > 0.0 && far >= APART_MIN * libm::sqrt(1.0 + few) * spread
}
