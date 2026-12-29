//! The menus and the sliders over a map.

use super::{Choices, Way, axis_of, words};
use crate::rows;
use egui::{Button, FontSelection, Popup, ScrollArea, Slider, TextWrapMode, Ui, WidgetInfo, WidgetType};
use eventfull_dataset::{Axis, GridSource, Parts, PlaceIndex};
use eventfull_dataset_view::{BlockShown, ColourFit, Fraction, HeldPlace, MapSpec, Scale, Shown};
use eventfull_view::heatmap::ColourMap;
use sw_panels::shown_name;
use ve_theme::{ActionButton, Tip, UiExt as _};

/// The share of the cells left out at each end of the colours without outliers.
const OUTLIERS: f64 = 0.02;

/// The most rows of sliders that show at once.
const SLIDER_ROWS: f32 = 3.0;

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

/// A button named `name` that says `text` and opens a menu; `off` says why it can't be opened now. One that has no room
/// in its line goes to the next: a combo box would not.
pub(crate) fn opens<R>(
    ui: &mut Ui,
    names: (&str, &str),
    text: &str,
    off: Option<&'static str>,
    menu: impl FnOnce(&mut Ui) -> Option<R>,
) -> Option<R> {
    let height_points = ui.spacing().combo_height;
    opens_to(ui, names, (text, off), height_points, menu)
}

