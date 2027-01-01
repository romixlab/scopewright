//! That the menu of a lane asks the large view of its track to look for what the numbers mean (TL-386).

use sw_across::Across;
use sw_api_types::{SessionId, TrackId};

/// That the view of a track is to look for what its numbers mean.
struct Wanted;

/// Asks the large view of `track` in `project` to look for what the numbers mean.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn ask(ctx: &egui::Context, project: SessionId, track: TrackId) {
    Across::of(ctx).hand((project, track), Wanted);
}

/// Whether the menu of the lane of `track` in `project` asked its large view to look for what the numbers mean, once.
pub fn wants_find(ctx: &egui::Context, project: SessionId, track: TrackId) -> bool {
    let of = |asked: (SessionId, TrackId)| asked == (project, track);
    Across::of(ctx).take::<_, Wanted>(ctx, of).is_some()
}
