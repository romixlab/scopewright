//! The Spectrum view as a picture (TL-61): the spectrum it shows, at the part of the axes it shows.

use super::{Look, Shown, plot};
use crate::pictures::{Drawing, fact};
use egui_plot::PlotBounds;
use eventfull_gpu::GpuLanes;
use sw_export_ui::{PictureRequest, Readiness};
use sw_sound::Spectrum;

/// The view as it stood when its picture was asked.
pub(super) struct Picture {
    spectrum: Spectrum,
    /// Whether the series is a sound, whose two channels are left and right.
    sound: bool,
    look: Look,
    /// The part of the axes shown.
    bounds: PlotBounds,
}

impl Picture {
    /// A copy of the `spectrum` of a series, a `sound` or another, drawn as `look` says at `bounds`.
    pub(super) fn of((spectrum, sound): (&Spectrum, bool), look: Look, bounds: PlotBounds) -> Self {
        Self { spectrum: spectrum.clone(), sound, look, bounds }
    }
}

/// What the window asks about: the view of `shown` in `project`, under `heading`, `points` large on screen.
pub(super) fn request(shown: &Shown, (project, heading): (String, String), points: egui::Vec2) -> PictureRequest {
    PictureRequest {
        title: format!("{} spectrum", shown.name),
        facts: vec![fact("Project", project), fact("Spectrum", heading)],
        points,
    }
}

impl Drawing for Picture {
    fn draw(&mut self, ui: &mut egui::Ui, _gpu: &dyn Fn() -> Option<GpuLanes>) -> Readiness {
        plot::spectrum_plot(ui, (&self.spectrum, self.sound), (self.look, Some(self.bounds)));
        Readiness::Ready
    }
}
