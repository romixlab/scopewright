//! A grid without time as a map, and a cut through it as a plot (DATA-10).
//!
//! The cells are read for the size of the picture on a thread ([Read]), and each frame shows the chart of what was read.
//! While a zoom or a drag goes on, the last read is drawn at its new place until the finer one is there. The ends of the
//! colours are those of the whole map, so a zoom does not change the colour of a cell.

mod chart;
mod controls;
mod cut;
mod menus;
mod words;

pub use words::number;

use self::cut::{CutPlot, Line};
use self::menus::menu_tips;
use crate::controls::spot::Lies;
use crate::controls::{Tool, bar};
use crate::open::OpenGrid;
use crate::reading::{Reader, Reading};
use egui::{Label, Pos2, Rect, Response, Role, Sense, Stroke, Ui, UiBuilder, Vec2, WidgetInfo};
use egui::{pos2, vec2};
use eventfull_dataset::{Axis, GridSource, PlaceIndex};
use eventfull_dataset_view::{BlockShown, CellPlaces, HeldPlace, Map, MapAxis, MapData, MapSpec};
use eventfull_dataset_view::{Place, Size, ValueRange, ViewError};
use eventfull_timeline::input::input_map;
use eventfull_view::heatmap::ColourMap;
use std::sync::Arc;
use std::time::Duration;
use sw_panels::shown;
use ve_chart::{AxisSide, Chart, Hit, Span};
use ve_chart_ui::{Boxed, ChartResponse, ChartView, Drag};
use ve_theme::props::notice;
use ve_theme::{ActionButton, EmptyState, Tokens, Tone, UiExt as _};

/// The share of the height that the plot of a cut has.
const CUT_SHARE: f32 = 0.4;
/// The least width and height of the map with its axes, in points.
const LEAST: Vec2 = vec2(160.0, 90.0);
/// The room the axes and the colours are thought to take before a frame has shown it, in points.
const BESIDE: Vec2 = vec2(120.0, 50.0);

/// What the line beneath the map says while the pointer is elsewhere.
fn hint(ctx: &egui::Context) -> String {
    let zoom = input_map(ctx).wheel.zoom().name();
    format!(
        "Point at a cell to read it. Click to cut, {zoom} and the wheel or Shift and a drag to zoom, drag to move, double-click to show all."
    )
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
    /// Whether lines of equal value are drawn
    has_lines: bool,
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
    /// The cells: no range of the colours
    cells: MapSpec,
    /// The ends of the colours
    range: Option<ValueRange>,
    pixels: [usize; 2],
    has_lines: bool,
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
    chart: Chart,
}

impl Read {
    /// Reads the cells; it may wait for a disk.
    fn of(grid: &dyn GridSource, asked: Asked) -> Result<Self, String> {
        let spec = MapSpec { range: asked.range, ..asked.cells };
        let (data, laid, whole) = Self::laid(grid, &spec, asked.pixels).map_err(|error| error.to_string())?;
        let merged = laid.across.cells.iter().chain(&laid.up.cells).any(|cell| cell.count() > 1);
        let chart = chart::chart_of(grid, (&spec, &laid), whole, asked.has_lines)?;
        Ok(Self { spec, data, laid, whole, merged, chart })
    }

