//! One model file of a 3MF package: its objects, its colours, and what is built of them.

use crate::error::shown;
use crate::mesh::kept;
use crate::place::Transform;
use crate::raw::number;
use crate::xml::{Element, Next, Xml};
use crate::{Colour, Limits, MeshError, Note, Unit};
use exact_units::Bytes;
use std::collections::HashMap;

/// How much more the model files of a package may hold together.
pub(super) struct Room {
    limits: Limits,
    places: u32,
    triangles: u32,
    objects: u32,
    colours: u32,
}

impl Room {
    pub(super) const fn new(limits: Limits) -> Self {
        Self {
            limits,
            places: limits.vertices_max.get(),
            triangles: limits.triangles_max.get(),
            objects: limits.parts_max.get(),
            colours: limits.triangles_max.get(),
        }
    }
}

/// Takes one off `left`, which began as `most`.
fn take(left: &mut u32, what: &'static str, most: u32) -> Result<(), MeshError> {
    *left = left.checked_sub(1).ok_or(MeshError::TooMany { what, most })?;
    Ok(())
}

/// An object put in its place: a thing that is built, or a part of another object.
#[derive(Debug, Clone)]
pub(super) struct Placed {
    pub(super) object: u32,
    /// The model file it is in, where it is another one.
    pub(super) file: Option<String>,
    pub(super) place: Transform,
}

/// An object: triangles, or other objects put together.
#[derive(Debug, Default)]
pub(super) struct Object {
    pub(super) name: String,
    pub(super) places: Vec<[f32; 3]>,
    pub(super) triangles: Vec<[u32; 3]>,
    /// The colour of each of its triangles.
    pub(super) colours: Vec<Option<Colour>>,
    pub(super) parts: Vec<Placed>,
    /// The colour of triangles without one of their own.
    colour: Option<Colour>,
    /// The list of colours it takes them from.
    list: Option<u32>,
}

/// A model file.
#[derive(Debug)]
pub(super) struct Model {
    pub(super) unit: Unit,
    pub(super) objects: HashMap<u32, Object>,
    pub(super) built: Vec<Placed>,
    pub(super) notes: Vec<Note>,
    /// The colours of each list. A list of what is no colour is empty.
    lists: HashMap<u32, Vec<Colour>>,
}

/// What of a model file is being read.
#[derive(Default)]
struct Open {
    object: Option<(u32, Object)>,
    list: Option<u32>,
}

impl Model {
    pub(super) fn read(bytes: &[u8], room: &mut Room) -> Result<Self, MeshError> {
        let mut xml = Xml::new(bytes, &room.limits)?;
        let mut model = Self {
            // what the standard says for a file that leaves it out
            unit: Unit::MILLIMETRE,
            objects: HashMap::new(),
            built: Vec::new(),
            notes: Vec::new(),
            lists: HashMap::new(),
        };
        let mut open = Open::default();
        let mut is_model = false;
        while let Some(next) = xml.next()? {
            let Next::Start(element) = next else { continue };
            if !is_model {
                if element.name() != "model" {
                    return Err(element.expected("a model"));
                }
                is_model = true;
                model.head(&element)?;
                continue;
            }
            model.element(&element, &mut open, room)?;
        }
        if !is_model {
            return Err(MeshError::expected("a model"));
        }
        model.close(&mut open);
        Ok(model)
    }

    /// Reads the unit, and refuses a file that cannot be read right without something.
    fn head(&mut self, element: &Element<'_>) -> Result<(), MeshError> {
        if let Some(text) = element.text("unit")? {
            self.unit = unit(&text).ok_or_else(|| element.expected("a unit of 3MF"))?;
        }
        // p: objects in other model files, m: colours, s: support material. Slices, beams and volumes make another shape
        let known = ["p", "m", "s"];
        let needed = element.text("requiredextensions")?.unwrap_or_default();
        match needed.split_whitespace().find(|name| !known.contains(name)) {
            Some(name) => Err(MeshError::Unsupported(format!("the extension {} of 3MF", shown(name)))),
            None => Ok(()),
        }
    }

    fn element(&mut self, element: &Element<'_>, open: &mut Open, room: &mut Room) -> Result<(), MeshError> {
        match element.name() {
            "vertex" => vertex(element, open, room),
            "triangle" => self.triangle(element, open, room),
            "object" => self.object(element, open, room),
            "component" => {
                let part = placed(element, room)?;
                open.object(element)?.parts.push(part);
                Ok(())
            }
            "item" => {
                self.built.push(placed(element, room)?);
                Ok(())
            }
            name => self.colours(name, element, open, room),
        }
    }

