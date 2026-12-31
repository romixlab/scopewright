//! A mesh: corners, the triangles between them, and the parts they belong to.

use crate::place::{self, Transform, Vector, direction, facing, wide};
use crate::{MeshError, Triangle};
use core::fmt;
use core::ops::Range;
use exact_units::Count;
use exact_units::units::Meter;
use exact_units::{Fixed, MaybeNan, prefix};

/// A length in metres.
pub type Metres = Fixed<Meter, prefix::One, f64, MaybeNan>;

/// The length that 1 stands for in a file.
#[derive(Debug, Clone, Copy)]
pub struct Unit(Metres);

impl PartialEq for Unit {
    fn eq(&self, other: &Self) -> bool {
        self.0.get() == other.0.get()
    }
}

impl Unit {
    /// A thousandth of a millimetre.
    pub const MICROMETRE: Self = Self(Metres::of(1e-6));
    /// A millimetre.
    pub const MILLIMETRE: Self = Self(Metres::of(1e-3));
    /// A centimetre.
    pub const CENTIMETRE: Self = Self(Metres::of(1e-2));
    /// An inch.
    pub const INCH: Self = Self(Metres::of(0.0254));
    /// A foot of 12 inches.
    pub const FOOT: Self = Self(Metres::of(0.3048));
    /// A metre.
    pub const METRE: Self = Self(Metres::of(1.0));

    /// The named units, for a person to choose from.
    pub const NAMED: [Self; 6] = [
        Self::MICROMETRE,
        Self::MILLIMETRE,
        Self::CENTIMETRE,
        Self::INCH,
        Self::FOOT,
        Self::METRE,
    ];

    /// The unit of this length, from a nanometre to a thousand kilometres; none for another.
    #[must_use]
    pub fn new(length: Metres) -> Option<Self> {
        (1e-9..=1e6).contains(&length.get()).then_some(Self(length))
    }

    /// Its length.
    #[must_use]
    pub const fn length(self) -> Metres {
        self.0
    }

    /// Its short name; none for a length without one.
    #[must_use]
    pub fn symbol(self) -> Option<&'static str> {
        let symbols = ["µm", "mm", "cm", "in", "ft", "m"];
        Self::NAMED.iter().zip(symbols).find(|(named, _)| **named == self).map(|(_, symbol)| symbol)
    }
}

/// Which way is up in a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpAxis {
    /// X points up.
    X,
    /// Y points up.
    Y,
    /// Z points up.
    Z,
}

/// A colour in sRGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Colour {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// How solid it is: 0 cannot be seen, 255 hides what is behind it.
    pub a: u8,
}

impl Colour {
    /// From values of 0 to 1 that are sRGB already; what lies outside is taken as the end it passed.
    pub(crate) fn of_parts(parts: [f64; 4]) -> Self {
        let [r, g, b, a] = parts.map(|part| (part.clamp(0.0, 1.0) * 255.0).round() as u8);
        Self { r, g, b, a }
    }

    /// From values of 0 to 1 in linear light.
    pub(crate) fn of_linear([r, g, b, a]: [f64; 4]) -> Self {
        let [r, g, b] = [r, g, b].map(|x| {
            if x <= 0.003_130_8 {
                x * 12.92
            } else {
                1.055 * libm::pow(x, 1.0 / 2.4) - 0.055
            }
        });
        Self::of_parts([r, g, b, a])
    }
}

/// Triangles that belong together: one thing of the file in one colour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// Its name in the file; may be empty.
    pub name: String,
    /// Its colour, where the file gives one.
    pub colour: Option<Colour>,
    /// Which of [`Mesh::triangles`] are its own.
    pub triangles: Range<usize>,
}

/// What of a file is not in the mesh, for the person who opened it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Note {
    /// Triangles without an area are left out.
    NoArea(Count<Triangle, u32>),
    /// Faces with a dent may be filled wrongly.
    Dented,
    /// Points and lines are left out.
    PointsAndLines,
    /// Pictures on surfaces are left out.
    Pictures,
    /// Colours of single corners or triangles, or in a way of one program, are left out.
    FineColours,
    /// The file moves or bends; it is shown at rest.
    AtRest,
    /// The file names this material or file of materials, which is not there.
    NoMaterial(String),
    /// The file has more bytes than its content needs.
    MoreBytes,
}

