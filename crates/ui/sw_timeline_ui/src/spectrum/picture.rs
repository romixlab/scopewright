//! The Spectrum view as a picture (TL-61): the spectrum it shows, at the part of the axes it shows, with the tones and
//! the figures in words under it.

use super::{SpectrumWidget, readout};
use sw_commands::Commands;
use sw_export_ui::{DrawsPicture, PictureOf, PictureRequest, PictureView, Readiness, RenderState};
use sw_linked_ui::exporting::fact;
use ve_chart::Chart;
use ve_chart_ui::ChartView;

/// The view as it stood when its picture was asked.
pub(super) struct Picture {
    chart: Chart,
    /// The part of the axes shown, and the painter.
    view: ChartView,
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
    /// A copy of the chart shown, `points` large, at the part of its axes shown; `None` without one.
    pub(super) fn picture(&self, commands: &Commands, points: egui::Vec2) -> Option<Picture> {
        let shown = self.shown.as_ref()?;
        let read = (&shown.read.as_ref()?.spectrum, shown.lines.as_ref()?);
        let mut view = ChartView::new("spectrum.picture").without_controls();
        view.set_view(self.view.as_ref()?.view().clone());
        Some(Picture {
            chart: self.drawn.as_ref()?.1.chart.clone().notes(readout::notes(read, &self.look)),
            view,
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
        self.view.show(ui, &self.chart);
        Readiness::Ready
    }
}
