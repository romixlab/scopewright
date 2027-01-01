//! A cut through a grid, plotted beneath its map.

use super::{axis_of, words};
use crate::open::{OpenGrid, OpenTable};
use crate::picked::Picked;
use crate::plot::PlotView;
use crate::reading::{Reader, Reading};
use egui::{Context, Label, Ui};
use eventfull_dataset::{GridSource, HeldTable};
use eventfull_dataset_view::{HeldPlace, Map, MapSpec, Shown};
use std::sync::Arc;
use sw_panels::{shown, shown_name};
use ve_theme::props::notice;
use ve_theme::{Tone, UiExt as _};

/// Which cells a cut is of.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Line {
    /// The axis it runs along.
    pub(super) along: String,
    /// The axis drawn beside that one, and the place the cut is at.
    pub(super) beside: HeldPlace,
    /// Where it is along the axes that are not drawn.
    pub(super) held: Vec<HeldPlace>,
    /// Which number of the cells it is of.
    pub(super) shown: Shown,
}

impl Line {
    /// The cut along `along` through the map of `spec`, at `beside`.
    pub(super) fn new(spec: &MapSpec, along: &str, beside: HeldPlace) -> Self {
        let drawn = |axis: &str| axis == spec.across || axis == spec.up;
        Self {
            along: along.to_owned(),
            beside,
            held: spec.at.iter().filter(|held| !drawn(&held.axis)).cloned().collect(),
            shown: spec.shown,
        }
    }

    fn read(self, grid: &dyn GridSource) -> Result<(Self, HeldTable), String> {
        let at: Vec<_> = std::iter::once(&self.beside).chain(&self.held).cloned().collect();
        let table = Map::cut(grid, &self.along, &at, self.shown).map_err(|error| error.to_string())?;
        Ok((self, table))
    }

    /// `Cut along load current at input voltage 12 V`.
    fn title(&self, grid: &dyn GridSource) -> String {
        let axis = axis_of(grid, &self.beside.axis);
        let value = axis.and_then(|axis| {
            let value = axis.at(self.beside.place)?;
            Some(words::with_unit(&words::number(value), axis.unit()))
        });
        format!(
            "Cut along {} at {} {}",
            shown_name(&self.along),
            shown_name(&self.beside.axis),
            value.unwrap_or_default()
        )
    }
}

/// The plot of a cut, kept while its place moves.
pub(super) struct CutPlot {
    reader: Reader,
    reading: Reading<(Line, HeldTable)>,
    asked: Option<Line>,
    plot: Option<(Line, PlotView)>,
    failed: Option<String>,
}

impl CutPlot {
    /// Nothing cut yet.
    pub(super) fn new(reader: Reader) -> Self {
        Self {
            reading: Reading::new(reader.clone()),
            reader,
            asked: None,
            plot: None,
            failed: None,
        }
    }

    /// A frame of the plot of `line` in the room `ui` has; the plot of the line before stays until this one is read.
    pub(super) fn ui(&mut self, ui: &mut Ui, grid: &OpenGrid, line: Line) {
        self.take(ui.ctx(), grid);
        if self.asked.as_ref() != Some(&line) {
            self.asked = Some(line.clone());
            let source = Arc::clone(&grid.source);
            self.reading.ask(move || line.read(&*source));
        }
        if let Some(why) = self.failed.as_ref().filter(|_| !self.reading.is_reading()) {
            notice(ui, Tone::Crit, format!("The cut was not read: {why}"));
            if ui.add(super::read_again()).clicked() {
                self.asked = None;
            }
            return;
        }
        let Some((line, plot)) = &mut self.plot else {
            ui.muted_label("Reading the cut…");
            return;
        };
        ui.add(Label::new(line.title(&*grid.source)).truncate());
        ui.push_id("cut", |ui| plot.ui(ui));
    }

    /// Takes the cut that was read. One along the same axis is plotted as the one before was, its zoom and its picks
    /// too, and the points of that one stay until the new ones are read.
    fn take(&mut self, ctx: &Context, grid: &OpenGrid) {
        let (line, table) = match self.reading.poll() {
            None => return,
            Some(Err(why)) => {
                self.failed = Some(shown(&why));
                return;
            }
            Some(Ok(cut)) => cut,
        };
        self.failed = None;
        let table = OpenTable::new(grid.at.clone(), Arc::new(table));
        match &mut self.plot {
            Some((before, plot)) if before.along == line.along && before.shown == line.shown => {
                plot.set_table(table);
                *before = line;
            }
            _ => {
                let turned = self.plot.as_ref().is_some_and(|(before, _)| before.along != line.along);
                if turned {
                    // a row picked is a place along the axis before, and none along this one
                    let mut picked = Picked::of(ctx, &grid.at);
                    picked.clear_rows();
                    picked.give(ctx, &grid.at);
                }
                self.plot = Some((line, PlotView::new(self.reader.clone(), table)));
            }
        }
    }
}
