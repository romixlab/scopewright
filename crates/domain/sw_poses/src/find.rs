//! Which number moves a joint, and how: found from a move of that joint there and back (FILE-33).
//!
//! It is pure: it takes the numbers that were recorded and says the bindings that explain them. A track counts by how it changed
//! against its own noise (`shape`), and its way is explained by a unit, an encoder and a common gear (`gears`).

mod gears;
mod shape;

use crate::moment::sort_of;
use crate::units::{Sort, amount};
use crate::{Answer, short, unfit};
use gears::{Fit, fit, meanings, tolerance};
use shape::{Shape, Way, shape};
use std::collections::HashMap;
use sw_api_types::{SessionTime, SourceRefOwned};
use sw_poses_api::{
    JointBindingOwned, MoveFoundOwned, MoveWantedOwned, NumberPickOwned, OTHER_CHANGES_MAX, OtherChangeOwned, OtherWhy, PROPOSALS_MAX,
    PoseAmount, PoseErrorOwned, PoseSetOwned, PoseUnit, ProposalOwned, Sense, Sure,
};
use sw_robot::Robot;
use sw_track_reads::{NumberPick, NumberSeries, NumbersOver};
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Item;

/// What it costs that another joint is bound to the number.
const BOUND_ELSEWHERE: f64 = 1.0;
/// A rival that costs at most this much more makes a proposal less sure.
const RIVAL: f64 = 1.5;
/// A way at least this many times over its noise is sure.
const FAR_OVER_NOISE: f64 = 20.0;

/// The joint that was moved, as the finder sees it.
struct Asked<'a> {
    wanted: &'a MoveWantedOwned,
    set: &'a PoseSetOwned,
    sort: Sort,
    /// How far it went, in radians or metres; never 0.
    by: f64,
    /// Where it stood.
    stood: f64,
    tolerance: f64,
}

/// A proposal with how badly it fits.
struct Ranked {
    cost: f64,
    proposal: ProposalOwned,
}

/// Finds the bindings that explain the move `wanted` of a joint of `robot`, from the numbers over its time, `moved`, and those
/// over the time in which nothing moved, `still`.
///
/// # Errors
///
/// [PoseErrorOwned::NotInRobot] for a joint the robot does not have, [PoseErrorOwned::BadBinding] for a move that means nothing.
pub fn find(
    (set, robot): (&PoseSetOwned, &Robot),
    wanted: &MoveWantedOwned,
    (moved, still): (&NumbersOver, &NumbersOver),
) -> Answer<MoveFoundOwned> {
    let asked = asked((set, robot), wanted)?;
    let at_rest: HashMap<(&SourceRefOwned, &NumberPick), &[(SessionTime, f64)]> = still
        .series
        .iter()
        .map(|series| ((&series.source, &series.pick), series.samples.as_slice()))
        .collect();
    let mut ranked = Vec::new();
    let mut others = Vec::new();
    for series in &moved.series {
        let still = at_rest.get(&(&series.source, &series.pick)).copied().unwrap_or_default();
        let why = match shape(&series.samples, still, wanted.moved) {
            Shape::Still => continue,
            Shape::Other(why) => why,
            Shape::There(way) => match explained(&asked, series, way) {
                Some(found) => {
                    ranked.push(found);
                    continue;
                }
                None => OtherWhy::OtherUnit,
            },
        };
        others.push(OtherChangeOwned {
            source: series.source.clone(),
            number: told_pick(&series.pick),
            why,
        });
    }
    ranked.sort_by(|one, other| one.cost.total_cmp(&other.cost));
    let proposals = judged(ranked);
    let (proposals, left_out) = most::<_, PROPOSALS_MAX>(proposals);
    let (others, others_left_out) = most::<_, OTHER_CHANGES_MAX>(others);
    Ok(MoveFoundOwned {
        proposals,
        left_out,
        others,
        others_left_out,
        looked_at: count_of(&moved.series),
        is_cut: moved.is_cut,
    })
}

/// Checks what was asked.
fn asked<'a>((set, robot): (&'a PoseSetOwned, &Robot), wanted: &'a MoveWantedOwned) -> Answer<Asked<'a>> {
    let index = robot.joint(wanted.joint.as_str()).ok_or(PoseErrorOwned::NotInRobot)?;
    let joint = robot.joints().get(usize::from(index.get())).ok_or(PoseErrorOwned::NotInRobot)?;
    let sort = sort_of(joint.kind).ok_or_else(|| unfit("no single number moves this joint"))?;
    let wants = || match sort {
        Sort::Angle => unfit("this joint turns: how far it moved and where it stood are angles"),
        Sort::Length => unfit("this joint slides: how far it moved and where it stood are lengths"),
    };
    let by = amount(wanted.by, sort).map_err(|_why| wants())?;
    let stood = amount(wanted.stood, sort).map_err(|_why| wants())?;
    means_a_move(wanted, (by, stood))?;
    let tolerance = tolerance(wanted.known).ok_or_else(|| unfit("it is from a later version"))?;
    Ok(Asked { wanted, set, sort, by, stood, tolerance })
}

