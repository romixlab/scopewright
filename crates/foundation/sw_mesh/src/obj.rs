//! OBJ: corners, faces between them, and materials in a file beside it. No unit and no up axis.

use crate::builder::{Builder, fan};
use crate::error::shown;
use crate::folder::{Budget, InnerPath};
use crate::mesh::kept;
use crate::place::{Vector, wide};
use crate::raw::{line, number};
use crate::{Colour, Folder, Format, Limits, Mesh, MeshError, Note, Spot};
use exact_units::Bytes;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::io::ErrorKind;

/// Most bytes of a file of materials, which are a few lines each.
const MATERIALS_LEN_MAX: Bytes<u64> = Bytes::new(4 << 20);
/// Most files of materials that a file may name.
const MATERIAL_FILES_MAX: u32 = 64;
/// Most corners of one face.
const CORNERS_MAX: usize = 4096;

pub(crate) fn read(bytes: &[u8], folder: &dyn Folder, limits: &Limits) -> Result<Mesh, MeshError> {
    let mut reader = Reader {
        builder: Builder::new(*limits, None, None),
        limits: *limits,
        budget: Budget::new(folder, bytes.len(), limits.file_max),
        places: Vec::new(),
        normals: Vec::new(),
        colours: BTreeMap::new(),
        files: 0,
        known: HashMap::new(),
        corners: Vec::new(),
        triangles: Vec::new(),
        part: Naming::default(),
        is_named: true,
    };
    each_line(bytes, |spot, words| reader.line(spot, words))?;
    reader.builder.finish(Format::Obj)
}

/// Gives `take` the lines that hold something, as words. A backslash at the end of a line joins it with the next.
fn each_line(bytes: &[u8], mut take: impl FnMut(Spot, &[Cow<'_, str>]) -> Result<(), MeshError>) -> Result<(), MeshError> {
    let mut words = Vec::new();
    // where the words began, while they run over lines
    let mut began = None;
    for (before, text) in bytes.split(|byte| *byte == b'\n').enumerate() {
        let spot = began.unwrap_or(line(before as u32));
        let text = text.trim_ascii_end();
        let (text, goes_on) = text.strip_suffix(b"\\").map_or((text, false), |text| (text, true));
        let text = text.split(|byte| *byte == b'#').next().unwrap_or_default();
        for word in text.split(|byte| byte.is_ascii_whitespace()).filter(|word| !word.is_empty()) {
            if words.len() > CORNERS_MAX {
                return Err(MeshError::TooMany { what: "words in a line", most: CORNERS_MAX as u32 });
            }
            words.push(letters(word));
        }
        began = goes_on.then_some(spot);
        if !goes_on && !words.is_empty() {
            take(spot, &words)?;
            words.clear();
        }
    }
    if words.is_empty() { Ok(()) } else { Err(MeshError::Cut("a line")) }
}

/// A word as text. Bytes that are no UTF-8 are taken for the first 256 characters: two names stay two.
fn letters(word: &[u8]) -> Cow<'_, str> {
    match std::str::from_utf8(word) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) => word.iter().map(|byte| char::from(*byte)).collect(),
    }
}

/// The object, the group and the material that the next faces belong to.
#[derive(Default)]
struct Naming {
    object: String,
    group: String,
    material: String,
}

/// A corner of a face: its place, and the direction the surface faces there.
type Corner = (u32, Option<u32>);

struct Reader<'f> {
    builder: Builder,
    limits: Limits,
    budget: Budget<'f>,
    places: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colours: BTreeMap<String, Colour>,
    /// Files of materials asked for.
    files: u32,
    /// The corner of the mesh for each corner of the file with a normal.
    known: HashMap<(u32, u32), u32>,
    /// The corners of the face at hand.
    corners: Vec<Corner>,
    /// Its triangles.
    triangles: Vec<[usize; 3]>,
    part: Naming,
    /// Whether a part has to be started before the next face.
    is_named: bool,
}

