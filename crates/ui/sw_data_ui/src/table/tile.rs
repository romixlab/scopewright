//! A table as it opens: its plot, or a chart of the sciences, above its rows.

use super::RowsView;
#[cfg(not(target_arch = "wasm32"))]
use super::still::{Drawn, Still};
use crate::kind::{self, Chosen, KindView, Told};
use crate::open::OpenTable;
use crate::plot::PlotView;
#[cfg(not(target_arch = "wasm32"))]
use crate::plot::StillPlot;
use crate::reading::Reader;
use crate::steps_menu::{StepsMenu, StepsWish};
use egui::{Ui, Vec2, vec2};
#[cfg(not(target_arch = "wasm32"))]
use eventfull_dataset::Conditions;
use eventfull_store::Store;
use std::sync::{Arc, Weak};
use sw_chart_tables::TableChart;
use ve_theme::split::{Split, SplitState};
use ve_theme::{ActionButton, Tokens, Tone};

/// The share of the plot before the person moves the split.
const PLOT_SHARE: f32 = 0.55;

/// The size of a picture of a plot that never showed, in points.
const PICTURE: Vec2 = vec2(800.0, 400.0);

/// Why this build exports no table.
pub(crate) const NO_EXPORT: Option<&str> = if cfg!(target_arch = "wasm32") {
    Some("A web page writes no files. The app on this PC does it")
} else {
    None
};

/// What a tile leaves out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Folded {
    Nothing,
    Plot,
    Rows,
}

/// A saved chart that this app does not read.
struct Unread {
    json: String,
    why: String,
}

/// A table as it opens: its plot above its rows. The line between them is dragged, and either can be folded away. In the
/// place of the plot a chart of the sciences can stand (DATA-21).
pub struct TableTile {
    reader: Reader,
    table: OpenTable,
    /// The project that holds the table, for a chart of several.
    project: Option<Weak<Store>>,
    plot: PlotView,
    /// The chart in the place of the plot.
    kind: Option<KindView>,
    /// The charts that were shown before, each as it was left.
    left: Vec<TableChart>,
    unread: Option<Unread>,
    rows: RowsView,
    split: SplitState,
    folded: Folded,
    /// The size of what stands above the rows, in points, when it last showed.
    above: Vec2,
    /// Whether the person asked to export the table since the tile was last asked for it; `None` where nothing exports it.
    is_export_asked: Option<bool>,
    /// The menu of the steps that run on it; none for a table of another place.
    steps: Option<StepsMenu>,
}

impl TableTile {
    /// `table`, with the plot that its columns' roles choose.
    pub fn new(reader: Reader, table: OpenTable) -> Self {
        Self {
            plot: PlotView::new(reader.clone(), table.clone()),
            rows: RowsView::new(reader.clone(), table.clone()),
            reader,
            table,
            project: None,
            kind: None,
            left: Vec::new(),
            unread: None,
            split: SplitState::default(),
            folded: Folded::Nothing,
            above: PICTURE,
            is_export_asked: None,
            steps: None,
        }
    }

    /// The same tile with the button "Export…", for the one that holds it and calls [Self::take_export].
    #[must_use]
    pub(crate) fn with_export(self) -> Self {
        Self { is_export_asked: Some(false), ..self }
    }

