//! A second pose of the same robot, and how far the measured one is from it (FILE-35): the setpoints of the joints, or another
//! recording at the same time after its start.

use crate::bound::as_binding;
use crate::moment::{Moment, moment_at, moment_in};
use crate::short;
use sw_api_types::{LookupError, RunId, SessionSpan, SessionTime, SourceRefOwned};
use sw_poses_api::{
    GhostMomentOwned, GhostOf, JointErrorOwned, JointStateAt, JointValue, POSE_RUNS_MAX, PoseAngle, PoseLength, PoseRunOwned,
    PoseRunsOwned, PoseSetOwned, WorstJointsOwned,
};
use sw_robot::{Kind, Robot};
use sw_track_reads::{Reply, SourceRun, TrackHost, runs_of, unknown};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos};

/// The second pose at a time, and how far each joint is off.
#[derive(Debug, Clone, PartialEq)]
pub struct Ghost {
    /// The second pose. That of another recording has its own times.
    pub moment: Moment,
    /// The joints with a value on both sides, in the order of the set: each measured value less the other one.
    pub errors: Vec<JointErrorOwned>,
}

impl Ghost {
    /// The ghost as the command API tells it.
    #[must_use]
    pub fn told(&self) -> GhostMomentOwned {
        GhostMomentOwned {
            pose: self.moment.told(),
            errors: MaxLen::new(self.errors.clone()).expect("as many as the pose set has joints at most"),
            worst: self.worst(),
        }
    }

    /// The joints furthest off: of those that turn, and of those that slide.
    #[must_use]
    pub fn worst(&self) -> WorstJointsOwned {
        let mut worst = WorstJointsOwned { turning: None, sliding: None };
        for error in &self.errors {
            let place = match error.off {
                JointValue::Angle(_) => &mut worst.turning,
                JointValue::Length(_) => &mut worst.sliding,
                JointValue::Unknown(_) => continue,
            };
            if place.as_ref().is_none_or(|worst| size(error.off) > size(worst.off)) {
                *place = Some(error.clone());
            }
        }
        worst
    }
}

/// How large `off` is, whichever way it is.
pub(crate) fn size(off: JointValue) -> f64 {
    match off {
        JointValue::Angle(angle) => angle.get().abs(),
        JointValue::Length(length) => length.get().abs(),
        JointValue::Unknown(_) => 0.0,
    }
}

/// The pose `of` compares the robot of `posed` with `at` a time, and how far the measured one is from it. It may wait for the
/// disk, so a window calls it off its thread.
///
/// # Errors
///
/// [LookupError::UnknownTape] for a recording that holds nothing of the pose set; an internal error when the project does not
/// read.
pub fn ghost_at(session: &impl TrackHost, posed: (&PoseSetOwned, &Robot), (of, at): (GhostOf, SessionTime)) -> Reply<Ghost> {
    let (set, robot) = posed;
    let (measured, moment, is_compared): (_, _, Vec<bool>) = match of {
        GhostOf::Setpoint => {
            let told = told_to_go(set);
            let has = |joint: &str| set.setpoints.iter().any(|setpoint| setpoint.joint.as_str() == joint);
            let has = set.joints.iter().map(|bound| has(bound.joint.as_str())).collect();
            (moment_at(session, posed, at)?, moment_at(session, (&told, robot), at)?, has)
        }
        GhostOf::Run { shown, other } => {
            let there = moved(at, between(session, set, (shown, other))?);
            let all = vec![true; set.joints.len()];
            (moment_in(session, shown, (posed, at))?, moment_in(session, other, (posed, there))?, all)
        }
        GhostOf::Unknown(_) => return Err(unknown(LookupError::UnknownTape)),
    };
    let pairs = measured.joints().iter().zip(moment.joints()).zip(is_compared);
    let errors = pairs.filter(|(_, is_compared)| *is_compared).filter_map(|(((name, measured), (_, other)), _)| {
        let (JointStateAt::Held { value: measured, .. }, JointStateAt::Held { value: other, .. }) = (measured, other) else {
            return None;
        };
        let off = off(kind_of(robot, name)?, *measured, *other)?;
        Some(JointErrorOwned { joint: short(name), off })
    });
    let errors = errors.collect();
    Ok(Ghost { moment, errors })
}

/// `set` with its joints moved by their setpoints and nothing shown beside them; one without a setpoint stays as it is measured.
fn told_to_go(set: &PoseSetOwned) -> PoseSetOwned {
    let mut told = set.clone();
    // arrows and colours are of the measured robot
    told.arrows = MaxLen::default();
    told.colour = None;
    for bound in told.joints.iter_mut() {
        let setpoint = set.setpoints.iter().find(|setpoint| setpoint.joint == bound.joint);
        if let Some(binding) = setpoint.and_then(|setpoint| as_binding(set, setpoint)) {
            *bound = binding;
        }
    }
    told
}

