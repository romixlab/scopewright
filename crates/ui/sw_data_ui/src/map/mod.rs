//! A grid without time as a map, and a cut through it as a plot (DATA-10).
//!
//! The cells are read for the size of the picture on a thread ([Read]), and each frame lays out what was read. While
//! a zoom or a drag goes on, the last read is drawn at its new place until the finer one is there. The ends of the
//! colours are those of the whole map, so a zoom does not change the colour of a cell.

mod controls;
mod cut;
mod draw;
mod picture;
mod words;

pub(crate) use words::number;
mod zoom;

use self::cut::{CutPlot, Line};
use self::draw::{ColourScale, Drawing, Parts, Pen};
use self::picture::{Look, Picture};
use crate::fonts;
use crate::open::OpenGrid;
use crate::reading::{Reader, Reading};
use egui::{Label, PointerButton, Pos2, Rect, Response, Sense, Ui, Vec2, WidgetInfo, WidgetType, vec2};
use eventfull_dataset::{Axis, GridSource, PlaceIndex};
use eventfull_dataset_view::{BlockShown, CellPlaces, HeldPlace, Map, MapAxis, MapData, MapSpec};
use eventfull_dataset_view::{Place, Size, ValueRange, ViewError};
use eventfull_timeline::input::{ChartTurn, input_map};
use eventfull_view::heatmap::ColourMap;
use std::sync::Arc;
use std::time::Duration;
use sw_panels::shown;
use ve_theme::props::notice;
use ve_theme::{ActionButton, EmptyState, Tokens, Tone, UiExt as _};

/// The share of the height that the plot of a cut has.
const CUT_SHARE: f32 = 0.4;

/// What the line beneath the map says while the pointer is elsewhere.
fn hint(ctx: &egui::Context) -> String {
    let zoom = input_map(ctx).wheel.zoom().name();
    format!("Point at a cell to read it. Click to cut, {zoom} and the wheel to zoom, drag to move, double-click to show all.")
}

/// One of the two ways an axis is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Way {
    #[default]
    Across,
    Up,
}

/// What a person chose that a layout's [MapSpec] does not hold.
#[derive(Debug, Default)]
struct Choices {
    /// The colours; none for those of the theme
    colours: Option<ColourMap>,
    /// The way a cut runs
    cut_along: Way,
    /// Where the cut is along the other axis
    cut: Option<PlaceIndex>,
}

/// The axis of `grid` named `name`.
fn axis_of<'a>(grid: &'a dyn GridSource, name: &str) -> Option<&'a Axis> {
    grid.axes().iter().find(|axis| axis.name() == name)
}

/// The button beneath a read that failed.
fn read_again() -> ActionButton {
    ActionButton::new("Read again", "Reads the cells once more.")
}

/// What a read was asked for.
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    /// The cells: no range of the colours, no choice of a block
    cells: MapSpec,
    pixels: [usize; 2],
    /// Whether it finds the ends of the colours
    fits: bool,
}

/// The cells of a map, read for a picture of some pixels.
struct Read {
    spec: MapSpec,
    data: MapData,
    /// The map as it was read, in pixels
    laid: Map,
    /// All of the axis across and of the axis upwards
    whole: (ValueRange, ValueRange),
    /// Whether a cell of the map is several of the grid
    merged: bool,
}

impl Read {
    /// Reads the cells; it may wait for a disk.
    fn of(grid: &dyn GridSource, spec: MapSpec, [width, height]: [usize; 2]) -> Result<Self, ViewError> {
        let size = Size { width: width as f64, height: height as f64 };
        let data = MapData::read(grid, &spec, size)?;
        let laid = Map::placed(&data, &spec, size)?;
        let all = MapSpec {
            across_range: None,
            up_range: None,
            range: laid.range,
            ..spec.clone()
        };
        let all = Map::placed(&data, &all, size)?;
        let whole = (all.across.values.range, all.up.values.range);
        let merged = laid.across.cells.iter().chain(&laid.up.cells).any(|cell| cell.count() > 1);
        Ok(Self { spec, data, laid, whole, merged })
    }

