//! The histogram on the chart core, linked with the timeline through the view context: a drag along the values or a
//! click on a bar marks its events in every view, and what another view marks or points at lights its bars.

use super::chart::{Drawn, Shows, Spread, chart};
use super::toolbar::{self, Tool};
use super::trace::{Trace, value};
use crate::linked::Reading;
use eventfull_view::histogram::{Bins, PowerLaw, Range, Scale, Settings, TrackValues, raised, span_text};
use eventfull_view::{Highlight, Shared, ViewContext, ViewLink, group_digits};
use serde::{Deserialize, Serialize};
use sw_api_types::eventfull_core::ItemRef;
use sw_capture::eventfull_store::{EventReads, StoreError};
use ve_chart::{Hit, Side};
use ve_chart_ui::{BoxDoes, Card, ChartResponse, ChartView};

/// Most events of another view's mark whose bars are lit.
const LIT_MAX: usize = 4_096;
/// Significant digits of the fit's and the selection's numbers.
const DIGITS: u8 = 3;

/// What stands over the bars, and whether the trace is beside them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Marks {
    /// The mean and the standard deviation about it.
    pub(super) spread: bool,
    pub(super) percentiles: bool,
    /// The values against time, beside the bars.
    pub(super) trace: bool,
}

impl Default for Marks {
    fn default() -> Self {
        Self { spread: true, percentiles: true, trace: false }
    }
}

/// The fit kept between frames: the values' count and the range it was made for.
#[derive(Clone, Copy, Debug)]
struct Fitted {
    len: usize,
    range: Range,
    fit: Option<PowerLaw>,
}

/// What a chart was made of.
#[derive(Clone, Debug, PartialEq)]
struct Made {
    values: usize,
    traced: usize,
    settings: Settings,
    shows: Shows,
}

/// The histogram: keep it between frames.
pub(super) struct View {
    link: ViewLink,
    pub(super) settings: Settings,
    chart: ChartView,
    shows: Shows,
    /// The events of another view's hover and highlight, whose bars are lit; and whether they are looked up already.
    others: (Vec<u64>, bool),
    /// The value a drag began at.
    drag_from: Option<f64>,
    /// The highlight this view gave last, and the count of the values it was made from.
    pushed: Option<(Highlight, usize)>,
    fitted: Option<Fitted>,
    /// The count of the values whose mean and spread are kept.
    spread_of: usize,
    drawn: Option<(Made, Option<Drawn>, Option<Bins>)>,
    plot_rect: Option<egui::Rect>,
}

impl View {
    /// A view linked to `ctx`, with `settings` and `marks`, nothing selected.
    pub(super) fn new(ctx: &ViewContext, id: impl std::hash::Hash + std::fmt::Debug, (settings, marks): (Settings, Marks)) -> Self {
        Self {
            link: ViewLink::new(ctx),
            settings,
            chart: ChartView::new(id).without_controls().on_drag(BoxDoes::Choose),
            shows: Shows { marks, ..Shows::default() },
            others: (Vec::new(), true),
            drag_from: None,
            pushed: None,
            fitted: None,
            spread_of: 0,
            drawn: None,
            plot_rect: None,
        }
    }

    /// What stands over the bars.
    pub(super) const fn marks(&self) -> Marks {
        self.shows.marks
    }

    /// Whether every bin is shown.
    pub(super) fn is_whole(&self) -> bool {
        self.chart.view().is_whole()
    }

    /// Where the bars were drawn in the last frame.
    pub(super) const fn plot_rect(&self) -> Option<egui::Rect> {
        self.plot_rect
    }

    /// Another quantity is counted: nothing selected or fitted of the last one stays.
    pub(super) fn restart(&mut self, values: &TrackValues) {
        self.settings.fit = None;
        self.select(None, values);
        self.others.1 = false;
        self.drawn = None;
        self.chart.set_view(ve_chart::View::default());
    }

