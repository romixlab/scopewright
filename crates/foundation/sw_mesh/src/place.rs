//! Places in space, and how a part is moved, turned and scaled into its place.

/// A place or a direction, in double precision while it is worked on.
pub(crate) type Vector = [f64; 3];

/// Single precision, as a mesh keeps it, to double.
pub(crate) fn wide(a: [f32; 3]) -> Vector {
    a.map(f64::from)
}

pub(crate) fn difference([ax, ay, az]: Vector, [bx, by, bz]: Vector) -> Vector {
    [ax - bx, ay - by, az - bz]
}

pub(crate) fn sum([ax, ay, az]: Vector, [bx, by, bz]: Vector) -> Vector {
    [ax + bx, ay + by, az + bz]
}

pub(crate) fn scaled(a: Vector, by: f64) -> Vector {
    a.map(|x| x * by)
}

pub(crate) fn dot([ax, ay, az]: Vector, [bx, by, bz]: Vector) -> f64 {
    ax * bx + ay * by + az * bz
}

pub(crate) fn cross([ax, ay, az]: Vector, [bx, by, bz]: Vector) -> Vector {
    [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
}

/// `a` with the length 1; none for a length of zero and for what is no number.
pub(crate) fn direction(a: Vector) -> Option<Vector> {
    // first by the largest part, so that no square is lost
    let largest = a.iter().fold(0.0_f64, |most, x| most.max(x.abs()));
    if !largest.is_finite() || largest <= 0.0 || a.iter().any(|x| x.is_nan()) {
        return None;
    }
    let near_one = a.map(|x| x / largest);
    let length = dot(near_one, near_one).sqrt();
    Some(near_one.map(|x| x / length))
}

/// The direction the triangle of these corners faces, its length twice the area.
pub(crate) fn facing([a, b, c]: [Vector; 3]) -> Vector {
    cross(difference(b, a), difference(c, a))
}

/// A move, turn and scale: three rows of a matrix, the last of each row the move.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Transform {
    rows: [[f64; 4]; 3],
}

impl Transform {
    /// Leaves everything where it is.
    pub(crate) const NONE: Self = Self {
        rows: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]],
    };

    /// From the images of the three axes and the place of zero.
    pub(crate) fn of_axes([ax, ay, az]: Vector, [bx, by, bz]: Vector, [cx, cy, cz]: Vector, [tx, ty, tz]: Vector) -> Self {
        Self { rows: [[ax, bx, cx, tx], [ay, by, cy, ty], [az, bz, cz, tz]] }
    }

    /// Scales, then turns by the quaternion `x, y, z, w`, then moves. None for a quaternion of length zero.
    pub(crate) fn of_parts(moved: Vector, [x, y, z, w]: [f64; 4], [sx, sy, sz]: Vector) -> Option<Self> {
        let length = (x * x + y * y + z * z + w * w).sqrt();
        if !(length.is_finite() && length > 0.0) {
            return None;
        }
        let [x, y, z, w] = [x, y, z, w].map(|part| part / length);
        let a = [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + w * z), 2.0 * (x * z - w * y)];
        let b = [2.0 * (x * y - w * z), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + w * x)];
        let c = [2.0 * (x * z + w * y), 2.0 * (y * z - w * x), 1.0 - 2.0 * (x * x + y * y)];
        Some(Self::of_axes(scaled(a, sx), scaled(b, sy), scaled(c, sz), moved))
    }

    /// First `inner`, then this one.
    pub(crate) fn after(&self, inner: &Self) -> Self {
        let [a, b, c] = inner.axes();
        let zero = self.place(inner.moved());
        Self::of_axes(self.turned(a), self.turned(b), self.turned(c), zero)
    }

    /// Where `at` goes.
    pub(crate) fn place(&self, at: Vector) -> Vector {
        sum(self.turned(at), self.moved())
    }

    /// Where a surface that faces `normal` faces afterwards, of any length.
    pub(crate) fn normal(&self, [x, y, z]: Vector) -> Vector {
        // the cofactors: the inverse transposed times the determinant, there for a flat matrix too
        let [a, b, c] = self.axes();
        let faced = sum(sum(scaled(cross(b, c), x), scaled(cross(c, a), y)), scaled(cross(a, b), z));
        if self.is_mirror() { scaled(faced, -1.0) } else { faced }
    }

    /// Whether it turns a right hand into a left one.
    pub(crate) fn is_mirror(&self) -> bool {
        let [a, b, c] = self.axes();
        dot(cross(a, b), c) < 0.0
    }

    fn turned(&self, at: Vector) -> Vector {
        self.rows.map(|[a, b, c, _]| dot([a, b, c], at))
    }

    fn moved(&self) -> Vector {
        self.rows.map(|[_, _, _, moved]| moved)
    }

    fn axes(&self) -> [Vector; 3] {
        [
            self.rows.map(|[a, ..]| a),
            self.rows.map(|[_, b, ..]| b),
            self.rows.map(|[_, _, c, _]| c),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_near(a: Vector, b: Vector) -> bool {
        difference(a, b).iter().all(|x| x.abs() < 1e-9)
    }

    #[test]
    fn a_quaternion_turns_by_the_right_hand() {
        let half = core::f64::consts::FRAC_1_SQRT_2;
        // a quarter turn about z
        let turn = Transform::of_parts([10.0, 0.0, 0.0], [0.0, 0.0, half, half], [2.0, 1.0, 1.0]).expect("a turn");
        assert!(is_near(turn.place([1.0, 0.0, 0.0]), [10.0, 2.0, 0.0]));
        assert!(is_near(turn.place([0.0, 1.0, 0.0]), [9.0, 0.0, 0.0]));
        assert_eq!(Transform::of_parts([0.0; 3], [0.0; 4], [1.0; 3]), None);
    }

    #[test]
    fn the_inner_transform_comes_first() {
        let moved = Transform::of_axes([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        let doubled = Transform::of_axes([2.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 2.0], [0.0; 3]);
        assert!(is_near(doubled.after(&moved).place([1.0, 0.0, 0.0]), [4.0, 0.0, 0.0]));
        assert!(is_near(moved.after(&doubled).place([1.0, 0.0, 0.0]), [3.0, 0.0, 0.0]));
    }

    #[test]
    fn a_normal_stays_square_to_its_surface() {
        // a slope of 45 degrees, made flatter
        let flatter = Transform::of_axes([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 0.5], [0.0; 3]);
        let normal = flatter.normal([1.0, 0.0, 1.0]);
        let slope = flatter.place([1.0, 0.0, -1.0]);
        assert!(dot(normal, slope).abs() < 1e-9);
    }

    #[test]
    fn a_mirror_keeps_the_outside_outside() {
        let mirror = Transform::of_axes([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]);
        assert!(mirror.is_mirror());
        assert!(is_near(mirror.normal([1.0, 0.0, 0.0]), [-1.0, 0.0, 0.0]));
        assert!(is_near(mirror.normal([0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]));
    }

    #[test]
    fn a_direction_survives_tiny_and_huge_numbers() {
        assert_eq!(direction([0.0, 1e-200, 0.0]), Some([0.0, 1.0, 0.0]));
        assert_eq!(direction([1e200, 0.0, 0.0]), Some([1.0, 0.0, 0.0]));
        assert_eq!(direction([0.0; 3]), None);
        assert_eq!(direction([f64::NAN, 1.0, 0.0]), None);
        assert_eq!(direction([f64::INFINITY, 1.0, 0.0]), None);
    }
}