/// As [opens], with a menu up to `height_points` high before it scrolls.
pub(crate) fn opens_to<R>(
    ui: &mut Ui,
    (name, about): (&str, &str),
    (text, off): (&str, Option<&'static str>),
    height_points: f32,
    menu: impl FnOnce(&mut Ui) -> Option<R>,
) -> Option<R> {
    let button = Button::new(format!("{name}: {text}"));
    let button = ui.add_enabled(off.is_none(), button);
    button.widget_info(|| {
        let mut info = WidgetInfo::labeled(WidgetType::Button, off.is_none(), name);
        info.current_text_value = Some(text.to_owned());
        info
    });
    let chosen = Popup::menu(&button).show(|ui| {
        ScrollArea::vertical()
            .max_height(height_points)
            // also for a list that came after the menu opened, which is as high as what it had
            .min_scrolled_height(height_points)
            .show(ui, |ui| {
                ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
                menu(ui)
            })
            .inner
    });
    Tip::new(name).value(text).text(about).off_because(off).show(button);
    chosen.and_then(|chosen| chosen.inner)
}

/// A menu of `choices` alone.
fn menu<T: PartialEq + Clone>(ui: &mut Ui, names: (&str, &str), now: &T, choices: &[Choice<T>], off: Option<&'static str>) -> Option<T> {
    let text = choices.iter().find(|choice| choice.value == *now).map_or("as set", |choice| choice.text.as_str());
    opens(ui, names, text, off, |ui| entries(ui, now, choices))
}

/// A slider over the places of `axis`, with the value it stands at beside it; the place it was moved to.
fn place_slider(ui: &mut Ui, (name, about): (&str, &str), axis: &Axis, now: PlaceIndex) -> Option<PlaceIndex> {
    let last = axis.count().saturating_sub(1);
    let mut place = now.get().min(last);
    let value = axis.at(PlaceIndex::new(place)).unwrap_or(f64::NAN);
    let value = words::with_unit(&words::number(value), axis.unit());
    // a slider does not go to the next line by itself
    let font = FontSelection::Default.resolve(ui.style());
    let written = |text: &str| rows::text_width(ui, text, font.clone());
    let spacing = ui.spacing();
    let width = spacing.slider_width + written(name) + written(&value) + 3.0 * spacing.item_spacing.x;
    rows::make_room(ui, width);
    let slider = Slider::new(&mut place, 0..=last).step_by(1.0).show_value(false).text(name);
    let slider = ui.add_enabled(last > 0, slider);
    let changed = slider.changed();
    let off = (last == 0).then_some("This axis has one place.");
    Tip::new(name).value(value.as_str()).text(about).off_because(off).show(slider);
    ui.muted_label(value);
    changed.then(|| PlaceIndex::new(place))
}

/// The controls of a map of `grid`, which change `spec` and `choices`. `merged` is whether a cell drawn is several.
pub(super) fn ui(ui: &mut Ui, grid: &dyn GridSource, spec: &mut MapSpec, choices: &mut Choices, merged: bool) {
    ui.horizontal_wrapped(|ui| {
        axes(ui, grid, spec, choices);
        numbers(ui, grid, spec, choices, merged);
        let lines = ui.add(Button::new("Contour lines").selected(choices.has_lines));
        let does = "Lines through the places of equal value, each with its number.";
        if Tip::new("Contour lines").text(does).show(lines).clicked() {
            choices.has_lines = !choices.has_lines;
        }
        cut_choice(ui, spec, choices);
        let zoomed = spec.across_range.is_some() || spec.up_range.is_some();
        let all = ActionButton::new("Show all", "Shows the whole map again, as a double-click on it does.");
        if ui.add(all.disabled_because((!zoomed).then_some("The whole map is shown."))).clicked() {
            (spec.across_range, spec.up_range) = (None, None);
        }
    });
    // a grid may have dozens of axes: their sliders scroll, so that the map keeps its room
    let height = SLIDER_ROWS * (ui.spacing().interact_size.y + ui.spacing().item_spacing.y);
    let sliders = ScrollArea::vertical().id_salt("map-sliders").max_height(height);
    sliders.show(ui, |ui| ui.horizontal_wrapped(|ui| places(ui, grid, spec, choices)));
}

/// What a menu of an axis changes.
enum AxisChange {
    Name(String),
    Scale(Scale),
}

/// Which axis lies which way, and its scale.
fn axes(ui: &mut Ui, grid: &dyn GridSource, spec: &mut MapSpec, choices: &mut Choices) {
    let about = "Draws this axis here. If it is drawn the other way now, the two change places.";
    let name = |axis: &Axis| Choice::new(axis.name().to_owned(), shown_name(axis.name()), about);
    let names: Vec<_> = grid.axes().iter().map(name).collect();
    for (way, menu_name) in [(Way::Across, "Across"), (Way::Up, "Up")] {
        let (now, scale) = match way {
            Way::Across => (&spec.across, spec.across_scale),
            Way::Up => (&spec.up, spec.up_scale),
        };
        let mut log = Choice::new(Scale::Log, "Log", "Equal ratios are equally far apart.");
        let above_zero = axis_of(grid, now).is_none_or(is_above_zero);
        log.off = (!above_zero).then_some("A log scale has no place for 0 and below, and this axis has such places.");
        let scales = [Choice::new(Scale::Linear, "Linear", "Equal steps are equally far apart."), log];
        let about = "The axis of the grid that is drawn this way, and its scale. Each other axis has a slider.";
        let change = opens(ui, (menu_name, about), &shown_name(now), None, |ui| {
            let name = entries(ui, now, &names).map(AxisChange::Name);
            ui.separator();
            let scale = entries(ui, &scale, &scales).map(AxisChange::Scale);
            name.or(scale)
        });
        match (change, way) {
            (None, _) => {}
            (Some(AxisChange::Scale(scale)), Way::Across) => (spec.across_scale, spec.across_range) = (scale, None),
            (Some(AxisChange::Scale(scale)), Way::Up) => (spec.up_scale, spec.up_range) = (scale, None),
            (Some(AxisChange::Name(name)), way) => {
                draw_axis(spec, way, name);
                choices.cut = None;
            }
        }
    }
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

/// Which number is shown, and its colours.
fn numbers(ui: &mut Ui, grid: &dyn GridSource, spec: &mut MapSpec, choices: &mut Choices, merged: bool) {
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

/// Which way a cut goes, and whether there is one.
fn cut_choice(ui: &mut Ui, spec: &MapSpec, choices: &mut Choices) {
    let ways = [
        Choice::new(Way::Across, shown_name(&spec.across), "A click cuts across the map."),
        Choice::new(Way::Up, shown_name(&spec.up), "A click cuts upwards through the map."),
    ];
    let about = "The axis a cut runs along. Its cells are plotted beneath the map.";
    if let Some(way) = menu(ui, ("Cut along", about), &choices.cut_along, &ways, None) {
        choices.cut_along = way;
        choices.cut = choices.cut.map(|_| PlaceIndex::new(0));
    }
    let button = if choices.cut.is_some() {
        ActionButton::new("Close cut", "Removes the cut and its plot.")
    } else {
        ActionButton::new("Cut", "Cuts through the map at the first place. A click on the map cuts there.")
    };
    if ui.add(button).clicked() {
        choices.cut = if choices.cut.is_some() { None } else { Some(PlaceIndex::new(0)) };
    }
}

/// A slider for each axis that is not drawn, and one for the place of the cut.
fn places(ui: &mut Ui, grid: &dyn GridSource, spec: &mut MapSpec, choices: &mut Choices) {
    for axis in grid.axes().iter().filter(|axis| axis.name() != spec.across && axis.name() != spec.up) {
        let held = spec.at.iter().position(|held| held.axis == axis.name());
        let now = held.and_then(|held| spec.at.get(held)).map_or(PlaceIndex::new(0), |held| held.place);
        let about = "The place along this axis that the map is at.";
        if let Some(place) = place_slider(ui, (&shown_name(axis.name()), about), axis, now) {
            spec.at.retain(|held| held.axis != axis.name());
            spec.at.push(HeldPlace { axis: axis.name().to_owned(), place });
        }
    }
    let other = match choices.cut_along {
        Way::Across => &spec.up,
        Way::Up => &spec.across,
    };
    if let Some((now, axis)) = choices.cut.zip(axis_of(grid, other)) {
        let name = format!("Cut at {}", shown_name(axis.name()));
        if let Some(place) = place_slider(ui, (&name, "Where the cut goes through the map."), axis, now) {
            choices.cut = Some(place);
        }
    }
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