/// How the joint `name` of `robot` moves.
pub(crate) fn kind_of(robot: &Robot, name: &str) -> Option<Kind> {
    let index = robot.joint(name)?;
    Some(robot.joints().get(usize::from(index.get()))?.kind)
}

/// `measured` less `other`, of a joint of this kind: one that turns without an end is at most half a turn off. `None` for an angle
/// and a length.
pub(crate) fn off(kind: Kind, measured: JointValue, other: JointValue) -> Option<JointValue> {
    match (measured, other) {
        (JointValue::Angle(measured), JointValue::Angle(other)) => {
            let off = measured.get() - other.get();
            let turns = if matches!(kind, Kind::Continuous { .. }) {
                (off / core::f64::consts::TAU).round()
            } else {
                0.0
            };
            Some(JointValue::Angle(PoseAngle::bounded(off - turns * core::f64::consts::TAU)))
        }
        (JointValue::Length(measured), JointValue::Length(other)) => {
            Some(JointValue::Length(PoseLength::bounded(measured.get() - other.get())))
        }
        _ => None,
    }
}

/// `at`, `by` later.
pub(crate) fn moved(at: SessionTime, by: SessionSpan) -> SessionTime {
    SessionTime::new(Nanos::new(at.raw().saturating_add(by.get())))
}

/// From the start of the recording `shown` to that of `other`.
///
/// # Errors
///
/// [LookupError::UnknownTape] for one that holds nothing `set` binds.
pub(crate) fn between(session: &impl TrackHost, set: &PoseSetOwned, (shown, other): (RunId, RunId)) -> Reply<SessionSpan> {
    let runs = runs_of(session, &sources_of(set), |run| run == shown || run == other)?;
    let start = |of: RunId| {
        let run = runs.iter().find(|run| run.run == of);
        run.map(|run| run.start.raw()).ok_or_else(|| unknown(LookupError::UnknownTape))
    };
    Ok(SessionSpan::new(start(other)?.saturating_sub(start(shown)?)))
}

/// The recordings that hold a track of a joint `set` binds, by their start.
///
/// # Errors
///
/// An internal error when the project does not read.
pub fn runs(session: &impl TrackHost, set: &PoseSetOwned) -> Reply<PoseRunsOwned> {
    // the base stands last: a recording of it alone has no joint to compare
    let joints_in = |run: &SourceRun| run.has.iter().filter(|place| **place < set.joints.len()).count();
    let found = runs_of(session, &sources_of(set), |_| true)?;
    let told = found.iter().map(|run| (run, joints_in(run))).filter(|(_, joints)| *joints > 0);
    let mut runs: Vec<_> = told
        .map(|(run, joints)| PoseRunOwned {
            run: run.run,
            name: short(&run.name),
            start: run.start,
            joints: Count::new(u16::try_from(joints).unwrap_or(u16::MAX)),
        })
        .collect();
    let left_out = runs.len().saturating_sub(POSE_RUNS_MAX);
    runs.truncate(POSE_RUNS_MAX);
    Ok(PoseRunsOwned {
        runs: MaxLen::new(runs).expect("cut to its most"),
        left_out: Count::new(u32::try_from(left_out).unwrap_or(u32::MAX)),
    })
}

/// The sources of the joints of `set`, in their order, then that of its base.
fn sources_of(set: &PoseSetOwned) -> Vec<SourceRefOwned> {
    let joints = set.joints.iter().map(|bound| bound.source.clone());
    joints.chain(set.base.as_ref().map(|base| base.source.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_robot::{FilePath, MemoryFolder};

    fn degrees(off: Option<JointValue>) -> f64 {
        match off {
            Some(JointValue::Angle(angle)) => angle.get().to_degrees(),
            other => panic!("no angle: {other:?}"),
        }
    }

    #[test]
    fn a_joint_without_an_end_is_at_most_half_a_turn_off() {
        let mut folder = MemoryFolder::new(None);
        let file = FilePath::new("arm.urdf").unwrap();
        folder.put(file.clone(), crate::fixtures::ARM_FILE.as_bytes().to_vec());
        let robot = sw_robot::read(&folder, &file).unwrap().robot;
        let angle = |degrees: f64| JointValue::Angle(PoseAngle::bounded(degrees.to_radians()));
        let (elbow, shoulder) = (kind_of(&robot, "elbow").unwrap(), kind_of(&robot, "shoulder").unwrap());
        for (measured, other, wanted) in [(350.0, 10.0, -20.0), (10.0, 350.0, 20.0), (725.0, 0.0, 5.0), (30.0, 50.0, -20.0)] {
            let is = degrees(off(elbow, angle(measured), angle(other)));
            assert!((is - wanted).abs() < 1e-9, "{measured} less {other} is {is}, not {wanted}");
        }
        let is = degrees(off(shoulder, angle(350.0), angle(10.0)));
        assert!((is - 340.0).abs() < 1e-9, "one with ends does not go round: {is}");
        assert_eq!(off(shoulder, angle(1.0), JointValue::Length(PoseLength::bounded(1.0))), None);
    }
}
