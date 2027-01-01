//! The buttons over a map, the menus at its axes and its colours, and the sliders under it.

use super::{Choices, Way, axis_of, words};
use crate::controls::{Act, Fold, Group, Item, Level, Tool, picture};
use crate::plot::{add_curve, heights, view_group};
use crate::rows;
use egui::{Button, Context, Role, ScrollArea, Slider, TextWrapMode, Ui, WidgetInfo};
use eventfull_dataset::{Axis, GridSource, Parts, PlaceIndex};
use eventfull_dataset_view::{BlockShown, ColourFit, Fraction, HeldPlace, MapSpec, Scale, Shown};
use eventfull_view::heatmap::ColourMap;
use sw_panels::shown_name;
use ve_theme::{Tip, UiExt as _};

/// The share of the cells left out at each end of the colours without outliers.
const OUTLIERS: f64 = 0.02;

/// The shortest a slider gets before the line of them scrolls, in points.
const SLIDER_LEAST: f32 = 40.0;

/// One entry of a menu.
struct Choice<T> {
    value: T,
    text: String,
    about: &'static str,
    /// Why it can't be chosen now
    off: Option<&'static str>,
}

impl<T> Choice<T> {
    fn new(value: T, text: impl Into<String>, about: &'static str) -> Self {
        Self { value, text: text.into(), about, off: None }
    }
}

/// The entries of a menu. The one clicked in this frame, if it is another one than `now`.
fn entries<T: PartialEq + Clone>(ui: &mut Ui, now: &T, choices: &[Choice<T>]) -> Option<T> {
    let mut chosen = None;
    for choice in choices {
        let entry = Button::selectable(choice.value == *now, choice.text.as_str());
        let entry = ui.add_enabled(choice.off.is_none(), entry);
        let entry = Tip::new(choice.text.as_str()).text(choice.about).off_because(choice.off).show(entry);
        if entry.clicked() {
            chosen = Some(choice.value.clone());
        }
    }
    chosen.filter(|chosen| chosen != now)
}

/// The button of a menu of `choices` alone, also in another menu; the one chosen.
fn menu<T: PartialEq + Clone>(ui: &mut Ui, names: (&str, &str), now: &T, choices: &[Choice<T>], off: Option<&'static str>) -> Option<T> {
    let (name, about) = names;
    let text = choices.iter().find(|choice| choice.value == *now).map_or("as set", |choice| choice.text.as_str());
    let mut chosen = None;
    let button = ui.add_enabled_ui(off.is_none(), |ui| {
        ui.menu_button(format!("{name}: {text}"), |ui| chosen = entries(ui, now, choices)).response
    });
    let button = button.inner;
    button.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Button, off.is_none(), name);
        info.current_text_value = Some(text.to_owned());
        info
    });
    Tip::new(name).value(text).text(about).off_because(off).show(button);
    chosen
}

/// A slider over the places of `axis`, with the value it stands at beside it; the place it was moved to.
fn place_slider(ui: &mut Ui, slid: &Slid<'_>) -> Option<PlaceIndex> {
    let (name, about, axis) = (slid.name.as_str(), slid.about, slid.axis);
    let last = axis.count().saturating_sub(1);
    let mut place = slid.now.get().min(last);
    let value = value_at(axis, PlaceIndex::new(place));
    let slider = Slider::new(&mut place, 0..=last).step_by(1.0).show_value(false).text(name);
    let slider = ui.add_enabled(last > 0, slider);
    let changed = slider.changed();
    let off = (last == 0).then_some("This axis has one place.");
    Tip::new(name).value(value.as_str()).text(about).off_because(off).show(slider);
    ui.muted_label(value);
    changed.then(|| PlaceIndex::new(place))
}

/// The groups of the bar over a map of `spec`.
pub(super) fn groups(ctx: &Context, spec: &MapSpec, choices: &Choices) -> Vec<Group> {
    let kind = Item::new((Tool::Kind, Act::Menu), picture::CHART, "Chart", crate::kind::ABOUT).text("Map");
    let steps = Item::new((Tool::Steps, Act::Menu), picture::STEPS, "Steps", "Opens the steps of every module in use.").text("Steps");
    let chart = vec![
        kind.off_because(Some("a grid shows as a map.")),
        steps.off_because(Some("steps run on tables, and this is a grid.")),
    ];
    let does = "Lines through the places of equal value, each with its number.";
    let contours = Item::new((Tool::Contours, Act::Toggle(choices.has_lines)), picture::CONTOURS, "Contour lines", does);
    let (name, does) = if choices.cut.is_some() {
        ("Close cut", "Removes the cut and its plot.")
    } else {
        ("Cut", "Cuts through the map at the first place. A click on the map cuts there.")
    };
    let cut = Item::new((Tool::Cut, Act::Toggle(choices.cut.is_some())), picture::CUT, name, does);
    let along = match choices.cut_along {
        Way::Across => &spec.across,
        Way::Up => &spec.up,
    };
    let does = "The axis a cut runs along. Its cells are plotted beneath the map.";
    let along = Item::new((Tool::CutAlong, Act::Menu), picture::CUT_ALONG, "Cut along", does).text(shown_name(along));
    let fold = Fold {
        name: "Lines and cut",
        picture: picture::CUT,
        about: "Opens the contour lines, the cut, and the axis it runs along.",
        from: Level::Case,
    };
    let map = || Some("a map has no curves.".to_owned());
    let is_whole = spec.across_range.is_none() && spec.up_range.is_none();
    let fit = is_whole.then(|| "the whole map is shown. Zoom or pan first.".to_owned());
    vec![
        Group::new("chart", chart),
        Group::new("map", vec![contours, cut, along]).folds(fold),
        add_curve(map()),
        heights([map(), map(), map()]),
        view_group(ctx, fit, Some("the cells of a map cover them.".to_owned())),
    ]
}

