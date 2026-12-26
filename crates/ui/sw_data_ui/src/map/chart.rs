//! What was read of a map as a chart of [ve_chart]: its cells in colours, its lines of equal value.

use super::{Read, axis_of, words};
use egui::{CornerRadius, Painter, Pos2, Rect, Sense, Ui, WidgetInfo, WidgetType};
use eventfull_dataset::{GridSource, Unit};
use eventfull_dataset_view::{BlockShown, ColourFit, Map, MapAxis, MapCell, MapSpec, Scale, ValueRange};
use eventfull_view::heatmap::ColourMap;
use ve_chart::{Axis, Cells, Chart, Contours, Form, Hit, Kept, Layer, Look, Mark, Pane, Part, Rgb, Role, Span, Xy};
use ve_chart_ui::{Card, Dress};
use ve_theme::{Tip, Tokens, paint_disabled_hatch};

/// The steps the colours are taken in: more than a screen tells apart.
const STEPS: usize = 256;
/// About how many lines of equal value there are.
const LEVELS: f64 = 8.0;

/// The chart of `laid`, read for `spec`, its axes over `whole`; with lines of equal value where `has_lines`.
pub(super) fn chart_of(
    grid: &dyn GridSource,
    (spec, laid): (&MapSpec, &Map),
    whole: (ValueRange, ValueRange),
    has_lines: bool,
) -> Result<Chart, String> {
    let axis = |name: &str, laid: &MapAxis, scale, whole: ValueRange| {
        let axis = Axis::new(sw_panels::shown_name(name), unit(&laid.unit)).scale(scale_of(scale));
        match Span::new(whole.lo, whole.hi) {
            Some(span) => axis.over(span),
            None => axis,
        }
    };
    debug_assert!(axis_of(grid, &spec.across).is_some(), "a map was read along an axis of its grid");
    let across = axis(&spec.across, &laid.across, spec.across_scale, whole.0);
    let up = axis(&spec.up, &laid.up, spec.up_scale, whole.1);
    let title = words::quantity(grid, spec.shown);
    let mut layers = Vec::new();
    if let Some(cells) = cells_of(laid, &title)? {
        let lines = has_lines.then(|| Contours::new(&cells, &levels(laid.range)));
        layers.push(Layer::new(title.clone(), Mark::Cells { cells, written: false }, Look::series(0).unnamed()));
        if let Some(lines) = lines {
            layers.push(Layer::new(title, Mark::Contours(lines), Look::role(Role::Outline).width(1.0).unnamed()));
        }
    }
    Ok(Chart::new([Pane::new(Xy::new(across, up), layers)]))
}

/// The cells of `laid` between edges in values; none where no cell has a colour.
fn cells_of(laid: &Map, title: &str) -> Result<Option<Cells>, String> {
    let Some(range) = laid.range.filter(|_| !laid.across.cells.is_empty() && !laid.up.cells.is_empty()) else {
        return Ok(None);
    };
    let edges = |axis: &MapAxis| axis.edges.iter().map(|at| axis.values.value(*at)).collect::<Vec<_>>();
    // an infinite cell has the colour of that end, a missing one none
    let numbers = laid.numbers().iter().map(|v| if v.is_infinite() { v.clamp(range.lo, range.hi) } else { *v });
    let heat = Axis::new(title, unit(&laid.unit)).over(colours_over(range).ok_or("the colours have no range")?);
    let cells = Cells::new(edges(&laid.across), edges(&laid.up), numbers.collect(), heat).map_err(|why| why.to_string())?;
    Ok(Some(match laid.block {
        BlockShown::Greatest => cells,
        BlockShown::Least => cells.keeping(Kept::Lowest),
    }))
}

/// The numbers at the ends of the colours. One number alone has the middle colour.
fn colours_over(range: ValueRange) -> Option<Span> {
    if range.lo < range.hi {
        return Span::new(range.lo, range.hi);
    }
    let half = (range.lo.abs() * 0.1).max(0.5);
    Span::new(range.lo - half, range.lo + half)
}

