//! The moments at which a joint is furthest from the second pose (FILE-35).
//!
//! Every value holds until the next one, so the error of a joint changes only where one of its two values does. The numbers of
//! both sides are read as steps, and the steps walked side by side: no moment in between is missed, whatever the rates are.

use crate::bound::as_binding;
use crate::ghost::{between, kind_of, moved, off, size};
use crate::moment::{Mover, pick_of};
use crate::{Answer, short};
use core::iter::Peekable;
use std::collections::BinaryHeap;
use std::sync::atomic::AtomicBool;
use sw_api_types::{LookupError, RunId, SessionSpan, SessionTime, TimeRange};
use sw_capture::Tick;
use sw_poses_api::{
    GhostOf, JointBindingOwned, JointErrorOwned, JointNameOwned, JointValue, PoseAngle, PoseErrorOwned, PoseLength, PoseSetOwned,
    WorstMomentOwned, WorstMomentsOwned,
};
use sw_robot::{Kind, Robot};
use sw_track_reads::{Precedence, Reply, TrackHost, Within, steps_of, tick, time, unknown};
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// What to search.
#[derive(Clone, Copy, Debug)]
pub struct Search<'a> {
    /// What the measured pose is compared with.
    pub against: GhostOf,
    /// Where to look; `None` for the whole session.
    pub range: Option<TimeRange>,
    /// The joints to look at; empty for all.
    pub joints: &'a [JointNameOwned],
    /// Most samples to read.
    pub items_max: Count<Item, u32>,
    /// Set by the caller to stop it.
    pub stop: &'a AtomicBool,
}

/// Refuses joints `set` does not bind.
///
/// # Errors
///
/// [PoseErrorOwned::NotBound] for the first of them.
pub fn check_joints(set: &PoseSetOwned, joints: &[JointNameOwned]) -> Answer<()> {
    let is_bound = |name: &JointNameOwned| set.joints.iter().any(|bound| bound.joint == name.0);
    joints.iter().all(is_bound).then_some(()).ok_or(PoseErrorOwned::NotBound)
}

/// The first moments of the largest errors of the robot of a pose set, as `search` says. It reads from the disk and may take
/// long: it runs on a thread of its own.
///
/// # Errors
///
/// A limit for more samples than it may read, before any is read; [LookupError::UnknownTape] for a recording that holds nothing of
/// the pose set; unavailable once it is stopped; an internal error when the project does not read.
pub fn worst(session: &impl TrackHost, (set, robot): (&PoseSetOwned, &Robot), search: &Search<'_>) -> Reply<WorstMomentsOwned> {
    let pairs = pairs_of(set, search);
    let (measured, other): (Vec<_>, Vec<_>) = pairs.into_iter().unzip();
    let (of_run, of_other, apart) = match search.against {
        GhostOf::Setpoint => (None, None, SessionSpan::new(0)),
        GhostOf::Run { shown, other } => (Some(shown), Some(other), between(session, set, (shown, other))?),
        GhostOf::Unknown(_) => return Err(unknown(LookupError::UnknownTape)),
    };
    let range = search.range.unwrap_or(ALL);
    let there = TimeRange { start: moved(range.start, apart), end: moved(range.end, apart) };
    let within = |run: Option<RunId>, range: TimeRange, items_max: Count<Item, u32>| Within { run, range, items_max, stop: search.stop };

    let (measured, read) = lines(session, (robot, &measured), &within(of_run, range, search.items_max))?;
    let left = Count::new(search.items_max.get().saturating_sub(read.get()));
    let (mut others, also_read) = lines(session, (robot, &other), &within(of_other, there, left))?;
    let back = SessionSpan::new(apart.get().saturating_neg());
    for held in others.iter_mut().flat_map(|line| &mut line.held) {
        held.from = tick(moved(time(held.from), back));
        held.until = tick(moved(time(held.until), back));
    }

    let samples = Count::new(read.get().saturating_add(also_read.get()));
    Ok(largest(measured.iter().zip(&others), samples))
}

/// The largest errors of `pairs`, each a joint as it is measured and what it is compared with, of which `samples` were read.
fn largest<'l>(pairs: impl Iterator<Item = (&'l Line, &'l Line)>, samples: Count<Item, u32>) -> WorstMomentsOwned {
    let mut found = WorstMomentsOwned { turning: None, sliding: None, samples };
    for (measured, other) in pairs {
        let Some(moment) = measured.worst_against(other) else { continue };
        let place = match moment.error.off {
            JointValue::Angle(_) => &mut found.turning,
            JointValue::Length(_) => &mut found.sliding,
            JointValue::Unknown(_) => continue,
        };
        if place.as_ref().is_none_or(|worst| is_worse(&moment, worst)) {
            *place = Some(moment);
        }
    }
    found
}

