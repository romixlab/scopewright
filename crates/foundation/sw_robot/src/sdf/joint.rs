//! Joints: how a link moves on another. Some of them are two joints here, one after the other.

use super::frames::{FrameAt, Frames, Holder, INSIDE, To, WORLD};
use super::pose::{filled, is_yes};
use super::walk::{Thing, has_axis_of_model};
use crate::error::{RobotError, Why};
use crate::file_path::told;
use crate::notes::{Notes, What};
use crate::place::{Axis, Place, Position};
use crate::tree::{Kind, PartIndex, SlideMost, Span, TurnMost};
use crate::units::{NUMBER_MAX, metres, quantity, radians};
use crate::xml::El;
use std::collections::HashSet;

/// A joint of the file, between two links.
pub(super) struct Bond<'a> {
    pub(super) thing: &'a Thing<'a>,
    /// The link it hangs on; `None` is the world.
    pub(super) parent: Option<PartIndex>,
    pub(super) child: PartIndex,
    /// The place of the child on its parent where nothing has moved.
    pub(super) origin: Place,
    /// The point the axes go through, in the frame of the child.
    pub(super) anchor: Position,
    /// How it moves, one after the other from the parent on.
    pub(super) motions: Vec<Motion<'a>>,
}

/// One way a joint moves.
pub(super) struct Motion<'a> {
    /// What follows the name of the joint in the name of this motion.
    pub(super) suffix: &'static str,
    pub(super) kind: Kind,
    pub(super) follows: Option<Leader<'a>>,
}

/// What a motion follows, by a factor and an offset.
pub(super) enum Leader<'a> {
    /// The first motion of the same joint.
    First {
        factor: f64,
    },
    Mimic(Mimic<'a>),
}

/// The element `<mimic>`.
#[derive(Clone, Copy)]
pub(super) struct Mimic<'a> {
    pub(super) element: El<'a>,
    /// The frame of the joint that leads.
    pub(super) leader: FrameAt,
    /// Whether that is a joint at all, and no link or model.
    pub(super) leads_as_joint: bool,
    /// Whether its second axis leads.
    pub(super) is_second: bool,
    pub(super) factor: f64,
    pub(super) offset: f64,
}

/// What a joint is read with.
pub(super) struct Reader<'a> {
    pub(super) frames: &'a Frames<'a>,
    pub(super) links: &'a [Thing<'a>],
    /// The frames of all joints.
    pub(super) joints: HashSet<FrameAt>,
}

