//! What is said of each joint: its limits, the track that moves it, its value or why it has none. And what is said of all of
//! them at the foot.

use crate::words;
use sw_api_types::{SessionSpan, SourceRefOwned, TrackId, TrackRef};
use sw_commands::Posed;
use sw_poses::moment::Moment;
use sw_poses_api::{
    BaseAt, JointBindingOwned, JointStateAt, JointValue, NumberPickOwned, PoseAngle, PoseLength, PoseMomentOwned, SetpointOwned, Taken,
};
use sw_robot::{Joint, JointState, Kind, Robot};
use ww_si::Nanos;

/// What one number does to a joint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Moves {
    /// It turns.
    Turns,
    /// It slides.
    Slides,
    /// No single number moves it, or the robot does not have it.
    No(&'static str),
}

/// How a joint stands.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum State {
    /// It has a value.
    Held {
        value: JointValue,
        /// How far it is beyond its limits.
        beyond: Option<JointValue>,
        /// When it was measured; `None` for one that follows another joint.
        taken: Option<Taken>,
    },
    /// It has none, for this reason.
    Missing(String),
}

impl State {
    /// Its value with how far it is beyond its limits, or why it has none.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn words(&self) -> String {
        match self {
            Self::Held { value, beyond: None, .. } => words::amount(*value),
            Self::Held { value, beyond: Some(beyond), .. } => format!("{}, {}", words::amount(*value), beyond_text(*beyond)),
            Self::Missing(why) => format!("no value: {why}"),
        }
    }
}

/// A joint in the list.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Row {
    pub(crate) name: String,
    /// The part it moves, by its place in the robot; `None` for a joint the robot does not have.
    pub(crate) part: Option<usize>,
    pub(crate) moves: Moves,
    /// Its limits in words; `None` without any.
    pub(crate) limits: Option<String>,
    pub(crate) binding: Option<JointBindingOwned>,
    /// The number that tells it where to go.
    pub(crate) setpoint: Option<SetpointOwned>,
    /// The track it is bound to, where the project has it.
    pub(crate) track: Option<TrackId>,
    /// Its lanes: those of the tracks that move it or tell its setpoint, or those of the joint it follows. One for each take of
    /// a device.
    pub(crate) lanes: Vec<TrackRef>,
    /// The joint it follows.
    pub(crate) follows: Option<String>,
    pub(crate) state: State,
}

impl Row {
    /// Whether the lane of `track` is one of its own.
    pub(crate) fn has_lane(&self, track: TrackId) -> bool {
        self.lanes.iter().any(|lane| lane.track == track)
    }
}

/// A track and which number of it, as they are shown: `tip/motor`, `arm/state: msg.angle`, `arm/angles · channel 2`.
pub(crate) fn source_text(source: &SourceRefOwned, number: &NumberPickOwned) -> String {
    let of = format!("{}/{}", source.role.0.as_str(), source.path.as_str());
    let of = match number {
        NumberPickOwned::Field(field) => format!("{of}: {}", field.as_str()),
        NumberPickOwned::Channel(channel) if channel.get() > 0 => format!("{of} · channel {}", u32::from(channel.get()) + 1),
        _ => of,
    };
    sw_panels::shown(&of)
}

/// What `joint`, the one numbered `nth` from 0, is called.
pub(crate) fn name_of(joint: &Joint, nth: usize) -> String {
    joint.name.clone().unwrap_or_else(|| format!("joint {}", nth + 1))
}

