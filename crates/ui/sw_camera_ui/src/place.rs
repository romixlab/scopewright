//! The place of the picture: the frame as large as it fits, or what the view says while there is no picture.

use egui::{Align2, ColorImage, Context, Image, Label, Rect, Sense, TextureHandle, TextureOptions, Ui, UiBuilder, Vec2};
use sw_api_types::TrackRef;
use sw_camera::{FramePicture, PictureSource};
use sw_camera_api::CameraFrame;
use ve_theme::{Tip, UiExt as _};
use ww_si::Millis;

/// What the place says where the camera has no frame.
pub(crate) const NO_FRAME: &str = "No frame here";
/// What it says where nothing decodes a frame.
const NO_PICTURES: &str = "This version does not decode the pictures of a camera yet. Their times and numbers are read.";
/// What it says while a frame is decoded.
const DECODING: &str = "Decoding the frame";
/// How long until a picture is asked for again that was not decoded.
const AGAIN: Millis<u32> = Millis::new(30);

/// The picture on the graphics card.
struct Shown {
    frame: CameraFrame,
    texture: TextureHandle,
}

/// The place of the picture in one view.
#[derive(Default)]
pub(crate) struct Place {
    shown: Option<Shown>,
}

impl Place {
    /// Drops the picture: a window the view comes to has graphics of its own.
    pub(crate) fn forget(&mut self) {
        self.shown = None;
    }

    /// Draws the picture of `frame` of the camera `track` from `source` into `room`, or says why there is none.
    pub(crate) fn ui(&mut self, ui: &mut Ui, room: Vec2, (source, track, frame): (&PictureSource, TrackRef, Option<&CameraFrame>)) {
        let (rect, _) = ui.allocate_exact_size(room, Sense::hover());
        let tokens = ui.tokens();
        ui.painter().rect_filled(rect, tokens.radius.s, tokens.colors.surface);
        // what is put into the room moves nothing under it, whatever its size
        let ui = &mut ui.new_child(UiBuilder::new().max_rect(rect));
        let Some(frame) = frame else {
            self.shown = None;
            return says(ui, rect, NO_FRAME);
        };
        if self.shown.as_ref().is_none_or(|shown| shown.frame != *frame) {
            // another frame's picture under this one's number would be wrong, so it goes before the new one is there
            self.shown = None;
            match self.take(ui.ctx(), source, (track, frame)) {
                Ok(shown) => self.shown = Some(shown),
                Err(why) => return says(ui, rect, why),
            }
        }
        if let Some(shown) = &self.shown {
            draw(ui, rect, shown);
        }
    }

    /// The picture of `frame` brought to the graphics card of `ctx`.
    fn take(&self, ctx: &Context, source: &PictureSource, (track, frame): (TrackRef, &CameraFrame)) -> Result<Shown, &'static str> {
        let pictures = source.get().ok_or(NO_PICTURES)?;
        let Some(picture) = pictures.picture(track, frame) else {
            ctx.request_repaint_after(AGAIN.into());
            return Err(DECODING);
        };
        let side_max = ctx.input(|input| input.max_texture_side);
        if picture.size().into_iter().any(|side| side > side_max) {
            return Err("The picture has more pixels a side than the graphics of this PC show.");
        }
        let texture = ctx.load_texture("camera.frame", image(&picture), TextureOptions::LINEAR);
        Ok(Shown { frame: *frame, texture })
    }
}

/// The pixels of `picture` as egui takes them.
fn image(picture: &FramePicture) -> ColorImage {
    ColorImage::from_rgba_unmultiplied(picture.size(), picture.rgba())
}

/// Writes `text` into the middle of `rect`.
fn says(ui: &mut Ui, rect: Rect, text: &str) {
    let muted = ui.tokens().colors.text_muted;
    let text = egui::RichText::new(text).color(muted);
    let room = rect.shrink(ui.tokens().space.s);
    ui.put(room, Label::new(text).wrap());
}

/// Draws the picture `shown` into the middle of `rect`, whole, and no larger than its pixels are.
fn draw(ui: &mut Ui, rect: Rect, Shown { frame, texture }: &Shown) {
    let pixels = texture.resolution_vec2();
    let natural = pixels / ui.ctx().pixels_per_point();
    let scale = (rect.width() / natural.x).min(rect.height() / natural.y).clamp(0.0, 1.0);
    let at = Align2::CENTER_CENTER.align_size_within_rect(natural * scale, rect);
    let name = format!("Picture of frame {}", frame.number.get());
    let image = Image::new((texture.id(), at.size())).fit_to_exact_size(at.size());
    let shown = ui.put(at, image.alt_text(name.as_str()));
    let text = if scale < 1.0 {
        "Made smaller to fit into the view."
    } else {
        "Shown pixel by pixel."
    };
    Tip::new(name).value(format!("{} × {} px", pixels.x, pixels.y)).text(text).show(shown);
}
