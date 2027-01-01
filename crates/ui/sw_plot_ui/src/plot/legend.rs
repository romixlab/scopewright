//! The legend of a plot, in the chart where no curve runs (DATA-5): each curve with its look and its menu, and for a family a
//! tick for each table.
//!
//! It is placed when the curves or the size of the chart change, and never by a zoom: it does not run away from the pointer.
//! Where there is no room for it, it is one button that opens it.

use super::clear::Covered;
use super::edit::{AxisName, Change};
use super::menu::{self, WIDTH};
use super::read::{self, Scene, Tables};
use super::shown::Laid;
use super::{PlotView, chart};
use crate::rows;
use egui::containers::menu::{MenuConfig, SubMenuButton, is_in_menu};
use egui::{Frame, Margin, Popup, PopupCloseBehavior, Pos2, Rect, Response, ScrollArea, Sense, Stroke, TextWrapMode, Ui, UiBuilder, Vec2};
use egui::{pos2, vec2};
use eventfull_dataset_view::{Drawn, PlotSpec};
use std::ops::Range;
use ve_theme::props::Checkbox;
use ve_theme::{Tip, Tokens};
use ww_si::units::Item;
use ww_si::{Count, Index};

/// The curves a legend names before the rest goes under a fold.
const LEGEND: usize = 8;
/// The share of the chart's width that a name may take, and of its height that the legend does before it scrolls.
const SHARE: Vec2 = vec2(0.5, 0.6);
/// The room of the handles of what is drawn at the upper edge of the chart, in points.
const HANDLES: f32 = 22.0;
/// How opaque the ground of the legend is: a line under it is still sensed.
const GROUND: f32 = 0.92;
/// How much the size of the area may differ, in points, before the legend is placed anew.
const SAME: f32 = 0.5;

/// A table that a person takes off the plot and puts back with a tick in the legend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tick {
    pub(crate) legend: String,
    /// What a click on its tick does.
    pub(crate) about: String,
    pub(crate) is_on: bool,
    /// Why it can't be changed.
    pub(crate) off: Option<String>,
    /// Its place among the tables of the plot; `None` while it is not drawn.
    pub(crate) drawn: Option<usize>,
}

/// The tables of a family that the plot cannot hold.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Rest {
    pub(crate) count: Count<Item, u64>,
    /// How many there are, short: `2 further tables`.
    pub(crate) name: String,
    pub(crate) about: String,
    pub(crate) lines: Vec<String>,
}

/// The tables of a family as the legend has them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Ticks {
    pub(crate) tables: Vec<Tick>,
    pub(crate) rest: Option<Rest>,
}

/// Where the legend stands, and of what.
#[derive(Debug, Default)]
pub(super) struct Placed {
    /// The names in it when it was placed.
    names: Vec<String>,
    /// The room of the whole chart then: its axes may take more or less of it with each zoom.
    room: Vec2,
    /// From the upper left corner of that room.
    at: Pos2,
    size: Vec2,
    /// Whether it is one button that opens it.
    is_button: bool,
}

/// The curves that are drawn, which may be those before the last choice.
struct Curves<'a> {
    tables: &'a Tables,
    spec: &'a PlotSpec,
    /// Whether they are those before what is chosen now, which is not read.
    is_older: bool,
}

impl PlotView {
    /// Lets the legend have a tick for each table of a family; `None` where there is no family.
    pub(crate) fn set_ticks(&mut self, ticks: Option<Ticks>) {
        self.ticks = ticks;
    }

    /// The table whose tick was clicked since the last call, by its place in [Ticks::tables].
    pub(crate) fn take_tick(&mut self) -> Option<usize> {
        self.ticked.take()
    }

    /// The names in the legend, as they stand there; none for a curve that its axis names.
    fn names(&self, spec: &PlotSpec) -> Vec<String> {
        if let Some(ticks) = &self.ticks {
            let state = |tick: &Tick| if tick.drawn.is_some() { "" } else { ", not drawn" };
            return ticks.tables.iter().map(|tick| format!("{}{}", tick.legend, state(tick))).collect();
        }
        if !self.beside.plan.curves().is_empty() {
            let own = (0..spec.curves.len()).map(|at| self.own_name(spec, at));
            let added = self.beside.plan.curves().added().iter().enumerate();
            return own.chain(added.map(|(place, added)| self.added_name(place, added))).collect();
        }
        let shown = self.reads.shown(&self.tables, spec);
        let (tables, spec) = shown.as_ref().map_or((&self.tables, spec), |(tables, drawn)| (tables, drawn));
        let curves = spec.curves.len();
        let all = (0..tables.all().count()).flat_map(|table| (0..curves).map(move |curve| (table, curve)));
        let names: Vec<_> = all.map(|(table, curve)| tables.curve_name(spec, table, curve)).collect();
        if names.len() < 2 { Vec::new() } else { names }
    }

