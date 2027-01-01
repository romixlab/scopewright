//! A frame of the chart of a plot, and what lies over it: the limits, the rows picked, the row pointed at.

use super::chart::PlotChart;
use super::edit::{self, AxisName, Change};
use super::hands::Strips;
use super::pins::Pin;
use super::read::Scene;
use super::{PlotView, bars, fine, point_at_row, pointed_row, words};
use crate::limits;
use crate::open::OpenTable;
use crate::picked::Picked;
use egui::layers::ShapeIdx;
use egui::{Label, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, UiBuilder, Vec2, vec2};
use eventfull_dataset::{RowCount, RowIndex, RowSet};
use eventfull_dataset_view::{Area, Place, PlotSpec, Side, Size};
use eventfull_timeline::input::input_map;
use std::collections::HashSet;
use sw_api::sw_api_types::DataRefOwned;
use ve_chart::Hit;
use ve_chart_ui::{Boxed, Card, Dress};
use ve_theme::Tokens;

/// The most rows picked that are marked by their own cells; of more, those among the points drawn are.
const MARKED_MAX: u64 = 512;
/// The least width and height of the plot with its labels, in points.
const LEAST: Vec2 = vec2(120.0, 80.0);
/// The height of a plot in a place without an end of its own, in points.
const HEIGHT: f32 = 320.0;
/// The room beside the area where no curve stands on an axis there, in points: it still takes a column.
const BESIDE: f32 = 24.0;
/// The radius of the ring round a row that is picked, in points.
const PICKED_RING: f32 = 7.0;
/// The radius of the ring round the row under the pointer, as the chart has it.
const POINTED_RING: f32 = 5.0;

/// The chart as it lies on the screen in this frame.
pub(super) struct Laid {
    /// Of the whole chart, its area that of the marks.
    pub(super) marks: Response,
    /// Where the chart begins on the screen: its scene counts from there.
    pub(super) origin: Vec2,
    pub(super) room: Rect,
    /// The row that is read, and whether the pointer means it.
    near: Option<(super::chart::Meant, bool)>,
    is_clicked: bool,
    boxed: Option<Boxed>,
    /// The place under the curves that is kept for the shades.
    under: Option<ShapeIdx>,
    painter: Painter,
}

/// What a plot adds to its chart.
struct Plotted<'a> {
    scene: &'a Scene,
    chart: &'a PlotChart,
    pins: &'a [Pin],
    under: Option<ShapeIdx>,
}

impl Dress for Plotted<'_> {
    fn card(&mut self, hit: &Hit, card: &mut Card) {
        let Some(meant) = self.chart.meant(hit) else {
            return;
        };
        let pin = self.pins.iter().find(|pin| (pin.table, pin.row) == (meant.table, meant.row));
        let name = pin.map_or_else(|| words::row(meant.row), Pin::name);
        card.title = match self.scene.tables.legend(meant.table) {
            Some(legend) => format!("{legend}, {name}"),
            None => name,
        };
        if let Some(pin) = pin {
            card.value.clear();
            card.rows = pin.said_from(meant.curve);
        } else if self.scene.tables.laid.is_some() {
            // the chart knows where a point is drawn, which may not be its value
            card.value.clear();
        }
        card.click = Some("A click picks the row, with the command key beside others".to_owned());
    }

    fn under(&mut self, painter: &Painter, _: &ve_chart::Scene, _: Pos2) {
        self.under = Some(painter.add(Shape::Noop));
    }
}

impl PlotView {
    /// The plot with its labels, the numbers of what is drawn on it, and the line that says what is pointed at. Gives what else
    /// is to say.
    ///
    /// `own` is the spec a person changes, `spec` the same with the curves of other tables.
    pub(super) fn plot(&mut self, ui: &mut Ui, (own, spec): (&PlotSpec, &PlotSpec), changes: &mut Vec<Change>) -> Vec<String> {
        // the line of what is drawn, the one that says what is pointed at, and the notes
        let room = self.room(ui, 1 + self.drawn_lines() + self.notes);
        self.lies = Some(room);
        self.reads.update(&self.tables, spec, self.marks.x);
        let scene = match self.reads.scene(&self.tables, spec, size_of(self.marks)) {
            Ok(Some(scene)) => scene,
            other => {
                let why = match other {
                    Err(why) => format!("{}.", words::said(&why)),
                    Ok(_) if self.reads.is_reading() => "Reading the table.".to_owned(),
                    Ok(_) => "Nothing was read.".to_owned(),
                };
                let mut child = ui.new_child(UiBuilder::new().max_rect(room).id_salt("no-chart"));
                self.without_chart(&mut child, own, &why, changes);
                self.drawn_line(ui);
                return Vec::new();
            }
        };
        let (says, scene) = self.plotted(ui, room, (own, spec, scene), changes);
        self.drawn_line(ui);
        // always one line: the room under the plot would change with what is pointed at, and the tile would scroll
        ui.add(Label::new(says.unwrap_or_else(|| self.hint(ui))).truncate());
        self.notes_of(&scene)
    }