    /// The cells, the map of them and all of both its axes.
    fn laid(
        grid: &dyn GridSource,
        spec: &MapSpec,
        [width, height]: [usize; 2],
    ) -> Result<(MapData, Map, (ValueRange, ValueRange)), ViewError> {
        let size = Size { width: width as f64, height: height as f64 };
        let data = MapData::read(grid, spec, size)?;
        let laid = Map::placed(&data, spec, size)?;
        let all = MapSpec {
            across_range: None,
            up_range: None,
            range: laid.range,
            ..spec.clone()
        };
        let all = Map::placed(&data, &all, size)?;
        let whole = (all.across.values.range, all.up.values.range);
        Ok((data, laid, whole))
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
    MapSpec {
        across_range: None,
        up_range: None,
        block: BlockShown::default(),
        ..cells_of(spec)
    }
}

/// The cells of `spec`, whatever their colours.
fn cells_of(spec: &MapSpec) -> MapSpec {
    MapSpec { range: None, ..spec.clone() }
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
    view: ChartView,
    /// The colours the view was given.
    colours: Option<ColourMap>,
    /// The size of the picture in the last frame, in points.
    marks: Option<Vec2>,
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
            view: ChartView::new("map").without_controls().on_drag(Drag::Pan),
            colours: None,
            marks: None,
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
        let groups = controls::groups(ui.ctx(), &spec, &self.choices);
        let clicked = bar(ui, "map", &groups, &mut |ui, tool| {
            if tool == Tool::CutAlong {
                controls::cut_menu(ui, &spec, &mut self.choices);
            }
        });
        if let Some(tool) = clicked {
            controls::pick(tool, &mut spec, &mut self.choices);
        }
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
        let cells = if fits {
            MapSpec { block: spec.block, ..whole }
        } else {
            cells_of(spec)
        };
        let range = if fits { None } else { self.colours(spec) };
        let asked = Asked { cells, range, pixels, has_lines: self.choices.has_lines, fits };
        // the read that found the ends of the colours has them itself
        let covers = |before: &Asked| {
            let has_colours = if before.fits {
                spec.range.is_none()
            } else {
                !fits && before.range == range
            };
            has_colours && (&before.cells, before.pixels, before.has_lines) == (&asked.cells, pixels, asked.has_lines)
        };
        if self.asked.as_ref().is_some_and(covers) {
            return;
        }
        self.asked = Some(asked.clone());
        let source = Arc::clone(&self.grid.source);
        self.reading.ask(move || Read::of(&*source, asked));
    }

    /// The size of the map in a tile `width` wide, over its sliders, its lines and its cut; `None` where that is too small.
    fn room(&self, ui: &Ui, width: f32, has_places: bool) -> Option<Vec2> {
        let room = vec2(width, ui.available_height()).max(Vec2::ZERO);
        let (between, line) = (ui.spacing().item_spacing.y, ui.text_style_height(&egui::TextStyle::Body));
        let sliders = if has_places { ui.spacing().interact_size.y + between } else { 0.0 };
        let cut = if self.choices.cut.is_some() { room.y * CUT_SHARE } else { 0.0 };
        let size = vec2(room.x, (room.y - sliders - 2.0 * (line + between) - cut).max(0.0));
        (size.x >= LEAST.x && size.y >= LEAST.y).then_some(size)
    }

    /// The map, the lines beneath it and the cut.
    /// It is `width` wide, the room before the controls: a control wider than the tile does not widen the map.
    fn map(&mut self, ui: &mut Ui, width: f32, spec: &mut MapSpec) {
        if ![spec.across_range, spec.up_range, spec.range].iter().flatten().all(is_range) {
            notice(ui, Tone::Crit, "The range of this map or of its colours is no range of numbers.");
            return;
        }
        let has_places = controls::has_places(&*self.grid.source, &self.choices);
        let Some(size) = self.room(ui, width, has_places) else {
            ui.label("The map needs more room.");
            self.menus_row(ui, spec);
            return;
        };
        let marks = self.marks.unwrap_or(size - BESIDE);
        let pixels_per_point = ui.ctx().pixels_per_point();
        let pixels = |side: f32| ((side * pixels_per_point).round() as usize).max(1);
        self.ask(spec, [marks.x, marks.y].map(pixels));
        match self.now(spec, marks) {
            None => {
                ui.muted_label("Reading the grid…");
                self.menus_row(ui, spec);
                return;
            }
            Some(Err(why)) => {
                notice(ui, Tone::Crit, format!("The map can't be shown: {why}"));
                if ui.add(read_again()).clicked() {
                    self.asked = None;
                }
                self.menus_row(ui, spec);
                return;
            }
            Some(Ok(_)) => {}
        }
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        menu_tips(ui, spec);
        let Some((shown, area)) = self.show(ui, rect, spec) else {
            return;
        };
        if self.marks != Some(area.size()) {
            self.marks = Some(area.size());
            ui.ctx().request_repaint();
        }
        // the chart has its new place already
        let Some(Ok(now)) = self.now(spec, area.size()) else {
            ui.ctx().request_repaint();
            return;
        };
        self.over(ui, spec, &now, (&shown, area));
        let lies = Lies { origin: shown.response.rect.min.to_vec2(), room: rect, area };
        self.menus(ui, &lies, spec);
        if has_places {
            controls::places_line(ui, &*self.grid.source, spec, &mut self.choices);
        }
        self.lines(ui, &now, (&shown, area));
        self.pointed(ui, spec, &now, (&shown, area));
        if let Some(line) = self.line(spec) {
            self.cut.ui(ui, &self.grid, line);
        }
    }