    /// Whether the map of `spec` has the same axes on the same scales, so this read can be drawn for it.
    fn has_axes_of(&self, spec: &MapSpec) -> bool {
        (&self.spec.across, &self.spec.up) == (&spec.across, &spec.up)
            && (self.spec.across_scale, self.spec.up_scale) == (spec.across_scale, spec.up_scale)
    }

    /// This read as `spec` shows it in a picture of `size`; as it was read while `spec` is of other axes.
    fn placed(&self, spec: &MapSpec, colours: Option<ValueRange>, size: Size) -> Result<Map, String> {
        let range = colours.or(self.laid.range);
        let now = if self.has_axes_of(spec) {
            MapSpec {
                across_range: spec.across_range,
                up_range: spec.up_range,
                block: spec.block,
                range,
                ..self.spec.clone()
            }
        } else {
            MapSpec { range, ..self.spec.clone() }
        };
        Map::placed(&self.data, &now, size).map_err(|error| error.to_string())
    }
}

/// The cells of `spec` over all of both axes, whatever their colours.
fn whole_of(spec: &MapSpec) -> MapSpec {
    MapSpec { across_range: None, up_range: None, ..cells_of(spec) }
}

/// The cells of `spec`, whatever their colours.
fn cells_of(spec: &MapSpec) -> MapSpec {
    MapSpec { range: None, block: BlockShown::default(), ..spec.clone() }
}

/// A click on the map. It cuts once no second one can follow: a double-click shows all and cuts nothing.
struct Click {
    place: PlaceIndex,
    /// The window's time of it, in seconds
    time: f64,
}

/// The map of a grid, with its scale of colours beside it and a cut beneath it.
pub struct MapView {
    grid: OpenGrid,
    spec: Option<MapSpec>,
    reading: Reading<Read>,
    asked: Option<Asked>,
    read: Option<Read>,
    failed: Option<String>,
    /// The ends of the colours over a whole map, and which map
    fitted: Option<(MapSpec, Option<ValueRange>)>,
    choices: Choices,
    picture: Picture,
    cut: CutPlot,
    click: Option<Click>,
}

impl MapView {
    /// The map of `grid` over its first two axes ([MapSpec::first]), read through `reader`.
    pub fn new(reader: Reader, grid: OpenGrid) -> Self {
        let spec = MapSpec::first(&*grid.source).ok();
        Self {
            grid,
            spec,
            reading: Reading::new(reader.clone()),
            asked: None,
            read: None,
            failed: None,
            fitted: None,
            choices: Choices::default(),
            picture: Picture::default(),
            cut: CutPlot::new(reader),
            click: None,
        }
    }

    /// What it shows, as a layout keeps it; `None` for a grid without two axes, which shows a sentence instead.
    ///
    /// A zoom is in its ranges. [MapSpec::range] stays as it was set: the colours a zoom keeps are not written there.
    pub fn spec(&self) -> Option<&MapSpec> {
        self.spec.as_ref()
    }

    /// Shows `spec`. One that does not fit the grid is shown as a sentence that says why.
    pub fn set_spec(&mut self, spec: MapSpec) {
        let axes = |spec: &MapSpec| (spec.across.clone(), spec.up.clone());
        if self.spec.as_ref().map(axes) != Some(axes(&spec)) {
            self.choices.cut = None;
        }
        self.click = None;
        self.spec = Some(spec);
    }

