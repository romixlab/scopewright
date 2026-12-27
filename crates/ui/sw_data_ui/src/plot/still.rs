//! The plot as a picture has it: the chart under its legend and over its notes, with nothing to click.

use super::read::Tables;
use super::{PlotView, chart, fine, words};
use crate::limits;
use crate::reading::Reader;
use egui::{Ui, Vec2};
use eventfull_dataset::TableState;
use eventfull_dataset_view::PlotSpec;
use std::sync::Arc;
use ww_si::Index;

/// A copy of a plot for a picture.
pub(crate) struct StillPlot {
    plot: PlotView,
    /// Whether the plot shown has its fine lines.
    has_fine_lines: bool,
    /// The size of the marks that the points were last asked for: those of a table that grows are read once for a picture.
    asked: Option<Vec2>,
}

impl StillPlot {
    /// `plot` as the window of `ctx` shows it, read again through `reader`.
    pub(crate) fn new(ctx: &egui::Context, plot: &PlotView, reader: Reader) -> Self {
        let mut copy = PlotView::new(reader, plot.table.clone());
        copy.set_overlays(plot.own.clone(), plot.overlays.clone());
        if let Some(spec) = &plot.spec {
            copy.set_spec(spec.clone());
        }
        Self { plot: copy, has_fine_lines: fine::is_on(ctx), asked: None }
    }

    /// Reads the points again for the next picture.
    ///
    /// # Errors
    ///
    /// In words, when there is nothing to draw.
    pub(crate) fn begin(&mut self) -> Result<(), String> {
        let plot = &mut self.plot;
        if plot.spec.is_none() {
            return Err(words::NOTHING.to_owned());
        }
        if let Some(fault) = &plot.fault {
            return Err(format!("This plot does not fit the table. {fault}"));
        }
        if plot.tables.all().all(|table| table.source.row_count().get() == 0) {
            let is_growing = plot.table.source.state() == TableState::Growing;
            return Err(if is_growing { words::NO_ROWS_YET } else { words::NO_ROWS }.to_owned());
        }
        self.asked = None;
        plot.reads.again();
        Ok(())
    }

    /// Draws all of it in `ui`; whether every point it shows is read.
    ///
    /// # Errors
    ///
    /// In words, when the table cannot be read or drawn.
    pub(crate) fn draw(&mut self, ui: &mut Ui) -> Result<bool, String> {
        fine::set(ui.ctx(), self.has_fine_lines);
        let plot = &mut self.plot;
        let Some(spec) = plot.spec.clone() else {
            return Err(words::NOTHING.to_owned());
        };
        plot.reads.take();
        if let Some(why) = &plot.reads.failed {
            return Err(format!("The table can't be read: {why}."));
        }
        legend(ui, &plot.tables, &spec);
        let room = plot.room(ui, plot.notes);
        if self.asked != Some(plot.marks) {
            self.asked = Some(plot.marks);
            plot.reads.update(&plot.tables, &spec, plot.marks.x);
        }
        let Some(scene) = plot
            .reads
            .scene(&plot.tables, &spec, super::shown::size_of(plot.marks))
            .map_err(|why| format!("{}.", words::said(&why)))?
        else {
            return Ok(false);
        };
        let area = plot.show(ui, room, &scene).marks.rect;
        limits::lines(ui.painter(), area, &scene.plot, plot.table.source.columns(), &plot.table.limits);
        let notes = plot.notes_of(&scene);
        for note in &notes {
            ui.label(note);
        }
        let is_settled = plot.marks == area.size() && plot.notes == notes.len();
        (plot.marks, plot.notes) = (area.size(), notes.len());
        Ok(is_settled && !plot.reads.is_reading())
    }
}

/// The names of the curves of `spec`, each beside its look; nothing for one curve, which its axis names.
fn legend(ui: &mut Ui, tables: &Arc<Tables>, spec: &PlotSpec) {
    let curves = spec.curves.len();
    let all = tables.all().count() * curves;
    if all < 2 {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        for index in 0..all {
            ui.horizontal(|ui| {
                ve_chart_ui::swatch(ui, &chart::look(Index::new(index as u64)));
                ui.label(tables.curve_name(spec, index / curves, index % curves));
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open::OpenTable;
    use egui::{RawInput, Rect, pos2, vec2};
    use eventfull_dataset::{Column, Columns, Conditions, HeldTable, MemoryTable, Values};
    use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
    use sw_session_host::{HeldTasks, Tasks};
    use ve_basics::calls::im_promise::{Manual, Runtime, Settings, Wake};
    use ww_api::prelude::MaxLen;

    struct Bench {
        ctx: egui::Context,
        still: StillPlot,
        manual: Manual,
        held: Arc<HeldTasks>,
    }

    fn bench(source: MemoryTable) -> Bench {
        let path = DataPathOwned(MaxLen::new("data/sweep".to_owned()).expect("a short path"));
        let at = DataRefOwned { place: DataPlaceOwned::Project, path };
        let held = Arc::new(HeldTasks::new("sw-data-read", Arc::new(sw_session_host::Threads)));
        let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
        let reader = Reader::new(runtime, Arc::clone(&held) as Arc<dyn Tasks>);
        let ctx = egui::Context::default();
        ve_theme::setup(&ctx);
        let plot = PlotView::new(reader.clone(), OpenTable::new(at, Arc::new(source)));
        Bench { still: StillPlot::new(&ctx, &plot, reader), ctx, manual, held }
    }

    impl Bench {
        /// A pass of the picture, 900 points wide, after the reads it asked for ended.
        fn pass(&mut self) -> Result<bool, String> {
            self.manual.settle();
            while let Some(read) = self.held.take() {
                futures_lite::future::block_on(read);
                self.manual.settle();
            }
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 500.0))),
                ..RawInput::default()
            };
            let mut drawn = Ok(false);
            let mut output = self.ctx.run_ui(input, |ui| drawn = self.still.draw(ui));
            output.textures_delta.clear(); // no painter here
            drawn
        }
    }

    #[test]
    fn a_picture_waits_for_the_points_of_its_own_width() {
        let mut bench = bench(MemoryTable::sweep());
        bench.still.begin().expect("the sweep has a plot");
        assert_eq!(bench.pass(), Ok(false), "nothing is read yet");
        let passes = (0..20).map(|_| bench.pass()).take_while(|drawn| *drawn == Ok(false)).count();
        assert!(passes < 20, "it is ready once the points of its width are read");
        assert!(bench.still.plot.marks.x > super::super::MARKS.x, "it is as wide as the picture");
    }

    #[test]
    fn a_table_without_a_plot_or_without_rows_says_so() {
        let table = |columns, cells| {
            let columns = Columns::new(columns).expect("columns");
            MemoryTable::new(HeldTable::new(columns, Conditions::default(), cells).expect("a table"))
        };
        let texts = table(vec![Column::label("note")], vec![Values::Texts(vec![Some("a".into())])]);
        assert_eq!(bench(texts).still.begin(), Err(words::NOTHING.to_owned()));
        let columns = vec![Column::number("level", "V"), Column::number("gain", "dB")];
        let empty = table(columns, vec![Values::Numbers(Vec::new()), Values::Numbers(Vec::new())]);
        assert_eq!(bench(empty).still.begin(), Err(words::NO_ROWS.to_owned()));
    }
}
