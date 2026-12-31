//! 3MF: a package with model files in XML, which slicers write. It has a unit, and Z is up.

mod model;
mod package;

use crate::builder::{Builder, by_colour};
use crate::mesh::placed;
use crate::place::{Transform, wide};
use crate::xml::{Next, Xml};
use crate::{Format, Limits, Mesh, MeshError, UpAxis};
use model::{Model, Object, Placed, Room};
use package::Package;
use std::collections::HashMap;
use std::rc::Rc;

/// The file that says which model file is the first.
const RELATIONS: &str = "_rels/.rels";
/// The end of the kind of a relation to that model file.
const FIRST_KIND: &str = "/3dmodel";
/// Where that model file is when nothing says it.
const FIRST: &str = "3D/3dmodel.model";
/// Most objects that are visited: an object may be a part of many others.
const VISITS_MAX: usize = 1 << 16;

pub(crate) fn read(bytes: &[u8], limits: &Limits) -> Result<Mesh, MeshError> {
    let mut package = Package::new(bytes, limits.unpacked_max)?;
    let first = first(&mut package, limits)?;
    let mut files = Files { package, room: Room::new(*limits), read: HashMap::new() };
    let model = files.model(&first)?;
    let mut builder = Builder::new(*limits, Some(model.unit), Some(UpAxis::Z));
    walk(&model, &mut files, &mut builder, limits)?;
    builder.finish(Format::ThreeMf)
}

/// The path of the first model file.
fn first(package: &mut Package<'_>, limits: &Limits) -> Result<String, MeshError> {
    let Some(bytes) = package.file(RELATIONS)? else {
        return Ok(FIRST.to_owned());
    };
    let mut xml = Xml::new(&bytes, limits)?;
    while let Some(next) = xml.next()? {
        let Next::Start(element) = next else { continue };
        let is_first = element.text("Type")?.is_some_and(|kind| kind.ends_with(FIRST_KIND));
        if let Some(target) = element.text("Target")?.filter(|_| is_first) {
            return Ok(target.into_owned());
        }
    }
    Ok(FIRST.to_owned())
}

/// The model files of a package, each read once.
struct Files<'b> {
    package: Package<'b>,
    room: Room,
    read: HashMap<String, Rc<Model>>,
}

impl Files<'_> {
    fn model(&mut self, path: &str) -> Result<Rc<Model>, MeshError> {
        let key = path.trim_start_matches('/').to_ascii_lowercase();
        if let Some(model) = self.read.get(&key) {
            return Ok(Rc::clone(model));
        }
        let bytes = self.package.file(path)?.ok_or(MeshError::missing("a model file of its package"))?;
        let model = Rc::new(Model::read(&bytes, &mut self.room)?);
        self.read.insert(key, Rc::clone(&model));
        Ok(model)
    }
}

/// An object still to be visited: in which model file, where, and how deep.
struct Visit {
    model: Rc<Model>,
    object: u32,
    place: Transform,
    depth: u32,
    /// The name of the object around it.
    name: String,
}

/// The objects still to be visited, the next one last.
struct Visits {
    left: Vec<Visit>,
    seen: usize,
}

impl Visits {
    /// Adds what stands in `model` at `place`, so deep inside of the object `name`.
    fn add(
        &mut self,
        parts: &[Placed],
        (model, files): (&Rc<Model>, &mut Files<'_>),
        (place, depth, name): (&Transform, u32, &str),
    ) -> Result<(), MeshError> {
        self.seen += parts.len();
        if self.seen > VISITS_MAX {
            return Err(MeshError::TooMany { what: "objects", most: VISITS_MAX as u32 });
        }
        for part in parts.iter().rev() {
            let (model, place) = placed_in(model, part, files, place)?;
            self.left.push(Visit { model, object: part.object, place, depth, name: name.to_owned() });
        }
        Ok(())
    }
}

fn walk(first: &Rc<Model>, files: &mut Files<'_>, builder: &mut Builder, limits: &Limits) -> Result<(), MeshError> {
    let mut visits = Visits { left: Vec::new(), seen: 0 };
    visits.add(&first.built, (first, files), (&Transform::NONE, 1, ""))?;
    while let Some(Visit { model, object, place, depth, name }) = visits.left.pop() {
        let most = limits.depth_max.get();
        if depth > most {
            return Err(MeshError::TooMany { what: "objects inside of each other", most });
        }
        let object = model.objects.get(&object).ok_or(MeshError::missing("an object"))?;
        for note in &model.notes {
            builder.note(note.clone());
        }
        let name = if object.name.is_empty() { &name } else { &object.name };
        shape(object, name, &place, builder)?;
        visits.add(&object.parts, (&model, files), (&place, depth + 1, name))?;
    }
    Ok(())
}

/// The model file that has the object of `part`, and its place where `part` stands in `model` at `place`.
fn placed_in(model: &Rc<Model>, part: &Placed, files: &mut Files<'_>, place: &Transform) -> Result<(Rc<Model>, Transform), MeshError> {
    let place = place.after(&part.place);
    let Some(path) = &part.file else {
        return Ok((Rc::clone(model), place));
    };
    let other = files.model(path)?;
    if other.unit == model.unit {
        return Ok((other, place));
    }
    // the other file counts in another unit
    let by = (other.unit.length() / model.unit.length()).get();
    let place = place.after(&Transform::of_axes([by, 0.0, 0.0], [0.0, by, 0.0], [0.0, 0.0, by], [0.0; 3]));
    Ok((other, place))
}

/// Adds the triangles of an object, a part for each colour.
fn shape(object: &Object, name: &str, place: &Transform, builder: &mut Builder) -> Result<(), MeshError> {
    builder.room_for(object.triangles.len() as u64)?;
    for (colour, triangles) in by_colour(&object.colours) {
        builder.part(name, colour)?;
        for triangle in triangles.iter().filter_map(|k| object.triangles.get(*k as usize)) {
            let [a, b, c] = triangle.map(|corner| object.places.get(corner as usize).map(|at| wide(*at)));
            let corners = a.zip(b).zip(c).map(|((a, b), c)| [a, b, c]);
            let corners = corners.ok_or(MeshError::missing("the corner of a triangle"))?;
            builder.flat(placed(corners, place))?;
        }
    }
    Ok(())
}
