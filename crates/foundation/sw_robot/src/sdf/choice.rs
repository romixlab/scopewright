//! Which model of a file is the robot, and which others there are.

use crate::error::{RobotError, Why};
use crate::file_path::told;
use crate::notes::{Notes, What};
use crate::xml::El;

/// The model that is read, and the element it stands in: a `<world>` or the whole file.
#[derive(Clone, Copy)]
pub(super) struct Choice<'a> {
    /// The `<model>`, or an `<include>` in its place.
    pub(super) model: El<'a>,
    pub(super) world: El<'a>,
}

/// Every model of a file, also those in its worlds, in their order.
fn models<'a>(root: El<'a>) -> impl Iterator<Item = Choice<'a>> {
    let of = |world: El<'a>| {
        let models = world.children().filter(|child| matches!(child.tag(), "model" | "include"));
        models.map(move |model| Choice { model, world })
    };
    let worlds = root.children().filter(|child| child.tag() == "world");
    of(root).chain(worlds.flat_map(of))
}

/// The name of a model. One that is included without a name has that of its folder here.
fn name(model: El<'_>) -> Result<&str, RobotError> {
    if model.tag() == "model" {
        return model.needed("name");
    }
    match model.said("name")? {
        Some(name) => Ok(name),
        None => model.needs_said("uri").map(|uri| uri.trim_end_matches('/').rsplit('/').next().unwrap_or(uri)),
    }
}

/// The model called `wanted`, or else the first.
pub(super) fn choose<'a>(root: El<'a>, wanted: Option<&str>) -> Result<Choice<'a>, RobotError> {
    for choice in models(root) {
        let is_wanted = match wanted {
            Some(wanted) => name(choice.model)? == wanted,
            None => true,
        };
        if is_wanted {
            return Ok(choice);
        }
    }
    Err(match wanted {
        Some(wanted) => root.bad("the name of a model in this file", wanted),
        None => root.refuse(Why::Missing { what: "a model" }),
    })
}

/// Tells what stands beside the chosen model: other models by their names, and all else.
pub(super) fn tell_others(root: El<'_>, chosen: Choice<'_>, notes: &mut Notes) -> Result<(), RobotError> {
    for other in models(root).filter(|other| !other.model.is(chosen.model)) {
        notes.tell(What::Model { name: told(name(other.model)?) }, other.model);
    }
    let worlds = root.children().filter(|child| child.tag() == "world");
    let around = root.children().chain(worlds.flat_map(El::children));
    for element in around.filter(|element| !matches!(element.tag(), "model" | "include" | "world" | "frame")) {
        notes.unread(element);
    }
    Ok(())
}
