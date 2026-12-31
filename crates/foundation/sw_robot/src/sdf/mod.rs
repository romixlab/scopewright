//! SDF, the format of Gazebo: links and joints in models, in metres and radians, each seen from any other.
//!
//! What it means is taken from its public specification, versions 1.4 to 1.12.

mod choice;
mod files;
mod frames;
mod joint;
mod pose;
mod shape;
mod tree;
mod walk;

pub(crate) use files::{Files, Sources};

use crate::error::RobotError;
use crate::folder::Folder;
use crate::notes::Notes;
use crate::tree::Robot;
use exact_units::Count;

/// The robot called `model` in these files, or the first.
pub(crate) fn read(sources: &Sources<'_>, folder: &dyn Folder, model: Option<&str>, notes: &mut Notes) -> Result<Robot, RobotError> {
    let found = walk::read(sources, model, notes)?;
    let mut shapes = shape::Shapes { frames: &found.frames, folder, count: Count::new(0) };
    let parts = found.links.iter().map(|link| shapes.part(link, notes)).collect::<Result<_, _>>()?;
    let reader = joint::Reader {
        frames: &found.frames,
        links: &found.links,
        joints: found.joints.iter().map(|joint| joint.frame).collect(),
    };
    let bonds = found.joints.iter().map(|joint| reader.bond(joint, notes)).collect::<Result<_, _>>()?;
    tree::build(&found, parts, bonds, notes)
}