    /// Draws the toolbar, the line over the bars and the chart of `values`, read from `reads` as `reading` says, with
    /// `trace` beside it where the marks want it.
    ///
    /// # Errors
    ///
    /// The store refused to read an event another view marks.
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        (reading, reads): (&Reading, &EventReads<'_>),
        (values, trace): (&TrackValues, &Trace),
    ) -> Result<(), StoreError> {
        self.take_shared(reading);
        self.refit(values);
        let is_whole = self.chart.view().is_whole();
        let tool = toolbar::toolbar(ui, &mut self.settings, (self.shows.marks, self.shows.selected.is_some(), is_whole));
        if let Some(tool) = tool {
            self.take(tool, values);
        }
        ve_theme::props::hint(ui, self.head(values));
        let lit = self.light(reading, reads, values);
        self.build(values, trace);
        let Some((_, drawn, bins)) = &self.drawn else { return lit };
        let (Some(drawn), Some(bins)) = (drawn, bins) else {
            ve_theme::props::hint(ui, empty(values, &self.settings));
            self.plot_rect = None;
            return lit;
        };
        self.chart.set_gestures(crate::charts::gestures(ui.ctx()));
        let mut view = self.chart.view().clone();
        view.fine_lines = Some(self.settings.fine_lines);
        self.chart.set_view(view);
        let (pane, bars) = (drawn.pane, drawn.bars);
        let fill = |hit: &Hit, card: &mut Card| {
            if hit.pane == pane && hit.layer == bars {
                bar_card(card, (bins, hit.row.unwrap_or_default()), values);
            }
        };
        let shown = self.chart.show_with(ui, &drawn.chart, fill);
        let min = shown.response.rect.min.ceil();
        self.plot_rect = self
            .chart
            .scene()
            .panes()
            .get(pane)
            .map(|area| egui::Rect::from_min_max(min + egui::Vec2::from(area.rect.min), min + egui::Vec2::from(area.rect.max)));
        let pointed = shown.reading.filter(|hit| hit.pane == pane && hit.layer == bars).and_then(|hit| hit.row);
        if pointed != self.shows.pointed {
            self.shows.pointed = pointed;
            ui.ctx().request_repaint();
        }
        self.pick(ui, &shown, values);
        self.follow_growth(values);
        lit
    }

    /// Takes in what another view changed: its highlight ends this view's selection, and its events light their bars.
    fn take_shared(&mut self, reading: &Reading) {
        let Some(shared) = self.link.take() else { return };
        let mine = self.pushed.as_ref().map(|(highlight, _)| highlight);
        if shared.highlight.as_ref() != mine {
            self.pushed = None;
            self.drag_from = None;
            self.shows.selected = None;
        }
        let others = others(&shared, reading, self.pushed.is_some());
        if others != self.others.0 {
            self.others = (others, false);
        }
    }

    /// Finds the bins of what other views mark, once after each change of it.
    fn light(&mut self, reading: &Reading, reads: &EventReads<'_>, values: &TrackValues) -> Result<(), StoreError> {
        let is_same = self
            .drawn
            .as_ref()
            .is_some_and(|(made, ..)| made.values == values.distribution().len() && made.settings == self.settings);
        if self.others.1 && (is_same || self.others.0.is_empty()) {
            return Ok(());
        }
        self.others.1 = true;
        self.shows.lit.clear();
        let Some(bins) = Bins::new(values.distribution(), &self.settings) else {
            return Ok(());
        };
        for ordinal in &self.others.0 {
            let Some(value) = value(reading, values.quantity(), reads, *ordinal)? else {
                continue;
            };
            let bin = Range::new(value, value).and_then(|at| bins.snap(at)).map(|(bins, _)| *bins.start());
            self.shows.lit.extend(bin);
        }
        self.shows.lit.sort_unstable();
        self.shows.lit.dedup();
        Ok(())
    }

    /// The fit over the settings' range and the spread, made again when the values grew or the range changed.
    fn refit(&mut self, values: &TrackValues) {
        let distribution = values.distribution();
        let len = distribution.len();
        self.fitted = self.settings.fit.map(|range| match self.fitted {
            Some(fitted) if fitted.len == len && fitted.range == range => fitted,
            _ => Fitted { len, range, fit: distribution.fit(range) },
        });
        self.shows.fit = self.fitted.and_then(|fitted| fitted.fit);
        if self.spread_of != len || self.shows.spread.is_none() {
            (self.shows.spread, self.spread_of) = (Spread::of(distribution.values()), len);
        }
    }

    /// Makes the chart again where anything it is made of changed.
    fn build(&mut self, values: &TrackValues, trace: &Trace) {
        let trace = trace.series().filter(|_| self.shows.marks.trace);
        let is_made = self.drawn.as_ref().is_some_and(|(made, ..)| {
            made.values == values.distribution().len()
                && made.traced == trace.map_or(0, ve_chart::Series::len)
                && made.settings == self.settings
                && made.shows == self.shows
        });
        if is_made {
            return;
        }
        let made = Made {
            values: values.distribution().len(),
            traced: trace.map_or(0, ve_chart::Series::len),
            settings: self.settings.clone(),
            shows: self.shows.clone(),
        };
        let bins = Bins::new(values.distribution(), &self.settings);
        let drawn = bins.as_ref().and_then(|bins| chart((values, &self.settings, bins), &self.shows, trace));
        self.drawn = Some((made, drawn, bins));
    }