/// All the time a session can have.
const ALL: TimeRange = TimeRange {
    start: SessionTime::new(Nanos::new(i64::MIN)),
    end: SessionTime::new(Nanos::new(i64::MAX)),
};

/// Whether `moment` is a larger error than `worst`, or as large and earlier.
fn is_worse(moment: &WorstMomentOwned, worst: &WorstMomentOwned) -> bool {
    let (is, was) = (size(moment.error.off), size(worst.error.off));
    is > was || (is == was && moment.at.raw() < worst.at.raw())
}

/// Each joint to look at as it is measured, and what it is compared with: those without a setpoint are left out of a search
/// against setpoints.
fn pairs_of(set: &PoseSetOwned, search: &Search<'_>) -> Vec<(JointBindingOwned, JointBindingOwned)> {
    let is_asked = |bound: &&JointBindingOwned| search.joints.is_empty() || search.joints.iter().any(|name| name.0 == bound.joint);
    let other = |bound: &JointBindingOwned| {
        if matches!(search.against, GhostOf::Setpoint) {
            let setpoint = set.setpoints.iter().find(|setpoint| setpoint.joint == bound.joint)?;
            as_binding(set, setpoint)
        } else {
            Some(bound.clone())
        }
    };
    let asked = set.joints.iter().filter(is_asked);
    asked.filter_map(|bound| Some((bound.clone(), other(bound)?))).collect()
}

/// The values of a joint over time.
pub(crate) struct Line {
    pub(crate) joint: String,
    /// How it moves; `None` for one the robot does not have.
    pub(crate) kind: Option<Kind>,
    /// In order of time, apart.
    pub(crate) held: Vec<Held>,
}

/// A value of a joint that holds over a while.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Held {
    pub(crate) from: Tick,
    /// The first time after it.
    pub(crate) until: Tick,
    /// When its sample was taken.
    pub(crate) since: Tick,
    /// Which of two samples of one time counts: that of the recording with the greater one.
    pub(crate) precedence: Precedence,
    /// Radians or metres; `None` for a number that is no value of the joint.
    pub(crate) value: Option<f64>,
}

/// The values of the joints of `bindings` over the range of `within`, and how many samples were read.
pub(crate) fn lines(
    session: &impl TrackHost,
    (robot, bindings): (&Robot, &[JointBindingOwned]),
    within: &Within<'_>,
) -> Reply<(Vec<Line>, Count<Item, u32>)> {
    let mut lines: Vec<_> = (bindings.iter())
        .map(|binding| {
            let joint = binding.joint.to_string();
            Line { kind: kind_of(robot, &joint), joint, held: Vec::new() }
        })
        .collect();
    // a joint nothing can move keeps an empty line
    let movers = bindings.iter().enumerate().filter_map(|(line, binding)| {
        let mover = Mover::of(robot, binding).ok()?;
        Some(((line, mover), (binding.source.clone(), pick_of(&binding.number)?)))
    });
    let (movers, wanted): (Vec<_>, Vec<_>) = movers.unzip();
    let read = steps_of(session, (&wanted, within), |step| {
        let Some((line, mover)) = movers.get(step.place) else { return };
        let value = mover.value(step.number, step.unit).ok().filter(|value| value.is_sane());
        let value = value.and_then(|value| match value {
            sw_robot::JointValue::Angle(angle) => Some(angle.get()),
            sw_robot::JointValue::Length(length) => Some(length.get()),
            sw_robot::JointValue::Turn(_) | sw_robot::JointValue::Place(_) => None,
        });
        let held = Held {
            from: tick(step.from),
            until: tick(step.until),
            since: tick(step.since),
            precedence: step.precedence,
            value,
        };
        if let Some(line) = lines.get_mut(*line) {
            line.held.push(held);
        }
    })?;
    for line in &mut lines {
        line.held = one_line(core::mem::take(&mut line.held));
    }
    Ok((lines, read))
}