    /// The map of `size` as this frame shows it, or why there is none; `None` before the first read has ended.
    fn now(&self, spec: &MapSpec, size: Vec2) -> Option<Result<Map, String>> {
        if let Some(why) = self.failed.as_ref().filter(|_| !self.reading.is_reading()) {
            return Some(Err(why.clone()));
        }
        let read = self.read.as_ref()?;
        let size = Size { width: f64::from(size.x), height: f64::from(size.y) };
        Some(read.placed(spec, self.colours(spec), size).map_err(|why| shown(&why)))
    }

    /// Shows the chart in `rect`, and gives `spec` the part that a person moved it to. Tells where the cells lie.
    fn show(&mut self, ui: &mut Ui, rect: Rect, spec: &mut MapSpec) -> Option<(ChartResponse, Rect)> {
        self.make_name_room();
        let read = self.read.as_ref()?;
        let theme = if ui.visuals().dark_mode {
            ColourMap::Magma
        } else {
            ColourMap::RedPurple
        };
        let colours = self.choices.colours.unwrap_or(theme);
        if self.colours != Some(colours) {
            self.view.set_heat(Some(chart::heat(colours)));
            self.colours = Some(colours);
        }
        let is_own = read.has_axes_of(spec);
        let of = if is_own { &*spec } else { &read.spec };
        let mut view = self.view.view().clone();
        view.show_whole();
        for (side, range) in [(AxisSide::Across, of.across_range), (AxisSide::Up, of.up_range)] {
            view.show(&read.chart, 0, side, range.and_then(|range| Span::new(range.lo, range.hi)));
        }
        self.view.set_view(view);
        self.view.set_name(format!("Map of {}", words::quantity(&*self.grid.source, of.shown)));
        let keys = input_map(ui.ctx());
        self.view.set_wheel_keys(keys.wheel, keys.strips);
        self.view.set_wheel_moves_up(of.up_range.is_some());

        let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("map"));
        let shown =
            sw_panels::puck::chart(&mut child, &mut self.view, |ui, view| view.show_dressed(ui, &read.chart, &mut chart::Told(read)));
        let origin = shown.response.rect.min.to_vec2();
        let area = self.view.scene().panes().first()?.rect;
        let area = Rect::from_min_max(area.min.into(), area.max.into()).translate(origin);
        chart::colours_told(ui, (self.view.scene(), origin), &read.laid, read.spec.fit);
        let cells = ui.interact(area, ui.scope_id().with("map-cells"), Sense::hover());
        cells.widget_info(|| WidgetInfo::labeled(Role::Unknown, true, "Cells"));
        if is_own && shown.has_moved {
            let part = |side| self.view.view().part(&read.chart, 0, side).and_then(|part| ValueRange::new(part.lo(), part.hi()));
            (spec.across_range, spec.up_range) = (part(AxisSide::Across), part(AxisSide::Up));
        }
        if let Some(boxed) = shown.boxed.as_ref().filter(|_| is_own) {
            zoom_to(spec, boxed, read.whole);
        }
        Some((shown, area))
    }

    /// Draws the cut over the map.
    fn over(&self, ui: &Ui, spec: &MapSpec, now: &Map, (_, area): (&ChartResponse, Rect)) {
        let Some(place) = self.choices.cut.filter(|_| self.read.as_ref().is_some_and(|read| read.has_axes_of(spec))) else {
            return;
        };
        let (along, axis) = match self.choices.cut_along {
            Way::Across => (&now.up, &spec.up),
            Way::Up => (&now.across, &spec.across),
        };
        let value = axis_of(&*self.grid.source, axis).and_then(|axis| axis.at(place));
        let Some(at) = value.and_then(|value| along.values.px(value)) else {
            return;
        };
        let line = match self.choices.cut_along {
            Way::Across => {
                let y = area.bottom() - at as f32;
                [pos2(area.left(), y), pos2(area.right(), y)]
            }
            Way::Up => {
                let x = area.left() + at as f32;
                [pos2(x, area.top()), pos2(x, area.bottom())]
            }
        };
        let t = Tokens::of_ui(ui);
        let inside = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
        // a line in the ground's colour under it: it is seen on every colour of the map
        inside.line_segment(line, Stroke::new(t.stroke.medium + 2.0 * t.stroke.thin, t.colors.bg));
        inside.line_segment(line, Stroke::new(t.stroke.medium, t.colors.accent));
    }

    /// The two lines beneath the map: how many cells are missing, and the cell under the pointer or read by the keys.
    fn lines(&self, ui: &mut Ui, now: &Map, (shown, area): (&ChartResponse, Rect)) {
        let mut cells = words::cells(now);
        if self.reading.is_reading() {
            cells.push_str(" Reading…");
        }
        ui.add(Label::new(cells).truncate());
        let by_keys = || shown.reading.map(|hit| on_screen(&shown.response, &hit));
        let at = shown.response.hover_pos().or_else(by_keys);
        let pointed = at.filter(|at| area.contains(*at)).and_then(|at| {
            let read = self.read.as_ref()?;
            Some(words::cell(now, &now.at(place_in(area, at))?, (&read.spec.across, &read.spec.up)))
        });
        match pointed {
            Some(cell) => ui.add(Label::new(cell).truncate()),
            None => ui.add(Label::new(egui::RichText::new(hint(ui.ctx())).weak()).truncate()),
        };
    }

    /// Cuts where a person clicks; a double-click shows all and cuts nothing.
    fn pointed(&mut self, ui: &Ui, spec: &MapSpec, now: &Map, (shown, area): (&ChartResponse, Rect)) {
        if !self.read.as_ref().is_some_and(|read| read.has_axes_of(spec)) {
            self.click = None;
            return;
        }
        let response = &shown.response;
        if response.double_clicked() || response.triple_clicked() {
            self.click = None;
        } else {
            let by_pointer = response.interact_pointer_pos().filter(|_| response.clicked());
            let by_keys = || shown.clicked.map(|hit| on_screen(response, &hit));
            let at = by_pointer.or_else(by_keys).filter(|at| area.contains(*at));
            if let Some(at) = at {
                self.click = self.clicked(ui, spec, now, place_in(area, at));
            }
        }
        self.cut_after_click(ui);
    }

    /// The click of this frame at `at`, and the place it cuts at.
    fn clicked(&self, ui: &Ui, spec: &MapSpec, now: &Map, at: Place) -> Option<Click> {
        let cell = now.at(at)?;
        let grid = &*self.grid.source;
        let place = match self.choices.cut_along {
            Way::Across => nearest(axis_of(grid, &spec.up)?, &now.up, &cell.up, now.size.height - at.y),
            Way::Up => nearest(axis_of(grid, &spec.across)?, &now.across, &cell.across, at.x),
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

/// Where the mark of `hit` is on the screen.
fn on_screen(response: &Response, hit: &Hit) -> Pos2 {
    response.rect.min + Vec2::from(hit.at)
}

/// The place in `area` of the point `at` of the screen.
fn place_in(area: Rect, at: Pos2) -> Place {
    Place {
        x: f64::from(at.x - area.left()),
        y: f64::from(at.y - area.top()),
    }
}

/// Lets `spec` show what a person drew a box round, as far as the map has it.
fn zoom_to(spec: &mut MapSpec, boxed: &Boxed, whole: (ValueRange, ValueRange)) {
    let part = |[a, b]: [f64; 2], whole: ValueRange| {
        let (lo, hi) = (a.min(b).max(whole.lo), a.max(b).min(whole.hi));
        ValueRange::new(lo, hi).filter(|range| range.lo < range.hi)
    };
    if let Some((across, up)) = part(boxed.x, whole.0).zip(part(boxed.y, whole.1)) {
        (spec.across_range, spec.up_range) = (Some(across), Some(up));
    }
}