    /// The legend over the chart `laid` of `scene`. `own` is the spec a person changes.
    pub(super) fn legend_over(&mut self, ui: &mut Ui, laid: &Laid, (own, scene): (&PlotSpec, &Scene), changes: &mut Vec<Change>) {
        let names = self.names(own);
        if names.is_empty() {
            self.legend = Placed::default();
            return;
        }
        let area = laid.marks.rect;
        let mut placed = std::mem::take(&mut self.legend);
        let is_same_size = (placed.room - laid.room.size()).abs().max_elem() < SAME;
        if placed.names != names || !is_same_size {
            placed = self.placed(ui, laid, (own, scene), (names, placed));
        }
        // one that grew stays in the area
        let most = (area.max - placed.size).max(area.min);
        let min = (laid.room.min + placed.at.to_vec2()).clamp(area.min, most);
        let builder = UiBuilder::new()
            .id_salt("plot-legend")
            .max_rect(Rect::from_min_max(min, area.max))
            .sense(Sense::click());
        let mut child = ui.new_child(builder);
        child.shrink_clip_rect(area);
        if placed.is_button {
            self.legend_button(&mut child, own, changes);
        } else {
            self.legend_lines(&mut child, area.size(), own, changes);
        }
        placed.size = child.min_size();
        self.legend = placed;
    }

    /// Finds the place of the legend of `names` in the chart `laid`, where the curves of `scene` leave one: that of `before` if
    /// it is still free, so that a tick does not move from under the pointer.
    fn placed(&self, ui: &mut Ui, laid: &Laid, (own, scene): (&PlotSpec, &Scene), (names, before): (Vec<String>, Placed)) -> Placed {
        let area = laid.marks.rect;
        let builder = UiBuilder::new().id_salt("plot-legend-size").max_rect(area).sizing_pass().invisible();
        let mut child = ui.new_child(builder);
        self.legend_lines(&mut child, area.size(), own, &mut Vec::new());
        let size = child.min_size();
        let covered = covered(scene, area.size());
        let above = if self.drawing.is_some() { HANDLES } else { 0.0 };
        let button = || {
            let text = rows::button_text(ui, &self.legend_count(own));
            vec2(text + 2.0 * ui.spacing().button_padding.x, ui.spacing().interact_size.y)
        };
        let beside = area.min - laid.room.min;
        let kept = Some(before.at - beside).filter(|_| !before.names.is_empty() && !before.is_button);
        let kept = kept.filter(|at| covered.is_free(*at, size));
        let (at, size, is_button) = match kept.or_else(|| covered.place(size, above)) {
            Some(at) => (at, size, false),
            None => {
                let size = button();
                (covered.least(size, above), size, true)
            }
        };
        Placed { names, room: laid.room.size(), at: at + beside, size, is_button }
    }

    /// What the button of the legend says: `4 curves`, or `3 of 4 curves` where one is not drawn. The tables that the plot
    /// cannot hold count too: nothing else on the screen says that they are missing.
    fn legend_count(&self, own: &PlotSpec) -> String {
        let (drawn, all, what) = if let Some(ticks) = &self.ticks {
            let drawn = ticks.tables.iter().filter(|tick| tick.drawn.is_some()).count();
            let rest = ticks.rest.as_ref().map_or(0, |rest| rest.count.get());
            (drawn as u64, ticks.tables.len() as u64 + rest, "tables")
        } else {
            let added = self.beside.plan.curves().added();
            let hidden = added.iter().filter(|added| added.is_hidden).count();
            let all = self.names(own).len();
            ((all - hidden.min(all)) as u64, all as u64, "curves")
        };
        if drawn == all {
            format!("{all} {what}")
        } else {
            format!("{drawn} of {all} {what}")
        }
    }