    /// Reads what belongs to a list of colours; what else a model has makes no shape.
    fn colours(&mut self, name: &str, element: &Element<'_>, open: &mut Open, room: &mut Room) -> Result<(), MeshError> {
        match name {
            "basematerials" | "colorgroup" => self.list(element, open, room),
            "texture2dgroup" => {
                self.note(Note::Pictures);
                self.list(element, open, room)
            }
            "compositematerials" | "multiproperties" => {
                self.note(Note::FineColours);
                self.list(element, open, room)
            }
            "base" => self.colour(element, "displaycolor", open, room),
            "color" => self.colour(element, "color", open, room),
            _ => Ok(()),
        }
    }

    /// Puts the object that is being read to the others.
    fn close(&mut self, open: &mut Open) {
        if let Some((id, object)) = open.object.take() {
            self.objects.entry(id).or_insert(object);
        }
    }

    fn note(&mut self, note: Note) {
        if !self.notes.contains(&note) {
            self.notes.push(note);
        }
    }

    /// Begins an object, after the one before it.
    fn object(&mut self, element: &Element<'_>, open: &mut Open, room: &mut Room) -> Result<(), MeshError> {
        self.close(open);
        take(&mut room.objects, "objects", room.limits.parts_max.get())?;
        let id = element.whole("id")?.ok_or_else(|| element.expected("an id of the object"))?;
        let list = element.whole("pid")?;
        let entry = element.whole("pindex")?.unwrap_or(0);
        let colour = list.and_then(|list| self.colour_of(list, entry));
        let name = shown(&element.text("name")?.unwrap_or_default());
        open.object = Some((id, Object { name, colour, list, ..Object::default() }));
        Ok(())
    }

    /// Begins a list of colours, or of what stands in the place of one.
    fn list(&mut self, element: &Element<'_>, open: &mut Open, room: &mut Room) -> Result<(), MeshError> {
        take(&mut room.objects, "objects", room.limits.parts_max.get())?;
        let id = element.whole("id")?.ok_or_else(|| element.expected("an id of the colours"))?;
        self.lists.insert(id, Vec::new());
        open.list = Some(id);
        Ok(())
    }

    fn colour(&mut self, element: &Element<'_>, name: &str, open: &Open, room: &mut Room) -> Result<(), MeshError> {
        take(&mut room.colours, "colours", room.limits.triangles_max.get())?;
        let list = open.list.and_then(|list| self.lists.get_mut(&list));
        let text = element.text(name)?.unwrap_or_default();
        let colour = colour(text.trim()).ok_or_else(|| element.expected("a colour such as #RRGGBB"))?;
        list.ok_or_else(|| element.expected("a list around the colour"))?.push(colour);
        Ok(())
    }

    /// An entry of a list of colours. The lists stand before what uses them; one that is not there is noted.
    fn colour_of(&mut self, list: u32, entry: u32) -> Option<Colour> {
        let Some(colours) = self.lists.get(&list) else {
            if self.notes.len() < NOTES_MAX {
                self.note(Note::NoMaterial(list.to_string()));
            }
            return None;
        };
        colours.get(entry as usize).copied()
    }

    fn triangle(&mut self, element: &Element<'_>, open: &mut Open, room: &mut Room) -> Result<(), MeshError> {
        take(&mut room.triangles, "triangles", room.limits.triangles_max.get())?;
        let object = open.object(element)?;
        let Stated { corners, list, entries, is_painted } = Stated::read(element)?;
        let is_there = |corner: &u32| (*corner as usize) < object.places.len();
        if !corners.iter().all(is_there) {
            return Err(MeshError::missing("the corner of a triangle"));
        }
        let [first, second, third] = entries;
        let differs = |entry: Option<u32>| entry.is_some() && entry != first;
        if is_painted || differs(second) || differs(third) {
            self.note(Note::FineColours);
        }
        let own = first.and_then(|entry| self.colour_of(list.or(object.list)?, entry));
        object.triangles.push(corners);
        object.colours.push(own.or(object.colour));
        Ok(())
    }
}

impl Open {
    /// The object around `element`.
    fn object(&mut self, element: &Element<'_>) -> Result<&mut Object, MeshError> {
        let object = self.object.as_mut().map(|(_, object)| object);
        object.ok_or_else(|| element.expected("an object around this"))
    }
}

/// What a triangle says of itself.
struct Stated {
    corners: [u32; 3],
    /// The list of its colours, where it is not that of its object.
    list: Option<u32>,
    /// The colour in that list at each corner.
    entries: [Option<u32>; 3],
    /// Whether a person painted on it, in the way of a slicer.
    is_painted: bool,
}

