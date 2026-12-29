//! What the export window asks of a picture: its format, its size, its colours and its file.

use super::{Format, Look, NO_FILES, PicturePart, SIDE_MIN, SORT, Shown};
use crate::model::TASK;
use crate::saving::{Last, picker};
use crate::span::as_read;
use egui::{Ui, Vec2, vec2};
use eventfull_export_picture::{PICTURE_SIDE_MAX, PictureSize};
use std::path::PathBuf;
use sw_panels::{Api, Failed};
use ve_theme::Tokens;
use ve_theme::props::{PathField, PropertyRow, ScalarField, Segmented, hint};

/// Width of a number's field, in points.
const NUMBER_WIDTH: f32 = 120.0;
/// The scales offered, in pixels per point.
const SCALES: std::ops::RangeInclusive<f64> = 0.5..=8.0;

impl PicturePart {
    /// What is asked of the picture, and the picture small.
    pub(crate) fn choices(&mut self, ui: &mut Ui, api: &Api, shown: &Shown<'_>) {
        let space = Tokens::of_ui(ui).space;
        self.format_ui(ui);
        self.size_ui(ui);
        PropertyRow::new("Colours").tooltip("The theme the view is drawn in").inline().show(ui, |ui| {
            Segmented::new(&mut self.look)
                .id_salt("sw_export_ui.picture.look")
                .item(Look::Shown, "As shown", "The theme of this window")
                .item(Look::Paper, "Light for paper", "The light theme, whichever the window has")
                .show(ui);
        });
        ui.add_space(space.s);
        self.path_ui(ui, api);
        ui.add_space(space.s);
        if shown.span.is_ok() {
            self.thumb.ui(ui, "picture");
        }
    }

    fn format_ui(&mut self, ui: &mut Ui) {
        let mut format = self.format();
        PropertyRow::new("Format").tooltip("The kind of the file").inline().show(ui, |ui| {
            Segmented::new(&mut format)
                .id_salt("sw_export_ui.picture.format")
                .item(Format::Png, "PNG", "Pixels: looks the same everywhere")
                .item(Format::Svg, "SVG", "Lines and text as shapes: sharp at any size, and a drawing program edits them")
                .show(ui);
        });
        if format != self.format() {
            self.turn_to(format);
            Last::Format(SORT).keep(ui.ctx(), format.label().to_owned());
        }
        if format == Format::Svg {
            hint(
                ui,
                "Waveforms and spectrograms the GPU draws, images and icons are pictures inside the SVG, at the scale below.",
            );
        }
    }

    fn size_ui(&mut self, ui: &mut Ui) {
        sides_ui(ui, &mut self.points, "sw_export_ui.picture.size");
        PropertyRow::new("Scale").tooltip("How fine the pixels are").inline().show(ui, |ui| {
            let scale = ScalarField::new(&mut self.scale).unit("×").decimals(1).speed(0.05).range(SCALES);
            ui.add(
                scale
                    .width(NUMBER_WIDTH)
                    .tooltip("Pixels per point; 2 is sharp in print")
                    .id_salt("sw_export_ui.picture.scale"),
            );
        });
        if let Ok(size) = PictureSize::new(self.points, self.scale) {
            let [width, height] = size.pixels();
            hint(ui, format!("{width} × {height} pixels"));
        }
    }

    /// Where the file goes: typed, or asked with the system's dialog.
    fn path_ui(&mut self, ui: &mut Ui, api: &Api) {
        let shown = PathField::new(&mut self.path)
            .label("File")
            .placeholder("A name, or a whole path")
            .tooltip("Where the file goes. A name alone is in the folder of the last export.")
            .browse("Ask with the system's dialog")
            .disabled_because(NO_FILES)
            .id_salt("sw_export_ui.picture.path")
            .show(ui);
        if let (true, Some(picker)) = (shown.browse && self.browsing.is_none(), picker(ui.ctx())) {
            let folder = Last::Folder.read(ui.ctx()).unwrap_or_default();
            let suggested = PathBuf::from(folder).join(&self.path);
            let picked = picker.save(suggested, self.format().label().to_owned(), self.format().extension().to_owned());
            self.browsing = Some(sw_panels::spawn(api, TASK, move |_caller| async move { picked.await.map_err(Failed::new) }));
        }
    }
}

/// `points` as the sides of a view that can be laid out: whole, and within what a picture may have.
pub(crate) fn sides(points: Vec2) -> Vec2 {
    let side = |points: f32| {
        if points.is_finite() {
            points.round().clamp(SIDE_MIN, PICTURE_SIDE_MAX as f32)
        } else {
            SIDE_MIN
        }
    };
    vec2(side(points.x), side(points.y))
}

/// The width and the height a view is laid out in; `salt` tells the fields of two parts of the window apart.
pub(crate) fn sides_ui(ui: &mut Ui, points: &mut Vec2, salt: &'static str) {
    PropertyRow::new("Size")
        .tooltip("Width and height the view is laid out in")
        .inline()
        .show(ui, |ui| {
            let range = f64::from(SIDE_MIN)..=f64::from(PICTURE_SIDE_MAX);
            let sides = [
                (&mut points.x, "Width of the view, in points of 1/96 inch", "width"),
                (&mut points.y, "Height of the view, in points of 1/96 inch", "height"),
            ];
            for (side, about, name) in as_read(ui, sides) {
                let field = ScalarField::new(side).unit("pt").decimals(0).speed(1.0).range(range.clone());
                ui.add(field.width(NUMBER_WIDTH).tooltip(about).id_salt((salt, name)));
            }
        });
}