    /// The legend as one button, where it has no room in the chart.
    fn legend_button(&self, ui: &mut Ui, own: &PlotSpec, changes: &mut Vec<Change>) {
        let count = self.legend_count(own);
        let button = ui.button(count.as_str());
        let does = "Opens the legend: how each curve is drawn, its axis, and Remove. A larger tile shows it in the chart.";
        let button = Tip::new(count.as_str()).text(does).show(button);
        // a tick and a fold leave it open
        Popup::menu(&button).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_min_width(WIDTH);
            self.curve_lines(ui, own, changes);
        });
    }

    /// The legend on its ground, in a chart of `size`.
    fn legend_lines(&self, ui: &mut Ui, size: Vec2, own: &PlotSpec, changes: &mut Vec<Change>) {
        let tokens = Tokens::of_ui(ui);
        let space = tokens.space;
        let around = Margin::from(vec2(space.s + space.xs, space.s));
        let ground = Frame::new()
            .fill(tokens.colors.surface.gamma_multiply(GROUND))
            .stroke(Stroke::new(tokens.stroke.thin, tokens.colors.line))
            .corner_radius(tokens.radius.s)
            .inner_margin(around);
        ground.show(ui, |ui| {
            // a name longer than its share is cut there, and its tip has all of it
            ui.set_max_width(size.x * SHARE.x);
            ScrollArea::vertical()
                .id_salt("plot-legend-lines")
                .max_height(size.y * SHARE.y)
                .show(ui, |ui| self.curve_lines(ui, own, changes));
        });
    }

    /// A line for each curve, or for each table of a family; what is beyond the first few is under a fold.
    pub(super) fn curve_lines(&self, ui: &mut Ui, own: &PlotSpec, changes: &mut Vec<Change>) {
        ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
        if let Some(ticks) = &self.ticks {
            folded(ui, ticks.tables.len(), |ui, shown| {
                for (at, tick) in ticks.tables.iter().enumerate().skip(shown.start).take(shown.len()) {
                    self.tick_line(ui, (at, tick), own, changes);
                }
            });
            self.family_line(ui, ticks, own, changes);
            return;
        }
        if !self.beside.plan.curves().is_empty() {
            let named = own.curves.len() + self.beside.plan.curves().added().len();
            folded(ui, named, |ui, shown| self.beside_legend(ui, own, shown, changes));
            return;
        }
        // the legend names the curves that are drawn, also while those chosen are not read
        let shown = self.reads.shown(&self.tables, own);
        let (tables, spec) = shown.as_ref().map_or((&self.tables, own), |(tables, drawn)| (tables, drawn));
        let curves = Curves { tables, spec, is_older: !read::has_same_columns(spec, own) };
        let named = tables.all().count() * spec.curves.len();
        if named > 1 {
            folded(ui, named, |ui, shown| self.drawn_lines_of(ui, &curves, shown, changes));
        }
    }

    /// The curves `shown` of those drawn, the own table's first; a click opens the menu of the curve.
    fn drawn_lines_of(&self, ui: &mut Ui, curves: &Curves<'_>, shown: Range<usize>, changes: &mut Vec<Change>) {
        let Curves { tables, spec, is_older } = *curves;
        for index in shown {
            // a spec that fits has a curve
            let (table, at) = (index / spec.curves.len().max(1), index % spec.curves.len().max(1));
            // of a plot of several tables that was shown before
            if !tables.draws(table, at) {
                continue;
            }
            let name = tables.curve_name(spec, table, at);
            ui.push_id(("plot-curve", index), |ui| {
                ui.horizontal(|ui| {
                    ve_chart_ui::swatch(ui, &chart::look(Index::new(tables.look_of(spec.curves.len(), table, at))));
                    let button = ui.add_enabled_ui(!is_older, |ui| curve_button(ui, &name, |ui| self.own_menu(ui, spec, at, changes)));
                    let off = is_older.then_some("the plot still shows the curves before the last choice, which is not read.");
                    let does = "Opens how the curve is drawn, its axis, and Remove. It holds for every table drawn.";
                    Tip::new(name.as_str()).text(does).off_because(off).show(button.inner);
                });
            });
        }
    }

    /// The menu of the curve `at` of `spec`.
    pub(super) fn own_menu(&self, ui: &mut Ui, spec: &PlotSpec, at: usize, changes: &mut Vec<Change>) {
        let columns = self.table.source.columns();
        menu::curve(ui, spec, columns, at, changes, &|ui, more, changes| self.more(ui, spec, more, changes));
    }

    /// The table `at` of a family: its tick, and the look of each of its curves.
    fn tick_line(&self, ui: &mut Ui, (at, tick): (usize, &Tick), spec: &PlotSpec, changes: &mut Vec<Change>) {
        let curves = spec.curves.len();
        let line = |ui: &mut Ui| {
            let mut is_on = tick.is_on;
            let button = Checkbox::new(&mut is_on, tick.legend.as_str());
            if ui.add(button.tooltip(tick.about.as_str()).disabled_because(tick.off.as_deref())).changed() {
                changes.push(Change::Tick(at));
            }
            for (place, curve) in spec.curves.iter().enumerate() {
                let Some(table) = tick.drawn else {
                    break;
                };
                ve_chart_ui::swatch(ui, &chart::look(Index::new(self.tables.look_of(curves, table, place))));
                if curves > 1 {
                    ui.weak(sw_panels::shown_name(&curve.column));
                }
            }
        };
        ui.push_id(("plot-table", at), |ui| ui.horizontal(line));
    }

    /// The last line of the legend of a family: how its curves are drawn, and the tables that the plot cannot hold.
    fn family_line(&self, ui: &mut Ui, ticks: &Ticks, spec: &PlotSpec, changes: &mut Vec<Change>) {
        let name = match &ticks.rest {
            Some(rest) => format!("Curves, {}", rest.name),
            None => "Curves".to_owned(),
        };
        let button = curve_button(ui, &name, |ui| {
            ui.set_min_width(WIDTH);
            for axis in [AxisName::Left, AxisName::Right] {
                for (at, curve) in spec.curves.iter().enumerate().filter(|(_, curve)| Some(curve.side) == axis.side()) {
                    let name = format!("Curve {}", sw_panels::shown_name(&curve.column));
                    let button = curve_button(ui, &name, |ui| self.own_menu(ui, spec, at, changes));
                    let does = "Opens how the curve is drawn, its axis, and Remove. It holds for every table drawn.";
                    Tip::new(name.as_str()).text(does).show(button);
                }
            }
            if let Some(rest) = &ticks.rest {
                ui.separator();
                let button = curve_button(ui, &rest.name, |ui| {
                    for line in &rest.lines {
                        ui.label(line);
                    }
                });
                Tip::new(rest.name.as_str()).text(rest.about.as_str()).show(button);
            }
        });
        let does = "Opens how the curves of all tables are drawn, and the tables that are not in the plot.";
        Tip::new(name.as_str()).text(does).show(button);
    }
}

