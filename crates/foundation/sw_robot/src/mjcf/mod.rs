//! MJCF, the format of `MuJoCo`: bodies in bodies, in metres and, unless the file says otherwise, degrees.
//!
//! What its documentation leaves open was tried out with `MuJoCo` 4.2.0.

mod compiler;
mod defaults;
mod equality;
mod files;
mod mesh;
mod shape;
mod turn;

pub(crate) use files::{Sources, gather};

use crate::build::{Builder, SHAPES_MAX, TreeError};
use crate::error::{RobotError, Why};
use crate::folder::Folder;
use crate::notes::{Notes, What};
use crate::place::{Axis, Place, Position, Turn};
use crate::tree::{Joint, JointValue, Kind, Part, PartIndex, Robot, SlideMost, Span, TurnMost};
use crate::units::{metres, radians};
use crate::xml::El;
use compiler::Compiler;
use defaults::{Classes, Styled};
use mesh::Meshes;

/// The most joints of one body: with more it would move in more ways than there are.
const JOINTS_MAX: u32 = 6;

/// The name of the part that everything stands on.
const WORLD: &str = "world";

/// The robot in these files, the first of which is the main one.
pub(crate) fn read(sources: &Sources<'_>, folder: &dyn Folder, notes: &mut Notes) -> Result<Robot, RobotError> {
    let root = sources.root();
    let sections = sources.children(root);
    let of_tag = |tag: &'static str| sections.iter().copied().filter(move |section| section.tag() == tag);
    let inside = |tag: &'static str| of_tag(tag).flat_map(|section| sources.children(section));
    for section in &sections {
        if !matches!(section.tag(), "compiler" | "default" | "asset" | "worldbody" | "equality") {
            notes.unread(*section);
        }
    }
    let compiler = Compiler::read(of_tag("compiler"), notes)?;
    let classes = Classes::read(of_tag("default"), sources)?;
    let meshes = Meshes::read(inside("asset"), (&compiler, &classes), (root.file(), folder), notes)?;
    let mut world = World {
        sources,
        compiler,
        classes,
        meshes,
        shapes: 0,
        parts: vec![Part { name: Some(WORLD.to_owned()), shapes: Vec::new() }],
        joints: Vec::new(),
    };
    world.walk(inside("worldbody"), notes)?;
    equality::read(inside("equality"), &mut world.joints, notes)?;
    let name = root.attribute("model").map(str::to_owned);
    tree(name, world.parts, world.joints).map_err(|why| root.refuse(Why::Tree(why)))
}

fn tree(name: Option<String>, parts: Vec<Part>, joints: Vec<Joint>) -> Result<Robot, TreeError> {
    let mut robot = Builder::new(name);
    for part in parts {
        robot.part(part)?;
    }
    for joint in joints {
        robot.joint(joint)?;
    }
    robot.finish()
}

/// What is read of the world so far, and what its elements are read with.
struct World<'a> {
    sources: &'a Sources<'a>,
    compiler: Compiler<'a>,
    classes: Classes<'a>,
    meshes: Meshes,
    shapes: u32,
    parts: Vec<Part>,
    joints: Vec<Joint>,
}

/// Where an element stands: in which part, in which frame of it, and the class it has by default.
#[derive(Clone, Copy)]
struct Context<'a> {
    part: PartIndex,
    frame: Place,
    class: Option<&'a str>,
}

impl<'a> World<'a> {
    /// Reads all bodies, each before those in it. The walk keeps its own list, so a deep file cannot use up the stack.
    fn walk(&mut self, inside: impl Iterator<Item = El<'a>>, notes: &mut Notes) -> Result<(), RobotError> {
        let ground = Context { part: PartIndex::new(0), frame: Place::default(), class: None };
        let mut left: Vec<(El<'a>, Context<'a>)> = inside.map(|child| (child, ground)).collect();
        left.reverse();
        while let Some((element, context)) = left.pop() {
            let inside = match element.tag() {
                "geom" => {
                    self.geom(element, context, notes)?;
                    continue;
                }
                "body" => self.body(element, context, notes)?,
                "frame" => self.frame(element, context)?,
                // read with their body
                "joint" | "freejoint" => continue,
                // these make bodies, and what hangs on them would be missing
                "replicate" | "composite" | "flexcomp" | "attach" => {
                    let what = format!("what <{}> makes", element.tag());
                    return Err(element.refuse(Why::Needs { what }));
                }
                _ => {
                    notes.unread(element);
                    continue;
                }
            };
            let children = self.sources.children(element);
            left.extend(children.into_iter().rev().map(|child| (child, inside)));
        }
        Ok(())
    }