/// `held` of several recordings as one line. Where two hold a value, that of the later sample counts, and of two as late the one of
/// the recording with the greater precedence: as the pose at one time has it.
fn one_line(mut held: Vec<Held>) -> Vec<Held> {
    held.sort_by_key(|held| (held.from, held.until));
    let is_apart = held.windows(2).all(|pair| matches!(pair, [one, next] if one.until <= next.from));
    if is_apart {
        return held;
    }
    let mut edges: Vec<Tick> = held.iter().flat_map(|held| [held.from, held.until]).collect();
    edges.sort_unstable();
    edges.dedup();
    let mut coming = held.iter().enumerate().peekable();
    let mut holding = BinaryHeap::new();
    let mut line = Vec::with_capacity(edges.len());
    for pair in edges.windows(2) {
        let [from, until] = *pair else { continue };
        while let Some((place, next)) = coming.next_if(|(_, next)| next.from <= from) {
            holding.push((next.since, next.precedence, place));
        }
        let has_ended = |place: usize| held.get(place).is_none_or(|held| held.until <= from);
        while holding.peek().is_some_and(|(_, _, place)| has_ended(*place)) {
            holding.pop();
        }
        let top = holding.peek().and_then(|(_, _, place)| held.get(*place));
        line.extend(top.map(|top| Held { from, until, ..*top }));
    }
    line
}

impl Line {
    /// The first moment at which it is furthest from `other`; `None` where they never both have a value.
    fn worst_against(&self, other: &Self) -> Option<WorstMomentOwned> {
        let kind = self.kind?;
        let is_length = matches!(kind, Kind::Sliding { .. });
        let value = |number: f64| {
            if is_length {
                JointValue::Length(PoseLength::bounded(number))
            } else {
                JointValue::Angle(PoseAngle::bounded(number))
            }
        };
        let mut worst: Option<(Tick, JointValue)> = None;
        for (at, measured, other) in both(self.held.iter().peekable(), other.held.iter().peekable()) {
            let Some(off) = off(kind, value(measured), value(other)) else {
                continue;
            };
            if worst.is_none_or(|(_, worst)| size(off) > size(worst)) {
                worst = Some((at, off));
            }
        }
        let (at, off) = worst?;
        Some(WorstMomentOwned {
            at: time(at),
            error: JointErrorOwned { joint: short(&self.joint), off },
        })
    }
}

/// Each time from which on `one` and `other` hold two values, with both.
fn both<'h>(
    mut one: Peekable<impl Iterator<Item = &'h Held>>,
    mut other: Peekable<impl Iterator<Item = &'h Held>>,
) -> impl Iterator<Item = (Tick, f64, f64)> {
    core::iter::from_fn(move || {
        loop {
            let (first, second) = (*one.peek()?, *other.peek()?);
            if first.until <= second.until {
                one.next();
            } else {
                other.next();
            }
            let from = first.from.max(second.from);
            if from < first.until.min(second.until)
                && let Some((first, second)) = first.value.zip(second.value)
            {
                return Some((from, first, second));
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held((from, until): (i64, i64), recording: usize, value: f64) -> Held {
        Held {
            from: Tick(from),
            until: Tick(until),
            since: Tick(from),
            precedence: Precedence::of_place(recording),
            value: Some(value),
        }
    }

    fn told(line: &[Held]) -> Vec<(i64, i64, Option<f64>)> {
        line.iter().map(|held| (held.from.0, held.until.0, held.value)).collect()
    }

    #[test]
    fn the_later_sample_counts_and_the_earlier_one_holds_again_after_it() {
        let line = one_line(vec![held((0, 10), 0, 1.0), held((4, 6), 1, 2.0), held((10, 12), 0, 3.0)]);
        let wanted = [(0, 4, Some(1.0)), (4, 6, Some(2.0)), (6, 10, Some(1.0)), (10, 12, Some(3.0))];
        assert_eq!(told(&line), wanted);
    }

    #[test]
    fn of_two_samples_of_one_time_that_of_the_first_recording_counts() {
        let line = one_line(vec![held((0, 10), 1, 1.0), held((0, 10), 0, 2.0)]);
        assert_eq!(told(&line), [(0, 10, Some(2.0))]);
    }

    #[test]
    fn two_lines_are_compared_wherever_both_hold() {
        // the other one has a hole from 3 to 5 and ends before the first does
        let one = [held((0, 4), 0, 1.0), held((4, 20), 0, 2.0)];
        let other = [held((1, 3), 0, 10.0), held((5, 7), 0, 20.0)];
        let pairs: Vec<_> = both(one.iter().peekable(), other.iter().peekable()).collect();
        assert_eq!(pairs, [(Tick(1), 1.0, 10.0), (Tick(5), 2.0, 20.0)]);
    }

    #[test]
    fn a_number_that_is_no_value_hides_an_earlier_one() {
        let broken = Held { value: None, ..held((2, 4), 1, 0.0) };
        let line = one_line(vec![held((0, 6), 0, 1.0), broken]);
        let other = [held((0, 6), 0, 5.0)];
        let pairs: Vec<_> = both(line.iter().peekable(), other.iter().peekable()).collect();
        assert_eq!(pairs, [(Tick(0), 1.0, 5.0), (Tick(4), 1.0, 5.0)]);
    }
}
