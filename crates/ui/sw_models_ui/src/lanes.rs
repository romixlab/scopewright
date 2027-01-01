//! The models of a project's tracks, given to what draws the lanes of a window.

use crate::read::{Loaded, of_file};
use eventfull_gpu::GpuLanes;
use eventfull_orientation::path_of;
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_api_types::{SessionId, TrackId};
use sw_capture::eventfull_store::Store;
use sw_commands::Commands;
use sw_data::seen::{Lying, Mark};
use sw_data::track_settings;

/// Models by the names their lanes ask for them by.
pub type Named = BTreeMap<String, Arc<Loaded>>;

/// A track with a file of its own.
struct Own {
    track: TrackId,
    /// Which version of its convention the project keeps: it can name the model.
    convention: Mark,
    /// Its model, once that is read.
    loaded: Option<Arc<Loaded>>,
}

impl Own {
    fn is(&self, other: &Self) -> bool {
        let is_one = match (&self.loaded, &other.loaded) {
            (Some(own), Some(other)) => Arc::ptr_eq(own, other),
            (None, None) => true,
            _ => false,
        };
        (self.track, self.convention) == (other.track, other.convention) && is_one
    }
}

/// What the models of a project's lanes come from. While it is the same, so are they.
struct Stand {
    project: SessionId,
    /// The version of the tracks, and of the looks.
    versions: (u64, u64),
    /// The tracks with a file of their own, each with its model once it is read.
    ready: Vec<Own>,
}

impl Stand {
    fn is(&self, other: &Self) -> bool {
        let is_as_long = self.ready.len() == other.ready.len();
        let are_same = is_as_long && self.ready.iter().zip(&other.ready).all(|(own, other)| own.is(other));
        (self.project, self.versions) == (other.project, other.versions) && are_same
    }
}

/// What draws the lanes of a window, with the models of the tracks it shows.
pub struct ModelLanes {
    lanes: GpuLanes,
    stand: Option<Stand>,
    given: Named,
}

impl ModelLanes {
    /// Draws through `lanes`.
    #[must_use]
    pub const fn new(lanes: GpuLanes) -> Self {
        Self { lanes, stand: None, given: BTreeMap::new() }
    }

    /// Draws through `lanes` the models `named`, which stay: for a picture, which has no window to wake.
    #[must_use]
    pub fn of_picture(mut lanes: GpuLanes, named: &Named) -> Self {
        for (name, loaded) in named {
            // a model that is refused leaves the built-in one, and the large view says why
            lanes.set_model(name, Some(loaded.model.clone())).ok();
        }
        Self { lanes, stand: None, given: named.clone() }
    }

    /// What draws the lanes in this frame of `ctx`, with the models that session `project` has for its tracks now.
    pub fn follow(&mut self, ctx: &egui::Context, (commands, project): (&Commands, SessionId)) -> &mut GpuLanes {
        let Some(stand) = stand_of(ctx, (commands, project)) else {
            return &mut self.lanes;
        };
        if self.stand.as_ref().is_some_and(|known| known.is(&stand)) {
            return &mut self.lanes;
        }
        let named = named_of(commands, &stand);
        for gone in self.given.keys().filter(|name| !named.contains_key(*name)) {
            self.lanes.set_model(gone, None).ok();
        }
        for (name, loaded) in &named {
            if self.given.get(name).is_none_or(|known| !Arc::ptr_eq(known, loaded)) {
                self.lanes.set_model(name, Some(loaded.model.clone())).ok();
            }
        }
        (self.given, self.stand) = (named, Some(stand));
        &mut self.lanes
    }

    /// What draws the lanes, with the models they have already.
    pub const fn lanes(&mut self) -> &mut GpuLanes {
        &mut self.lanes
    }
}

/// The models that session `project` has for its tracks and that are read by now, by the names of their lanes.
pub fn named(ctx: &egui::Context, (commands, project): (&Commands, SessionId)) -> Named {
    stand_of(ctx, (commands, project)).map_or_else(Named::new, |stand| named_of(commands, &stand))
}

/// What the models of `project` come from now; `None` once it closed or while its tracks do not read.
fn stand_of(ctx: &egui::Context, (commands, project): (&Commands, SessionId)) -> Option<Stand> {
    let captures = commands.captures_of(project)?;
    let store: &Store = captures.store();
    let model = |(track, path): (TrackId, String)| {
        let shape = of_file(ctx, commands, (project, &path));
        let convention = Lying::at(store, &[&path_of(track)]).mark;
        Own { track, convention, loaded: shape.ready().cloned() }
    };
    let ready: Vec<_> = track_settings::models(store).into_iter().map(model).collect();
    // a project without such a model reads nothing more
    let tracks = if ready.is_empty() { 0 } else { captures.lanes().ok()?.version() };
    Some(Stand { project, versions: (tracks, commands.looks_revision()), ready })
}

fn named_of(commands: &Commands, stand: &Stand) -> Named {
    let named = |own: &Own| {
        let convention = commands.convention_of(stand.project, own.track)?.ok()?;
        Some((convention.model().to_owned(), Arc::clone(own.loaded.as_ref()?)))
    };
    stand.ready.iter().filter_map(named).collect()
}
