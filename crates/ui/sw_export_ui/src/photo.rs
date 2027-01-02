//! A picture on its way: a view laid out off screen a pass a frame until it has loaded what it shows, then drawn by the
//! GPU and read back; for an SVG, only what of it has no shape.

use crate::picture::{DrawsPicture, offscreen};
use crate::request::PictureOf;
use crate::svg::{SvgError, cut};
use egui::{Color32, Context, Pos2, Rect, Theme, Vec2};
use egui_wgpu::RenderState;
use eventfull_export_picture::{Drawing, Offscreen, Painted, PictureSize, Pixels, Readback};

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
    /// The pixels are on their way: all of them, or those that the shapes lack.
    Reading(Box<Readback>, Option<Box<Drawing>>),
}

/// The shapes of a view, for [svg_text](crate::svg_text).
pub struct Shapes {
    /// The shapes.
    pub drawing: Box<Drawing>,
    /// The pixels of what has no shape.
    pub pixels: Option<Pixels>,
}

/// A picture of a view being made over the frames of a window: [Photo::frame] gives its pixels, [Photo::shapes] its shapes.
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
                if let Some(painted) = laid_out(offscreen, ctx, view)? {
                    self.0 = Stage::Reading(Box::new(offscreen.render(painted.shapes, painted.ground)), None);
                }
                Ok(None)
            }
            Stage::Reading(readback, _) => readback.poll().map_err(|error| error.to_string()),
        }
    }

    /// Goes on with it as [Self::frame] does; the shapes of the view once they are there. Call one of the two alone.
    ///
    /// # Errors
    ///
    /// When the view does not get ready, has more shapes than an SVG takes or the GPU fails.
    pub fn shapes(&mut self, ctx: &Context, view: &mut dyn DrawsPicture) -> Result<Option<Shapes>, SvgError> {
        match &mut self.0 {
            Stage::Layout(offscreen) => {
                let Some(Painted { shapes, ground }) = laid_out(offscreen, ctx, view).map_err(SvgError::View)? else {
                    return Ok(None);
                };
                let size = offscreen.size();
                // a view may paint past its picture, and under what it covers
                let shapes = cut(shapes, Rect::from_min_size(Pos2::ZERO, size.points()), &[])?;
                let mut drawing = Box::new(Drawing::new(shapes, size, ground, &offscreen.fonts())?);
                if !drawing.needs_pixels() {
                    return Ok(Some(Shapes { drawing, pixels: None }));
                }
                let readback = offscreen.render(drawing.take_raster(), Color32::TRANSPARENT);
                self.0 = Stage::Reading(Box::new(readback), Some(drawing));
                Ok(None)
            }
            Stage::Reading(readback, drawing) => {
                let Some(pixels) = readback.poll()? else {
                    return Ok(None);
                };
                let drawing = drawing
                    .take()
                    .ok_or_else(|| SvgError::View("its pixels were asked for, not its shapes".to_owned()))?;
                Ok(Some(Shapes { drawing, pixels: Some(pixels) }))
            }
        }
    }
}

/// Runs a pass of `view`; what it painted once it is ready.
fn laid_out(offscreen: &mut Offscreen, ctx: &Context, view: &mut dyn DrawsPicture) -> Result<Option<Painted>, String> {
    let now = core::time::Duration::try_from_secs_f64(ctx.input(|input| input.time)).unwrap_or_default();
    let painted = offscreen.layout(now, &mut |ui, state| view.draw(ui, state)).map_err(|error| error.to_string())?;
    match view.failed() {
        Some(why) => Err(why),
        None => Ok(painted),
    }
}