impl Stated {
    fn read(element: &Element<'_>) -> Result<Self, MeshError> {
        const NAMES: [&str; 7] = ["v1", "v2", "v3", "pid", "p1", "p2", "p3"];
        let mut numbers = [None; NAMES.len()];
        let mut is_painted = false;
        element.each(|name, text| {
            is_painted |= matches!(name, "paint_color" | "mmu_segmentation");
            if let Some((_, number)) = NAMES.iter().zip(&mut numbers).find(|(known, _)| **known == name) {
                *number = Some(text.trim().parse::<u32>().ok().ok_or_else(|| element.expected("a whole number"))?);
            }
            Ok(())
        })?;
        let [Some(a), Some(b), Some(c), list, first, second, third] = numbers else {
            return Err(element.expected("three corners of the triangle"));
        };
        Ok(Self {
            corners: [a, b, c],
            list,
            entries: [first, second, third],
            is_painted,
        })
    }
}

/// The unit of this name.
fn unit(name: &str) -> Option<Unit> {
    let names = ["micron", "millimeter", "centimeter", "inch", "foot", "meter"];
    names.iter().zip(Unit::NAMED).find(|(known, _)| **known == name).map(|(_, unit)| unit)
}

/// Longest path of another model file: it is looked up each time its object is put somewhere.
const PATH_MAX: Bytes<u64> = Bytes::new(1024);

/// Most notes of one model file.
const NOTES_MAX: usize = 32;

fn vertex(element: &Element<'_>, open: &mut Open, room: &mut Room) -> Result<(), MeshError> {
    take(&mut room.places, "corners", room.limits.vertices_max.get())?;
    let mut at = [None; 3];
    element.each(|name, text| {
        if let Some((_, place)) = ["x", "y", "z"].iter().zip(&mut at).find(|(axis, _)| **axis == name) {
            *place = Some(number(text.trim()).ok_or_else(|| element.expected("a number"))?);
        }
        Ok(())
    })?;
    let [Some(x), Some(y), Some(z)] = at else {
        return Err(element.expected("x, y and z"));
    };
    open.object(element)?.places.push(kept([x, y, z])?);
    Ok(())
}

/// Reads an item of the build or a component.
fn placed(element: &Element<'_>, room: &mut Room) -> Result<Placed, MeshError> {
    take(&mut room.objects, "objects", room.limits.parts_max.get())?;
    let object = element.whole("objectid")?.ok_or_else(|| element.expected("the id of an object"))?;
    let place = match element.text("transform")? {
        None => Transform::NONE,
        Some(text) => transform(&text).ok_or_else(|| element.expected("twelve numbers of a transform"))?,
    };
    let file = element.text("path")?.map(std::borrow::Cow::into_owned);
    if file.as_ref().is_some_and(|path| path.len() as u64 > PATH_MAX.get()) {
        return Err(MeshError::TooLong { what: "the path of a model file", most: PATH_MAX });
    }
    Ok(Placed { object, file, place })
}

/// Twelve numbers: where the three axes go, then where zero goes.
fn transform(text: &str) -> Option<Transform> {
    let mut numbers = [0.0; 12];
    let mut words = text.split_whitespace();
    for place in &mut numbers {
        *place = number(words.next()?)?;
    }
    let [ax, ay, az, bx, by, bz, cx, cy, cz, tx, ty, tz] = numbers;
    words
        .next()
        .is_none()
        .then(|| Transform::of_axes([ax, ay, az], [bx, by, bz], [cx, cy, cz], [tx, ty, tz]))
}

/// `#RRGGBB` or `#RRGGBBAA`, in sRGB.
fn colour(text: &str) -> Option<Colour> {
    let digits = text.strip_prefix('#').filter(|digits| digits.bytes().all(|digit| digit.is_ascii_hexdigit()))?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    let [r, g, b, a] = match digits.len() {
        6 => (value << 8 | 0xFF).to_be_bytes(),
        8 => value.to_be_bytes(),
        _ => return None,
    };
    Some(Colour { r, g, b, a })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_has_six_or_eight_digits() {
        assert_eq!(colour("#FF8000"), Some(Colour { r: 255, g: 128, b: 0, a: 255 }));
        assert_eq!(colour("#ff800040"), Some(Colour { r: 255, g: 128, b: 0, a: 64 }));
        for text in ["", "#", "FF8000", "#FF80", "#+F8000", "#FF80000", "#FF8000400"] {
            assert_eq!(colour(text), None, "{text}");
        }
    }

    #[test]
    fn a_transform_has_twelve_numbers() {
        let place = transform("0 1 0  -1 0 0  0 0 1  10 20 30").expect("a transform");
        assert_eq!(place.place([1.0, 0.0, 0.0]), [10.0, 21.0, 30.0]);
        assert_eq!(transform("1 0 0 0 1 0 0 0 1 0 0"), None);
        assert_eq!(transform("1 0 0 0 1 0 0 0 1 0 0 0 0"), None);
        assert_eq!(transform("1 0 0 0 1 0 0 0 1 0 0 inf"), None);
    }
}