impl<'a> Reader<'a> {
    pub(super) fn bond(&self, joint: &'a Thing<'a>, notes: &mut Notes) -> Result<Bond<'a>, RobotError> {
        let element = joint.element;
        tell_unread(element, notes);
        let (parent, child) = (self.end(joint, "parent")?, self.end(joint, "child")?);
        let Some(child) = child.filter(|child| parent != Some(*child)) else {
            return Err(element.bad("child", element.needs_said("child")?));
        };
        let child_place = self.link(child);
        let from = parent.map_or_else(Place::default, |parent| self.link(parent));
        Ok(Bond {
            thing: joint,
            parent,
            child,
            origin: from.back().then(child_place),
            anchor: child_place.back().point(self.frames.place(joint.frame).at),
            motions: self.motions(joint, child_place, notes)?,
        })
    }

    /// Where a link is in the world.
    fn link(&self, part: PartIndex) -> Place {
        let link = self.links.get(crate::tree::at(part));
        link.map_or_else(Place::default, |link| self.frames.place(link.frame))
    }

    /// The link that `<parent>` or `<child>` names, or the frame of which it names; `None` is the world.
    fn end(&self, joint: &Thing<'a>, what: &'static str) -> Result<Option<PartIndex>, RobotError> {
        let name = joint.element.needs_said(what)?;
        if name == WORLD {
            return Ok(None);
        }
        let frame = self.frames.resolve(joint.element, joint.scope, To::Named { what, name })?;
        match self.frames.holder(frame) {
            Holder::World => Ok(None),
            Holder::Part(part) => Ok(Some(part)),
            Holder::Nothing => Err(joint.element.bad(what, name)),
        }
    }

    /// The ways the joint moves, with their axes in the frame of the child.
    fn motions(&self, joint: &Thing<'a>, child: Place, notes: &mut Notes) -> Result<Vec<Motion<'a>>, RobotError> {
        let element = joint.element;
        let still = |kind| Ok(vec![Motion { suffix: "", kind, follows: None }]);
        match element.needed("type")? {
            "fixed" => still(Kind::Fixed),
            "ball" => still(Kind::Ball { most: None }),
            // it ties the turns of two other joints together over a third link
            "gearbox" => Err(element.refuse(Why::Needs { what: "a joint of the type gearbox".to_owned() })),
            kind => self.moving(joint, kind, child, notes),
        }
    }

    /// The ways a joint moves that has an axis.
    fn moving(&self, joint: &Thing<'a>, kind: &str, child: Place, notes: &mut Notes) -> Result<Vec<Motion<'a>>, RobotError> {
        let axis = AxisOf::read(self, joint, "axis", child)?;
        match kind {
            "revolute" => Ok(vec![axis.turning("", joint, notes)?]),
            "continuous" => Ok(vec![axis.endless()?]),
            "prismatic" => Ok(vec![axis.sliding(joint, notes)?]),
            "universal" | "revolute2" => {
                let second = AxisOf::read(self, joint, "axis2", child)?;
                Ok(vec![axis.turning("", joint, notes)?, second.turning("axis2", joint, notes)?])
            }
            "screw" => Ok(vec![axis.turning("", joint, notes)?, axis.slide_of_screw(joint.element)?]),
            other => Err(joint.element.bad("type", other)),
        }
    }
}

/// Tells what of a joint is not read.
fn tell_unread(joint: El<'_>, notes: &mut Notes) {
    const READ: [&str; 6] = ["parent", "child", "pose", "axis", "thread_pitch", "screw_thread_pitch"];
    let has_two = matches!(joint.attribute("type"), Some("universal" | "revolute2"));
    for child in joint.children() {
        let is_axis = child.tag() == "axis" || has_two && child.tag() == "axis2";
        if is_axis {
            let is_read = |tag: &str| matches!(tag, "xyz" | "limit" | "mimic" | "use_parent_model_frame");
            for inner in child.children().filter(|inner| !is_read(inner.tag())) {
                notes.unread(inner);
            }
        } else if !READ.contains(&child.tag()) {
            notes.unread(child);
        }
    }
}

/// How far a screw goes for each radian, along its axis.
fn pitch(joint: El<'_>) -> Result<f64, RobotError> {
    if let Some(turn) = joint.said_number("screw_thread_pitch")? {
        return Ok(turn / std::f64::consts::TAU);
    }
    // the older one counts radians for each metre, and the other way round
    match joint.said_number("thread_pitch")? {
        Some(0.0) => Err(joint.bad("thread_pitch", "0")),
        Some(pitch) => Ok(-1.0 / pitch),
        None => Err(joint.refuse(Why::Missing { what: "screw_thread_pitch" })),
    }
}

/// An `<axis>` or `<axis2>`; without the element it is Z, without limits.
struct AxisOf<'a> {
    element: Option<El<'a>>,
    /// The axis in the frame of the child.
    along: Axis,
    mimic: Option<Mimic<'a>>,
}

impl<'a> AxisOf<'a> {
    fn read(reader: &Reader<'a>, joint: &Thing<'a>, tag: &str, child: Place) -> Result<Self, RobotError> {
        let element = joint.element.child(tag);
        let Some(axis) = element else {
            return Ok(Self {
                element,
                along: turned(reader, joint.frame, child, Axis::Z).unwrap_or(Axis::Z),
                mimic: None,
            });
        };
        let along = axis.said_numbers("xyz")?.unwrap_or([0.0, 0.0, 1.0]);
        let frame = frame_of(reader, joint, axis)?;
        let along = Axis::new(along).and_then(|along| turned(reader, frame, child, along));
        let along = along.ok_or_else(|| axis.bad("xyz", axis.said("xyz").ok().flatten().unwrap_or_default()))?;
        let mimic = axis.child("mimic").map(|mimic| mimic_of(reader, joint, mimic)).transpose()?;
        Ok(Self { element, along, mimic })
    }

    fn motion(&self, suffix: &'static str, kind: Kind) -> Motion<'a> {
        Motion { suffix, kind, follows: self.mimic.map(Leader::Mimic) }
    }

    fn turning(&self, suffix: &'static str, joint: &Thing<'a>, notes: &mut Notes) -> Result<Motion<'a>, RobotError> {
        let (axis, most) = (self.along, self.turn_most()?);
        let kind = match self.range(joint, notes)? {
            Some([from, to]) => Kind::Turning { axis, range: Span { from: radians(from), to: radians(to) }, most },
            None => Kind::Continuous { axis, most },
        };
        Ok(self.motion(suffix, kind))
    }