/// The button `name` that opens a menu, also from within the menu that the legend is where it has no room.
pub(super) fn curve_button(ui: &mut Ui, name: &str, menu: impl FnOnce(&mut Ui)) -> Response {
    if is_in_menu(ui) {
        // a choice closes all of them, unlike a tick
        SubMenuButton::new(name).config(MenuConfig::new()).ui(ui, menu).0
    } else {
        ui.menu_button(name, menu).response
    }
}

/// Draws the `named` lines of a legend: the first by `draw`, the rest under a fold.
fn folded(ui: &mut Ui, named: usize, mut draw: impl FnMut(&mut Ui, Range<usize>)) {
    draw(ui, 0..named.min(LEGEND));
    if named > LEGEND {
        // spirit-level: allow(ui-more-count) the header of a fold that opens to every curve
        let header = format!("{} more curves", named - LEGEND);
        ve_basics::fold_rest(ui, "plot-legend", header, |ui| draw(ui, LEGEND..named));
    }
}

/// What the curves of `scene` cover of an area of `size`.
fn covered(scene: &Scene, size: Vec2) -> Covered {
    let mut covered = Covered::new(size);
    for curve in &scene.plot.curves {
        let drawn = scene.spec.curves.get(curve.curve).map(|curve| curve.drawn).unwrap_or_default();
        for stroke in &curve.strokes {
            let places = stroke.iter().map(|point| pos2(point.at.x as f32, point.at.y as f32));
            let mut before = None;
            for at in places {
                let from = match drawn {
                    Drawn::Bars => pos2(at.x, size.y),
                    Drawn::Points => at,
                    Drawn::Line | Drawn::LineAndPoints => before.unwrap_or(at),
                };
                covered.line(from, at);
                before = Some(at);
            }
        }
    }
    covered
}
