//! A picture of what stands above the rows of a table: a copy of its plot or of its chart, drawn off screen (FILE-15).

use egui::Ui;
use sw_export_ui::{DrawsPicture, PictureOf, Readiness, RenderState};
use sw_plot_ui::StillPlot;
use sw_plot_ui::kind::KindView;

/// The plot or the chart of a table as it stood when its picture was asked.
pub(crate) struct Still {
    drawn: Drawn,
    /// Why the last picture came to nothing.
    failed: Option<String>,
}

pub(super) enum Drawn {
    Plot(Box<StillPlot>),
    /// A chart that shows without its inputs.
    Chart(Box<KindView>),
}

impl Still {
    pub(super) fn new(drawn: Drawn) -> Self {
        Self { drawn, failed: None }
    }

    /// Whether it is of a chart, not of the plot of the columns.
    pub(crate) fn is_chart(&self) -> bool {
        matches!(self.drawn, Drawn::Chart(_))
    }
}

impl DrawsPicture for Still {
    fn begin(&mut self, _of: PictureOf) -> Result<(), String> {
        self.failed = None;
        match &mut self.drawn {
            Drawn::Plot(plot) => plot.begin(),
            Drawn::Chart(chart) => chart.begin_still(),
        }
    }

    fn draw(&mut self, ui: &mut Ui, _state: &RenderState) -> Readiness {
        let drawn = match &mut self.drawn {
            Drawn::Plot(plot) => plot.draw(ui),
            Drawn::Chart(chart) => chart.draw_still(ui),
        };
        match drawn {
            Ok(true) => Readiness::Ready,
            Ok(false) => Readiness::Waiting,
            Err(why) => {
                self.failed = Some(why);
                Readiness::Waiting
            }
        }
    }

    fn failed(&self) -> Option<String> {
        self.failed.clone()
    }
}
