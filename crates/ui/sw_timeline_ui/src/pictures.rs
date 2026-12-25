//! What the views' pictures share (TL-61): a view draws a copy of itself off screen, for a report or a bug.
//!
//! A copy is made as the export window opens and shares nothing with the view on screen but the store: the view goes on,
//! plays or records, and the picture shows what the person saw. The window draws the copy in an egui context of its own.
//!
//! The view may move to another OS window meanwhile, which has a context and a thread of its own: so a copy keeps no
//! context of a window, and what it drew in is made anew where the context is another.

use eventfull_gpu::GpuLanes;
use sw_export_ui::{PictureFact, RenderState};

/// A line of where a picture is from.
pub(crate) fn fact(name: &str, value: impl Into<String>) -> PictureFact {
    PictureFact { name: name.to_owned(), value: value.into() }
}

/// What draws through the GPU in a picture laid out in `ctx`.
pub(crate) fn gpu(ctx: &egui::Context, state: &RenderState) -> Option<GpuLanes> {
    GpuLanes::new(ctx, Some(state)).ok()
}