impl fmt::Display for Note {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoArea(triangles) => write!(f, "{} triangles without an area are left out", triangles.get()),
            Self::Dented => f.write_str("faces with a dent may be filled wrongly"),
            Self::PointsAndLines => f.write_str("points and lines are left out"),
            Self::Pictures => f.write_str("pictures on surfaces are left out"),
            Self::FineColours => f.write_str("colours of single corners or triangles are left out"),
            Self::AtRest => f.write_str("the file moves or bends; it is shown at rest"),
            Self::NoMaterial(name) => write!(f, "the material {name} is not there; its parts have no colour"),
            Self::MoreBytes => f.write_str("the file has more bytes than its content needs"),
        }
    }
}

/// The box around a mesh, in the unit of its file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Extent {
    /// The least x, y and z.
    pub least: [f32; 3],
    /// The greatest x, y and z.
    pub greatest: [f32; 3],
}

impl Extent {
    /// Its sides along x, y and z, in the unit of the file.
    #[must_use]
    pub fn sides(&self) -> [f64; 3] {
        place::difference(wide(self.greatest), wide(self.least))
    }

    /// Its sides where 1 stands for `unit`.
    #[must_use]
    pub fn sides_in(&self, unit: Unit) -> [Metres; 3] {
        self.sides().map(|side| unit.length() * side)
    }
}

/// Triangles in parts, with what the file says of its unit and its up axis.
///
/// Every corner is a number, every normal has the length 1, every triangle has three corners of the mesh and an area, and
/// the parts follow each other without a gap.
#[derive(Debug, Clone, PartialEq)]
pub struct Mesh {
    pub(crate) positions: Vec<[f32; 3]>,
    pub(crate) normals: Vec<[f32; 3]>,
    pub(crate) triangles: Vec<[u32; 3]>,
    pub(crate) parts: Vec<Part>,
    pub(crate) notes: Vec<Note>,
    pub(crate) unit: Option<Unit>,
    pub(crate) up: Option<UpAxis>,
}

impl Mesh {
    pub(crate) const fn new(unit: Option<Unit>, up: Option<UpAxis>) -> Self {
        Self {
            positions: Vec::new(),
            normals: Vec::new(),
            triangles: Vec::new(),
            parts: Vec::new(),
            notes: Vec::new(),
            unit,
            up,
        }
    }

    /// The places of the corners.
    #[must_use]
    pub fn positions(&self) -> &[[f32; 3]] {
        &self.positions
    }

    /// The direction the surface faces at each of [`Self::positions`].
    #[must_use]
    pub fn normals(&self) -> &[[f32; 3]] {
        &self.normals
    }

    /// Three of [`Self::positions`] each, counterclockwise as seen from outside.
    #[must_use]
    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.triangles
    }

    /// The parts, in the order of their triangles.
    #[must_use]
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// What of the file is not in the mesh.
    #[must_use]
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// The unit of the file; none where the file does not say it, which a person then has to.
    #[must_use]
    pub const fn unit(&self) -> Option<Unit> {
        self.unit
    }

    /// The up axis of the file; none where the file does not say it.
    #[must_use]
    pub const fn up(&self) -> Option<UpAxis> {
        self.up
    }

    /// The box around the triangles.
    #[must_use]
    pub fn extent(&self) -> Extent {
        let corners = self.triangles.iter().flatten().filter_map(|corner| self.positions.get(*corner as usize));
        let nothing = Extent { least: [f32::INFINITY; 3], greatest: [f32::NEG_INFINITY; 3] };
        corners.fold(nothing, |Extent { least: [ax, ay, az], greatest: [bx, by, bz] }, [x, y, z]| Extent {
            least: [ax.min(*x), ay.min(*y), az.min(*z)],
            greatest: [bx.max(*x), by.max(*y), bz.max(*z)],
        })
    }

    /// Its size in words, such as `84 x 20 x 5 mm`, or `84 x 20 x 5, no unit in the file`.
    #[must_use]
    pub fn size_text(&self) -> String {
        let [x, y, z] = self.extent().sides().map(short);
        match self.unit.map(|unit| (unit.symbol(), unit.length())) {
            Some((Some(symbol), _)) => format!("{x} x {y} x {z} {symbol}"),
            Some((None, length)) => format!("{x} x {y} x {z} times {length}"),
            None => format!("{x} x {y} x {z}, no unit in the file"),
        }
    }

    /// The mesh in metres with Z up, where 1 stands for `unit` and `up` points up.
    ///
    /// Both are the caller's word: they are those of the file, or what a person said where the file is silent.
    #[must_use]
    pub fn in_metres(&self, unit: Unit, up: UpAxis) -> Self {
        let turn = |[x, y, z]: Vector| match up {
            UpAxis::X => [-z, y, x],
            UpAxis::Y => [x, -z, y],
            UpAxis::Z => [x, y, z],
        };
        let by = unit.length().get();
        let positions = self.positions.iter().map(|at| place::scaled(turn(wide(*at)), by).map(|x| x as f32));
        let normals = self.normals.iter().map(|normal| turn(wide(*normal)).map(|x| x as f32));
        Self {
            positions: positions.collect(),
            normals: normals.collect(),
            unit: Some(Unit::METRE),
            up: Some(UpAxis::Z),
            triangles: self.triangles.clone(),
            parts: self.parts.clone(),
            notes: self.notes.clone(),
        }
    }

    /// The corners of a triangle; none where one is not there.
    pub(crate) fn corners(&self, triangle: [u32; 3]) -> Option<[Vector; 3]> {
        let [a, b, c] = triangle.map(|corner| self.positions.get(corner as usize).map(|at| wide(*at)));
        Some([a?, b?, c?])
    }

    /// Adds a triangle with corners of its own that face as it does; false for one without an area.
    pub(crate) fn add_flat(&mut self, corners: [[f32; 3]; 3]) -> bool {
        let Some(normal) = direction(facing(corners.map(wide))) else {
            return false;
        };
        let first = self.positions.len() as u32;
        self.positions.extend(corners);
        self.normals.extend([normal.map(|x| x as f32); 3]);
        self.triangles.push([first, first + 1, first + 2]);
        true
    }

    /// Ends the part of the triangles since the last one; there is none for no triangles.
    pub(crate) fn end_part(&mut self, name: &str, colour: Option<Colour>) {
        let start = self.parts.last().map_or(0, |part| part.triangles.end);
        if start < self.triangles.len() {
            let triangles = start..self.triangles.len();
            self.parts.push(Part { name: name.to_owned(), colour, triangles });
        }
    }

    /// Notes something once.
    pub(crate) fn note(&mut self, note: Note) {
        if !self.notes.contains(&note) && self.notes.len() < NOTES_MAX {
            self.notes.push(note);
        }
    }
}

