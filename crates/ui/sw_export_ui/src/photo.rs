//! A picture on its way: a view laid out off screen a pass a frame until it has loaded what it shows, then drawn by the
//! GPU and read back.

use crate::picture::{DrawsPicture, offscreen};
use crate::request::PictureOf;
use egui::{Context, Theme, Vec2};
use egui_wgpu::RenderState;
use eventfull_export_picture::{Offscreen, PictureSize, Pixels, Readback};

/// How a picture is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhotoSize {
    /// Its size in points.
    pub points: Vec2,
    /// The pixels of a point.
    pub scale: f32,
    /// Its colours; `None`: as the app shows them.
    pub theme: Option<Theme>,
}

enum Stage {
    Layout(Box<Offscreen>),
    Reading(Box<Readback>),
}

/// A picture of a view being made over the frames of a window.
pub struct Photo(Stage);

impl Photo {
    /// Starts the picture `of` the `view`, with `caption` below it, in the window of `ctx`, whose GPU `state` is.
    ///
    /// # Errors
    ///
    /// In words, when there is nothing to draw or the GPU takes no picture of this size.
    pub fn begin(
        (ctx, state): (&Context, &RenderState),
        (of, size): (PictureOf, PhotoSize),
        caption: String,
        view: &mut dyn DrawsPicture,
    ) -> Result<Self, String> {
        view.begin(of)?;
        let pixels = PictureSize::new(size.points, size.scale).map_err(|error| error.to_string())?;
        Ok(Self(Stage::Layout(Box::new(offscreen(ctx, (state, pixels), size.theme, caption)?))))
    }

    /// Goes on with it in a frame of `ctx`, with the `view` it began with; the picture once it is there. The next frame has
    /// to come: ask for it.
    ///
    /// # Errors
    ///
    /// In words, when the view does not get ready or the GPU fails.
    pub fn frame(&mut self, ctx: &Context, view: &mut dyn DrawsPicture) -> Result<Option<Pixels>, String> {
        match &mut self.0 {
            Stage::Layout(offscreen) => {
                let now = core::time::Duration::try_from_secs_f64(ctx.input(|input| input.time)).unwrap_or_default();
                let painted = offscreen.layout(now, &mut |ui, state| view.draw(ui, state)).map_err(|error| error.to_string())?;
                if let Some(why) = view.failed() {
                    return Err(why);
                }
                if let Some(painted) = painted {
                    self.0 = Stage::Reading(Box::new(offscreen.render(painted.shapes, painted.ground)));
                }
                Ok(None)
            }
            Stage::Reading(readback) => readback.poll().map_err(|error| error.to_string()),
        }
    }
}