    /// Whether the person asked to export the table since the last call.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn take_export(&mut self) -> bool {
        self.is_export_asked.as_mut().is_some_and(core::mem::take)
    }

    /// The conditions the table holds under.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn conditions(&self) -> &Conditions {
        self.table.source.conditions()
    }

    /// A copy of what stands above the rows in the window of `ctx`, for a picture, and its size in points.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn still(&self, ctx: &egui::Context) -> (Still, Vec2) {
        let drawn = match &self.kind {
            Some(kind) => Drawn::Chart(Box::new(kind.still(self.reader.clone(), (self.table.clone(), self.project.clone())))),
            None => Drawn::Plot(Box::new(StillPlot::new(ctx, &self.plot, self.reader.clone()))),
        };
        (Still::new(drawn), self.above)
    }

    /// The same tile with the menu `steps` beside that of its charts.
    #[must_use]
    pub fn with_steps(self, steps: StepsMenu) -> Self {
        Self { steps: Some(steps), ..self }
    }

    /// What was chosen in the menu of the steps since the last call.
    pub fn take_step(&mut self) -> Option<StepsWish> {
        self.steps.as_mut().and_then(StepsMenu::take)
    }

    /// The same tile, whose plot and charts can take columns of the other tables of `project` too.
    #[must_use]
    pub fn of_project(self, project: &Arc<Store>) -> Self {
        let mut tile = Self { project: Some(Arc::downgrade(project)), ..self };
        tile.plot.set_project(tile.project.clone());
        tile
    }

    /// Shows `table` in the place of the one before: the plot keeps what it shows as far as the columns allow, the rows start
    /// at the first.
    ///
    /// `project` holds it, where one does.
    pub fn set_table(&mut self, reader: Reader, table: OpenTable, project: Option<&Arc<Store>>) {
        self.project = project.map(Arc::downgrade);
        self.plot.set_project(self.project.clone());
        self.plot.set_table(table.clone());
        if let Some(kind) = &mut self.kind {
            kind.set_table(&reader, (table.clone(), self.project.clone()));
        }
        self.rows = RowsView::new(reader.clone(), table.clone());
        (self.reader, self.table) = (reader, table);
    }

    /// The data of the project changed: a plot or a chart that takes columns of other tables is made again.
    pub(crate) fn look_again(&mut self) {
        self.plot.look_again();
        if let Some(kind) = &mut self.kind {
            kind.look_again();
        }
    }

    /// The chart in the place of the plot, with what it tells the commands; `None` while the plot shows.
    pub(crate) fn told(&self) -> Option<(TableChart, Told)> {
        self.kind.as_ref().map(|kind| (kind.chart().clone(), kind.told()))
    }

    /// The table shown.
    pub(crate) const fn table(&self) -> &OpenTable {
        &self.table
    }

    /// The plot.
    pub fn plot(&mut self) -> &mut PlotView {
        &mut self.plot
    }

    /// Shows the plot `json` that [Self::plot_kept] gave; that of the columns' roles where it is empty.
    pub(crate) fn set_plot(&mut self, json: &str) {
        self.plot.set_kept(json);
    }

    /// The plot to be saved with the tile; empty for the one a table opens with.
    pub(crate) fn plot_kept(&self) -> &str {
        self.plot.kept()
    }

    /// Shows the chart of the document `json` in the place of the plot; the plot where it is empty. One that cannot be read
    /// is kept as it is, and the tile says why it shows the plot.
    pub fn set_chart(&mut self, json: &str) {
        (self.kind, self.unread) = (None, None);
        if json.is_empty() {
            return;
        }
        match TableChart::read(json) {
            Ok(chart) => {
                self.show(chart);
                if self.folded == Folded::Plot {
                    self.folded = Folded::Nothing;
                }
            }
            Err(error) => self.unread = Some(Unread { json: json.to_owned(), why: error.to_string() }),
        }
    }

    fn show(&mut self, chart: TableChart) {
        self.kind = Some(KindView::new(self.reader.clone(), (self.table.clone(), self.project.clone()), chart));
    }

    /// The document of the chart in the place of the plot, to be saved with the tile; empty while the plot shows.
    pub fn chart(&self) -> &str {
        let unread = self.unread.as_ref().map(|unread| unread.json.as_str());
        self.kind.as_ref().map(KindView::json).or(unread).unwrap_or_default()
    }

    /// Shows what was chosen in the menu. A kind that was shown before comes back as it was left.
    fn choose(&mut self, chosen: Chosen) {
        self.unread = None;
        if let Some(kind) = self.kind.take() {
            self.left.retain(|left| left.kind().name != kind.chart().kind().name);
            self.left.push(kind.chart().clone());
        }
        if let Chosen::Kind(kind) = chosen {
            let left = self.left.iter().find(|left| left.kind().name == kind.name).cloned();
            let chart = left.unwrap_or_else(|| TableChart::first(kind, &self.table.at.path.0, &*self.table.source));
            self.show(chart);
        }
        if self.folded == Folded::Plot {
            self.folded = Folded::Nothing;
        }
    }

    /// A frame of the tile in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.folds(ui);
        if let Some(unread) = &self.unread {
            let why = sw_panels::shown(&unread.why);
            let text = format!("The chart saved with this tile cannot be read: {why}. It is kept until another one is chosen.");
            ve_theme::props::notice(ui, Tone::Warn, text);
        }
        match self.folded {
            Folded::Plot => self.rows.ui(ui),
            Folded::Rows => above(ui, self.kind.as_mut(), &mut self.plot, &mut self.above),
            Folded::Nothing => {
                let tokens = Tokens::of_ui(ui);
                // Each keeps room for its heads and a few rows, or for its axes.
                let least_points = tokens.chrome.panel_header * 3.0;
                let id = ui.scope_id().with("table split");
                let (kind, plot, points, rows) = (self.kind.as_mut(), &mut self.plot, &mut self.above, &mut self.rows);
                Split::vertical(id)
                    .names("the plot", "the rows")
                    .default_ratio(PLOT_SHARE)
                    .min_sizes(least_points, least_points)
                    .show(ui, &mut self.split, |ui| above(ui, kind, plot, points), |ui| rows.ui(ui));
            }
        }
    }

    fn export_button(&mut self, ui: &mut Ui) {
        let Some(is_asked) = &mut self.is_export_asked else { return };
        let help = "Writes the table, what was found in it, or a picture of the plot to a file. It asks which, the format and where to.";
        *is_asked |= ui.add(ActionButton::new("Export…", help).disabled_because(NO_EXPORT)).clicked();
    }

    /// The menu of the charts, the buttons that fold the plot, the rows and the inputs of a chart, and that of the export. The
    /// plot or the rows always show.
    fn folds(&mut self, ui: &mut Ui) {
        let sides = [
            (Folded::Plot, "the plot", "The rows are folded. Show them first: one of the two stays."),
            (Folded::Rows, "the rows", "The plot is folded. Show it first: one of the two stays."),
        ];
        ui.horizontal_wrapped(|ui| {
            let now = self.kind.as_ref().map(|kind| kind.chart().kind());
            if let Some(chosen) = kind::menu(ui, now, self.table.source.columns()) {
                self.choose(chosen);
            }
            if let Some(steps) = &mut self.steps {
                steps.ui(ui);
            }
            if let Some(kind) = &mut self.kind {
                fold_inputs(ui, kind);
            }
            for (side, name, why_not) in sides {
                let is_folded = self.folded == side;
                let button = if is_folded {
                    ActionButton::new(format!("Show {name}"), "Puts both in the tile again.")
                } else {
                    ActionButton::new(format!("Fold {name}"), "Gives the whole tile to the other.")
                };
                let off = (!is_folded && self.folded != Folded::Nothing).then_some(why_not);
                if ui.add(button.disabled_because(off)).clicked() {
                    self.folded = if is_folded { Folded::Nothing } else { side };
                }
            }
            self.export_button(ui);
        });
    }
}

/// The button that folds the inputs of the chart `kind`.
fn fold_inputs(ui: &mut Ui, kind: &mut KindView) {
    let button = if kind.is_folded() {
        ActionButton::new("Show the inputs", "Puts the columns, the settings and the values beside the chart again.")
    } else {
        ActionButton::new("Fold the inputs", "Gives their room to the chart.")
    };
    if ui.add(button).clicked() {
        kind.fold();
    }
}

/// What stands above the rows: `kind` where one is chosen, else the plot. Its size goes to `points`.
fn above(ui: &mut Ui, kind: Option<&mut KindView>, plot: &mut PlotView, points: &mut Vec2) {
    *points = ui.available_size();
    match kind {
        Some(kind) => kind.ui(ui),
        None => plot.ui(ui),
    }
}