/// Checks that `wanted` tells a move of some way in some time, `by` so much from where the joint `stood`.
fn means_a_move(wanted: &MoveWantedOwned, (by, stood): (f64, f64)) -> Answer<()> {
    if !(by.is_finite() && by != 0.0 && stood.is_finite()) {
        return Err(unfit("the move is a number other than 0"));
    }
    if wanted.moved.end <= wanted.moved.start {
        return Err(unfit("the time of the move is empty"));
    }
    if wanted.counts_per_turn.is_some_and(|counts| counts.get() == 0) {
        return Err(unfit("a turn has at least one count"));
    }
    Ok(())
}

/// The binding that explains the `way` of `series`; `None` where its number is not of the sort the joint takes.
fn explained(asked: &Asked<'_>, series: &NumberSeries, way: Way) -> Option<Ranked> {
    let is_whole = series.samples.iter().all(|(_, number)| number.fract() == 0.0);
    let meanings = meanings(&series.unit, is_whole, (asked.sort, asked.wanted.counts_per_turn));
    let went = way.to - way.from;
    let found = fit(&meanings, went.abs(), (asked.by.abs(), asked.tolerance))?;
    let sense = if (went > 0.0) == (asked.by > 0.0) {
        Sense::With
    } else {
        Sense::Against
    };
    let number = told_pick(&series.pick);
    let bound = asked
        .set
        .joints
        .iter()
        .find(|bound| bound.source == series.source && bound.number == number && bound.joint != asked.wanted.joint);
    let binding = JointBindingOwned {
        joint: asked.wanted.joint.clone(),
        source: series.source.clone(),
        number,
        unit: found.meaning.unit,
        counts_per_turn: found.meaning.per_turn,
        ratio: found.ratio,
        sense,
        zero: zero(asked, (sense, &found), way.from),
    };
    Some(Ranked {
        cost: found.cost + if bound.is_some() { BOUND_ELSEWHERE } else { 0.0 },
        proposal: ProposalOwned {
            sure: sure_alone(&found, way),
            binding,
            from: way.from,
            to: way.to,
            far_at: way.far_at,
            measured_ratio: found.measured,
            other_ratios: MaxLen::new(found.others).expect("at most OTHER_RATIOS_MAX are taken"),
            over_noise: way.over_noise,
            is_unit_guessed: found.meaning.is_unit_guessed,
            are_counts_guessed: found.meaning.are_counts_guessed,
            bound_to: bound.map(|bound| bound.joint.clone()),
        },
    })
}

/// The value of the joint where the number is 0: it stood at a known value while the number was `from`.
fn zero(asked: &Asked<'_>, (sense, found): (Sense, &Fit), from: f64) -> PoseAmount {
    let sign = if sense == Sense::Against { -1.0 } else { 1.0 };
    let zero = asked.stood - sign * from * found.meaning.one / found.ratio;
    let (number, unit) = match asked.sort {
        Sort::Angle => (zero.to_degrees(), PoseUnit::Degree),
        Sort::Length => (zero * 1e3, PoseUnit::Millimetre),
    };
    // a hundredth of a degree or a millimetre: a hand knows no more. The 0.0 turns a -0 into 0
    let number = (number * 100.0).round() / 100.0 + 0.0;
    PoseAmount { number, unit }
}

/// How sure a proposal is that has no rival.
fn sure_alone(found: &Fit, way: Way) -> Sure {
    if found.meaning.is_unit_guessed || !found.is_common {
        return Sure::Guess;
    }
    let is_faint = way.over_noise.is_some_and(|times| times < FAR_OVER_NOISE);
    if is_faint || found.meaning.are_counts_guessed || !found.others.is_empty() {
        Sure::Likely
    } else {
        Sure::Sure
    }
}

/// The proposals of `ranked`, the best first, each less sure where another explains the move nearly as well.
fn judged(ranked: Vec<Ranked>) -> Vec<ProposalOwned> {
    let costs: Vec<f64> = ranked.iter().map(|one| one.cost).collect();
    let judge = |(nth, Ranked { cost, mut proposal }): (usize, Ranked)| {
        let has_rival = costs.iter().enumerate().any(|(other, own)| other != nth && own - cost <= RIVAL);
        if proposal.sure == Sure::Sure && (has_rival || proposal.bound_to.is_some()) {
            proposal.sure = Sure::Likely;
        }
        proposal
    };
    ranked.into_iter().enumerate().map(judge).collect()
}

/// The first `N` of `all`, and how many more there are.
fn most<T, const N: usize>(mut all: Vec<T>) -> (MaxLen<Vec<T>, N>, Count<Item, u32>) {
    let rest = all.split_off(all.len().min(N));
    (MaxLen::new(all).expect("cut to its most"), count_of(&rest))
}

fn count_of<T>(all: &[T]) -> Count<Item, u32> {
    Count::new(u32::try_from(all.len()).unwrap_or(u32::MAX))
}

/// `pick` as a binding holds it.
fn told_pick(pick: &NumberPick) -> NumberPickOwned {
    match pick {
        NumberPick::Whole => NumberPickOwned::Whole,
        NumberPick::Field(name) => NumberPickOwned::Field(short(name)),
        NumberPick::Channel(channel) => NumberPickOwned::Channel(*channel),
    }
}

#[cfg(test)]
#[path = "find/tests.rs"]
mod tests;