/// The joints of the robot of `posed` that move, in the order of its file, and those only the set names. `tracks` are those of
/// the bindings, in their order, the one still written first, and `told` those of the setpoints; without a `moment` no joint has a value. It may be of the set as it was before a change.
pub(crate) fn rows(
    posed: &Posed,
    (tracks, told): (&[Vec<TrackRef>], &[Vec<TrackRef>]),
    moment: Option<(&Moment, &PoseMomentOwned)>,
) -> Vec<Row> {
    let robot = &posed.reading.robot;
    let lanes = |name: Option<&str>| {
        let nth = posed.set.joints.iter().position(|bound| Some(bound.joint.as_str()) == name)?;
        let setpoint = posed.set.setpoints.iter().position(|setpoint| Some(setpoint.joint.as_str()) == name);
        let told = setpoint.and_then(|nth| told.get(nth)).into_iter().flatten();
        Some(tracks.get(nth)?.iter().chain(told).copied().collect::<Vec<_>>())
    };
    let setpoint = |name: Option<&str>| {
        let mut all = posed.set.setpoints.iter();
        all.find(|setpoint| Some(setpoint.joint.as_str()) == name).cloned()
    };
    let bound = |name: Option<&str>| {
        let nth = posed.set.joints.iter().position(|bound| Some(bound.joint.as_str()) == name)?;
        // by the name: the set may have changed since the pose was read
        let state = moment.and_then(|(_, told)| told.joints.iter().find(|joint| Some(joint.joint.as_str()) == name));
        let state = state.map(|joint| joint.state);
        Some((
            posed.set.joints.get(nth)?.clone(),
            tracks.get(nth).and_then(|own| own.first()).map(|own| own.track),
            state,
        ))
    };
    let moving = robot.joints().iter().enumerate().filter(|(_, joint)| joint.kind.moves());
    let own = moving.map(|(nth, joint)| {
        let bound = bound(joint.name.as_deref());
        let state = match &bound {
            Some((_, _, state)) => state_of(*state),
            None if joint.follows.is_some() => following(moment.and_then(|(moment, _)| moment.pose().joints().get(nth).copied())),
            None => State::Missing("no track moves it".to_owned()),
        };
        let leader = joint.follows.as_ref().map(|follow| usize::from(follow.leader.get()));
        let led = leader.and_then(|leader| robot.joints().get(leader)).and_then(|joint| lanes(joint.name.as_deref()));
        Row {
            name: name_of(joint, nth),
            part: Some(usize::from(joint.child.get())),
            moves: moves(joint),
            limits: limits(joint.kind),
            setpoint: setpoint(joint.name.as_deref()),
            track: bound.as_ref().and_then(|(_, track, _)| *track),
            lanes: lanes(joint.name.as_deref()).or(led).unwrap_or_default(),
            binding: bound.map(|(binding, ..)| binding),
            follows: leader.and_then(|leader| robot.joints().get(leader).map(|joint| name_of(joint, leader))),
            state,
        }
    });
    let lost = posed.set.joints.iter().filter(|bound| robot.joint(bound.joint.as_str()).is_none());
    let lost = lost.filter_map(|binding| bound(Some(binding.joint.as_str()))).map(|(binding, track, state)| Row {
        name: binding.joint.to_string(),
        part: None,
        moves: Moves::No("The robot has no joint of this name."),
        limits: None,
        setpoint: setpoint(Some(binding.joint.as_str())),
        track,
        lanes: lanes(Some(binding.joint.as_str())).unwrap_or_default(),
        binding: Some(binding),
        follows: None,
        state: state_of(state),
    });
    own.chain(lost).collect()
}

fn moves(joint: &Joint) -> Moves {
    match joint.kind {
        _ if joint.name.is_none() => Moves::No("The robot file gives this joint no name to bind it by."),
        Kind::Turning { .. } | Kind::Continuous { .. } => Moves::Turns,
        Kind::Sliding { .. } => Moves::Slides,
        Kind::Fixed | Kind::Ball { .. } | Kind::Free => Moves::No("No single number moves this joint."),
    }
}

/// What the limits of a joint of this kind are, in words.
fn limits(kind: Kind) -> Option<String> {
    let (from, to) = match kind {
        Kind::Turning { range, .. } => (JointValue::Angle(range.from), JointValue::Angle(range.to)),
        Kind::Sliding { range: Some(range), .. } => (JointValue::Length(range.from), JointValue::Length(range.to)),
        _ => return None,
    };
    Some(format!("{} to {}", words::amount(from), words::amount(to)))
}

fn state_of(state: Option<JointStateAt>) -> State {
    match state {
        None => State::Missing("the pose is not read".to_owned()),
        Some(JointStateAt::Held { value, beyond, taken }) => State::Held { value, beyond, taken: Some(taken) },
        Some(JointStateAt::NoValue { why }) => State::Missing(words::why(why).to_owned()),
        Some(JointStateAt::Unknown(_)) => State::Missing("it is of a later version".to_owned()),
    }
}

