//! The mesh files of projects as models, each read once for all windows, off their threads.

use crate::mesh::{MESH_TRIANGLES_MAX, drawn};
use egui::{Color32, Context};
use std::sync::Arc;
use sw_across::Across;
use sw_api_types::SessionId;
use sw_capture::eventfull_store::Store;
use sw_commands::Commands;
use sw_data::seen::{Lying, Mark};
use sw_mesh::{Limits, Unit, UpAxis};
use sw_poses::{meshes, robot};
use ve_theme::Tokens;
use ve_view3d::{Model, Scene};

/// The name of the work that reads a file.
const TASK: &str = "sw-models";
/// Most files kept as models; the one asked for longest ago goes first.
const MODELS_MAX: usize = 32;

/// A mesh file as a model.
#[derive(Debug)]
pub struct Loaded {
    /// The model: X is its nose, Y its left side and Z its top.
    pub model: Model,
    /// Whether it has fewer triangles than its file.
    pub is_coarse: bool,
}

/// What is known of a mesh file.
#[derive(Debug, Clone)]
pub enum Shape {
    /// It is being read.
    Reading,
    /// It reads.
    Ready(Arc<Loaded>),
    /// It does not read, and why.
    Failed(String),
}

impl Shape {
    /// The model, once it is read.
    #[must_use]
    pub const fn ready(&self) -> Option<&Arc<Loaded>> {
        match self {
            Self::Ready(loaded) => Some(loaded),
            Self::Reading | Self::Failed(_) => None,
        }
    }
}

/// One version of a file, in the colour of what its parts give none.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Key {
    project: SessionId,
    path: String,
    mark: Mark,
    colour: Color32,
}

/// The models all windows share, the one asked for last at the end.
#[derive(Default)]
struct Models(Vec<(Key, Shape)>);

impl Models {
    /// What is known of `key`, and whether its file is to be read now.
    fn ask(&mut self, key: &Key) -> (Shape, bool) {
        if let Some(at) = self.0.iter().position(|(known, _)| known == key) {
            let known = self.0.remove(at);
            let shape = known.1.clone();
            self.0.push(known);
            return (shape, false);
        }
        // another version of the file took its place
        self.0
            .retain(|(known, _)| (known.project, &known.path, known.colour) != (key.project, &key.path, key.colour));
        if self.0.len() >= MODELS_MAX {
            self.0.remove(0);
        }
        self.0.push((key.clone(), Shape::Reading));
        (Shape::Reading, true)
    }

    /// Takes what the reading of `key` came to; nothing for one that left meanwhile.
    fn take(&mut self, key: &Key, shape: Shape) {
        if let Some((_, known)) = self.0.iter_mut().find(|(known, _)| known == key) {
            *known = shape;
        }
    }
}

/// The mesh file at `path` of session `project` as a model, for the window of `ctx`. The first call starts to read it, and the
/// window is woken once it is read.
pub fn of_file(ctx: &Context, commands: &Commands, (project, path): (SessionId, &str)) -> Shape {
    let Some(captures) = commands.captures_of(project) else {
        return Shape::Failed("its project is closed".to_owned());
    };
    let store = Arc::clone(captures.store());
    let key = Key {
        project,
        path: path.to_owned(),
        mark: Lying::at(&store, &[path]).mark,
        colour: Tokens::of(ctx, ctx.theme()).colors.text_muted,
    };
    let across = Across::of(ctx);
    let (shape, is_new) = across.show(ctx, |models: &mut Models| models.ask(&key));
    if !is_new {
        return shape;
    }
    // the work may run at once, so nothing is locked here
    let (wakes, read_as) = (across.clone(), key.clone());
    let work = move || {
        let shape = read(&store, &read_as.path, read_as.colour).map_or_else(Shape::Failed, |loaded| Shape::Ready(Arc::new(loaded)));
        wakes.change(|models: &mut Models| models.take(&read_as, shape));
    };
    if let Err(why) = commands.tasks().blocking(TASK, Box::new(work)) {
        across.change(|models: &mut Models| models.take(&key, Shape::Failed(format!("the file is not read: {why}"))));
    }
    across.with(|models: &mut Models| models.ask(&key).0)
}

/// Reads the mesh file at `path` of `store`. It waits for the disk.
fn read(store: &Store, path: &str, colour: Color32) -> Result<Loaded, String> {
    let (folder, file) = robot::folder(store, path).map_err(|why| why.to_string())?;
    let mesh = meshes::read(&folder, &file, &Limits::default()).map_err(|why| why.to_string())?;
    let mesh = mesh.in_metres(mesh.unit().unwrap_or(Unit::METRE), mesh.up().unwrap_or(UpAxis::Z));
    if mesh.triangles().is_empty() {
        return Err("the file has nothing to draw".to_owned());
    }
    let is_coarse = mesh.triangles().len() > MESH_TRIANGLES_MAX.get() as usize;
    let mesh = if is_coarse { mesh.coarse() } else { mesh };
    let scene = Scene { meshes: vec![drawn(&mesh, colour, false)], ..Scene::default() };
    Ok(Loaded { model: Model::new(scene), is_coarse })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_capture::{Captures, Tick};
    use sw_session_clock::SessionClock;

    fn key(path: &str) -> Key {
        let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
        Key {
            project: SessionId(1),
            path: path.to_owned(),
            mark: Lying::at(captures.store(), &[]).mark,
            colour: Color32::WHITE,
        }
    }

    #[test]
    fn a_file_is_read_once_and_the_one_unused_longest_goes() {
        let mut models = Models::default();
        let first = key("files/models/0.stl");
        assert!(models.ask(&first).1, "new");
        models.take(&first, Shape::Failed("no mesh".to_owned()));
        for nth in 1..MODELS_MAX {
            assert!(models.ask(&key(&format!("files/models/{nth}.stl"))).1);
        }
        let (shape, is_new) = models.ask(&first);
        assert!(matches!(shape, Shape::Failed(_)) && !is_new, "what was read stays, a failure too");
        assert!(models.ask(&key("files/models/more.stl")).1);
        assert!(!models.ask(&first).1, "it was asked for meanwhile");
        assert!(models.ask(&key("files/models/1.stl")).1, "this one made room");
    }
}
