//! A table's plot (DATA-5).
//!
//! What is read ([PlotData](eventfull_dataset_view::PlotData)) goes through a [Reading]; a frame only lays it out anew,
//! so a zoom moves what is there at once and the points between come when they are read.

mod convert;
mod drawn;
mod edit;
mod hands;
mod menu;
mod paint;
mod pins;
mod pointed;
mod read;
mod ticks;
mod words;
mod zoom;

pub use convert::{plot_from_kept, plot_to_keep};
pub use drawn::Drawn;
pub use pointed::{point_at_row, pointed_row};

use crate::limits;
use crate::open::OpenTable;
use crate::picked::Picked;
use crate::reading::{Reader, Reading};
use edit::{AxisName, Change};
use egui::{Popup, Rect, Sense, Ui, vec2};
use eventfull_dataset::{RowCount, RowIndex, RowSet, TableState};
use eventfull_dataset_view::{Area, Near, Place, PlotSpec, Side, Size};
use hands::{Dragged, Parts};
use paint::{Canvas, PICKED_RING, POINTED_RING};
use pins::{Pin, Pins};
use read::{Reads, Scene, Tables};
use std::sync::Arc;
use std::time::Duration;
use sw_api::sw_api_types::DataRefOwned;
use ticks::Gutters;
use ve_theme::{Tip, Tokens};

/// How often a table that grows is looked at for new rows.
const LOOK_AGAIN: Duration = Duration::from_millis(250);
/// How far from a point the pointer still means it, in points.
const REACH: f64 = 12.0;
/// The most rows picked that are marked by their own cells; of more, those among the points drawn are.
const MARKED_MAX: u64 = 512;
/// The curves a legend names before the rest goes under a fold.
const LEGEND: usize = 8;
/// The notes under the plot before the rest goes under a fold.
const NOTES: usize = 3;
/// The least width and height of the plot with its labels, in points.
const LEAST: egui::Vec2 = vec2(120.0, 80.0);
/// The height of a plot in a place without an end of its own, in points.
const HEIGHT: f32 = 320.0;

/// Another table drawn under a plot's own.
#[derive(Debug, Clone)]
pub struct Overlay {
    /// What the legend calls it: `85 °C`, not the name of a file.
    pub legend: String,
    /// The table; its columns have the names of the plot's own.
    pub table: OpenTable,
}

/// The rows a box held in one table.
struct Boxed {
    at: DataRefOwned,
    rows: Arc<RowSet>,
    /// Whether what was picked before stays beside them.
    adds: bool,
    /// What was picked when `after` was made of it.
    before: Picked,
    /// What is to be picked.
    after: Picked,
}

impl Boxed {
    /// Joins `rows` to `before`. It takes a while for many stretches, so it is done off the frame.
    fn new(at: DataRefOwned, rows: Arc<RowSet>, adds: bool, before: Picked) -> Self {
        let mut after = before.clone();
        if !adds {
            after.clear_rows();
        }
        after.add_all(rows.ranges().iter().cloned());
        Self { at, rows, adds, before, after }
    }
}

/// What a legend is of.
struct Legend<'a> {
    tables: &'a Tables,
    spec: &'a PlotSpec,
    /// Whether the curves are those before what is chosen now, which is not read.
    is_older: bool,
}

/// The plot of a table, with the axes, the zoom and the menus a person works with. Its picks are the
/// [Picked](crate::Picked) of the table, shared with its rows.
pub struct PlotView {
    table: OpenTable,
    spec: Option<PlotSpec>,
    /// Why the spec does not fit the table.
    fault: Option<String>,
    /// What the legend calls the table where others lie under it.
    own: String,
    overlays: Vec<Overlay>,
    /// The table and those of the overlays that can be drawn so.
    tables: Arc<Tables>,
    /// The overlays that can't, in words.
    left_out: Vec<String>,
    reads: Reads,
    picks: Reading<Vec<Boxed>>,
    /// What was picked in each table in the last frame, and how many rows that is.
    counted: (Vec<Picked>, u64),
    /// The cells of the row under the pointer, and of the rows picked.
    pointed: Pins,
    picked: Pins,
    dragged: Option<Dragged>,
    /// The room the labels took in the last frame, and how many lines the notes.
    gutters: Gutters,
    notes: usize,
}

