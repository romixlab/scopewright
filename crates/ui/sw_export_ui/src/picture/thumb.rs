//! A picture small, as the export window shows it before the file is written.

use super::DrawsPicture;
use crate::photo::{Photo, PhotoSize};
use crate::request::PictureOf;
use egui::{Align, Context, Layout, TextureHandle, TextureOptions, Theme, Ui, Vec2};
use egui_wgpu::RenderState;
use ve_theme::Tip;
use ve_theme::loading::Spinner;
use ve_theme::props::hint;

/// Widest a preview is, in points of the window.
const WIDTH: f32 = 600.0;
/// Highest a preview is, in points of the window.
const HEIGHT: f32 = 240.0;

/// What a preview is of: the picture, its size in points and its theme.
type Of = (PictureOf, Vec2, Option<Theme>);

/// The preview, made anew when the picture changes. While one is made, the last one shows.
#[derive(Default)]
pub(crate) struct Thumb {
    /// What is shown or made.
    of: Option<Of>,
    /// The size of the picture chosen now, in points: the preview has its room before it is made.
    chosen: Vec2,
    /// The one being made.
    making: Option<Photo>,
    shown: Option<TextureHandle>,
    failed: Option<String>,
}

impl Thumb {
    /// Why there is no preview, and so no picture.
    pub(crate) fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// Goes on with the preview of `of`, `None` where nothing can be drawn as chosen.
    pub(crate) fn frame(&mut self, (ctx, state): (&Context, &RenderState), of: Option<Of>, caption: String, view: &mut dyn DrawsPicture) {
        if let Some((_, points, _)) = of {
            self.chosen = points;
        }
        if self.making.is_none() && of.is_some() && self.of != of {
            self.of = of;
            let begun = of.map(|(picture, points, theme)| {
                let size = PhotoSize { points, scale: fit(points) * ctx.pixels_per_point(), theme };
                Photo::begin((ctx, state), (picture, size), caption, view)
            });
            match begun.transpose() {
                Ok(photo) => (self.making, self.failed) = (photo, None),
                Err(why) => self.fail(why),
            }
        }
        let Some(photo) = &mut self.making else { return };
        match photo.frame(ctx, view) {
            Ok(Some(pixels)) => {
                self.shown = Some(ctx.load_texture("sw_export_ui.picture", pixels.image(), TextureOptions::LINEAR));
                self.making = None;
            }
            Ok(None) => {}
            Err(why) => self.fail(why),
        }
        ctx.request_repaint();
    }

    fn fail(&mut self, why: String) {
        (self.making, self.failed, self.shown) = (None, Some(why), None);
    }

    /// Draws it in the room of the picture chosen, also while that one is made: nothing moves under the pointer once it is
    /// there. `what` it is a preview of: "picture".
    pub(crate) fn ui(&self, ui: &mut Ui, what: &str) {
        if self.failed.is_some() {
            return;
        }
        let room = self.chosen * fit(self.chosen);
        ui.allocate_ui_with_layout(room, Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_size(room);
            if let Some(shown) = &self.shown {
                let points = self.of.map_or(shown.resolution_vec2(), |(_, points, _)| points);
                let smaller = (room.x / points.x).min(room.y / points.y);
                let image = egui::Image::new((shown.id(), points * smaller)).alt_text(format!("Preview of the {what}"));
                let about = format!("The {what} as the file will show it, made smaller");
                Tip::new("Preview").text(about).show(ui.add(image));
            } else {
                ui.add(Spinner::new().waiting_for("The preview being drawn"));
                hint(ui, "Drawing the preview");
            }
        });
    }
}

/// How much smaller than `points` its preview is.
fn fit(points: Vec2) -> f32 {
    (WIDTH / points.x).min(HEIGHT / points.y).min(1.0)
}