impl Reader<'_> {
    fn line(&mut self, spot: Spot, words: &[Cow<'_, str>]) -> Result<(), MeshError> {
        let Some((key, values)) = words.split_first() else { return Ok(()) };
        match key.as_ref() {
            "v" => add(&mut self.places, spot, values, self.limits),
            "vn" => add(&mut self.normals, spot, values, self.limits),
            "f" => self.face(spot, values),
            "o" | "g" | "usemtl" => {
                self.name(key, values);
                Ok(())
            }
            "mtllib" => self.materials(&values.join(" ")),
            "p" | "l" => {
                self.builder.note(Note::PointsAndLines);
                Ok(())
            }
            // places on a picture, smoothing groups, curves and what programs add of their own
            _ => Ok(()),
        }
    }

    /// Takes the name of an object, a group or a material for the faces from here on.
    fn name(&mut self, key: &str, values: &[Cow<'_, str>]) {
        let name = match key {
            "o" => &mut self.part.object,
            "g" => &mut self.part.group,
            _ => &mut self.part.material,
        };
        *name = shown(&values.join(" "));
        self.is_named = true;
    }

    fn face(&mut self, spot: Spot, values: &[Cow<'_, str>]) -> Result<(), MeshError> {
        self.start_part()?;
        self.corners.clear();
        for value in values {
            self.corners
                .push(corner(value, self.places.len(), self.normals.len()).map_err(|what| what.at(spot))?);
        }
        if self.corners.len() < 3 {
            return Err(MeshError::Expected { spot, what: "a face of three corners or more" });
        }
        let places: Vec<_> = self
            .corners
            .iter()
            .filter_map(|(at, _)| self.places.get(*at as usize))
            .map(|at| wide(*at))
            .collect();
        if !fan(&places, &mut self.triangles) {
            self.builder.note(Note::Dented);
        }
        self.fill(&places)
    }

    /// Adds the triangles of the face at hand, whose corners lie at `places`.
    fn fill(&mut self, places: &[Vector]) -> Result<(), MeshError> {
        let is_smooth = self.corners.iter().all(|(_, normal)| normal.is_some());
        for k in 0..self.triangles.len() {
            let triangle = self.triangles.get(k).copied().unwrap_or_default();
            if is_smooth {
                let [a, b, c] = triangle.map(|k| self.corners.get(k).copied().unwrap_or_default());
                let shared = [self.shared(a)?, self.shared(b)?, self.shared(c)?];
                self.builder.triangle(shared)?;
            } else {
                self.builder.flat(triangle.map(|k| places.get(k).copied().unwrap_or_default()))?;
            }
        }
        Ok(())
    }

    /// The corner of the mesh with this place and this normal.
    fn shared(&mut self, (at, normal): Corner) -> Result<u32, MeshError> {
        let normal = normal.unwrap_or_default();
        if let Some(known) = self.known.get(&(at, normal)) {
            return Ok(*known);
        }
        let place = self.places.get(at as usize).copied().unwrap_or_default();
        let faced = self.normals.get(normal as usize).map(|faced| wide(*faced));
        let vertex = self.builder.vertex(wide(place), faced)?;
        self.known.insert((at, normal), vertex);
        Ok(vertex)
    }

    /// Starts the part of the names at hand, once.
    fn start_part(&mut self) -> Result<(), MeshError> {
        if !std::mem::take(&mut self.is_named) {
            return Ok(());
        }
        let Naming { object, group, material } = &self.part;
        let colour = self.colours.get(material).copied();
        if colour.is_none() && !material.is_empty() {
            self.builder.note(Note::NoMaterial(material.clone()));
        }
        self.builder.part(if object.is_empty() { group } else { object }, colour)
    }

    /// Reads a file of materials. One that is not there is noted: the shape is whole without it.
    fn materials(&mut self, name: &str) -> Result<(), MeshError> {
        if self.files >= MATERIAL_FILES_MAX {
            return Err(MeshError::TooMany { what: "files of materials", most: MATERIAL_FILES_MAX });
        }
        self.files += 1;
        let bytes = match self.budget.read(&InnerPath::new(name)?, MATERIALS_LEN_MAX) {
            Ok(bytes) => bytes,
            Err(why) if why.kind() == ErrorKind::NotFound => {
                self.builder.note(Note::NoMaterial(shown(name)));
                return Ok(());
            }
            Err(source) => return Err(MeshError::File { name: shown(name), source }),
        };
        let mut materials = Materials {
            colours: &mut self.colours,
            most: self.limits.parts_max.get(),
            name: String::new(),
            opacity: 1.0,
            has_pictures: false,
        };
        each_line(&bytes, |spot, words| materials.line(spot, words))?;
        if materials.has_pictures {
            self.builder.note(Note::Pictures);
        }
        Ok(())
    }
}

/// Reads a file of materials.
struct Materials<'r> {
    colours: &'r mut BTreeMap<String, Colour>,
    most: u32,
    /// The material at hand.
    name: String,
    /// How solid it is, from 0 to 1.
    opacity: f64,
    has_pictures: bool,
}

impl Materials<'_> {
    fn line(&mut self, spot: Spot, words: &[Cow<'_, str>]) -> Result<(), MeshError> {
        let Some((key, values)) = words.split_first() else { return Ok(()) };
        match (key.as_ref(), values) {
            ("newmtl", _) => {
                self.name = shown(&values.join(" "));
                self.opacity = 1.0;
            }
            ("Kd", [r, g, b]) => self.colour(rgb(spot, [r, g, b])?)?,
            ("d", [solid]) => self.opaque(stated(spot, solid)?),
            ("Tr", [clear]) => self.opaque(1.0 - stated(spot, clear)?),
            ("map_Kd", _) => self.has_pictures = true,
            _ => {}
        }
        Ok(())
    }

    fn colour(&mut self, [r, g, b]: [f64; 3]) -> Result<(), MeshError> {
        if self.colours.len() >= self.most as usize {
            return Err(MeshError::TooMany { what: "materials", most: self.most });
        }
        self.colours.insert(self.name.clone(), Colour::of_parts([r, g, b, self.opacity]));
        Ok(())
    }

    fn opaque(&mut self, opacity: f64) {
        self.opacity = opacity;
        if let Some(colour) = self.colours.get_mut(&self.name) {
            colour.a = Colour::of_parts([0.0, 0.0, 0.0, opacity]).a;
        }
    }
}

/// The three numbers of a colour.
fn rgb(spot: Spot, [r, g, b]: [&str; 3]) -> Result<[f64; 3], MeshError> {
    Ok([stated(spot, r)?, stated(spot, g)?, stated(spot, b)?])
}

/// The number that `word` says.
fn stated(spot: Spot, word: &str) -> Result<f64, MeshError> {
    number(word).ok_or(MeshError::Expected { spot, what: "a number" })
}

/// Adds the first three of `values`.
fn add(to: &mut Vec<[f32; 3]>, spot: Spot, values: &[Cow<'_, str>], limits: Limits) -> Result<(), MeshError> {
    let most = limits.vertices_max.get();
    if to.len() >= most as usize {
        return Err(MeshError::TooMany { what: "corners", most });
    }
    let expected = || MeshError::Expected { spot, what: "three numbers" };
    let part = |k: usize| values.get(k).and_then(|value| number(value)).ok_or_else(expected);
    to.push(kept([part(0)?, part(1)?, part(2)?])?);
    Ok(())
}

/// What is wrong with a corner of a face.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    NoNumber,
    NotThere,
}

impl Fault {
    const fn at(self, spot: Spot) -> MeshError {
        match self {
            Self::NoNumber => MeshError::Expected { spot, what: "a corner such as 1, 1/2/3 or 1//3" },
            Self::NotThere => MeshError::Missing { spot, what: "a corner or normal of this face" },
        }
    }
}

/// Reads `1`, `1/2`, `1/2/3` or `1//3`, where so many places and normals are there. Below zero counts from the last.
fn corner(text: &str, places: usize, normals: usize) -> Result<Corner, Fault> {
    let one = |text: &str, there: usize| {
        let stated: i64 = text.parse().ok().ok_or(Fault::NoNumber)?;
        let from_first = if stated < 0 {
            stated + i64::try_from(there).ok().ok_or(Fault::NotThere)?
        } else {
            stated - 1
        };
        u32::try_from(from_first).ok().filter(|k| (*k as usize) < there).ok_or(Fault::NotThere)
    };
    let mut fields = text.split('/');
    let place = one(fields.next().unwrap_or_default(), places)?;
    let normal = fields.nth(1).filter(|text| !text.is_empty());
    Ok((place, normal.map(|text| one(text, normals)).transpose()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_corner_is_read_in_all_its_forms() {
        assert_eq!(corner("1", 3, 0), Ok((0, None)));
        assert_eq!(corner("3/9", 3, 0), Ok((2, None)));
        assert_eq!(corner("2//1", 3, 1), Ok((1, Some(0))));
        assert_eq!(corner("-1/7/-2", 3, 2), Ok((2, Some(0))));
        for text in ["0", "4", "-4", "1//2", "9223372036854775807", "-9223372036854775808"] {
            assert_eq!(corner(text, 3, 1), Err(Fault::NotThere), "{text}");
        }
        for text in ["", "x", "1.5", "1//x", "9223372036854775808"] {
            assert_eq!(corner(text, 3, 1), Err(Fault::NoNumber), "{text}");
        }
    }

    #[test]
    fn a_backslash_joins_lines() {
        let mut lines = Vec::new();
        each_line(b"f 1 \\\r\n 2 3 # and\n\nv 1\n", |spot, words| {
            lines.push((spot, words.join(" ")));
            Ok(())
        })
        .expect("lines");
        assert_eq!(lines, [(line(0), "f 1 2 3".to_owned()), (line(3), "v 1".to_owned())]);
        assert!(matches!(each_line(b"f 1 \\", |_, _| Ok(())), Err(MeshError::Cut(_))));
    }
}