impl PlotView {
    /// The plot of `table` that its columns' roles choose ([PlotSpec::first]), read through `reader`. A table without two
    /// columns to plot shows a sentence that says so.
    pub fn new(reader: Reader, table: OpenTable) -> Self {
        let spec = PlotSpec::first(table.source.columns()).ok();
        let (tables, _) = Tables::new(table.clone(), "", &[], None);
        Self {
            table,
            spec,
            fault: None,
            own: String::new(),
            overlays: Vec::new(),
            tables: Arc::new(tables),
            left_out: Vec::new(),
            reads: Reads::new(reader.clone()),
            picks: Reading::new(reader.clone()),
            counted: (Vec::new(), 0),
            pointed: Pins::new(reader.clone()),
            picked: Pins::new(reader),
            dragged: None,
            gutters: Gutters::default(),
            notes: 0,
        }
    }

    /// What it shows, as a layout keeps it; `None` while there is nothing to plot.
    ///
    /// [PlotSpec::overlay] is empty here: the tables under it are those of [Self::set_overlays].
    pub fn spec(&self) -> Option<&PlotSpec> {
        self.spec.as_ref()
    }

    /// Shows `spec`. One that does not fit the table's columns is shown as a sentence that says why.
    pub fn set_spec(&mut self, spec: PlotSpec) {
        let mut spec = PlotSpec { overlay: Vec::new(), ..spec };
        edit::sane(&mut spec);
        if self.spec.as_ref() != Some(&spec) {
            self.spec = Some(spec);
            self.fit_tables();
        }
    }

    /// Draws `overlays` under the table, in this order, which the legend calls `own`: a family has `25 °C` over `60 °C`
    /// and `85 °C`. With none the legend names the columns alone again.
    ///
    /// Giving the same ones again costs nothing, so a caller may do it each frame.
    pub fn set_overlays(&mut self, own: String, overlays: Vec<Overlay>) {
        if self.own != own || !read::is_same(&self.overlays, &overlays) {
            self.own = own;
            self.overlays = overlays;
            self.fit_tables();
        }
    }

    /// Shows `table` in the place of the one before, by the same spec and over the same overlays; the points drawn stay
    /// until its own are read. A range goes where a column it is of has another unit, and a plot that had nothing to
    /// show opens as a new one does.
    ///
    /// Giving the same one again costs nothing, so a caller may do it each frame.
    pub fn set_table(&mut self, table: OpenTable) {
        let before = std::mem::replace(&mut self.table, table);
        if read::is_one(&before, &self.table) {
            return;
        }
        let columns = self.table.source.columns();
        let mut spec = self.spec.take().or_else(|| PlotSpec::first(columns).ok());
        if let Some(spec) = &mut spec {
            if !read::has_units_of(spec, before.source.columns(), columns) {
                edit::fit_all(spec);
            }
        }
        self.spec = spec;
        self.fit_tables();
    }

    /// Finds out anew what of the spec and the overlays can be drawn.
    fn fit_tables(&mut self) {
        let spec = self.spec.as_ref();
        self.fault = spec.and_then(|spec| {
            let is_full = spec.curves.len() > edit::CURVES_MAX;
            let full = is_full.then(|| format!("A plot has {} curves at most.", edit::CURVES_MAX));
            full.or_else(|| spec.check(self.table.source.columns()).err().map(|why| format!("{}.", words::said(&why))))
        });
        let (tables, left_out) = Tables::new(self.table.clone(), &self.own, &self.overlays, spec);
        self.left_out = left_out;
        if !tables.is_same(&self.tables) {
            self.tables = Arc::new(tables);
        }
    }

    /// Makes `changes`.
    fn change(&mut self, ui: &Ui, changes: Vec<Change>) {
        let Some(mut spec) = self.spec.clone().filter(|_| !changes.is_empty()) else {
            return;
        };
        for change in changes {
            edit::apply(&mut spec, change);
        }
        self.set_spec(spec);
        // spirit-level: allow(egui-repaint-every-frame) reached only when a menu or a hand changed the plot
        ui.ctx().request_repaint();
    }

