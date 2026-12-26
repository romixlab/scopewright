//! The toolbar of a histogram: what its bars count, the scales, what stands over the bars, the fit and the selection.

use super::view::Marks;
use eventfull_view::histogram::{BINS_MAX, Measure, Scale, Settings};
use ve_theme::Tokens;
use ve_theme::segments::{self, Segment, SegmentValue, Segments};

/// Height of the toolbar's rows, points.
const TOOLBAR_PX: f32 = 24.0;

/// A segment of the toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tool {
    /// What the bars count.
    Measure(Measure),
    /// A log value axis.
    LogX,
    /// A log height axis.
    LogY,
    /// Fine lines between the numbers of both axes.
    FineLines,
    /// The number of bins.
    Bins,
    /// The mean and the spread.
    Spread,
    Percentiles,
    /// The trace beside the bars.
    Trace,
    /// Shows every bin again.
    ShowAll,
    /// Fits a law over the selection.
    Fit,
    /// Drops the fitted law.
    NoFit,
    /// Ends the selection.
    Clear,
}

/// The other scale.
const fn flipped(scale: Scale) -> Scale {
    match scale {
        Scale::Linear => Scale::Log,
        Scale::Log => Scale::Linear,
    }
}

/// The toolbar, wrapped to the room there is; a number typed goes into `settings`. The segment clicked.
pub(super) fn toolbar(ui: &mut egui::Ui, settings: &mut Settings, (marks, is_selected, is_whole): (Marks, bool, bool)) -> Option<Tool> {
    let tokens = Tokens::of_ui(ui);
    let foot = egui::Stroke::new(tokens.stroke.thin, tokens.colors.line);
    segments::strip(ui, TOOLBAR_PX, (tokens.colors.surface, foot), |ui| {
        let measure = measures(settings).show(ui).picked;
        let scales = scales(settings).show(ui);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the segment keeps it within 1 and BINS_MAX"
        )]
        if let Some(bins) = scales.value.and_then(|(_, bins)| core::num::NonZeroU16::new(bins as u16)) {
            settings.bins = bins;
        }
        let over = overlays(marks).show(ui).picked;
        let fit = fits(settings, is_selected, is_whole).show(ui).picked;
        measure.or(scales.picked).or(over).or(fit)
    })
    .inner
}

/// A piece of the toolbar.
fn piece(name: &'static str) -> Segments<Tool> {
    Segments::new(("histogram", name)).in_bar(TOOLBAR_PX)
}

/// What the bars count.
fn measures(settings: &Settings) -> Segments<Tool> {
    let ccdf = "Bars show the share of values at or above each bin: a power law is a straight line on log-log axes";
    let items = [
        (Tool::Measure(Measure::Counts), Segment::text("Counts", "Bars count the values in each bin")),
        (Tool::Measure(Measure::Ccdf), Segment::text("CCDF", ccdf)),
    ];
    piece("measure").choice(&Tool::Measure(settings.measure), items)
}

/// The scales of both axes, their fine lines and the number of bins.
fn scales(settings: &Settings) -> Segments<Tool> {
    let log_x = Segment::text("log x", "Bins of equal ratio on a log value axis; values not above 0 are left out");
    let log_y = Segment::text("log y", "A log height axis; empty bins draw no bar");
    let fine = Segment::text("fine lines", "Fine lines between the numbers of both axes");
    let bins = SegmentValue::whole(f64::from(settings.bins.get()), 1.0..=f64::from(BINS_MAX.get()), " bins");
    piece("scales")
        .toggles([
            (Tool::LogX, log_x, settings.value_scale == Scale::Log),
            (Tool::LogY, log_y, settings.height_scale == Scale::Log),
            (Tool::FineLines, fine, settings.fine_lines),
        ])
        .value(Tool::Bins, Segment::text("", "How many bins: drag or type").named("bins"), bins)
}

/// What stands over the bars and beside them.
fn overlays(marks: Marks) -> Segments<Tool> {
    let spread = Segment::text("mean \u{b1} \u{3c3}", "The mean of all values, and a band of one standard deviation to each side");
    let percentiles = Segment::text("percentiles", "Lines at the values that half, 90 % and 99 % of all lie below");
    let trace = Segment::text("trace", "The values against time beside the bars, on one value axis: a bar lights its places in it");
    piece("over").toggles([
        (Tool::Spread, spread, marks.spread),
        (Tool::Percentiles, percentiles, marks.percentiles),
        (Tool::Trace, trace, marks.trace),
    ])
}

/// Turns what the toggle `tool` stands for on or off; an action turns nothing.
pub(super) fn turn(tool: Tool, settings: &mut Settings, marks: &mut Marks) {
    match tool {
        Tool::Measure(measure) => settings.measure = measure,
        Tool::LogX => settings.value_scale = flipped(settings.value_scale),
        Tool::LogY => settings.height_scale = flipped(settings.height_scale),
        Tool::FineLines => settings.fine_lines = !settings.fine_lines,
        Tool::Spread => marks.spread = !marks.spread,
        Tool::Percentiles => marks.percentiles = !marks.percentiles,
        Tool::Trace => marks.trace = !marks.trace,
        Tool::Bins | Tool::ShowAll | Tool::Fit | Tool::NoFit | Tool::Clear => {}
    }
}

/// What is shown, the fit and the selection.
fn fits(settings: &Settings, is_selected: bool, is_whole: bool) -> Segments<Tool> {
    let none = |why: &'static str| (!is_selected).then_some(why);
    let all = Segment::text("Show all", "Show every bin again; a double click does the same");
    let fit = Segment::text("Fit selection", "Fit a power law over the selected bins' values");
    let no_fit = Segment::text("No fit", "Remove the fitted law");
    let clear = Segment::text("Clear", "End the selection and its highlight in the linked views");
    piece("fit").actions([
        (Tool::ShowAll, all.off_because(is_whole.then_some("Every bin is shown"))),
        (Tool::Fit, fit.off_because(none("Select bins first: drag across the bars"))),
        (Tool::NoFit, no_fit.off_because(settings.fit.is_none().then_some("No law is fitted"))),
        (Tool::Clear, clear.off_because(none("Nothing is selected"))),
    ])
}
