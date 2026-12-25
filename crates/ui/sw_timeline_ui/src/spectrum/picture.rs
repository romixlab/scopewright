//! The Spectrum view as a picture (TL-61): the spectrum it shows, at the part of the axes it shows.

use super::{Look, SpectrumWidget, plot};
use crate::pictures::fact;
use egui_plot::PlotBounds;
use sw_commands::Commands;
use sw_export_ui::{DrawsPicture, PictureOf, PictureRequest, PictureView, Readiness, RenderState};
use sw_sound::Spectrum;

/// The view as it stood when its picture was asked.
pub(super) struct Picture {
    spectrum: Spectrum,
    /// Whether the series is a sound, whose two channels are left and right.
    sound: bool,
    look: Look,
    /// The part of the axes shown.
    bounds: PlotBounds,
    /// The name of the series.
    name: String,
    /// The name of its project.
    project: String,
    /// What the view says of the spectrum.
    heading: String,
    /// How large it was on screen, in points.
    points: egui::Vec2,
}

impl SpectrumWidget {
    /// A copy of the spectrum shown, drawn `points` large at `bounds`; `None` without one.
    pub(super) fn picture(&self, commands: &Commands, (points, bounds): (egui::Vec2, PlotBounds)) -> Option<Picture> {
        let shown = self.shown.as_ref()?;
        Some(Picture {
            spectrum: shown.spectrum.clone()?,
            sound: shown.sound,
            look: self.look,
            bounds,
            name: shown.name.clone(),
            project: self.follow.owner(commands).map_or_else(|| commands.session_name(), |owner| owner.name),
            heading: self.heading()?,
            points,
        })
    }
}

impl Picture {
    /// What the export window asks about.
    pub(super) fn request(&self) -> PictureRequest {
        PictureRequest {
            views: vec![PictureView {
                label: "This view",
                about: "The spectrum as the view shows it now",
                title: format!("{} spectrum", self.name),
                facts: vec![fact("Project", self.project.as_str()), fact("Spectrum", self.heading.as_str())],
                points: self.points,
                no_span: Some("The picture is of the spectrum shown: select another span on the timeline to draw that one"),
                extent: None,
            }],
        }
    }
}

impl DrawsPicture for Picture {
    fn begin(&mut self, _of: PictureOf) -> Result<(), String> {
        Ok(())
    }

    fn draw(&mut self, ui: &mut egui::Ui, _state: &RenderState) -> Readiness {
        plot::spectrum_plot(ui, (&self.spectrum, self.sound), (self.look, Some(self.bounds)));
        Readiness::Ready
    }
}