/// The values of the lines: steps of 1, 2 or 5 within `range`.
fn levels(range: Option<ValueRange>) -> Vec<f64> {
    let Some(range) = range.filter(|range| range.lo < range.hi && (range.hi - range.lo).is_finite()) else {
        return Vec::new();
    };
    let rough = (range.hi - range.lo) / LEVELS;
    let ten = 10f64.powi(rough.log10().floor() as i32);
    let step = [1.0, 2.0, 5.0, 10.0].into_iter().map(|by| by * ten).find(|step| *step >= rough).unwrap_or(rough);
    let first = (range.lo / step).floor() + 1.0;
    let levels = (0..=LEVELS as u32).map(|at| (first + f64::from(at)) * step);
    levels.take_while(|level| *level < range.hi).collect()
}

fn unit(unit: &Unit) -> ve_chart::Unit {
    ve_chart::Unit::new(sw_panels::shown_name(unit.symbol()))
}

fn scale_of(scale: Scale) -> ve_chart::Scale {
    match scale {
        Scale::Linear => ve_chart::Scale::Linear,
        Scale::Log => ve_chart::Scale::Log,
    }
}

/// The colours of `map` as a chart takes them.
pub(super) fn heat(map: ColourMap) -> Vec<Rgb> {
    let last = (STEPS - 1) as f64;
    (0..STEPS).filter_map(|step| map.colour(step as f64 / last)).collect()
}

/// Names the bar of colours of `scene`, which begins at `origin`, for a screen reader, and says in its card how its ends
/// were found.
pub(super) fn colours_told(ui: &Ui, (scene, origin): (&ve_chart::Scene, egui::Vec2), laid: &Map, fit: ColourFit) {
    let bar = scene.shapes().iter().find_map(|shape| match &shape.form {
        Form::Raster { rect, .. } if shape.part == Part::Frame => Some(*rect),
        _ => None,
    });
    let Some((bar, range)) = bar.zip(laid.range) else {
        return;
    };
    let bar = Rect::from_min_max(bar.min.into(), bar.max.into()).translate(origin);
    let ends = words::span((range.lo, range.hi), &laid.unit);
    let response = ui.interact(bar, ui.id().with("map-scale"), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Image, true, format!("Colours: {ends}")));
    let about = match fit {
        ColourFit::All => "From the least number of the map to the greatest.".to_owned(),
        ColourFit::Quantiles { low, high } => {
            let percent = |share: f64| words::number((share * 1e4).round() / 1e2);
            format!(
                "{} % of the cells lie below, {} % above. They have the colour of that end.",
                percent(low.get()),
                percent(1.0 - high.get())
            )
        }
    };
    Tip::new("Colours").value(ends).text(about).show(response);
}

/// What a map adds to its chart: the card of a cell, and the hatch where cells are missing.
pub(super) struct Told<'a>(pub(super) &'a Read);

impl Dress for Told<'_> {
    fn card(&mut self, hit: &Hit, card: &mut Card) {
        let laid = &self.0.laid;
        let Some(cell) = hit.row.filter(|_| hit.layer == 0).and_then(|row| cell_of(laid, row)) else {
            return;
        };
        card.value = words::value(laid, &cell);
        let spec = &self.0.spec;
        card.rows = vec![
            (sw_panels::shown_name(&spec.across), words::span(cell.across.values, &laid.across.unit)),
            (sw_panels::shown_name(&spec.up), words::span(cell.up.values, &laid.up.unit)),
        ];
        card.click = Some("A click cuts through the map here".to_owned());
    }

    fn under(&mut self, painter: &Painter, scene: &ve_chart::Scene, origin: Pos2) {
        let Some(pane) = scene.panes().first().filter(|_| self.0.laid.missing.get() > 0) else {
            return;
        };
        // a missing cell has no colour, so the hatch shows there alone
        let (across, up) = (&self.0.laid.across.values.range, &self.0.laid.up.values.range);
        let ends = [[across.lo, up.hi], [across.hi, up.lo]].map(|[x, y]| pane.place.px(ve_chart::Side::Left, [x, y]));
        let [Some(from), Some(to)] = ends else { return };
        let read = Rect::from_min_max(from.map(|v| v as f32).into(), to.map(|v| v as f32).into());
        let area = Rect::from_min_max(pane.rect.min.into(), pane.rect.max.into());
        let hatched = area.intersect(read).translate(origin.to_vec2());
        paint_disabled_hatch(painter, &Tokens::of(painter.ctx(), painter.ctx().theme()), hatched, CornerRadius::ZERO, &[]);
    }
}