/// How a joint stands that follows another one.
fn following(state: Option<JointState>) -> State {
    let told = |value| match value {
        sw_robot::JointValue::Angle(angle) => Some(JointValue::Angle(angle)),
        sw_robot::JointValue::Length(length) => Some(JointValue::Length(length)),
        sw_robot::JointValue::Turn(_) | sw_robot::JointValue::Place(_) => None,
    };
    let held = match state {
        Some(JointState::Within(value)) => told(value).map(|value| (value, None)),
        Some(JointState::Beyond { value, by }) => told(value).map(|value| (value, told(by))),
        _ => None,
    };
    held.map_or_else(
        || State::Missing("the joint it follows has no value".to_owned()),
        |(value, beyond)| State::Held { value, beyond, taken: None },
    )
}

/// How far `beyond` its limits a joint is, in words.
pub(crate) fn beyond_text(beyond: JointValue) -> String {
    let (is_under, by) = match beyond {
        JointValue::Angle(angle) => (angle.get() < 0.0, JointValue::Angle(PoseAngle::bounded(angle.get().abs()))),
        JointValue::Length(length) => (length.get() < 0.0, JointValue::Length(PoseLength::bounded(length.get().abs()))),
        JointValue::Unknown(_) => (false, beyond),
    };
    format!("{} {} its limits", words::amount(by), if is_under { "below" } else { "above" })
}

/// What is said of all joints at once.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Foot {
    /// The joint, or the base, with the oldest value, and its age.
    pub(crate) oldest: Option<(String, SessionSpan)>,
    /// How far the clocks of the values may be off, the largest that is known.
    pub(crate) clock_error: Option<Nanos<u64>>,
    /// Those whose clock nobody knows the error of.
    pub(crate) unsure: Vec<String>,
    /// The joints without a value.
    pub(crate) missing: Vec<String>,
    /// The joints beyond their limits, each with how far.
    pub(crate) beyond: Vec<String>,
    /// Why nobody knows how the base is turned, where a track should say so.
    pub(crate) base: Option<&'static str>,
}

/// What is said of the joints `rows`, and of the base as `told`.
pub(crate) fn foot(rows: &[Row], told: Option<&PoseMomentOwned>) -> Foot {
    let mut foot = Foot::default();
    let mut takens = Vec::new();
    for row in rows {
        match &row.state {
            State::Held { beyond, taken, .. } => {
                takens.extend(taken.map(|taken| (row.name.clone(), taken)));
                foot.beyond.extend(beyond.map(|beyond| format!("{} {}", row.name, beyond_text(beyond))));
            }
            State::Missing(_) => foot.missing.push(row.name.clone()),
        }
    }
    match told.and_then(|told| told.base) {
        Some(BaseAt::Held { taken, .. }) => takens.push(("base".to_owned(), taken)),
        Some(BaseAt::NoValue { why }) => foot.base = Some(words::why(why)),
        Some(BaseAt::Unknown(_)) | None => {}
    }
    foot.clock_error = takens.iter().filter_map(|(_, taken)| taken.clock_error).max();
    foot.unsure = takens
        .iter()
        .filter(|(_, taken)| taken.clock_error.is_none())
        .map(|(name, _)| name.clone())
        .collect();
    // of several as old the first in the list
    let oldest = takens.into_iter().rev().max_by_key(|(_, taken)| taken.age);
    foot.oldest = oldest.map(|(name, taken)| (name, taken.age));
    foot
}

/// The row of the joint that moves the part `part` of `robot`: its own, or that of the next joint towards the root that moves.
pub(crate) fn row_of_part(robot: &Robot, rows: &[Row], part: usize) -> Option<usize> {
    let mut part = part;
    // a tree has no more steps to its root than joints
    for _ in 0..=robot.joints().len() {
        if let Some(row) = rows.iter().position(|row| row.part == Some(part)) {
            return Some(row);
        }
        let joint = robot.joints().iter().find(|joint| usize::from(joint.child.get()) == part)?;
        part = usize::from(joint.parent.get());
    }
    None
}
