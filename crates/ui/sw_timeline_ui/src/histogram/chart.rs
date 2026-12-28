//! The chart of a histogram: its bars with the mean, the spread, the percentiles and a fitted law, alone or standing on
//! the value axis of its trace.

use super::view::Marks;
use eventfull_view::histogram::{Bins, Measure, Plot, PowerLaw, Range, Scale as BinScale, Settings, TrackValues};
use ve_chart::{Axis, AxisOf, Bins as Bars, Chart, Dash, Flow, Grow, Layer, Look, Mark, Pane, Role, Rule, Scale, Series, Span, Xy};

/// The room of the bars beside a trace, as a share of the trace's.
const BARS_SHARE: f32 = 0.45;
/// How much further than the bars a log axis of heights goes, as a ratio.
const LOG_ROOM: f64 = 1.25;
/// The size of the symbols of a trace, in points.
const SYMBOL_PX: f32 = 4.0;
/// The side of the plot the fitted law is laid out in before it is drawn: any will do.
const LAYOUT: f64 = 1_000.0;

/// The mean of the values and how far they spread about it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Spread {
    pub(super) mean: f64,
    /// The standard deviation of the values.
    pub(super) deviation: f64,
}

impl Spread {
    /// Of `values`; `None` for none.
    pub(super) fn of(values: &[f64]) -> Option<Self> {
        let mut mean = 0.0;
        let mut squares = 0.0;
        let mut count = 0.0;
        // Welford's: no sum outgrows the values
        for value in values {
            count += 1.0;
            let from = value - mean;
            mean += from / count;
            squares += from * (value - mean);
        }
        (count > 0.0).then(|| Self { mean, deviation: (squares / count).sqrt() })
    }
}

/// What a chart is made of besides its values and settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Shows {
    pub(super) marks: Marks,
    /// The values selected.
    pub(super) selected: Option<Range>,
    /// The bin under the pointer.
    pub(super) pointed: Option<usize>,
    /// The bins that hold what another view points at or marks, rising.
    pub(super) lit: Vec<usize>,
    pub(super) fit: Option<PowerLaw>,
    pub(super) spread: Option<Spread>,
}

/// The chart, and where in it the bars are.
#[derive(Debug)]
pub(super) struct Drawn {
    pub(super) chart: Chart,
    /// The pane of the bars and their layer in it.
    pub(super) pane: usize,
    pub(super) bars: usize,
}

/// Builds the layers of the bars, on whichever axis their values are.
struct Builder<'a> {
    values: &'a TrackValues,
    settings: &'a Settings,
    bins: &'a Bins,
    shows: &'a Shows,
    /// Whether the values run up, beside a trace.
    up: bool,
}

/// The chart of `values` in `bins`, with its trace where one is given; `None` on axes that no chart has.
pub(super) fn chart((values, settings, bins): (&TrackValues, &Settings, &Bins), shows: &Shows, trace: Option<&Series>) -> Option<Drawn> {
    let builder = Builder { values, settings, bins, shows, up: trace.is_some() };
    let (layers, bars) = builder.layers()?;
    let heights = builder.heights()?;
    let axis = builder.axis()?;
    let Some(trace) = trace else {
        let chart = Chart::new([Pane::new(Xy::new(axis, heights), layers)]);
        return Some(Drawn { chart, pane: 0, bars });
    };
    let time = Axis::new("Time from the first event", "s");
    let left = Pane::new(Xy::new(time, axis), builder.trace(trace));
    let right = Pane::new(Xy::new(heights, AxisOf::Before), layers).share(BARS_SHARE);
    Some(Drawn {
        chart: Chart::new([left, right]).flow(Flow::Across),
        pane: 1,
        bars,
    })
}