/// The cell `at` of `laid`, counted row by row from the lowest.
fn cell_of(laid: &Map, at: usize) -> Option<MapCell> {
    let columns = laid.across.cells.len();
    let ends = (*laid.least.get(at)?, *laid.greatest.get(at)?);
    Some(MapCell {
        across: *laid.across.cells.get(at.checked_rem(columns)?)?,
        up: *laid.up.cells.get(at.checked_div(columns)?)?,
        value: laid.numbers().get(at).copied().filter(|v| !v.is_nan()),
        ends: Some(ends).filter(|(least, greatest)| least.is_finite() && greatest.is_finite()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_dataset::{Conditions, MemoryGrid, Quantity};
    use eventfull_dataset_view::Size;

    /// `cells` in rows of the places `across`, upwards at 0, 1, 2.
    fn laid(across: &[f64], cells: Vec<f64>) -> Map {
        let rows = u32::try_from(cells.len() / across.len()).expect("a few rows");
        let axes = [
            eventfull_dataset::Axis::regular("up", "", 0.0, 1.0, rows).expect("an even axis"),
            eventfull_dataset::Axis::listed("across", "", across).expect("a rising axis"),
        ];
        let quantity = Quantity { name: "level".into(), unit: Unit::none() };
        let grid = MemoryGrid::new(axes.into(), quantity, Conditions::default(), cells).expect("a cell each");
        let size = Size { width: 100.0, height: 20.0 };
        Map::layout(&grid, &MapSpec::first(&grid).expect("two axes"), size).expect("laid out")
    }

    fn cells(laid: &Map) -> Cells {
        cells_of(laid, "level").expect("cells").expect("one has a colour")
    }

    #[test]
    fn a_cell_has_its_true_width_and_a_missing_one_no_value() {
        let cells = cells(&laid(&[0.0, 1.0, 4.0], vec![1.0, 2.0, 3.0, 4.0, f64::NAN, 6.0]));
        let [x, _] = cells.edges();
        for (at, edge) in [-0.5, 0.5, 2.5, 5.5].into_iter().enumerate() {
            let is = x.get(at).expect("an edge");
            assert!((is - edge).abs() < 1e-9, "edge {at}: {is}");
        }
        assert_eq!((cells.value(0, 0), cells.value(2, 1)), (1.0, 6.0), "the lowest row first");
        assert!(cells.value(1, 1).is_nan());
    }

    #[test]
    fn cells_of_one_number_and_infinite_ones_have_a_colour() {
        let one = cells(&laid(&[0.0, 1.0], vec![5.0, 5.0]));
        let (_, span) = one.heat();
        assert!((span.lo().midpoint(span.hi()) - 5.0).abs() < 1e-9 && span.lo() < span.hi());
        let endless = cells(&laid(&[0.0, 1.0, 2.0], vec![1.0, 2.0, f64::INFINITY]));
        assert_eq!(endless.value(2, 0), 2.0, "the colour of the upper end");
        assert!(cells_of(&laid(&[0.0, 1.0], vec![f64::NAN; 2]), "level").expect("read").is_none());
    }

    #[test]
    fn the_lines_are_at_round_values_within_the_numbers() {
        assert_eq!(levels(ValueRange::new(0.0, 80.0)), [10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0]);
        assert_eq!(levels(ValueRange::new(5.0, 5.0)), [0.0; 0]);
        let few = levels(ValueRange::new(-1.0, 1.0));
        assert_eq!(few, [-0.5, 0.0, 0.5]);
    }
}
