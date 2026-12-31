//! Goes through the chosen model and all models in it, and collects their links and joints.

use super::choice::{Choice, choose, tell_others};
use super::files::{Sources, Version, version_of};
use super::frames::{Frame, FrameAt, Frames, Held, Opening, ScopeAt, To};
use super::pose::{self, Said, filled, is_yes};
use crate::build::PARTS_MAX;
use crate::error::{RobotError, Why};
use crate::file_path::FilePath;
use crate::notes::{Notes, What};
use crate::tree::PartIndex;
use crate::xml::El;
use exact_units::Bytes;
use std::collections::HashMap;

/// How much of included files may be gone through for one robot. Each may be included many times.
const READ_MAX: Bytes<u64> = Bytes::new(64 << 20);

/// A link or a joint, and its frame.
pub(super) struct Thing<'a> {
    pub(super) element: El<'a>,
    pub(super) scope: ScopeAt,
    pub(super) frame: FrameAt,
    /// Its name with those of the models it is in.
    pub(super) name: String,
    /// The part of a link; of a joint it says nothing.
    pub(super) part: PartIndex,
}

/// What the files of a robot say.
pub(super) struct Found<'a> {
    pub(super) name: &'a str,
    /// The main file.
    pub(super) file: &'a FilePath,
    /// Whether the whole robot stands still in the world.
    pub(super) is_static: bool,
    pub(super) frames: Frames<'a>,
    pub(super) links: Vec<Thing<'a>>,
    pub(super) joints: Vec<Thing<'a>>,
}

/// A model where it stands, included or not.
struct Instance<'a> {
    model: El<'a>,
    /// The element that says its place.
    placed_by: El<'a>,
    said: Said<'a>,
    is_static: bool,
    opening: Opening<'a>,
}

struct Walk<'a> {
    sources: &'a Sources<'a>,
    found: Found<'a>,
    /// What is still to be read, the next at the end. A deep file cannot use up the stack so.
    left: Vec<(El<'a>, ScopeAt)>,
    read: Bytes<u64>,
}

/// The links and joints of the robot called `model`, or of the first.
pub(super) fn read<'a>(sources: &'a Sources<'a>, model: Option<&str>, notes: &mut Notes) -> Result<Found<'a>, RobotError> {
    let root = sources.main();
    let choice = choose(root, model)?;
    tell_others(root, choice, notes)?;
    let version = version_of(root)?;
    let (frames, world) = Frames::new(choice.world, version);
    let found = Found {
        name: "",
        file: root.file(),
        is_static: false,
        frames,
        links: Vec::new(),
        joints: Vec::new(),
    };
    let mut walk = Walk { sources, found, left: Vec::new(), read: Bytes::new(0) };
    walk.start(choice, world, notes)?;
    while let Some((element, scope)) = walk.left.pop() {
        walk.element(element, scope, notes)?;
    }
    walk.found.frames.settle()?;
    Ok(walk.found)
}

impl<'a> Walk<'a> {
    /// Opens the robot, and reads the frames of the world that its place needs. Others may be tied to other models.
    fn start(&mut self, choice: Choice<'a>, world: ScopeAt, notes: &mut Notes) -> Result<(), RobotError> {
        let robot = self.instance(choice.model, notes)?;
        let frames = choice.world.children().filter(|child| child.tag() == "frame");
        let mut frames: HashMap<_, _> = frames.filter_map(|frame| Some((frame.attribute("name")?, frame))).collect();
        let mut needed = robot.said.seen_from;
        while let Some(frame) = needed.and_then(|name| frames.remove(name)) {
            let base = To::Frame(self.found.frames.model(world));
            let attached = filled(frame, "attached_to");
            let to = attached.map_or(base, |name| To::Named { what: "attached_to", name });
            // nothing in the robot is held by it, so only its place counts
            self.thing(frame, world, to, Held::World)?;
            needed = pose::read(frame)?.seen_from.or(attached);
        }
        (self.found.name, self.found.is_static) = (robot.opening.name, robot.is_static);
        self.open(&robot, world)
    }

    fn element(&mut self, element: El<'a>, scope: ScopeAt, notes: &mut Notes) -> Result<(), RobotError> {
        match element.tag() {
            "link" => self.link(element, scope),
            "joint" => self.joint(element, scope),
            "frame" => self.frame(element, scope),
            "model" | "include" => {
                let instance = self.instance(element, notes)?;
                if instance.is_static && !self.found.is_static {
                    notes.tell(What::Setting { name: "<static> of a model within the robot" }, element);
                }
                self.open(&instance, scope)
            }
            // read with their model
            "pose" | "static" => Ok(()),
            _ => {
                notes.unread(element);
                Ok(())
            }
        }
    }

    fn open(&mut self, instance: &Instance<'a>, scope: ScopeAt) -> Result<(), RobotError> {
        let frame = Frame {
            element: instance.placed_by,
            scope,
            base: Some(seen_from(&instance.said, To::Frame(self.found.frames.model(scope)))),
            place: instance.said.place,
            // the frames know which scope it opens
            held: Held::World,
        };
        let inside = self.found.frames.open(frame, &instance.opening)?;
        let start = self.left.len();
        self.left.extend(instance.model.children().map(|child| (child, inside)));
        if let Some(new) = self.left.get_mut(start..) {
            new.reverse();
        }
        Ok(())
    }

    fn link(&mut self, element: El<'a>, scope: ScopeAt) -> Result<(), RobotError> {
        let there = u16::try_from(self.found.links.len()).ok().filter(|there| *there < PARTS_MAX);
        let part = there.ok_or_else(|| element.refuse(Why::TooMany { what: "parts", most: PARTS_MAX.into() }))?;
        let model = To::Frame(self.found.frames.model(scope));
        let link = self.thing(element, scope, model, Held::Part(PartIndex::new(part)))?;
        self.found.links.push(link);
        Ok(())
    }

