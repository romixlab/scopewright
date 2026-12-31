//! Robots made up for these tests, and where their parts are.

#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

mod arm;
mod corpus;
mod folders;
mod fuzzed;
mod mjcf;
mod paths;
mod pose;
mod sdf;
mod sdf_files;
mod tree;
mod urdf;

use sw_robot::{Axis, Joint, JointValue, Kind, Metres, Part, PartIndex, Place, Position, Radians, Span, TurnMost};

fn part(name: &str) -> Part {
    Part { name: Some(name.to_owned()), shapes: Vec::new() }
}

fn metres(number: f64) -> Metres {
    Metres::bounded(number)
}

fn radians(number: f64) -> Radians {
    Radians::bounded(number)
}

fn angle(number: f64) -> JointValue {
    JointValue::Angle(radians(number))
}

fn length(number: f64) -> JointValue {
    JointValue::Length(metres(number))
}

fn position([x, y, z]: [f64; 3]) -> Position {
    Position { x: metres(x), y: metres(y), z: metres(z) }
}

fn turning(axis: Axis, from: f64, to: f64) -> Kind {
    Kind::Turning {
        axis,
        range: Span { from: radians(from), to: radians(to) },
        most: TurnMost::default(),
    }
}

fn continuous(axis: Axis) -> Kind {
    Kind::Continuous { axis, most: TurnMost::default() }
}

fn joint(name: &str, parts: (PartIndex, PartIndex), kind: Kind) -> Joint {
    Joint {
        name: Some(name.to_owned()),
        ..Joint::new(parts.0, parts.1, kind)
    }
}

/// Fails unless the origin and the directions of the X and Z axes are at these numbers, to a billionth.
#[track_caller]
fn assert_place(place: Place, at: [f64; 3], x_axis: [f64; 3], z_axis: [f64; 3]) {
    let numbers = |position: Position| [position.x.get(), position.y.get(), position.z.get()];
    let turned = |axis| numbers(place.turn.apply(position(axis)));
    for (there, wanted) in [
        (numbers(place.at), at),
        (turned([1.0, 0.0, 0.0]), x_axis),
        (turned([0.0, 0.0, 1.0]), z_axis),
    ] {
        let is_near = there.iter().zip(wanted).all(|(there, wanted)| (there - wanted).abs() < 1e-9);
        assert!(is_near, "{there:?} is not {wanted:?} in {place:?}");
    }
}
