//! The Spectrum view as a picture (TL-61): the spectrum it shows, at the part of the axes it shows.

use super::{Look, SpectrumWidget, plot};
use crate::pictures::{Drawing, fact};
use egui_plot::PlotBounds;
use eventfull_gpu::GpuLanes;
use sw_commands::Commands;
use sw_export_ui::{PictureRequest, Readiness};
use sw_sound::Spectrum;

/// The view as it stood when its picture was asked.
struct Picture {
    spectrum: Spectrum,
    /// Whether the series is a sound, whose two channels are left and right.
    sound: bool,
    look: Look,
    /// The part of the axes shown.
    bounds: PlotBounds,
}

impl SpectrumWidget {
    /// Opens the window that makes a picture of the spectrum shown under `heading`, drawn `points` large at `bounds`.
    pub(super) fn picture(&mut self, commands: &Commands, heading: String, (points, bounds): (egui::Vec2, PlotBounds)) {
        let Some(shown) = &self.shown else { return };
        let Some(spectrum) = shown.spectrum.clone() else { return };
        let project = self.follow.owner(commands).map_or_else(|| commands.session_name(), |owner| owner.name);
        let request = PictureRequest {
            title: format!("{} spectrum", shown.name),
            facts: vec![fact("Project", project), fact("Spectrum", heading)],
            points,
        };
        let copy = Picture { spectrum, sound: shown.sound, look: self.look, bounds };
        self.pictures.open(request, Box::new(copy));
    }
}

impl Drawing for Picture {
    fn draw(&mut self, ui: &mut egui::Ui, _gpu: &dyn Fn() -> Option<GpuLanes>) -> Readiness {
        plot::spectrum_plot(ui, (&self.spectrum, self.sound), (self.look, Some(self.bounds)));
        Readiness::Ready
    }
}
