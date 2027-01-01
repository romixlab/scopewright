//! The models of a project's tracks, given to what draws the lanes of a window.

use crate::read::{Loaded, of_file};
use eventfull_gpu::GpuLanes;
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_api_types::{SessionId, TrackId};
use sw_capture::eventfull_store::Store;
use sw_commands::Commands;
use sw_data::track_settings;

/// The models of tracks, each by its track: two tracks of one label can have two.
pub type OfTracks = BTreeMap<TrackId, Arc<Loaded>>;

/// What draws the lanes of a window, with the models of the tracks it shows.
pub struct ModelLanes {
    lanes: GpuLanes,
    given: OfTracks,
}

impl ModelLanes {
    /// Draws through `lanes`.
    #[must_use]
    pub const fn new(lanes: GpuLanes) -> Self {
        Self { lanes, given: BTreeMap::new() }
    }

    /// Draws through `lanes` the models `of_tracks`, which stay: for a picture, which has no window to wake.
    #[must_use]
    pub fn of_picture(lanes: GpuLanes, of_tracks: &OfTracks) -> Self {
        let mut drawn = Self::new(lanes);
        drawn.give(of_tracks.clone());
        drawn
    }

    /// What draws the lanes in this frame of `ctx`, with the models that session `project` has for its tracks now. Those
    /// of a project that closed stay.
    pub fn follow(&mut self, ctx: &egui::Context, (commands, project): (&Commands, SessionId)) -> &mut GpuLanes {
        if let Some(now) = read_by_now(ctx, (commands, project)) {
            self.give(now);
        }
        &mut self.lanes
    }

    /// Has each track of `now` show its model, and every other one the built-in body. Only what changed goes to the lanes:
    /// a model given again is drawn anew.
    fn give(&mut self, now: OfTracks) {
        for gone in self.given.keys().filter(|track| !now.contains_key(*track)) {
            self.lanes.set_track_model(*gone, None).ok();
        }
        for (track, loaded) in &now {
            if self.given.get(track).is_none_or(|known| !Arc::ptr_eq(known, loaded)) {
                // a model that is refused leaves the one before, and the large view says why
                self.lanes.set_track_model(*track, Some(loaded.model.clone())).ok();
            }
        }
        self.given = now;
    }

    /// What draws the lanes, with the models they have already.
    pub const fn lanes(&mut self) -> &mut GpuLanes {
        &mut self.lanes
    }
}

/// The models that session `project` has for its tracks and that are read by now.
pub fn of_tracks(ctx: &egui::Context, (commands, project): (&Commands, SessionId)) -> OfTracks {
    read_by_now(ctx, (commands, project)).unwrap_or_default()
}

/// [of_tracks]; `None` once the project closed.
fn read_by_now(ctx: &egui::Context, (commands, project): (&Commands, SessionId)) -> Option<OfTracks> {
    let captures = commands.captures_of(project)?;
    let store: &Store = captures.store();
    let model = |(track, path): (TrackId, String)| Some((track, Arc::clone(of_file(ctx, commands, (project, &path)).ready()?)));
    Some(track_settings::models(store).into_iter().filter_map(model).collect())
}