/// Does what the button of `tool` says.
pub(super) const fn pick(tool: Tool, spec: &mut MapSpec, choices: &mut Choices) {
    match tool {
        Tool::Contours => choices.has_lines = !choices.has_lines,
        Tool::Cut => choices.cut = if choices.cut.is_some() { None } else { Some(PlaceIndex::new(0)) },
        Tool::FitAll => (spec.across_range, spec.up_range) = (None, None),
        _ => {}
    }
}

/// What a menu of an axis changes.
enum AxisChange {
    Name(String),
    Scale(Scale),
}

/// What the menu of the axis that lies `way` is called, and what it is for.
pub(super) const fn axis_names(way: Way) -> (&'static str, &'static str) {
    let about = "The axis of the grid that is drawn this way, and its scale. Each other axis has a slider.";
    match way {
        Way::Across => ("Across", about),
        Way::Up => ("Up", about),
    }
}

/// What the menu of the axis that lies `way` holds: the axes of the grid, and the scale.
pub(super) fn axis_menu(ui: &mut Ui, grid: &dyn GridSource, way: Way, (spec, choices): (&mut MapSpec, &mut Choices)) {
    let about = "Draws this axis here. If it is drawn the other way now, the two change places.";
    let name = |axis: &Axis| Choice::new(axis.name().to_owned(), shown_name(axis.name()), about);
    let names: Vec<_> = grid.axes().iter().map(name).collect();
    let (now, scale) = match way {
        Way::Across => (&spec.across, spec.across_scale),
        Way::Up => (&spec.up, spec.up_scale),
    };
    let mut log = Choice::new(Scale::Log, "Log", "Equal ratios are equally far apart.");
    let above_zero = axis_of(grid, now).is_none_or(is_above_zero);
    log.off = (!above_zero).then_some("A log scale has no place for 0 and below, and this axis has such places.");
    let scales = [Choice::new(Scale::Linear, "Linear", "Equal steps are equally far apart."), log];
    let height_points = ui.spacing().combo_height;
    let list = ScrollArea::vertical().max_height(height_points).min_scrolled_height(height_points);
    let change = list.show(ui, |ui| {
        ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
        let name = entries(ui, now, &names).map(AxisChange::Name);
        ui.separator();
        name.or(entries(ui, &scale, &scales).map(AxisChange::Scale))
    });
    match (change.inner, way) {
        (None, _) => {}
        (Some(AxisChange::Scale(scale)), Way::Across) => (spec.across_scale, spec.across_range) = (scale, None),
        (Some(AxisChange::Scale(scale)), Way::Up) => (spec.up_scale, spec.up_range) = (scale, None),
        (Some(AxisChange::Name(name)), way) => {
            draw_axis(spec, way, name);
            choices.cut = None;
        }
    }
}

/// The menus that a map has at its axes and at its colours, in a row: for while there is no map.
pub(super) fn row(ui: &mut Ui, grid: &dyn GridSource, (spec, choices): (&mut MapSpec, &mut Choices), merged: bool) {
    ui.horizontal_wrapped(|ui| {
        for way in [Way::Across, Way::Up] {
            let (name, about) = axis_names(way);
            let now = shown_name(if way == Way::Across { &spec.across } else { &spec.up });
            let button = ui.menu_button(format!("{name}: {now}"), |ui| axis_menu(ui, grid, way, (&mut *spec, &mut *choices)));
            button.response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
            Tip::new(name).value(now.as_str()).text(about).show(button.response);
        }
        numbers(ui, grid, spec, choices, merged);
    });
}

/// Whether there is a slider under the map: for an axis that is not drawn, or for a cut.
pub(super) fn has_places(grid: &dyn GridSource, choices: &Choices) -> bool {
    grid.axes().len() > 2 || choices.cut.is_some()
}