impl Builder<'_> {
    /// The axis of the values, over every bin.
    fn axis(&self) -> Option<Axis> {
        let quantity = self.values.quantity();
        let span = Span::new(*self.bins.edges().first()?, *self.bins.edges().last()?)?;
        let scale = match self.bins.scale() {
            BinScale::Linear => Scale::Linear,
            BinScale::Log => Scale::Log,
        };
        Some(Axis::new(quantity.name(), quantity.unit().symbol()).scale(scale).over(span))
    }

    /// The axis of the heights: from 0, or on a log one from under the lowest bar.
    fn heights(&self) -> Option<Axis> {
        let axis = match self.settings.measure {
            Measure::Counts => Axis::new("Values", "").whole(),
            Measure::Ccdf => Axis::new("Share at or above", ""),
        };
        let heights = || self.bins.heights().iter().copied().filter(|height| *height > 0.0);
        let most = heights().fold(0.0, f64::max);
        Some(match self.settings.height_scale {
            BinScale::Linear => axis,
            BinScale::Log => {
                let least = heights().fold(most, f64::min);
                let mut ends = [least / LOG_ROOM, most * LOG_ROOM];
                if self.settings.measure == Measure::Counts {
                    // the counts beside the bars' have a number too: an axis with one tells no scale
                    ends = [ends[0].min((least - 1.0).max(1.0 / LOG_ROOM)), ends[1].max(most + 1.0)];
                }
                axis.scale(Scale::Log).over(Span::new(ends[0], ends[1])?)
            }
        })
    }

    /// A line at `value` through the bars.
    fn rule(&self, value: f64) -> Mark {
        Mark::Rule(if self.up { Rule::Y(value) } else { Rule::X(value) })
    }

    /// The stretch of values `range` through the whole pane.
    fn region(&self, range: Range) -> Mark {
        let ends = Some([range.lo, range.hi]);
        if self.up {
            Mark::Region { x: None, y: ends }
        } else {
            Mark::Region { x: ends, y: None }
        }
    }

    /// The bars of the bins that `is_it` says; the others have no height.
    fn bars(&self, is_it: impl Fn(usize) -> bool) -> Option<Mark> {
        let heights: Vec<f64> = self
            .bins
            .heights()
            .iter()
            .enumerate()
            .map(|(bin, height)| if is_it(bin) { *height } else { 0.0 })
            .collect();
        let bins = Bars::new(self.bins.edges().to_vec(), heights).ok()?;
        Some(Mark::Bars { bins, grow: if self.up { Grow::Right } else { Grow::Up } })
    }

    /// The layers of the bars, and which of them is every bar.
    fn layers(&self) -> Option<(Vec<Layer>, usize)> {
        let shows = self.shows;
        let mut layers = Vec::new();
        if let Some(spread) = shows.spread.filter(|_| shows.marks.spread) {
            let range = Range::new(spread.mean - spread.deviation, spread.mean + spread.deviation)?;
            layers.push(Layer::new("mean \u{b1} \u{3c3}", self.region(range), Look::role(Role::Quiet).unnamed()).over());
        }
        layers.extend(self.selected());
        let picked = shows.selected.and_then(|range| self.bins.snap(range)).map(|(bins, _)| bins);
        let is_lit = |bin: usize| shows.lit.binary_search(&bin).is_ok() || picked.as_ref().is_some_and(|picked| picked.contains(&bin));
        let some = picked.is_some() || !shows.lit.is_empty();
        let name = self.values.quantity().name();
        // a pick keeps its bars and quiets the rest
        let look = if some { Look::role(Role::Quiet) } else { Look::series(0) };
        let bars = layers.len();
        layers.push(Layer::new(name, self.bars(|_| true)?, look.unnamed()));
        if some {
            layers.push(Layer::new(name, self.bars(is_lit)?, Look::series(0).unnamed()).over());
        }
        layers.extend(self.lines());
        Some((layers, bars))
    }

    /// The mean, the percentiles and the fitted law.
    fn lines(&self) -> Vec<Layer> {
        let shows = self.shows;
        let mut lines = Vec::new();
        if let Some(spread) = shows.spread.filter(|_| shows.marks.spread) {
            lines.push(Layer::new("mean", self.rule(spread.mean), Look::role(Role::Outline)).over());
        }
        if shows.marks.percentiles {
            lines.extend(
                self.percentiles()
                    .into_iter()
                    .map(|(name, value)| Layer::new(name, self.rule(value), Look::role(Role::Outline).dash(Dash::Dashed)).over()),
            );
        }
        if let Some(line) = shows.fit.and_then(|fit| self.law(&fit)) {
            lines.push(Layer::new("power law", Mark::Line(line), Look::role(Role::Outline).width(2.0)).over());
        }
        lines
    }

    /// The percentiles the settings mark, by name; those at one value share a line: `p50, p90`.
    fn percentiles(&self) -> Vec<(String, f64)> {
        let mut marked: Vec<(String, f64)> = Vec::new();
        for share in &self.settings.percentiles {
            let Some(value) = self.values.distribution().percentile(*share) else {
                continue;
            };
            let name = format!("p{}", (share.get() * 1_000.0).round() / 10.0);
            match marked.last_mut().filter(|(_, last)| last.total_cmp(&value).is_eq()) {
                Some((names, _)) => {
                    names.push_str(", ");
                    names.push_str(&name);
                }
                None => marked.push((name, value)),
            }
        }
        marked
    }

    /// The curve of `fit` as the bars would show it.
    fn law(&self, fit: &PowerLaw) -> Option<Series> {
        let settings = Settings { shown: None, ..self.settings.clone() };
        let plot = Plot::new(self.values.distribution(), self.bins, &settings, Some(fit), [LAYOUT, LAYOUT])?;
        let points = plot.fit.iter().map(|at| [plot.x.value(at[0]), plot.y.value(LAYOUT - at[1])]);
        let (values, heights): (Vec<f64>, Vec<f64>) = points.map(|at| (at[0], at[1])).unzip();
        if self.up {
            Series::new(heights, values)
        } else {
            Series::new(values, heights)
        }
        .ok()
    }

    /// The stretch of the values selected.
    fn selected(&self) -> Option<Layer> {
        let range = self.shows.selected?;
        Some(Layer::new("selected", self.region(range), Look::role(Role::Busy).unnamed()).over())
    }

    /// The trace, with the values selected and the bin under the pointer across it: a bar lights its places.
    fn trace(&self, trace: &Series) -> Vec<Layer> {
        let bin = |bin: usize| Range::new(*self.bins.edges().get(bin)?, *self.bins.edges().get(bin + 1)?);
        let pointed = self
            .shows
            .pointed
            .and_then(bin)
            .map(|range| Layer::new("bin", self.region(range), Look::role(Role::Quiet).unnamed()).over());
        let line = Layer::new(
            self.values.quantity().name(),
            Mark::Points(trace.clone()),
            Look::series(0).size(SYMBOL_PX).unnamed(),
        );
        self.selected().into_iter().chain(pointed).chain([line]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mean_and_the_spread_are_those_of_all_values() {
        let spread = Spread::of(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]).expect("values");
        assert!((spread.mean - 5.0).abs() < 1e-12 && (spread.deviation - 2.0).abs() < 1e-12, "{spread:?}");
        assert_eq!(Spread::of(&[]), None);
        assert_eq!(Spread::of(&[3.0]), Some(Spread { mean: 3.0, deviation: 0.0 }));
    }
}