    /// What stands in the place of the chart while there is none: `why`, and the menus that the chart has at its axes and in
    /// its legend, which are the way to a plot that can be read.
    pub(super) fn without_chart(&self, ui: &mut Ui, own: &PlotSpec, why: &str, changes: &mut Vec<Change>) {
        ui.label(why);
        self.axis_row(ui, own, changes);
        self.curve_lines(ui, own, changes);
    }

    /// The chart of `scene` in `room` with all that lies over it: what it says of the pointer, and the scene as it lies there now.
    fn plotted(
        &mut self,
        ui: &mut Ui,
        room: Rect,
        (own, spec, scene): (&PlotSpec, &PlotSpec, Scene),
        changes: &mut Vec<Change>,
    ) -> (Option<String>, Scene) {
        self.make_name_room(ui, &scene.spec);
        self.axis_tips(ui, own);
        let laid = self.show(ui, room, &scene);
        self.chart_id = Some(laid.marks.id);
        let area = laid.marks.rect;
        let now = self.turned(&scene, spec, changes);
        if self.marks != area.size() {
            self.marks = area.size();
            ui.ctx().request_repaint();
        }
        // what lies over the chart stands where the chart is now: in its own area, after its own zoom
        let scene = self.reads.scene(&self.tables, &now, size_of(self.marks)).ok().flatten().unwrap_or(scene);
        if let Some(boxed) = &laid.boxed {
            let place = |at: Pos2| Place {
                x: f64::from(at.x - area.left()),
                y: f64::from(at.y - area.top()),
            };
            let within = Area { from: place(boxed.rect.min), to: place(boxed.rect.max) };
            self.pick_box(ui, &scene, within, boxed.adds);
        }
        let strips = Strips::new(ui, laid.marks.id, laid.room, area);
        let dropped = strips.dropped(ui, (&self.table.at, self.table.source.columns()), own, changes);
        self.draw_hands(ui, &laid.marks, &scene);
        if let Some(under) = laid.under {
            laid.painter.set(under, self.drawn_under(ui, area));
        }
        let table = self.limited(&scene);
        limits::lines(ui.painter(), area, &scene.plot, table.source.columns(), &table.limits);
        let picked = self.mark_picked(ui, &scene, &laid);
        let pointed = self.mark_pointed(ui, &scene, &laid);
        self.paint_handles(ui, area);
        let boxing = self.view.is_boxing();
        let boxing = boxing.then(|| "Drag a box over points. Their rows are picked when you let go.".to_owned());
        self.axis_menus(ui, &laid, (own, &scene.spec), changes);
        self.legend_over(ui, &laid, (own, &scene), changes);
        (dropped.or(boxing).or(self.drawn_says()).or(pointed).or(picked), scene)
    }

    /// The table whose limits lie over `scene`: those of curves that are scaled or shifted are left out.
    pub(super) fn limited<'a>(&'a self, scene: &'a Scene) -> &'a OpenTable {
        if scene.tables.laid.is_some() {
            &scene.tables.own
        } else {
            &self.table
        }
    }

    /// Takes the room of the plot in `ui`, all but the `lines` under it.
    pub(super) fn room(&self, ui: &mut Ui, lines: usize) -> Rect {
        let line = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
        let below = line * lines as f32;
        let room = ui.available_size();
        let height = if room.y.is_finite() { room.y - below } else { HEIGHT };
        ui.allocate_exact_size(vec2(room.x, height).max(LEAST), Sense::hover()).0
    }

    fn hint(&self, ui: &Ui) -> String {
        let zoom = input_map(ui.ctx()).wheel.zoom().name();
        let drawn = self.drawn_hint();
        format!("Point at a curve to see its row. Shift and drag picks rows, {zoom} and the wheel zoom.{drawn}")
    }