/// The line of the sliders under the map, shorter where there are many. A grid may have dozens of axes: then it scrolls, so that
/// the map keeps its room.
pub(super) fn places_line(ui: &mut Ui, grid: &dyn GridSource, spec: &mut MapSpec, choices: &mut Choices) {
    let sliders = ScrollArea::horizontal().id_salt("map-sliders").auto_shrink([false, true]);
    let all = slid(grid, spec, choices);
    let width = slider_width(ui, &all, ui.available_width());
    let draw = |ui: &mut Ui| {
        ui.spacing_mut().slider_width = width;
        for slid in all {
            match place_slider(ui, &slid) {
                None => {}
                Some(place) if slid.is_cut => choices.cut = Some(place),
                Some(place) => {
                    spec.at.retain(|held| held.axis != slid.axis.name());
                    spec.at.push(HeldPlace { axis: slid.axis.name().to_owned(), place });
                }
            }
        }
    };
    sliders.show(ui, |ui| ui.horizontal(draw));
}

/// Whether a log scale has a place for all of `axis`: its places rise or fall, so its ends say it.
fn is_above_zero(axis: &Axis) -> bool {
    let ends = [0, axis.count().saturating_sub(1)];
    ends.iter().all(|place| axis.at(PlaceIndex::new(*place)).is_some_and(|v| v > 0.0))
}

/// Draws the axis `name` along `way`; if the other way shows it now, the two change places.
fn draw_axis(spec: &mut MapSpec, way: Way, name: String) {
    let other = match way {
        Way::Across => &spec.up,
        Way::Up => &spec.across,
    };
    if *other == name {
        std::mem::swap(&mut spec.across, &mut spec.up);
        std::mem::swap(&mut spec.across_scale, &mut spec.up_scale);
        std::mem::swap(&mut spec.across_range, &mut spec.up_range);
        return;
    }
    spec.at.retain(|held| held.axis != name);
    match way {
        Way::Across => (spec.across, spec.across_scale, spec.across_range) = (name, Scale::Linear, None),
        Way::Up => (spec.up, spec.up_scale, spec.up_range) = (name, Scale::Linear, None),
    }
}

/// Which number is shown, and its colours: a menu each.
pub(super) fn numbers(ui: &mut Ui, grid: &dyn GridSource, spec: &mut MapSpec, choices: &mut Choices, merged: bool) {
    let complex = grid.parts() == Parts::Complex;
    let value = if complex { "Real part" } else { "Value" };
    let shown = [
        Choice::new(Shown::Value, value, "The number as it is kept."),
        Choice::new(Shown::Imaginary, "Imaginary part", "The imaginary part of the complex number."),
        Choice::new(Shown::Magnitude, "Magnitude", "The size of the complex number."),
        Choice::new(Shown::Phase, "Phase", "The angle of the complex number, in degrees."),
    ];
    let off = (!complex && spec.shown == Shown::Value).then_some("The cells are single numbers, not complex ones.");
    if let Some(shown) = menu(ui, ("Show", "The number of each cell that is shown."), &spec.shown, &shown, off) {
        (spec.shown, spec.range) = (shown, None);
    }
    let about = "Low numbers are dark in the dark theme and light in the light one.";
    let by_theme = Choice::new(None, "by theme", about);
    let maps = ColourMap::ALL.iter().map(|map| Choice::new(Some(*map), map.name(), map.about()));
    let maps: Vec<_> = std::iter::once(by_theme).chain(maps).collect();
    let about = "The colours from the least number to the greatest. In each of them the lightness changes one way.";
    if let Some(colours) = menu(ui, ("Colours", about), &choices.colours, &maps, None) {
        choices.colours = colours;
    }
    let fits = [
        Choice::new(ColourFit::All, "all values", "The colours reach from the least number to the greatest."),
        Choice::new(
            without_outliers(),
            "without outliers",
            "2 % of the cells at each end take the colour of that end, so a few outliers do not hide the rest.",
        ),
    ];
    let about = "Which numbers the ends of the colours are.";
    if let Some(fit) = menu(ui, ("Colour range", about), &spec.fit, &fits, None) {
        (spec.fit, spec.range) = (fit, None);
    }
    let blocks = [
        Choice::new(BlockShown::Greatest, "greatest", "A peak of one cell is seen."),
        Choice::new(BlockShown::Least, "least", "A dip of one cell is seen."),
    ];
    let off = (!merged).then_some("Every cell is wide enough to be drawn alone.");
    let about = "Which number colours a block of cells too narrow to be drawn alone.";
    if let Some(block) = menu(ui, ("Block colour", about), &spec.block, &blocks, off) {
        spec.block = block;
    }
}