    /// A frame of the map in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.take();
        let width = ui.available_width();
        let Some(mut spec) = self.spec.clone() else {
            let _clicked = EmptyState::new("No map").text(self.no_map()).show(ui).clicked;
            return;
        };
        let merged = self.read.as_ref().is_some_and(|read| read.merged);
        controls::ui(ui, &*self.grid.source, &mut spec, &mut self.choices, merged);
        self.map(ui, width, &mut spec);
        if self.spec.as_ref() != Some(&spec) {
            // what changed below the controls shows in the next frame
            ui.ctx().request_repaint();
            self.spec = Some(spec);
        }
    }

    /// Why there is no map.
    fn no_map(&self) -> String {
        match self.grid.source.axes() {
            [axis] => format!("This grid has one axis, {}. A map needs two.", sw_panels::shown_name(axis.name())),
            _ => "This grid has no axes. A map needs two.".to_owned(),
        }
    }

    /// Takes the cells that were read.
    fn take(&mut self) {
        match self.reading.poll() {
            None => {}
            Some(Err(why)) => self.failed = Some(shown(&why)),
            Some(Ok(read)) => {
                if read.spec.range.is_none() && read.spec.across_range.is_none() && read.spec.up_range.is_none() {
                    self.fitted = Some((whole_of(&read.spec), read.laid.range));
                }
                self.failed = None;
                self.picture.forget();
                self.read = Some(read);
            }
        }
    }

    /// The ends of the colours of `spec`: those set, else those of its whole map once that was read.
    fn colours(&self, spec: &MapSpec) -> Option<ValueRange> {
        let fitted = || self.fitted.as_ref().filter(|(of, _)| *of == whole_of(spec)).and_then(|(_, range)| *range);
        spec.range.or_else(fitted)
    }

    /// Asks for the cells of `spec` in a picture of `pixels`, if they were not asked for. A map whose colours are not
    /// known yet is read whole first, so that a zoom kept by a layout has the colours of the whole map.
    fn ask(&mut self, spec: &MapSpec, pixels: [usize; 2]) {
        let whole = whole_of(spec);
        let fits = spec.range.is_none() && self.fitted.as_ref().is_none_or(|(of, _)| *of != whole);
        let cells = if fits { whole } else { cells_of(spec) };
        let covers = |asked: &Asked| asked.cells == cells && asked.pixels == pixels && (asked.fits || !fits);
        if self.asked.as_ref().is_some_and(covers) {
            return;
        }
        let range = if fits { None } else { self.colours(spec) };
        let read = MapSpec { range, ..cells.clone() };
        self.asked = Some(Asked { cells, pixels, fits });
        let source = Arc::clone(&self.grid.source);
        self.reading.ask(move || Read::of(&*source, read, pixels).map_err(|error| error.to_string()));
    }

    /// The map, the lines beneath it and the cut.
    /// It is `width` wide, the room before the controls: a control wider than the tile does not widen the map.
    fn map(&mut self, ui: &mut Ui, width: f32, spec: &mut MapSpec) {
        if ![spec.across_range, spec.up_range, spec.range].iter().flatten().all(is_range) {
            notice(ui, Tone::Crit, "The range of this map or of its colours is no range of numbers.");
            return;
        }
        fonts::add_raised_minus(ui.ctx());
        let t = Tokens::of_ui(ui);
        let pen = Pen::of(ui, &t);
        let room = vec2(width, ui.available_height()).max(Vec2::ZERO);
        let lines = 2.0 * (ui.text_style_height(&egui::TextStyle::Body) + ui.spacing().item_spacing.y);
        let cut = if self.choices.cut.is_some() { room.y * CUT_SHARE } else { 0.0 };
        let size = vec2(room.x, (room.y - lines - cut).max(0.0));
        let pixels_per_point = ui.ctx().pixels_per_point();
        let rect = Rect::from_min_size(ui.cursor().min, size);
        let Some(parts) = Parts::of(rect, &pen, &t, pixels_per_point) else {
            ui.label("The map needs more room.");
            return;
        };
        let side_max = ui.ctx().input(|i| i.max_texture_side).max(1);
        let pixels = |side: f32| ((side * pixels_per_point).round() as usize).clamp(1, side_max);
        let pixels = [parts.area.width(), parts.area.height()].map(pixels);
        self.ask(spec, pixels);
        let now = match self.now(spec, parts.size()) {
            None => {
                ui.muted_label("Reading the grid…");
                return;
            }
            Some(Err(why)) => {
                notice(ui, Tone::Crit, format!("The map can't be shown: {why}"));
                if ui.add(read_again()).clicked() {
                    self.asked = None;
                }
                return;
            }
            Some(Ok(now)) => now,
        };
        ui.allocate_exact_size(size, Sense::hover());
        let response = self.picture(ui, spec, &now, (&parts, &pen, &t), pixels);
        self.lines(ui, &now, &response);
        self.pointed(ui, spec, &now, &response);
        if let Some(line) = self.line(spec) {
            self.cut.ui(ui, &self.grid, line);
        }
    }

    /// The map as this frame shows it, or why there is none; `None` before the first read has ended.
    fn now(&self, spec: &MapSpec, size: Size) -> Option<Result<Map, String>> {
        if let Some(why) = self.failed.as_ref().filter(|_| !self.reading.is_reading()) {
            return Some(Err(why.clone()));
        }
        let read = self.read.as_ref()?;
        Some(read.placed(spec, self.colours(spec), size).map_err(|why| shown(&why)))
    }

    /// Draws the picture with its axes, the cut and the scale of colours.
    fn picture(&mut self, ui: &Ui, spec: &MapSpec, now: &Map, (parts, pen, t): (&Parts, &Pen, &Tokens), pixels: [usize; 2]) -> Response {
        let response = ui.interact(parts.area, ui.id().with("map"), Sense::click_and_drag());
        let name = words::quantity(&*self.grid.source, spec.shown);
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Image, true, format!("Map of {name}")));
        let Some(read) = &self.read else {
            return response;
        };
        let theme = if ui.visuals().dark_mode {
            ColourMap::Magma
        } else {
            ColourMap::RedPurple
        };
        let colours = self.choices.colours.unwrap_or(theme);
        let look = Look { range: now.range, colours, block: now.block, pixels };
        let texture = self.picture.show(ui.ctx(), &read.laid, look);
        if let Some(placed) = picture::place(parts.area, now, &read.laid) {
            let cut = self.choices.cut.filter(|_| read.has_axes_of(spec)).and_then(|place| {
                let (along, axis) = match self.choices.cut_along {
                    Way::Across => (&now.up, &spec.up),
                    Way::Up => (&now.across, &spec.across),
                };
                let value = axis_of(&*self.grid.source, axis)?.at(place)?;
                Some((self.choices.cut_along, along.values.px(value)?))
            });
            let drawing = Drawing { map: now, spec: &read.spec, texture, placed, cut };
            drawing.paint(ui, parts, pen, t);
        }
        if let Some(range) = now.range {
            let title = words::titled(&words::quantity(&*self.grid.source, read.spec.shown), &now.unit);
            let scale = ColourScale { colours, title, unit: &now.unit, range, fit: read.spec.fit };
            scale.paint(ui, parts.scale, pen, t);
        }
        response
    }

    /// The two lines beneath the map: how many cells are missing, and the cell under the pointer.
    fn lines(&self, ui: &mut Ui, now: &Map, response: &Response) {
        let area = response.rect;
        let mut cells = words::cells(now);
        if self.reading.is_reading() {
            cells.push_str(" Reading…");
        }
        ui.add(Label::new(cells).truncate());
        let pointed = response.hover_pos().and_then(|pos| {
            let place = Place {
                x: f64::from(pos.x - area.left()),
                y: f64::from(pos.y - area.top()),
            };
            let read = self.read.as_ref()?;
            Some(words::cell(now, &now.at(place)?, (&read.spec.across, &read.spec.up)))
        });
        match pointed {
            Some(cell) => ui.add(Label::new(cell).truncate()),
            None => ui.add(Label::new(egui::RichText::new(hint(ui.ctx())).weak()).truncate()),
        };
    }

    /// What the pointer does on the map: zooms, moves, shows all, cuts.
    fn pointed(&mut self, ui: &Ui, spec: &mut MapSpec, now: &Map, response: &Response) {
        let Some(read) = self.read.as_ref().filter(|read| read.has_axes_of(spec)) else {
            self.click = None;
            return;
        };
        let whole = read.whole;
        let (across, up) = (&now.across.values, &now.up.values);
        if response.dragged_by(PointerButton::Primary) && response.drag_delta() != Vec2::ZERO {
            let by = response.drag_delta();
            spec.across_range = zoom::moved(across, whole.0, f64::from(by.x));
            spec.up_range = zoom::moved(up, whole.1, f64::from(-by.y));
        }
        if let Some(pos) = response.hover_pos() {
            wheel(ui, spec, now, (response, pos), whole);
        }
        if response.double_clicked() || response.triple_clicked() {
            (spec.across_range, spec.up_range) = (None, None);
            self.click = None;
        } else if response.clicked() {
            self.click = self.clicked(ui, spec, now, response);
        }
        self.cut_after_click(ui);
    }

    /// The click of this frame, and the place it cuts at.
    fn clicked(&self, ui: &Ui, spec: &MapSpec, now: &Map, response: &Response) -> Option<Click> {
        let pos = response.interact_pointer_pos()?;
        let (x, y) = (f64::from(pos.x - response.rect.left()), f64::from(pos.y - response.rect.top()));
        let cell = now.at(Place { x, y })?;
        let grid = &*self.grid.source;
        let place = match self.choices.cut_along {
            Way::Across => nearest(axis_of(grid, &spec.up)?, &now.up, &cell.up, now.size.height - y),
            Way::Up => nearest(axis_of(grid, &spec.across)?, &now.across, &cell.across, x),
        };
        Some(Click { place, time: ui.input(|i| i.time) })
    }

    /// Cuts at the last click once no second one makes it a double-click.
    fn cut_after_click(&mut self, ui: &Ui) {
        let Some(click) = &self.click else {
            return;
        };
        let wait = ui.ctx().options(|o| o.input_options.max_double_click_delay);
        let left = click.time + wait - ui.input(|i| i.time);
        if left > 0.0 {
            ui.ctx().request_repaint_after(Duration::try_from_secs_f64(left).unwrap_or_default());
        } else {
            self.choices.cut = Some(click.place);
            self.click = None;
            ui.ctx().request_repaint();
        }
    }

    /// The cells of the cut.
    fn line(&self, spec: &MapSpec) -> Option<Line> {
        let place = self.choices.cut?;
        let (along, beside) = match self.choices.cut_along {
            Way::Across => (&spec.across, &spec.up),
            Way::Up => (&spec.up, &spec.across),
        };
        Some(Line::new(spec, along, HeldPlace { axis: beside.clone(), place }))
    }
}