    /// The element with what its class, or else the class of where it stands, says of such elements.
    fn styled(&self, element: El<'a>, class: Option<&'a str>) -> Result<Styled<'a>, RobotError> {
        self.classes.style(element, class)
    }

    fn geom(&mut self, element: El<'a>, context: Context<'a>, notes: &mut Notes) -> Result<(), RobotError> {
        self.shapes = self.shapes.saturating_add(1);
        if self.shapes > SHAPES_MAX.into() {
            return Err(element.refuse(Why::TooMany { what: "shapes", most: SHAPES_MAX.into() }));
        }
        let styled = self.styled(element, context.class)?;
        let shape = shape::read(&styled, &self.compiler, &self.meshes, notes)?;
        if let (Some(mut shape), Some(part)) = (shape, self.parts.get_mut(crate::tree::at(context.part))) {
            shape.place = context.frame.then(shape.place);
            part.shapes.push(shape);
        }
        Ok(())
    }

    /// The frame inside the element `<frame>`.
    fn frame(&self, element: El<'a>, context: Context<'a>) -> Result<Context<'a>, RobotError> {
        Ok(Context {
            part: context.part,
            frame: context.frame.then(self.place(element)?),
            class: element.attribute("childclass").or(context.class),
        })
    }

    /// The place a body or a frame has by its own attributes.
    fn place(&self, element: El<'a>) -> Result<Place, RobotError> {
        let plain = Styled::plain(element);
        let at = plain.numbers("pos")?.map(Position::of).unwrap_or_default();
        Ok(Place {
            at,
            turn: turn::read(&plain, &self.compiler)?.unwrap_or_default(),
        })
    }

    /// Adds a body with its joints. Between two joints of one body stands a part without a name or a shape.
    fn body(&mut self, element: El<'a>, context: Context<'a>, notes: &mut Notes) -> Result<Context<'a>, RobotError> {
        if element.attribute("mocap") == Some("true") {
            notes.tell(What::Setting { name: "mocap" }, element);
        }
        let place = context.frame.then(self.place(element)?);
        let class = element.attribute("childclass").or(context.class);
        let mut parent = context.part;
        let mut joints = Vec::new();
        for (joint, frame) in self.joints_of(element, class)? {
            joints.push(self.joint(&joint, frame, notes)?);
        }
        if joints.is_empty() {
            joints.push(Joint::new(parent, parent, Kind::Fixed));
        }
        let last = joints.len().saturating_sub(1);
        for (number, mut joint) in joints.into_iter().enumerate() {
            let name = element.attribute("name").filter(|_| number == last).map(str::to_owned);
            joint.parent = parent;
            joint.child = self.new_part(name, element)?;
            if number == 0 {
                joint.stand_at(place);
            }
            parent = joint.child;
            self.joints.push(joint);
        }
        Ok(Context { part: parent, frame: Place::default(), class })
    }

    fn new_part(&mut self, name: Option<String>, element: El<'_>) -> Result<PartIndex, RobotError> {
        let most = crate::build::PARTS_MAX;
        let there = u16::try_from(self.parts.len()).ok().filter(|there| *there < most);
        let index = there.ok_or_else(|| element.refuse(Why::TooMany { what: "parts", most: most.into() }))?;
        self.parts.push(Part { name, shapes: Vec::new() });
        Ok(PartIndex::new(index))
    }

    /// The joints of a body, also those in its frames, each with its frame.
    fn joints_of(&self, body: El<'a>, class: Option<&'a str>) -> Result<Vec<(Styled<'a>, Place)>, RobotError> {
        let start = Context { part: PartIndex::new(0), frame: Place::default(), class };
        let of = |element, context: Context<'a>| {
            let mut children = self.sources.children(element);
            children.retain(|child| matches!(child.tag(), "joint" | "freejoint" | "frame"));
            children.into_iter().rev().map(move |child| (child, context))
        };
        let mut left: Vec<_> = of(body, start).collect();
        let mut joints = Vec::new();
        while let Some((element, context)) = left.pop() {
            if element.tag() == "frame" {
                left.extend(of(element, self.frame(element, context)?));
            } else if joints.len() >= JOINTS_MAX as usize {
                return Err(element.refuse(Why::TooMany { what: "joints in one body", most: JOINTS_MAX }));
            } else {
                joints.push((self.styled(element, context.class)?, context.frame));
            }
        }
        Ok(joints)
    }

    /// The joint of the element, whose numbers are seen from `frame`. Its parts and origin are still to be filled in.
    fn joint(&self, joint: &Styled<'a>, frame: Place, notes: &mut Notes) -> Result<Joint, RobotError> {
        let nowhere = PartIndex::new(0);
        let kind = if joint.element.tag() == "freejoint" {
            Some("free")
        } else {
            joint.attribute("type")
        };
        let (kind, rest) = match kind {
            Some("free") => (Kind::Free, None),
            Some("ball") => {
                let most = self.range(joint, notes)?.map(|[_, to]| self.compiler.angle(to));
                (Kind::Ball { most }, None)
            }
            None | Some("hinge") => self.hinge(joint, frame, notes)?,
            Some("slide") => self.slide(joint, frame, notes)?,
            Some(_) => return Err(joint.bad("type")),
        };
        Ok(Joint {
            name: joint.element.attribute("name").map(str::to_owned),
            anchor: frame.point(joint.numbers("pos")?.map(Position::of).unwrap_or_default()),
            rest,
            ..Joint::new(nowhere, nowhere, kind)
        })
    }

    fn hinge(&self, joint: &Styled<'a>, frame: Place, notes: &mut Notes) -> Result<(Kind, Option<JointValue>), RobotError> {
        let (axis, most) = (axis(joint, frame)?, TurnMost::default());
        let kind = match self.range(joint, notes)?.map(|range| range.map(|number| self.compiler.angle(number))) {
            Some([from, to]) => Kind::Turning { axis, range: Span { from, to }, most },
            None => Kind::Continuous { axis, most },
        };
        let rest = self.compiler.angle(joint.number("ref")?.unwrap_or_default());
        Ok((kind, Some(JointValue::Angle(rest))))
    }

    fn slide(&self, joint: &Styled<'a>, frame: Place, notes: &mut Notes) -> Result<(Kind, Option<JointValue>), RobotError> {
        let range = self.range(joint, notes)?.map(|[from, to]| Span { from: metres(from), to: metres(to) });
        let rest = metres(joint.number("ref")?.unwrap_or_default());
        let kind = Kind::Sliding { axis: axis(joint, frame)?, range, most: SlideMost::default() };
        Ok((kind, Some(JointValue::Length(rest))))
    }

    /// The least and the most value as the file has them; `None` where the joint has no limits.
    fn range(&self, joint: &Styled<'a>, notes: &mut Notes) -> Result<Option<[f64; 2]>, RobotError> {
        let range = joint.numbers::<2>("range")?;
        let is_limited = match joint.attribute("limited") {
            None | Some("auto") => self.compiler.limits_by_range && range.is_some(),
            Some("true") => true,
            Some("false") => false,
            Some(_) => return Err(joint.bad("limited")),
        };
        if !is_limited {
            return Ok(None);
        }
        let range = range.filter(|[from, to]| from < to);
        if range.is_none() {
            let name = joint.element.attribute("name").unwrap_or("without a name");
            notes.tell(What::NoLimits { joint: crate::file_path::told(name) }, joint.element);
        }
        Ok(range)
    }
}

impl Joint {
    /// Puts the joint at `place` in its parent. The value of a free joint is the place itself, so there it is the rest.
    fn stand_at(&mut self, place: Place) {
        if self.kind == Kind::Free {
            self.rest = Some(JointValue::Place(place));
        } else {
            self.origin = place;
        }
    }
}

/// The axis of a joint in this frame, Z where the file does not say.
fn axis(joint: &Styled<'_>, frame: Place) -> Result<Axis, RobotError> {
    let along = joint.numbers("axis")?.unwrap_or([0.0, 0.0, 1.0]);
    // of length 1 before it is turned: a turn takes places, and those have a limit
    let along = Axis::new(along).ok_or_else(|| joint.bad("axis"))?.direction();
    Axis::new(frame.turn.apply(Position::of(along)).numbers()).ok_or_else(|| joint.bad("axis"))
}

/// The turn of a direction from the Z axis to `along`, the shortest way.
fn from_z(along: Axis) -> Turn {
    let [x, y, z] = along.direction();
    // half way between the two directions; straight down it is half a turn, about X as MuJoCo has it
    Turn::from_wxyz([1.0 + z, -y, x, 0.0]).unwrap_or_else(|| Turn::about(Axis::X, radians(std::f64::consts::PI)))
}