/// The colours without the outliers at both ends.
fn without_outliers() -> ColourFit {
    let shares = Fraction::new(OUTLIERS).zip(Fraction::new(1.0 - OUTLIERS));
    shares.map_or(ColourFit::All, |(low, high)| ColourFit::Quantiles { low, high })
}

/// What the menu of the way of a cut holds.
pub(super) fn cut_menu(ui: &mut Ui, spec: &MapSpec, choices: &mut Choices) {
    let ways = [
        Choice::new(Way::Across, shown_name(&spec.across), "A click cuts across the map."),
        Choice::new(Way::Up, shown_name(&spec.up), "A click cuts upwards through the map."),
    ];
    if let Some(way) = entries(ui, &choices.cut_along, &ways) {
        choices.cut_along = way;
        choices.cut = choices.cut.map(|_| PlaceIndex::new(0));
    }
}

/// What a slider under the map is for.
struct Slid<'a> {
    name: String,
    about: &'static str,
    axis: &'a Axis,
    now: PlaceIndex,
    /// Whether it is the place of the cut, not of an axis that is not drawn.
    is_cut: bool,
}

/// A slider for each axis that is not drawn, and one for the place of the cut.
fn slid<'a>(grid: &'a dyn GridSource, spec: &MapSpec, choices: &Choices) -> Vec<Slid<'a>> {
    let held = grid.axes().iter().filter(|axis| axis.name() != spec.across && axis.name() != spec.up);
    let held = held.map(|axis| Slid {
        name: shown_name(axis.name()),
        about: "The place along this axis that the map is at.",
        axis,
        now: spec.at.iter().find(|held| held.axis == axis.name()).map_or(PlaceIndex::new(0), |held| held.place),
        is_cut: false,
    });
    let other = match choices.cut_along {
        Way::Across => &spec.up,
        Way::Up => &spec.across,
    };
    let cut = choices.cut.zip(axis_of(grid, other)).map(|(now, axis)| Slid {
        name: format!("Cut at {}", shown_name(axis.name())),
        about: "Where the cut goes through the map.",
        axis,
        now,
        is_cut: true,
    });
    held.chain(cut).collect()
}

/// How long each of `sliders` is so that all stand in `room` with their names and values: as the theme has it, or shorter down
/// to [SLIDER_LEAST].
fn slider_width(ui: &Ui, sliders: &[Slid<'_>], room: f32) -> f32 {
    let most = ui.spacing().slider_width;
    let gaps = 3.0 * ui.spacing().item_spacing.x;
    let written = |slid: &Slid<'_>| {
        let last = PlaceIndex::new(slid.axis.count().saturating_sub(1));
        // the widest of these, so that a slider keeps its length while it is dragged
        let values = [PlaceIndex::new(0), slid.now, last].map(|at| rows::label_text(ui, &value_at(slid.axis, at)));
        rows::label_text(ui, &slid.name) + values.into_iter().fold(0.0, f32::max) + gaps
    };
    let texts: f32 = sliders.iter().map(written).sum();
    ((room - texts) / sliders.len().max(1) as f32).floor().clamp(SLIDER_LEAST.min(most), most)
}

/// The value of `axis` at `place` with its unit.
fn value_at(axis: &Axis, place: PlaceIndex) -> String {
    words::with_unit(&words::number(axis.at(place).unwrap_or(f64::NAN)), axis.unit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_dataset_view::ValueRange;

    fn spec() -> MapSpec {
        MapSpec {
            across: "load".into(),
            up: "input".into(),
            at: vec![HeldPlace { axis: "board".into(), place: PlaceIndex::new(2) }],
            across_scale: Scale::Log,
            across_range: ValueRange::new(1.0, 2.0),
            ..MapSpec::default()
        }
    }

    #[test]
    fn an_axis_that_is_drawn_already_changes_places() {
        let mut spec = spec();
        draw_axis(&mut spec, Way::Up, "load".into());
        assert_eq!((spec.across.as_str(), spec.up.as_str()), ("input", "load"));
        assert_eq!((spec.across_scale, spec.up_scale), (Scale::Linear, Scale::Log));
        assert_eq!((spec.across_range, spec.up_range), (None, ValueRange::new(1.0, 2.0)));
    }

    #[test]
    fn an_axis_that_was_held_is_drawn_whole() {
        let mut spec = spec();
        draw_axis(&mut spec, Way::Across, "board".into());
        assert_eq!((spec.across.as_str(), spec.up.as_str()), ("board", "input"));
        assert_eq!((spec.across_scale, spec.across_range), (Scale::Linear, None));
        assert!(spec.at.is_empty(), "it has no place of its own now");
    }

    #[test]
    fn without_outliers_leaves_out_both_ends() {
        let ColourFit::Quantiles { low, high } = without_outliers() else {
            panic!("two shares")
        };
        assert_eq!((low.get(), high.get()), (0.02, 0.98));
    }
}