    /// Shows the chart of `scene` in `room`.
    pub(super) fn show(&mut self, ui: &mut Ui, room: Rect, scene: &Scene) -> Laid {
        let (chart, older) = PlotChart::of(scene, self.chart.take());
        if let Some(older) = older {
            self.view.follow(|hit| chart.follow(&older, hit));
        }
        let mut view = self.view.view().clone();
        chart.give_ranges(&mut view, &scene.spec);
        view.fine_lines = Some(fine::is_on(ui.ctx()));
        self.view.set_view(view);
        self.view.set_name(format!("Plot of {}", self.table.name()));
        let keys = input_map(ui.ctx());
        self.view.set_wheel_keys(keys.wheel, keys.strips);
        let sides = [AxisName::Left, AxisName::Right];
        self.view.set_wheel_moves_up(sides.iter().any(|axis| axis.look(&scene.spec).range.is_some()));

        let mut inner = room;
        let has = |side| scene.spec.curves.iter().any(|curve| curve.side == side);
        if !has(Side::Left) {
            inner.min.x += BESIDE;
        }
        if !has(Side::Right) {
            inner.max.x -= BESIDE;
        }
        let mut dress = Plotted {
            scene,
            chart: &chart,
            pins: self.pointed.held(scene),
            under: None,
        };
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt("chart"));
        let shown = sw_panels::puck::chart(&mut child, &mut self.view, |ui, view| view.show_dressed(ui, &chart.chart, &mut dress));
        let under = dress.under;