    /// The value at `at` on screen, on whichever axis the values are.
    fn value_at(&self, shown: &ChartResponse, at: egui::Pos2) -> Option<(usize, f64)> {
        let at = at - shown.response.rect.min.ceil();
        let panes = self.chart.scene().panes();
        let pane = panes.iter().position(|pane| pane.rect.holds(at.into()))?;
        let value = panes.get(pane)?.place.value(Side::Left, [f64::from(at.x), f64::from(at.y)])?;
        Some((pane, value[usize::from(panes.len() > 1)]))
    }

    /// A drag along the values selects the bins it covers, a click on a bar its bin and on a point of the trace its event,
    /// a click off them nothing.
    fn pick(&mut self, ui: &egui::Ui, shown: &ChartResponse, values: &TrackValues) {
        let Some(bins) = self.drawn.as_ref().and_then(|(_, _, bins)| bins.as_ref()) else {
            return;
        };
        let snap = |a: f64, b: f64| Range::new(a, b).and_then(|range| bins.snap(range)).map(|(_, range)| range);
        let response = &shown.response;
        let by_first = egui::PointerButton::Primary;
        if response.drag_started_by(by_first) {
            let from = ui.input(|input| input.pointer.press_origin());
            self.drag_from = from.and_then(|from| self.value_at(shown, from)).map(|(_, value)| value);
        }
        let wanted = if response.dragged_by(by_first) {
            let at = response.interact_pointer_pos().and_then(|at| self.value_at(shown, at));
            let Some((from, (_, to))) = self.drag_from.zip(at) else { return };
            snap(from, to)
        } else if response.clicked() || shown.clicked.is_some() {
            let hit = shown
                .clicked
                .map(|hit| hit.values[usize::from(self.shows.marks.trace && self.chart.scene().panes().len() > 1)]);
            let at = response.interact_pointer_pos().and_then(|at| self.value_at(shown, at)).map(|(_, value)| value);
            let inside =
                |value: &f64| bins.edges().first().is_some_and(|low| low <= value) && bins.edges().last().is_some_and(|high| value <= high);
            hit.or(at).filter(inside).and_then(|value| snap(value, value))
        } else {
            self.drag_from = None;
            return;
        };
        self.select(wanted, values);
    }

    /// Does what `tool` says.
    fn take(&mut self, tool: Tool, values: &TrackValues) {
        let settings = &mut self.settings;
        let marks = &mut self.shows.marks;
        match tool {
            Tool::Measure(measure) => settings.measure = measure,
            Tool::LogX => {
                settings.value_scale = toolbar::flipped(settings.value_scale);
                self.chart.set_view(ve_chart::View::default());
            }
            Tool::LogY => {
                settings.height_scale = toolbar::flipped(settings.height_scale);
                self.chart.set_view(ve_chart::View::default());
            }
            Tool::FineLines => settings.fine_lines = !settings.fine_lines,
            Tool::Spread => marks.spread = !marks.spread,
            Tool::Percentiles => marks.percentiles = !marks.percentiles,
            Tool::Trace => {
                marks.trace = !marks.trace;
                self.chart.set_view(ve_chart::View::default());
            }
            Tool::ShowAll => self.chart.set_view(ve_chart::View::default()),
            Tool::Fit => settings.fit = self.shows.selected,
            Tool::NoFit => settings.fit = None,
            Tool::Clear => self.select(None, values),
            Tool::Bins => {}
        }
    }

    /// Selects `range`, or nothing, and marks its events in every view.
    fn select(&mut self, range: Option<Range>, values: &TrackValues) {
        if range != self.shows.selected {
            self.shows.selected = range;
            self.push(values);
        }
    }

    /// Gives the context the events of the bins selected, or no highlight without a selection.
    fn push(&mut self, values: &TrackValues) {
        let highlight = self.shows.selected.map(|range| values.highlight(range));
        self.pushed = highlight.clone().map(|highlight| (highlight, values.distribution().len()));
        self.link.push(|shared| shared.highlight = highlight);
    }

