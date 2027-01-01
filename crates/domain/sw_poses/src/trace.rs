//! The path of a point of a robot over a while (FILE-37).
//!
//! Every value holds until the next one, so the point moves only where a value on the way to it changes. The path has a point at
//! each such time, thinned to a number a view can draw. Where a joint on the way has no value, it breaks and begins anew.

use crate::ghost::moved;
use crate::worst::{Held, Line, lines};
use crate::{Answer, short};
use core::ops::Range;
use std::sync::atomic::AtomicBool;
use sw_api_types::{SessionSpan, SessionTime, TimeRange};
use sw_capture::Tick;
use sw_poses_api::{
    JointBindingOwned, PoseErrorOwned, PosePoint, PoseSetOwned, TRACE_POINTS_MAX, TraceAtOwned, TraceBindingOwned, TracePoint,
};
use sw_robot::{Joint, JointIndex, JointValue, Kind, Metres, PartIndex, Placed, Position, Radians, Robot};
use sw_track_reads::{Reply, TrackHost, Within, time};
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Item;

/// How much a read of a path may cost.
#[derive(Clone, Copy, Debug)]
pub struct Most<'a> {
    /// Most samples to read.
    pub items_max: Count<Item, u32>,
    /// Set by the caller to stop it.
    pub stop: &'a AtomicBool,
}

/// The traced point of a pose set, and the joints on the way to it.
#[derive(Debug)]
pub struct Way<'r> {
    robot: &'r Robot,
    part: PartIndex,
    point: Position,
    span: SessionSpan,
    joints: Vec<JointBindingOwned>,
    /// A joint on the way that moves and that no track tells.
    unbound: Option<String>,
}

impl<'r> Way<'r> {
    /// That of the point `set` traces on `robot`.
    ///
    /// # Errors
    ///
    /// [PoseErrorOwned::NotBound] where it traces none, [PoseErrorOwned::NotInRobot] for a part the robot does not have.
    pub fn of(set: &PoseSetOwned, robot: &'r Robot) -> Answer<Self> {
        let TraceBindingOwned { part, point, span } = set.trace.as_ref().ok_or(PoseErrorOwned::NotBound)?;
        let part = robot.part(part.as_str()).ok_or(PoseErrorOwned::NotInRobot)?;
        let PosePoint { x, y, z } = *point;
        let mut way = Self {
            robot,
            part,
            point: Position { x, y, z },
            span: *span,
            joints: Vec::new(),
            unbound: None,
        };
        let mut at = part;
        while let Some(joint) = robot.joints().iter().find(|joint| joint.child == at) {
            way.need(set, joint);
            at = joint.parent;
        }
        Ok(way)
    }

    /// Takes in `joint`, which is on the way: its binding in `set`, or that of the joint it follows.
    fn need(&mut self, set: &PoseSetOwned, joint: &Joint) {
        if !joint.kind.moves() {
            return;
        }
        let bound = |joint: &Joint| set.joints.iter().find(|bound| Some(bound.joint.as_str()) == joint.name.as_deref());
        let leader = || self.robot.joints().get(usize::from(joint.follows?.leader.get()));
        match bound(joint).or_else(|| bound(leader()?)) {
            Some(binding) if self.joints.iter().any(|needed| needed.joint == binding.joint) => {}
            Some(binding) => self.joints.push(binding.clone()),
            None => self.unbound = Some(joint.name.clone().unwrap_or_default()),
        }
    }

    /// Reads the path up to `at` a time. It reads from the disk and may take long: it runs on a thread of its own.
    ///
    /// # Errors
    ///
    /// A limit for more samples than it may read, before any is read; unavailable once it is stopped; an internal error when the
    /// project does not read.
    pub fn read(&self, session: &impl TrackHost, at: SessionTime, most: Most<'_>) -> Reply<TraceAtOwned> {
        let back = SessionSpan::new(self.span.get().saturating_neg());
        // the point is where it is at `at` too
        let range = TimeRange { start: moved(at, back), end: moved(at, SessionSpan::new(1)) };
        let within = Within { run: None, range, items_max: most.items_max, stop: most.stop };
        let (lines, samples) = if self.unbound.is_some() {
            (Vec::new(), Count::new(0))
        } else {
            lines(session, (self.robot, &self.joints), &within)?
        };
        let (points, found) = self.points(&lines);
        Ok(TraceAtOwned {
            range,
            points: MaxLen::new(points).expect("thinned to its most"),
            found,
            samples,
            unbound: short(self.unbound.as_deref().unwrap_or_default()),
        })
    }

    /// The points of the path the values `lines` make, and how many there were before it was thinned.
    fn points(&self, lines: &[Line]) -> (Vec<TracePoint>, Count<Item, u32>) {
        let known = known(lines);
        let mut times: Vec<Tick> = lines.iter().flat_map(|line| &line.held).map(|held| held.from).collect();
        times.sort_unstable();
        times.dedup();
        let piece = |at: Tick| {
            let piece = known.partition_point(|span| span.end <= at);
            known.get(piece).filter(|span| span.start <= at).map(|_| piece)
        };
        let times: Vec<_> = times.into_iter().filter_map(|at| Some((at, piece(at)?))).collect();
        let mut points = Vec::new();
        let mut before = None;
        for (at, piece) in thinned(&times, TRACE_POINTS_MAX) {
            if let Some(point) = self.point_at(lines, at) {
                points.push(TracePoint { at: time(at), point, is_start: before != Some(piece) });
                before = Some(piece);
            }
        }
        (points, Count::new(u32::try_from(times.len()).unwrap_or(u32::MAX)))
    }