        let mut marks = shown.response;
        let origin = marks.rect.min.to_vec2();
        let pane = self.view.scene().panes().first().map(|pane| pane.rect);
        let area = pane.map_or(marks.rect, |pane| Rect::from_min_max(pane.min.into(), pane.max.into()).translate(origin));
        let is_hovered = marks.hovered();
        (marks.rect, marks.interact_rect) = (area, area);
        let near = shown.reading.and_then(|hit| chart.meant(&hit)).map(|meant| (meant, is_hovered));
        let laid = Laid {
            near,
            is_clicked: shown.clicked.is_some(),
            boxed: shown.boxed,
            under,
            painter: ui.painter().with_clip_rect(area.intersect(ui.clip_rect())),
            marks,
            origin,
            room,
        };
        self.chart = Some(chart);
        laid
    }

    /// `spec` with the ranges the chart shows now, told to `changes` too. The axes of a scene of other columns are not
    /// those a zoom would set.
    fn turned(&self, scene: &Scene, spec: &PlotSpec, changes: &mut Vec<Change>) -> PlotSpec {
        let mut now = spec.clone();
        if !scene.has_columns_of(spec) {
            return now;
        }
        let ranges = self.chart.iter().flat_map(|chart| chart.ranges(self.view.view()));
        for (axis, range) in ranges {
            if axis.look(spec).range != range {
                edit::apply(&mut now, Change::Range(axis, range));
                changes.push(Change::Range(axis, range));
            }
        }
        now
    }

    /// Marks the rows picked, and counts them in words.
    fn mark_picked(&mut self, ui: &Ui, scene: &Scene, laid: &Laid) -> Option<String> {
        let picks: Vec<_> = scene.tables.all().map(|table| Picked::of(ui.ctx(), &table.at)).collect();
        // counted once: a box over noise picks a stretch for each few rows
        if self.counted.0 != picks {
            let each = picks.iter().enumerate().filter(|(at, _)| scene.tables.is_first(*at));
            let stretches = each.flat_map(|(_, picked)| picked.rows());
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
        let mut marked: Vec<Place> = self.picked.of(scene, rows).iter().flat_map(|pin| places(scene, pin)).map(|(_, at)| at).collect();
        if count > MARKED_MAX {
            for curve in &scene.plot.curves {
                let Some(picked) = picks.get(curve.table).filter(|picked| !picked.rows().is_empty()) else {
                    continue;
                };
                let shift = bars::shift(scene, curve.table, curve.curve);
                let points = curve.strokes.iter().flatten().filter(|point| picked.has_row(point.row));
                marked.extend(points.map(|point| Place { x: point.at.x + shift, y: point.at.y }));
            }
        }
        let tokens = Tokens::of_ui(ui);
        let stroke = Stroke::new(tokens.stroke.medium, tokens.colors.title);
        rings((&laid.painter, laid.marks.rect), marked.into_iter(), PICKED_RING, &[stroke]);
        (count > 0).then(|| format!("{} picked.", words::rows(RowCount::new(count))))
    }

    /// Finds the row that is read, here or in another tile, marks it and says its values. A click picks it.
    fn mark_pointed(&mut self, ui: &Ui, scene: &Scene, laid: &Laid) -> Option<String> {
        let near = laid.near.map(|(meant, _)| meant);
        self.tell(ui, scene, laid);
        let from_rows = || scene.tables.all().enumerate().find_map(|(at, table)| Some((at, pointed_row(ui.ctx(), &table.at)?)));
        let read = near.map(|near| (near.table, near.row)).or_else(from_rows);
        let pinned = self.view.pins().iter().filter_map(|hit| self.chart.as_ref()?.meant(hit));
        let mut asked: Vec<(usize, RowSet)> = Vec::new();
        for (table, row) in read.into_iter().chain(pinned.map(|meant| (meant.table, meant.row))) {
            if let Some((_, rows)) = asked.iter_mut().find(|(at, _)| *at == table) {
                rows.insert(row..after(row));
            } else {
                let mut rows = RowSet::new();
                rows.insert(row..after(row));
                asked.push((table, rows));
            }
        }
        let pins = self.pointed.of(scene, asked);
        let (table, row) = read?;
        let pin = pins.iter().find(|pin| pin.table == table && pin.row == row);
        let marked = pin.map(|pin| places(scene, pin)).unwrap_or_default();
        let tokens = Tokens::of_ui(ui);
        if let Some((_, first)) = marked.first().filter(|_| near.is_none()) {
            let x = laid.marks.rect.left() + first.x as f32;
            laid.painter
                .vline(x, laid.marks.rect.y_range(), Stroke::new(tokens.stroke.thin, tokens.colors.text_muted));
        }
        // the chart has its own ring at the mark that is read
        let others = marked.into_iter().filter(|(curve, _)| near.is_none_or(|near| near.curve != *curve));
        let stroke = &tokens.stroke;
        let strokes = [
            Stroke::new(stroke.medium + stroke.thick, tokens.colors.bg),
            Stroke::new(stroke.medium, tokens.colors.text),
        ];
        rings((&laid.painter, laid.marks.rect), others.map(|(_, at)| at), POINTED_RING, &strokes);
        let legend = scene.tables.legend(table).map_or_else(String::new, |legend| format!("{legend}, "));
        let values = pin.map_or_else(String::new, |pin| format!(": {}", pin.text()));
        Some(words::first_upper(&format!("{legend}row {}{values}", row.get().saturating_add(1))))
    }

    /// Tells the other tiles which row the pointer is at, and picks it at a click.
    fn tell(&self, ui: &Ui, scene: &Scene, laid: &Laid) {
        let own = laid
            .near
            .and_then(|(meant, is_hovered)| Some((scene.tables.get(meant.table)?, meant.row, is_hovered)));
        let told = own.filter(|(.., is_hovered)| *is_hovered);
        let at = told.map_or(&self.table.at, |(table, ..)| &table.at);
        point_at_row(ui.ctx(), laid.marks.id, at, told.map(|(_, row, _)| row));
        if let Some((table, row, _)) = own.filter(|_| laid.is_clicked) {
            pick_row(ui, &table.at, row);
        }
    }
}

/// A size of the screen as a layout takes it.
pub(super) fn size_of(size: Vec2) -> Size {
    Size { width: f64::from(size.x), height: f64::from(size.y) }
}

/// Where the points of `pin` are drawn, each with its curve.
fn places(scene: &Scene, pin: &Pin) -> Vec<(usize, Place)> {
    let shifted = |(curve, at): (usize, Place)| (curve, Place { x: at.x + bars::shift(scene, pin.table, curve), y: at.y });
    pin.places(scene).into_iter().map(shifted).collect()
}

/// A ring of `strokes` round each of `places` in `area`, those that share a few points once.
fn rings((painter, area): (&Painter, Rect), places: impl Iterator<Item = Place>, radius: f32, strokes: &[Stroke]) {
    let mut taken = HashSet::new();
    for place in places {
        let at = area.min + vec2(place.x as f32, place.y as f32);
        if area.contains(at) && taken.insert(((at.x / radius) as i32, (at.y / radius) as i32)) {
            for stroke in strokes {
                painter.circle_stroke(at, radius, *stroke);
            }
        }
    }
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
