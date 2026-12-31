//! The ghost beside the robot: where the joint is asked to go, or where a proposal has it.

use super::Reads;
use std::sync::Arc;
use sw_api::Caller;
use sw_api_types::SessionTime;
use sw_commands::Posed;
use sw_panels::Failed;
use sw_poses::bound;
use sw_poses::moment::Moment;
use sw_poses_api::{JointBindingOwned, JointStateAt, PoseAmount, PoseUnit, ProposalOwned};
use sw_robot::{JointIndex, JointState, JointValue, Metres, Pose, Radians, Robot, Turn};
use ve_basics::calls::im_promise::{Promise, Spec};

/// A robot in a pose that is not its own.
pub(crate) struct Ghost {
    pub(crate) pose: Pose,
    /// How its base is turned; `None` where nobody knows.
    pub(crate) turn: Option<Turn>,
}

/// The robot as it stands in `moment`, with the joint `to` at another value. A joint without a value stands at 0, as the ghost
/// is there to show one joint.
pub(crate) fn target(robot: &Robot, moment: Option<&Moment>, (joint, to): (&str, PoseAmount)) -> Option<Ghost> {
    let own = robot.joint(joint)?;
    let value = match to.unit {
        PoseUnit::Millimetre => JointValue::Length(Metres::bounded(to.number / 1e3)),
        _ => JointValue::Angle(Radians::bounded(to.number.to_radians())),
    };
    let states = moment.map(|moment| moment.pose().joints()).unwrap_or_default();
    let mut values: Vec<(JointIndex, JointValue)> = Vec::new();
    for (nth, joint) in robot.joints().iter().enumerate() {
        let Some(index) = joint.name.as_deref().and_then(|name| robot.joint(name)) else {
            continue;
        };
        let known = match states.get(nth) {
            Some(JointState::Within(value) | JointState::Beyond { value, .. }) => Some(*value),
            _ => None,
        };
        let known = known.or(match joint.kind {
            _ if joint.follows.is_some() => None,
            sw_robot::Kind::Turning { .. } | sw_robot::Kind::Continuous { .. } => Some(JointValue::Angle(Radians::bounded(0.0))),
            sw_robot::Kind::Sliding { .. } => Some(JointValue::Length(Metres::bounded(0.0))),
            _ => None,
        });
        // one that follows is moved by its leader
        values.extend(known.filter(|_| joint.follows.is_none()).map(|value| (index, value)));
    }
    // the last of two values of a joint counts
    values.push((own, value));
    Some(Ghost {
        pose: robot.pose(&values).ok()?,
        turn: moment.and_then(Moment::turn),
    })
}

/// A read of the pose of a proposal.
struct Reading {
    at: SessionTime,
    answer: Promise<Moment, Failed>,
}

/// The proposal that is chosen, and the robot as it has it.
pub(super) struct Proposed {
    /// Its place among the proposals.
    pub(super) nth: usize,
    joint: String,
    /// The pose set as it is once the proposal is taken.
    posed: Arc<Posed>,
    /// When the joint was farthest.
    far_at: SessionTime,
    /// The pose read last, and its time.
    read: Option<(SessionTime, Moment)>,
    /// The time read last, whether it gave a pose or not.
    tried_at: Option<SessionTime>,
    /// The playhead at which the proposal has no value.
    empty_at: Option<SessionTime>,
    reading: Option<Reading>,
}

/// `posed` with `binding` in it.
fn with(posed: &Posed, binding: JointBindingOwned) -> Option<Posed> {
    let mut posed = posed.clone();
    bound::bind(&mut posed.set, binding).ok()?;
    Some(posed)
}

impl Proposed {
    /// The proposal `proposal`, the one numbered `nth` from 0; `None` where `posed` cannot take it.
    pub(super) fn new(posed: &Arc<Posed>, nth: usize, proposal: &ProposalOwned) -> Option<Self> {
        Some(Self {
            nth,
            joint: proposal.binding.joint.to_string(),
            posed: Arc::new(with(posed, proposal.binding.clone())?),
            far_at: proposal.far_at,
            read: None,
            tried_at: None,
            empty_at: None,
            reading: None,
        })
    }

    /// Whether the ghost stands at the playhead, and not where the joint was farthest.
    pub(super) fn is_at_playhead(&self) -> bool {
        self.empty_at.is_none() && self.read.as_ref().is_some_and(|(at, _)| *at != self.far_at)
    }

    /// Reads the pose at the playhead `head`, or where the joint was farthest while there is none at the playhead.
    pub(super) fn follow(&mut self, reads: &Reads, head: Option<SessionTime>) {
        self.take();
        if self.empty_at.is_some() && self.empty_at != head {
            self.empty_at = None;
        }
        let at = head.filter(|_| self.empty_at.is_none()).unwrap_or(self.far_at);
        if self.reading.is_some() || self.tried_at == Some(at) {
            return;
        }
        self.tried_at = Some(at);
        let (commands, posed) = (reads.commands.clone(), Arc::clone(&self.posed));
        let call = move |_: Caller| {
            let (commands, posed) = (commands.clone(), Arc::clone(&posed));
            async move { commands.standing(posed, at).await.map_err(Failed::from) }
        };
        self.reading = Some(Reading {
            at,
            answer: sw_panels::run(&reads.api, Spec::read("poses.ghost"), call),
        });
    }

    /// Takes the pose that was read.
    fn take(&mut self) {
        let Some(mut reading) = self.reading.take() else { return };
        if reading.answer.is_waiting() {
            self.reading = Some(reading);
            return;
        }
        // one that does not read is no ghost there, and is not asked for again
        let moment = reading.answer.take().and_then(Result::ok);
        let has_value = moment.as_ref().is_some_and(|moment| {
            let told = moment.told();
            let own = told.joints.iter().find(|joint| joint.joint.as_str() == self.joint);
            own.is_some_and(|joint| matches!(joint.state, JointStateAt::Held { .. }))
        });
        if !has_value && reading.at != self.far_at {
            self.empty_at = Some(reading.at);
            return;
        }
        if let Some(moment) = moment {
            self.read = Some((reading.at, moment));
        }
    }

    pub(super) fn ghost(&self) -> Option<Ghost> {
        let (_, moment) = self.read.as_ref()?;
        Some(Ghost { pose: moment.pose().clone(), turn: moment.turn() })
    }
}