    /// A frame of the plot in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        let Some(spec) = self.spec.clone() else {
            ui.label(words::NOTHING);
            return;
        };
        if let Some(fault) = self.fault.clone() {
            self.fault_ui(ui, &fault);
            return;
        }
        self.take_picks(ui);
        self.reads.take();
        if self.tables.is_growing() {
            ui.ctx().request_repaint_after(LOOK_AGAIN);
        }
        let mut changes = Vec::new();
        self.head(ui, &spec, &mut changes);
        if self.tables.all().all(|table| table.source.row_count().get() == 0) {
            let is_growing = self.table.source.state() == TableState::Growing;
            ui.label(if is_growing { words::NO_ROWS_YET } else { words::NO_ROWS });
        } else {
            let notes = self.plot(ui, &spec, &mut changes);
            self.notes_ui(ui, notes);
        }
        self.change(ui, changes);
    }

    /// Why the spec can't be shown, and the way back to one that can.
    fn fault_ui(&mut self, ui: &mut Ui, fault: &str) {
        ui.label(format!("This plot does not fit the table. {fault}"));
        let first = PlotSpec::first(self.table.source.columns()).ok();
        let button = ui.add_enabled(first.is_some(), egui::Button::new("Plot the first columns"));
        let off = first.is_none().then_some("the table has no measured column of numbers.");
        let button = Tip::new("Plot the first columns")
            .text("Shows the plot a new table opens with.")
            .off_because(off)
            .show(button);
        if let Some(first) = first.filter(|_| button.clicked()) {
            self.set_spec(first);
        }
    }

    /// The buttons of the axes, the fit, and the legend.
    fn head(&self, ui: &mut Ui, spec: &PlotSpec, changes: &mut Vec<Change>) {
        let columns = self.table.source.columns();
        ui.horizontal_wrapped(|ui| {
            for axis in AxisName::ALL {
                menu::axis(ui, spec, columns, axis, changes);
            }
            let is_zoomed = AxisName::ALL.into_iter().any(|axis| axis.look(spec).range.is_some());
            let button = ui.add_enabled(is_zoomed, egui::Button::new("Fit all"));
            let off = (!is_zoomed).then_some("every axis fits already. Zoom or pan first.");
            let tip = Tip::new("Fit all").text("Shows every value again. A double-click in the plot does the same.");
            if tip.off_because(off).show(button).clicked() {
                changes.push(Change::FitAll);
            }
        });
        // the legend names the curves that are drawn, also while those chosen are not read
        let shown = self.reads.shown(&self.tables, spec);
        let (tables, drawn) = shown.as_ref().map_or((&self.tables, spec), |(tables, drawn)| (tables, drawn));
        let legend = Legend {
            tables,
            spec: drawn,
            is_older: !read::has_same_columns(drawn, spec),
        };
        let count = legend.tables.all().count() * legend.spec.curves.len();
        if count < 2 {
            return;
        }
        ui.horizontal_wrapped(|ui| self.legend(ui, &legend, 0..count.min(LEGEND), changes));
        if count > LEGEND {
            // spirit-level: allow(ui-more-count) the header of a fold that opens to every curve
            let header = format!("{} more curves", count - LEGEND);
            ve_basics::fold_rest(ui, "plot-legend", header, |ui| {
                ui.horizontal_wrapped(|ui| self.legend(ui, &legend, LEGEND..count, changes));
            });
        }
    }

    /// The curves `shown` of the legend, the own table's first; a click opens the menu of the curve.
    fn legend(&self, ui: &mut Ui, legend: &Legend<'_>, shown: std::ops::Range<usize>, changes: &mut Vec<Change>) {
        let Legend { tables, spec, is_older } = *legend;
        let tokens = Tokens::of_ui(ui);
        let columns = self.table.source.columns();
        for index in shown {
            // a spec that fits has a curve
            let (table, at) = (index / spec.curves.len().max(1), index % spec.curves.len().max(1));
            let Some(curve) = spec.curves.get(at) else {
                continue;
            };
            let column = sw_panels::shown_name(&curve.column);
            let name = match tables.legend(table) {
                None => column,
                Some(legend) if spec.curves.len() == 1 => legend,
                Some(legend) => format!("{legend}, {column}"),
            };
            ui.push_id(("plot-curve", index), |ui| {
                ui.horizontal(|ui| {
                    paint::swatch(ui, &tokens, ww_si::Index::new(index as u64));
                    let button = ui.add_enabled_ui(!is_older, |ui| {
                        ui.menu_button(name.as_str(), |ui| menu::curve(ui, spec, columns, at, changes)).response
                    });
                    let off = is_older.then_some("the plot still shows the curves before the last choice, which is not read.");
                    let does = "Opens how the curve is drawn, its axis, and Remove. It holds for every table drawn.";
                    Tip::new(name.as_str()).text(does).off_because(off).show(button.inner);
                });
            });
        }
    }

    /// The plot with its labels, and the line that says what is pointed at. Gives what else is to say.
    fn plot(&mut self, ui: &mut Ui, spec: &PlotSpec, changes: &mut Vec<Change>) -> Vec<String> {
        let tokens = Tokens::of_ui(ui);
        let line = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
        let below = line * (1 + self.notes) as f32;
        let room = ui.available_size();
        let height = if room.y.is_finite() { room.y - below } else { HEIGHT };
        let (room, _) = ui.allocate_exact_size(vec2(room.x, height).max(LEAST), Sense::hover());
        let area = Rect::from_min_max(
            room.min + vec2(self.gutters.left, tokens.space.xs),
            room.max - vec2(self.gutters.right, ticks::height(&tokens)),
        );
        self.reads.update(&self.tables, spec, area.width());
        let parts = Parts::new(ui, &self.table.name(), room, area);
        let size = Size { width: f64::from(area.width()), height: f64::from(area.height()) };
        let scene = match self.reads.scene(&self.tables, spec, size) {
            Ok(Some(scene)) => scene,
            Ok(None) => {
                let text = if self.reads.is_reading() {
                    "Reading the table."
                } else {
                    "Nothing was read."
                };
                ui.label(text);
                return Vec::new();
            }
            Err(why) => {
                ui.label(format!("{}.", words::said(&why)));
                return Vec::new();
            }
        };
        let boxed = parts.boxed(ui, &mut self.dragged);
        if let Some(boxed) = boxed {
            self.pick_box(ui, &scene, boxed.area, boxed.adds);
        }
        // the axes of a scene of other columns are not those a zoom would set
        if scene.has_columns_of(spec) {
            parts.moves(ui, &scene, self.dragged.is_some(), changes);
        }
        let dropped = parts.dropped(ui, (&self.table.at, self.table.source.columns()), spec, changes);

        let gutters = ticks::draw(ui, &tokens, room, area, &scene);
        if gutters != self.gutters {
            self.gutters = gutters;
            ui.ctx().request_repaint();
        }
        let canvas = Canvas::new(ui.painter(), area, &scene, &tokens);
        canvas.grid();
        canvas.curves();
        limits::lines(ui.painter(), area, &scene.plot, self.table.source.columns(), &self.table.limits);
        let picked = self.mark_picked(ui, &scene, &canvas);
        let pointed = self.mark_pointed(ui, &scene, &canvas, &parts);
        if let Some(dragged) = parts.box_shown(ui, self.dragged) {
            canvas.picking(dragged);
        }
        let boxing = self.dragged.map(|_| "Drag a box over points. Their rows are picked when you let go.".to_owned());
        let hint = || "Point at a curve to see its row. Shift and drag picks rows.".to_owned();
        ui.label(dropped.or(boxing).or(pointed).or(picked).unwrap_or_else(hint));
        self.notes_of(&scene)
    }

    /// Marks the rows picked, and counts them in words.
    fn mark_picked(&mut self, ui: &Ui, scene: &Scene, canvas: &Canvas<'_>) -> Option<String> {
        let picks: Vec<_> = scene.tables.all().map(|table| Picked::of(ui.ctx(), &table.at)).collect();
        // counted once: a box over noise picks a stretch for each few rows
        if self.counted.0 != picks {
            let stretches = picks.iter().flat_map(|picked| picked.rows());
            let count = stretches.map(|rows| rows.end.get().saturating_sub(rows.start.get())).fold(0, u64::saturating_add);
            self.counted = (picks.clone(), count);
        }
        let count = self.counted.1;
        let mut rows = Vec::new();
        if count <= MARKED_MAX {
            for (table, picked) in picks.iter().enumerate().filter(|(_, picked)| !picked.rows().is_empty()) {
                let mut set = RowSet::new();
                picked.rows().iter().for_each(|stretch| set.insert(stretch.clone()));
                rows.push((table, set));
            }
        }
        let pins = self.picked.of(scene, rows);
        canvas.rings(pins.iter().flat_map(|pin| places(scene, pin)), PICKED_RING);
        if count > MARKED_MAX {
            for curve in &scene.plot.curves {
                let Some(picked) = picks.get(curve.table).filter(|picked| !picked.rows().is_empty()) else {
                    continue;
                };
                let shift = paint::shift(scene, curve.table, curve.curve);
                let points = curve.strokes.iter().flatten().filter(|point| picked.has_row(point.row));
                canvas.rings(points.map(|point| Place { x: point.at.x + shift, y: point.at.y }), PICKED_RING);
            }
        }
        (count > 0).then(|| format!("{} picked.", words::rows(RowCount::new(count))))
    }

    /// Finds the row under the pointer, here or in the rows, marks it and says its values. A click picks it.
    fn mark_pointed(&mut self, ui: &Ui, scene: &Scene, canvas: &Canvas<'_>, parts: &Parts) -> Option<String> {
        let near = self.near(ui, scene, parts);
        let from_rows = || scene.tables.all().enumerate().find_map(|(at, table)| Some((at, pointed_row(ui.ctx(), &table.at)?)));
        let (table, row) = near.map(|near| (near.table, near.point.row)).or_else(from_rows)?;
        let mut rows = RowSet::new();
        rows.insert(row..after(row));
        let pin = self.pointed.of(scene, vec![(table, rows)]).iter().find(|pin| pin.table == table && pin.row == row);
        let mut marked = pin.map(|pin| places(scene, pin)).unwrap_or_default();
        if let Some(near) = near.filter(|_| marked.is_empty()) {
            let shift = paint::shift(scene, near.table, near.curve);
            marked.push(Place { x: near.point.at.x + shift, y: near.point.at.y });
        }
        if let Some(first) = marked.first() {
            canvas.upright(first.x);
        }
        canvas.rings(marked.into_iter(), POINTED_RING);
        let legend = scene.tables.legend(table).map_or_else(String::new, |legend| format!("{legend}, "));
        let values = pin.map_or_else(String::new, |pin| format!(": {}", pin.text()));
        Some(first_upper(&format!("{legend}row {}{values}", row.get().saturating_add(1))))
    }

    /// The point nearest to the pointer, told to the other tiles of its table; a click picks its row.
    fn near(&self, ui: &Ui, scene: &Scene, parts: &Parts) -> Option<Near> {
        let is_free = parts.area.hovered() && !parts.area.dragged() && !Popup::is_any_open(ui.ctx());
        let at = parts.area.hover_pos().filter(|_| is_free).map(|at| hands::place(parts.area.rect, at));
        let near = at.and_then(|at| paint::bar_at(scene, at).or_else(|| scene.plot.row_at(at, REACH)));
        let own = near.and_then(|near| Some((scene.tables.get(near.table)?, near)));
        point_at_row(
            ui.ctx(),
            parts.area.id,
            own.map_or(&self.table.at, |(table, _)| &table.at),
            near.map(|near| near.point.row),
        );
        if let Some((table, near)) = own.filter(|_| parts.area.clicked()) {
            pick_row(ui, &table.at, near.point.row);
        }
        near
    }

    /// Reads which rows of each table have a point in `area`: the points drawn are not all there are.
    fn pick_box(&mut self, ui: &Ui, scene: &Scene, area: Area, adds: bool) {
        let scene = scene.clone();
        let before: Vec<_> = scene.tables.all().map(|table| (table.at.clone(), Picked::of(ui.ctx(), &table.at))).collect();
        self.picks.ask(move || {
            let rows = scene.plot.rows_in(&scene.tables.views(), &scene.spec, area).map_err(|why| words::said(&why))?;
            let boxed = before.into_iter().zip(rows);
            Ok(boxed.map(|((at, before), rows)| Boxed::new(at, Arc::new(rows), adds, before)).collect())
        });
    }

    /// Picks what a box held, once it is read. What a person picked meanwhile stays: then the rows are joined once more.
    fn take_picks(&mut self, ui: &Ui) {
        match self.picks.poll() {
            Some(Ok(boxed)) => {
                let now: Vec<_> = boxed.iter().map(|boxed| Picked::of(ui.ctx(), &boxed.at)).collect();
                if boxed.iter().zip(&now).all(|(boxed, now)| boxed.before.rows() == now.rows()) {
                    for (boxed, now) in boxed.into_iter().zip(now) {
                        let mut picked = boxed.after;
                        picked.columns = now.columns;
                        picked.give(ui.ctx(), &boxed.at);
                    }
                    return;
                }
                self.picks.ask(move || {
                    let again = boxed.into_iter().zip(now).map(|(boxed, now)| {
                        let adds = boxed.adds || boxed.before.rows() != now.rows();
                        Boxed::new(boxed.at, boxed.rows, adds, now)
                    });
                    Ok(again.collect())
                });
            }
            Some(Err(why)) => self.reads.failed = Some(why),
            None => {}
        }
    }

    /// What the plot does not show, in sentences.
    fn notes_of(&self, scene: &Scene) -> Vec<String> {
        let plot = &scene.plot;
        let rows = scene.tables.all().map(|table| table.source.row_count().get()).fold(0, u64::saturating_add);
        let mut notes = Vec::new();
        if rows == 1 {
            notes.push(words::ONE_ROW.to_owned());
        }
        let curves = |side: Side| scene.spec.curves.iter().filter(|curve| curve.side == side).count() as u64;
        let axes = [
            (Some(&plot.left), rows.saturating_mul(curves(Side::Left))),
            (plot.right.as_ref(), rows.saturating_mul(curves(Side::Right))),
            (Some(&plot.bottom), rows),
        ];
        for (axis, cells) in axes {
            let Some(axis) = axis else {
                continue;
            };
            notes.extend(words::all_missing(axis, cells));
            notes.extend(words::left_out(axis));
        }
        notes.extend(self.left_out.iter().cloned());
        notes
    }

    /// The lines under the plot: a read that failed, then `notes`.
    fn notes_ui(&mut self, ui: &mut Ui, notes: Vec<String>) {
        let failed = self.reads.failed.clone();
        self.notes_changed(ui, usize::from(failed.is_some()) + notes.len().min(NOTES + 1));
        if let Some(why) = failed {
            ui.horizontal(|ui| {
                ui.label(format!("The table can't be read: {why}."));
                let button = Tip::new("Read again").text("Reads the points of the plot once more.").show(ui.button("Read again"));
                if button.clicked() {
                    self.reads.again();
                }
            });
        }
        let rest = notes.len().saturating_sub(NOTES);
        for note in notes.iter().take(NOTES) {
            ui.label(note);
        }
        if rest > 0 {
            ve_basics::fold_rest(ui, "plot-notes", format!("{rest} more notes"), |ui| {
                for note in notes.iter().skip(NOTES) {
                    ui.label(note);
                }
            });
        }
    }

    /// Keeps room for `lines` notes from the next frame on.
    fn notes_changed(&mut self, ui: &Ui, lines: usize) {
        if self.notes != lines {
            self.notes = lines;
            ui.ctx().request_repaint();
        }
    }
}

/// Where the points of `pin` are drawn.
fn places(scene: &Scene, pin: &Pin) -> Vec<Place> {
    let places = pin.places(scene).into_iter();
    places
        .map(|(curve, at)| Place { x: at.x + paint::shift(scene, pin.table, curve), y: at.y })
        .collect()
}

/// Picks `row` of the table at `at` alone, or beside the others with the command key.
fn pick_row(ui: &Ui, at: &DataRefOwned, row: RowIndex) {
    let mut picked = Picked::of(ui.ctx(), at);
    if !ui.input(|i| i.modifiers.command) {
        picked.clear_rows();
    }
    picked.add_rows(row..after(row));
    picked.give(ui.ctx(), at);
}

/// The row after `row`.
fn after(row: RowIndex) -> RowIndex {
    RowIndex::new(row.get().saturating_add(1))
}

/// `text` with a capital at its start.
fn first_upper(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}