/// Most notes a mesh keeps.
const NOTES_MAX: usize = 32;

/// A number with four digits that count, for a person.
fn short(value: f64) -> String {
    let digits = if value > 0.0 {
        3 - libm::floor(libm::log10(value)) as i32
    } else {
        0
    };
    let places = digits.clamp(0, 12) as usize;
    let text = format!("{value:.places$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    }
}

/// A number of a mesh as it is kept.
///
/// # Errors
///
/// It is no number, or farther out than [`COORDINATE_MAX`](crate::COORDINATE_MAX).
pub(crate) fn kept(at: Vector) -> Result<[f32; 3], MeshError> {
    // what is no number is not within the limit either
    if at.iter().all(|x| x.abs() <= crate::COORDINATE_MAX) {
        Ok(at.map(|x| x as f32))
    } else {
        Err(MeshError::TooFar)
    }
}

/// The corners of a triangle in their place; a mirror turns them round, so that they stay counterclockwise.
pub(crate) fn placed(corners: [Vector; 3], to: &Transform) -> [Vector; 3] {
    let [a, b, c] = corners.map(|at| to.place(at));
    if to.is_mirror() { [a, c, b] } else { [a, b, c] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_is_short_and_exact_enough() {
        assert_eq!(short(84.0), "84");
        assert_eq!(short(0.084), "0.084");
        assert_eq!(short(1234.567), "1235");
        assert_eq!(short(1000.0), "1000");
        assert_eq!(short(0.0), "0");
        assert_eq!(short(f64::from(5.2_f32)), "5.2");
    }

    #[test]
    fn linear_light_becomes_srgb() {
        assert_eq!(Colour::of_linear([0.0, 1.0, 0.214, 0.5]), Colour { r: 0, g: 255, b: 127, a: 128 });
        assert_eq!(Colour::of_linear([-1.0, 7.0, f64::NAN, 1.0]).r, 0);
    }

    #[test]
    fn a_unit_has_a_sane_length() {
        assert_eq!(Unit::new(Metres::of(0.0254)), Some(Unit::INCH));
        for length in [0.0, -1.0, f64::NAN, f64::INFINITY, 1e-12] {
            assert_eq!(Unit::new(Metres::of(length)), None, "{length}");
        }
        assert_eq!(Unit::MILLIMETRE.symbol(), Some("mm"));
        assert_eq!(Unit::new(Metres::of(0.5)).and_then(Unit::symbol), None);
    }
}