    /// Where the point is with the values `lines` have `at` a time.
    fn point_at(&self, lines: &[Line], at: Tick) -> Option<PosePoint> {
        let values: Option<Vec<(JointIndex, JointValue)>> = lines
            .iter()
            .map(|line| {
                let value = held_at(&line.held, at)?.value?;
                let value = if matches!(line.kind?, Kind::Sliding { .. }) {
                    JointValue::Length(Metres::bounded(value))
                } else {
                    JointValue::Angle(Radians::bounded(value))
                };
                Some((self.robot.joint(&line.joint)?, value))
            })
            .collect();
        let pose = self.robot.pose(&values?).ok()?;
        match pose.part(self.part)? {
            Placed::Known(place) => {
                let Position { x, y, z } = place.point(self.point);
                Some(PosePoint { x, y, z })
            }
            Placed::Unknown { .. } => None,
        }
    }
}

/// The value `line` holds `at` a time.
fn held_at(line: &[Held], at: Tick) -> Option<&Held> {
    line.get(line.partition_point(|held| held.until <= at)).filter(|held| held.from <= at)
}

/// The spans over which every one of `lines` has a value, in order of time.
fn known(lines: &[Line]) -> Vec<Range<Tick>> {
    let mut lines = lines.iter().map(spans);
    let Some(mut known) = lines.next() else { return Vec::new() };
    for line in lines {
        known = in_both(&known, &line);
    }
    known
}

/// The spans over which `line` has a value without a break.
fn spans(line: &Line) -> Vec<Range<Tick>> {
    let mut spans: Vec<Range<Tick>> = Vec::new();
    for held in line.held.iter().filter(|held| held.value.is_some()) {
        match spans.last_mut() {
            Some(last) if last.end == held.from => last.end = held.until,
            _ => spans.push(held.from..held.until),
        }
    }
    spans
}

/// Where a span of `one` and a span of `other` overlap.
fn in_both(one: &[Range<Tick>], other: &[Range<Tick>]) -> Vec<Range<Tick>> {
    let (mut one, mut other) = (one.iter().peekable(), other.iter().peekable());
    let mut both = Vec::new();
    while let (Some(first), Some(second)) = (one.peek(), other.peek()) {
        let overlap = first.start.max(second.start)..first.end.min(second.end);
        if first.end <= second.end {
            one.next();
        } else {
            other.next();
        }
        if overlap.start < overlap.end {
            both.push(overlap);
        }
    }
    both
}

/// At most `most` of `all`, evenly, the first and the last among them.
fn thinned<T: Copy>(all: &[T], most: usize) -> Vec<T> {
    if all.len() <= most {
        return all.to_vec();
    }
    let last = all.len().saturating_sub(1);
    let steps = most.saturating_sub(1).max(1);
    (0..most).filter_map(|nth| all.get(nth.saturating_mul(last) / steps).copied()).collect()
}

#[cfg(test)]
#[expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]
mod tests {
    use super::*;
    use sw_track_reads::Precedence;

    fn line(held: &[(i64, i64, Option<f64>)]) -> Line {
        let held = held.iter().map(|(from, until, value)| Held {
            from: Tick(*from),
            until: Tick(*until),
            since: Tick(*from),
            precedence: Precedence::of_place(0),
            value: *value,
        });
        Line { joint: "joint".to_owned(), kind: None, held: held.collect() }
    }

    fn told(known: &[Range<Tick>]) -> Vec<(i64, i64)> {
        known.iter().map(|span| (span.start.0, span.end.0)).collect()
    }

    #[test]
    fn a_path_is_known_where_every_joint_has_a_value() {
        let whole = line(&[(0, 5, Some(1.0)), (5, 20, Some(2.0))]);
        // a hole from 8 to 10, and from 15 on a number that is no value
        let broken = line(&[(2, 8, Some(1.0)), (10, 15, Some(1.0)), (15, 20, None)]);
        assert_eq!(told(&known(&[whole, broken])), [(2, 8), (10, 15)]);
        assert_eq!(told(&known(&[line(&[(0, 9, Some(1.0))]), line(&[])])), [], "a joint without a value anywhere");
    }

    #[test]
    fn a_thinned_path_keeps_its_ends() {
        let all: Vec<u32> = (0..10_000).collect();
        let few = thinned(&all, 1_000);
        assert_eq!((few.len(), few.first(), few.last()), (1_000, Some(&0), Some(&9_999)));
        assert!(few.windows(2).all(|pair| matches!(pair, [one, next] if one < next)), "none twice");
        assert_eq!(thinned(&all[..3], 1_000), [0, 1, 2]);
    }
}