    fn endless(&self) -> Result<Motion<'a>, RobotError> {
        Ok(self.motion("", Kind::Continuous { axis: self.along, most: self.turn_most()? }))
    }

    /// The way of a screw along its axis, by how far it is turned.
    fn slide_of_screw(&self, joint: El<'_>) -> Result<Motion<'a>, RobotError> {
        let kind = Kind::Sliding { axis: self.along, range: None, most: SlideMost::default() };
        Ok(Motion {
            suffix: "slide",
            kind,
            follows: Some(Leader::First { factor: pitch(joint)? }),
        })
    }

    fn sliding(&self, joint: &Thing<'a>, notes: &mut Notes) -> Result<Motion<'a>, RobotError> {
        let range = self.range(joint, notes)?.map(|[from, to]| Span { from: metres(from), to: metres(to) });
        let [speed, force] = self.most()?;
        let most = SlideMost { speed: speed.and_then(quantity), force: force.and_then(quantity) };
        Ok(self.motion("", Kind::Sliding { axis: self.along, range, most }))
    }

    /// The least and the most value, one of which may be infinite; `None` where nothing ends it.
    fn range(&self, joint: &Thing<'a>, notes: &mut Notes) -> Result<Option<[f64; 2]>, RobotError> {
        let Some(limit) = self.element.and_then(|axis| axis.child("limit")) else {
            return Ok(None);
        };
        let from = bound(limit, "lower")?.unwrap_or(f64::NEG_INFINITY);
        let to = bound(limit, "upper")?.unwrap_or(f64::INFINITY);
        if from > to {
            notes.tell(What::NoLimits { joint: told(&joint.name) }, limit);
            return Ok(None);
        }
        Ok(Some([from, to]).filter(|_| from.is_finite() || to.is_finite()))
    }

    /// The most speed and effort. Less than 0 stands for none.
    fn most(&self) -> Result<[Option<f64>; 2], RobotError> {
        let Some(limit) = self.element.and_then(|axis| axis.child("limit")) else {
            return Ok([None, None]);
        };
        let most = |tag| Ok(bound(limit, tag)?.filter(|most| (0.0..=NUMBER_MAX).contains(most)));
        Ok([most("velocity")?, most("effort")?])
    }

    fn turn_most(&self) -> Result<TurnMost, RobotError> {
        let [speed, torque] = self.most()?;
        Ok(TurnMost {
            speed: speed.and_then(quantity),
            torque: torque.and_then(quantity),
        })
    }
}

/// A limit; infinite where it is larger than any robot has, which is how a file says that there is none.
fn bound(limit: El<'_>, tag: &'static str) -> Result<Option<f64>, RobotError> {
    let Some(text) = limit.said(tag)? else {
        return Ok(None);
    };
    let number = text.parse::<f64>().ok().filter(|number| !number.is_nan());
    let number = number.ok_or_else(|| limit.bad(tag, text))?;
    Ok(Some(if number.abs() > NUMBER_MAX {
        number.signum() * f64::INFINITY
    } else {
        number
    }))
}

/// The frame that the numbers of an axis are seen from.
fn frame_of<'a>(reader: &Reader<'a>, joint: &Thing<'a>, axis: El<'a>) -> Result<FrameAt, RobotError> {
    const FLAG: &str = "use_parent_model_frame";
    if let Some(name) = axis.child("xyz").and_then(|xyz| filled(xyz, "expressed_in")) {
        return reader.frames.resolve(axis, joint.scope, To::Named { what: "expressed_in", name });
    }
    let is_of_model = match axis.said(FLAG)? {
        Some(text) => is_yes(axis, FLAG, text)?,
        None => has_axis_of_model(reader.frames.version(joint.scope)),
    };
    Ok(if is_of_model {
        reader.frames.model(joint.scope)
    } else {
        joint.frame
    })
}

/// The axis `along`, given in a frame, as the child at the place `child` sees it.
fn turned(reader: &Reader<'_>, frame: FrameAt, child: Place, along: Axis) -> Option<Axis> {
    let turn = child.turn.back().then(reader.frames.place(frame).turn);
    Axis::new(turn.apply(Position::of(along.direction())).numbers())
}

fn mimic_of<'a>(reader: &Reader<'a>, joint: &Thing<'a>, mimic: El<'a>) -> Result<Mimic<'a>, RobotError> {
    let name = mimic.needed("joint")?;
    let leader = reader.frames.resolve(mimic, joint.scope, To::Named { what: "joint", name })?;
    let is_second = match filled(mimic, "axis") {
        None | Some("axis") => false,
        Some("axis2") => true,
        Some(other) => return Err(mimic.bad("axis", other)),
    };
    let factor = mimic.said_number("multiplier")?.unwrap_or(1.0);
    let offset = mimic.said_number("offset")?.unwrap_or_default();
    let reference = mimic.said_number("reference")?.unwrap_or_default();
    let leads_as_joint = reader.joints.contains(&leader);
    Ok(Mimic {
        element: mimic,
        leader,
        leads_as_joint,
        is_second,
        factor,
        offset: offset - factor * reference,
    })
}

impl Motion<'_> {
    /// The name of this motion of the joint called `joint`.
    pub(super) fn name(&self, joint: &str) -> String {
        match self.suffix {
            "" => joint.to_owned(),
            suffix => format!("{joint}{INSIDE}{suffix}"),
        }
    }
}