/// Whether both ends are numbers: a layout may hold anything.
fn is_range(range: &ValueRange) -> bool {
    range.lo.is_finite() && range.hi.is_finite()
}

/// The place of `cell` nearest to the value `at` points from the low end of its axis.
fn nearest(axis: &Axis, laid: &MapAxis, cell: &CellPlaces, at: f64) -> PlaceIndex {
    let pointed = laid.values.value(at);
    let (low, high) = (cell.low.get(), cell.high.get());
    let places = (low.min(high)..=low.max(high)).map(PlaceIndex::new);
    let off = |place: &PlaceIndex| axis.at(*place).map_or(f64::INFINITY, |v| (v - pointed).abs());
    places.min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(cell.low)
}

/// What the wheel does over the map, the pointer at `pos`: it zooms about the pointer, or moves what is shown of `whole`.
///
/// A plain turn scrolls what the map lies in until a part of the height is shown.
fn wheel(ui: &Ui, spec: &mut MapSpec, now: &Map, (response, pos): (&Response, Pos2), whole: (ValueRange, ValueRange)) {
    let (area, across, up) = (response.rect, &now.across.values, &now.up.values);
    let turn = ChartTurn::take(ui, response.id.with("wheel"), spec.up_range.is_some());
    if turn.zoom.is_finite() && turn.zoom > 0.0 && turn.zoom != 1.0 {
        spec.across_range = zoom::zoomed(across, whole.0, f64::from(pos.x - area.left()), turn.zoom);
        spec.up_range = zoom::zoomed(up, whole.1, f64::from(area.bottom() - pos.y), turn.zoom);
        return;
    }
    if turn.across_px != 0.0 {
        spec.across_range = zoom::moved(across, whole.0, f64::from(-turn.across_px));
    }
    if turn.down_px != 0.0 {
        spec.up_range = zoom::moved(up, whole.1, f64::from(turn.down_px));
    }
}