    /// A joint is seen from its child, and moves with it.
    fn joint(&mut self, element: El<'a>, scope: ScopeAt) -> Result<(), RobotError> {
        let child = To::Named { what: "child", name: element.needs_said("child")? };
        let joint = self.thing(element, scope, child, Held::To(child))?;
        self.found.joints.push(joint);
        Ok(())
    }

    /// A frame is seen from what it is attached to, or else from its model.
    fn frame(&mut self, element: El<'a>, scope: ScopeAt) -> Result<(), RobotError> {
        let attached = filled(element, "attached_to").map(|name| To::Named { what: "attached_to", name });
        let to = attached.unwrap_or(To::Frame(self.found.frames.model(scope)));
        self.thing(element, scope, to, Held::To(to)).map(|_| ())
    }

    /// Adds the frame of an element that has a name. Its place is seen from `base` where it names nothing else.
    fn thing(&mut self, element: El<'a>, scope: ScopeAt, base: To<'a>, held: Held<'a>) -> Result<Thing<'a>, RobotError> {
        let said = pose::read(element)?;
        let base = Some(seen_from(&said, base));
        let frame = Frame { element, scope, base, place: said.place, held };
        let (frame, name) = self.found.frames.add(frame, element.needed("name")?)?;
        let part = if let Held::Part(part) = held { part } else { PartIndex::new(0) };
        Ok(Thing { element, scope, frame, name, part })
    }

    /// The model of a `<model>` or an `<include>`, which may say some things in its place.
    fn instance(&mut self, element: El<'a>, notes: &mut Notes) -> Result<Instance<'a>, RobotError> {
        if element.tag() == "include" {
            return self.included(element, notes);
        }
        let opening = Opening {
            name: element.needed("name")?,
            version: version_of(element)?,
            is_merged: false,
            canonical: filled(element, "canonical_link"),
            placement: filled(element, "placement_frame"),
        };
        let is_static = is_static(element)?.unwrap_or(false);
        Ok(Instance {
            model: element,
            placed_by: element,
            said: pose::read(element)?,
            is_static,
            opening,
        })
    }

    fn included(&mut self, include: El<'a>, notes: &mut Notes) -> Result<Instance<'a>, RobotError> {
        let model = self.model_of(include, notes)?;
        let own = self.instance(model, notes)?;
        let placement = include.said("placement_frame")?;
        let placed_by = placed_by(include, model, placement)?;
        let merges = filled(include, "merge").unwrap_or("false");
        Ok(Instance {
            model,
            placed_by,
            said: pose::read(placed_by)?,
            is_static: is_static(include)?.unwrap_or(own.is_static),
            opening: Opening {
                name: include.said("name")?.unwrap_or(own.opening.name),
                is_merged: is_yes(include, "merge", merges)?,
                placement: placement.or(own.opening.placement),
                ..own.opening
            },
        })
    }

    /// The model that an `<include>` names. Its file counts once more, and what else is in both is told.
    fn model_of(&mut self, include: El<'a>, notes: &mut Notes) -> Result<El<'a>, RobotError> {
        let model = self.sources.included(include)?;
        self.count(include, model.outermost().len())?;
        tell_beside(include, model, notes)?;
        Ok(model)
    }

    /// Counts a file that is gone through once more.
    fn count(&mut self, include: El<'a>, len: Bytes<u64>) -> Result<(), RobotError> {
        self.read += len;
        if self.read > READ_MAX {
            let most = u32::try_from(READ_MAX.get()).unwrap_or(u32::MAX);
            return Err(include.refuse(Why::TooMany { what: "bytes in all the models it includes", most }));
        }
        Ok(())
    }
}

/// Which of the two says the place of the model. A frame that the include wants somewhere needs its pose.
fn placed_by<'a>(include: El<'a>, model: El<'a>, placement: Option<&str>) -> Result<El<'a>, RobotError> {
    match (include.child("pose"), placement) {
        (Some(_), _) => Ok(include),
        (None, None) => Ok(model),
        (None, Some(_)) => Err(include.refuse(Why::Missing { what: "pose" })),
    }
}

/// Tells what of an `<include>` and of the file it names is not read. What would change the model is refused.
fn tell_beside(include: El<'_>, model: El<'_>, notes: &mut Notes) -> Result<(), RobotError> {
    for child in include.children() {
        match child.tag() {
            "uri" | "name" | "pose" | "static" | "placement_frame" => {}
            // these change the model that is included, or tie it to others
            "params" | "joint" | "frame" | "link" | "model" => {
                let what = format!("<{}> in an <include>", child.tag());
                return Err(child.refuse(Why::Needs { what }));
            }
            _ => notes.unread(child),
        }
    }
    for other in model.outermost().children().filter(|other| !other.is(model)) {
        notes.unread(other);
    }
    Ok(())
}

/// What a pose is seen from: what it names, or else `other`.
pub(super) fn seen_from<'a>(said: &Said<'a>, other: To<'a>) -> To<'a> {
    said.seen_from.map_or(other, |name| To::Named { what: "relative_to", name })
}

/// What the element says of standing still; `None` where it says nothing.
fn is_static(element: El<'_>) -> Result<Option<bool>, RobotError> {
    element.said("static")?.map(|text| is_yes(element, "static", text)).transpose()
}

/// Whether the axis of a joint is seen from its model where the file does not say it: so before SDF 1.5.
pub(super) fn has_axis_of_model(version: Version) -> bool {
    version < Version::new(5)
}