    /// Marks the events of the selection again when the values grew: new ones in the range join it.
    fn follow_growth(&mut self, values: &TrackValues) {
        if self.shows.selected.is_some() && self.pushed.as_ref().is_some_and(|(_, len)| *len != values.distribution().len()) {
            self.push(values);
        }
    }

    /// The line over the bars: the fit, or what is counted, then the mean and the spread, then the selection.
    pub(super) fn head(&self, values: &TrackValues) -> String {
        let float = |value: f64, digits| raised(eventfull_view::decode::float(value, digits).to_string());
        let quantity = values.quantity();
        let unit = quantity.unit();
        let range = |range: Range| {
            let (range, unit) = span_text(range, unit);
            format!("{range} {unit}").trim_end().to_owned()
        };
        let counted = || {
            let symbol = unit.symbol();
            let unit = if symbol.is_empty() {
                "no unit".to_owned()
            } else {
                format!("in {symbol}")
            };
            format!("{} of {} values, {unit}", quantity.name(), group_digits(values.distribution().len() as u64))
        };
        let mut parts = vec![match (self.settings.fit, self.shows.fit) {
            (Some(_), Some(fit)) => format!(
                "\u{3b1} = {} \u{b1} {} over {} (n = {})",
                float(fit.alpha, DIGITS),
                float(fit.sigma, 2),
                range(fit.range),
                group_digits(fit.n)
            ),
            (Some(over), None) => format!("no fit over {}: fewer than 2 distinct values above 0", range(over)),
            (None, _) => counted(),
        }];
        if let Some(spread) = self.shows.spread {
            let text = |value: f64| ve_chart::Unit::new(unit.symbol()).text(value);
            parts.push(format!("mean {}", text(spread.mean)));
            parts.push(format!("\u{3c3} {}", text(spread.deviation)));
        }
        if let Some(selected) = self.shows.selected {
            parts.push(format!("selected {}: {}", range(selected), group_digits(values.distribution().count_in(selected))));
        }
        parts.join(" \u{b7} ")
    }
}

/// The events of the track of `reading` that `shared` marks in other views: the one under the pointer, the ones selected and
/// the highlight, unless that is this view's own. At most [LIT_MAX].
fn others(shared: &Shared, reading: &Reading, is_mine: bool) -> Vec<u64> {
    let track = reading.track;
    let of = |item: &ItemRef| (item.run == track.run && item.track == track.track).then_some(item.ordinal);
    let hovered = shared.hover.iter().filter_map(|hover| of(&hover.item));
    let selected = shared.selection.items().iter().filter_map(of);
    let marked = shared
        .highlight
        .as_ref()
        .filter(|marked| !is_mine && (marked.run, marked.track) == (track.run, track.track));
    let marked = marked.into_iter().flat_map(|marked| marked.ordinals().iter().copied());
    hovered.chain(selected).chain(marked).take(LIT_MAX).collect()
}

/// Writes the card of bar `at` of `bins`: its count, its range and its shares.
fn bar_card(card: &mut Card, (bins, at): (&Bins, usize), values: &TrackValues) {
    let (Some(&count), Some(&lo), Some(&hi)) = (bins.counts().get(at), bins.edges().get(at), bins.edges().get(at + 1)) else {
        return;
    };
    let (range, unit) = span_text(Range { lo, hi }, values.quantity().unit());
    #[expect(clippy::cast_precision_loss, reason = "a share in percent")]
    let share = |count: u64| {
        let share = count as f64 / bins.placed().max(1) as f64 * 100.0;
        format!("{} %", raised(eventfull_view::decode::float(share, DIGITS).to_string()))
    };
    values.quantity().name().clone_into(&mut card.title);
    card.value = format!("{} {}", group_digits(count), if count == 1 { "value" } else { "values" });
    card.rows = vec![
        ("range".to_owned(), format!("{range} {unit}").trim_end().to_owned()),
        ("share".to_owned(), share(count)),
        ("at or above".to_owned(), share(bins.counts().iter().skip(at).sum())),
    ];
    card.click = Some("Marks its events in every view".to_owned());
}

/// Why there are no bars.
fn empty(values: &TrackValues, settings: &Settings) -> String {
    let len = group_digits(values.distribution().len() as u64);
    if values.distribution().is_empty() {
        format!("No {} values read yet", values.quantity().name())
    } else if settings.value_scale == Scale::Log {
        format!("None of the {len} values lies above 0: a log axis cannot place them")
    } else {
        format!("No bars for {len} values")
    }
}
