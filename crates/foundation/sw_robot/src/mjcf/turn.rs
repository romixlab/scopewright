//! The five ways a file says how something is turned.

use super::compiler::{Compiler, Follows};
use super::defaults::Styled;
use super::from_z;
use crate::error::RobotError;
use crate::place::{Axis, Turn, cross, dot};
use crate::units::radians;
use crate::xml::El;

/// How the element is turned; `None` where it does not say. What it says itself counts more than what its class says,
/// in whichever way.
pub(super) fn read(styled: &Styled<'_>, compiler: &Compiler<'_>) -> Result<Option<Turn>, RobotError> {
    for level in styled.levels() {
        if let Some(turn) = of(level, compiler)? {
            return Ok(Some(turn));
        }
    }
    Ok(None)
}

fn of(element: El<'_>, compiler: &Compiler<'_>) -> Result<Option<Turn>, RobotError> {
    const WAYS: [&str; 5] = ["quat", "axisangle", "euler", "xyaxes", "zaxis"];
    let mut said = WAYS.into_iter().filter(|way| element.attribute(way).is_some());
    let Some(way) = said.next() else {
        return Ok(None);
    };
    let value = element.attribute(way).unwrap_or_default();
    if said.next().is_some() {
        return Err(element.bad("the first of two turns", value));
    }
    turn(element, way, compiler)?.map(Some).ok_or_else(|| element.bad(way, value))
}

/// The turn that the attribute `way` says; `None` where its numbers are no turn.
fn turn(element: El<'_>, way: &'static str, compiler: &Compiler<'_>) -> Result<Option<Turn>, RobotError> {
    Ok(match way {
        "quat" => element.numbers(way)?.and_then(Turn::from_wxyz),
        "axisangle" => element.numbers(way)?.and_then(|numbers| about(numbers, compiler)),
        "euler" => element.numbers(way)?.map(|angles| euler(angles, compiler)),
        "xyaxes" => element.numbers(way)?.and_then(axes),
        _ => element.numbers(way)?.and_then(Axis::new).map(from_z),
    })
}

fn about([x, y, z, angle]: [f64; 4], compiler: &Compiler<'_>) -> Option<Turn> {
    Some(Turn::about(Axis::new([x, y, z])?, compiler.angle(angle)))
}

fn euler(angles: [f64; 3], compiler: &Compiler<'_>) -> Turn {
    let mut turned = Turn::NONE;
    for (angle, (axis, follows)) in angles.into_iter().zip(compiler.euler) {
        let next = Turn::about(axis, compiler.angle(angle));
        turned = match follows {
            Follows::Thing => turned.then(next),
            Follows::Nothing => next.then(turned),
        };
    }
    turned
}

/// The turn to these X and Y axes. Y is made square to X.
fn axes([ax, ay, az, bx, by, bz]: [f64; 6]) -> Option<Turn> {
    let x = Axis::new([ax, ay, az])?.direction();
    let y = Axis::new([bx, by, bz])?.direction();
    let [zx, zy, zz] = Axis::new(cross(x, y))?.direction();
    let y = cross([zx, zy, zz], x);
    // first Z to its place, then about it until X fits
    let first = from_z(Axis::new([zx, zy, zz])?);
    let there = first.apply(crate::place::Position::of([1.0, 0.0, 0.0])).numbers();
    let angle = libm::atan2(-dot(there, y), dot(there, x));
    Some(first.then(Turn::about(Axis::Z, radians(angle))))
}
