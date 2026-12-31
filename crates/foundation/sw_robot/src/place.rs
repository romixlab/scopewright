//! Places: where something is and how it is turned.

use crate::units::{Metres, Radians, is_sane, metres, radians};

/// Below this length a direction or a quaternion says nothing.
const LENGTH_MIN: f64 = 1e-9;

/// `v` with the length 1; `None` where it has none.
fn unit<const N: usize>(v: [f64; N]) -> Option<[f64; N]> {
    // divided by its largest number first, so that no square overflows
    let largest = v.iter().fold(0.0_f64, |most, part| most.max(part.abs()));
    if !v.iter().all(|part| part.is_finite()) || largest < LENGTH_MIN {
        return None;
    }
    let scaled = v.map(|part| part / largest);
    let length = scaled.iter().map(|part| part * part).sum::<f64>().sqrt();
    Some(scaled.map(|part| part / length))
}

pub(crate) fn cross([ax, ay, az]: [f64; 3], [bx, by, bz]: [f64; 3]) -> [f64; 3] {
    [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
}

pub(crate) fn dot([ax, ay, az]: [f64; 3], [bx, by, bz]: [f64; 3]) -> f64 {
    ax * bx + ay * by + az * bz
}

/// A point in the frame of a part, or a step from one point to another.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Position {
    /// Along the X axis.
    pub x: Metres,
    /// Along the Y axis.
    pub y: Metres,
    /// Along the Z axis.
    pub z: Metres,
}

impl Position {
    /// The point at these three numbers of metres.
    pub(crate) fn of([x, y, z]: [f64; 3]) -> Self {
        Self { x: metres(x), y: metres(y), z: metres(z) }
    }

    /// The numbers of metres.
    pub(crate) const fn numbers(self) -> [f64; 3] {
        [self.x.get(), self.y.get(), self.z.get()]
    }

    fn plus(self, step: Self) -> Self {
        let ([x, y, z], [dx, dy, dz]) = (self.numbers(), step.numbers());
        Self::of([x + dx, y + dy, z + dz])
    }
}

/// The direction of a joint's axis: its length is always 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Axis([f64; 3]);

impl Axis {
    /// The X axis.
    pub const X: Self = Self([1.0, 0.0, 0.0]);
    /// The Y axis.
    pub const Y: Self = Self([0.0, 1.0, 0.0]);
    /// The Z axis.
    pub const Z: Self = Self([0.0, 0.0, 1.0]);

    /// The direction of `along`, whatever its length; `None` where it points nowhere.
    pub fn new(along: [f64; 3]) -> Option<Self> {
        unit(along).map(Self)
    }

    /// The direction, with the length 1.
    pub const fn direction(self) -> [f64; 3] {
        self.0
    }

    /// The step of this many metres along the axis.
    pub(crate) fn step(self, length: f64) -> Position {
        Position::of(self.0.map(|part| part * length))
    }
}

/// How something is turned: a quaternion whose length is 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Turn {
    /// w, x, y, z.
    wxyz: [f64; 4],
}

impl Default for Turn {
    fn default() -> Self {
        Self::NONE
    }
}

impl Turn {
    /// Not turned.
    pub const NONE: Self = Self { wxyz: [1.0, 0.0, 0.0, 0.0] };

    /// The turn of a quaternion in the order w, x, y, z, made to the length 1; `None` where it has no length.
    pub fn from_wxyz(wxyz: [f64; 4]) -> Option<Self> {
        unit(wxyz).map(|wxyz| Self { wxyz })
    }

    /// The quaternion in the order w, x, y, z.
    pub const fn wxyz(self) -> [f64; 4] {
        self.wxyz
    }

    /// Turned by `angle` about `axis`, counterclockwise as seen against the axis.
    pub fn about(axis: Axis, angle: Radians) -> Self {
        let (sine, cosine) = libm::sincos((angle * 0.5).get());
        let [x, y, z] = axis.0;
        Self { wxyz: [cosine, x * sine, y * sine, z * sine] }
    }

    /// Roll about X, then pitch about Y, then yaw about Z, all three about axes that stay where they are.
    pub fn roll_pitch_yaw([roll, pitch, yaw]: [Radians; 3]) -> Self {
        Self::about(Axis::Z, yaw).then(Self::about(Axis::Y, pitch)).then(Self::about(Axis::X, roll))
    }

    /// `next`, given in the frame this turn makes.
    #[must_use]
    pub fn then(self, next: Self) -> Self {
        let [aw, ax, ay, az] = self.wxyz;
        let [bw, bx, by, bz] = next.wxyz;
        Self {
            wxyz: [
                aw * bw - ax * bx - ay * by - az * bz,
                aw * bx + ax * bw + ay * bz - az * by,
                aw * by - ax * bz + ay * bw + az * bx,
                aw * bz + ax * by - ay * bx + az * bw,
            ],
        }
    }

    /// The turn back.
    #[must_use]
    pub const fn back(self) -> Self {
        let [w, x, y, z] = self.wxyz;
        Self { wxyz: [w, -x, -y, -z] }
    }

    /// The point `at` after the turn.
    pub fn apply(self, at: Position) -> Position {
        let [w, x, y, z] = self.wxyz;
        let v = at.numbers();
        let twice = cross([x, y, z], v).map(|part| 2.0 * part);
        let [vx, vy, vz] = v;
        let [tx, ty, tz] = twice;
        let [cx, cy, cz] = cross([x, y, z], twice);
        Position::of([vx + w * tx + cx, vy + w * ty + cy, vz + w * tz + cz])
    }

    /// How far it is turned, whatever the axis: from none to half a turn.
    pub fn angle(self) -> Radians {
        let [w, x, y, z] = self.wxyz;
        radians(2.0 * libm::atan2(dot([x, y, z], [x, y, z]).sqrt(), w.abs()))
    }
}

/// The turn of a direction from the Z axis to `along`, the shortest way.
pub(crate) fn from_z(along: Axis) -> Turn {
    let [x, y, z] = along.direction();
    // half way between the two directions; straight down it is half a turn, about X as `MuJoCo` has it
    Turn::from_wxyz([1.0 + z, -y, x, 0.0]).unwrap_or_else(|| Turn::about(Axis::X, radians(std::f64::consts::PI)))
}

/// Where a frame is and how it is turned, as seen from another frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Place {
    /// Where its origin is.
    pub at: Position,
    /// How it is turned.
    pub turn: Turn,
}

impl Place {
    /// `next`, given in the frame of this place.
    #[must_use]
    pub fn then(self, next: Self) -> Self {
        Self {
            at: self.at.plus(self.turn.apply(next.at)),
            turn: self.turn.then(next.turn),
        }
    }

    /// The place of the outer frame, seen from this one.
    #[must_use]
    pub(crate) fn back(self) -> Self {
        let turn = self.turn.back();
        let [x, y, z] = turn.apply(self.at).numbers();
        Self { at: Position::of([-x, -y, -z]), turn }
    }

    /// The place of a point given in this frame.
    pub fn point(self, at: Position) -> Position {
        self.at.plus(self.turn.apply(at))
    }

    pub(crate) fn is_sane(self) -> bool {
        self.at.numbers().into_iter().all(is_sane)
    }
}
