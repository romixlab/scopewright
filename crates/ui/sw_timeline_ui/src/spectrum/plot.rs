//! What the Spectrum view draws: its toolbar, and the level of each channel against frequency on egui_plot, with zoom,
//! pan and a readout of the frequency and the level under the pointer.

use super::export::{Off, Take};
use super::{FftSize, Look, Window};
use egui_plot::{GridInput, GridMark, HoverPosition, Legend, Line, Plot, PlotBounds, PlotPoints};
use exact_units::Prefix;
use exact_units::Unit as _;
use exact_units::format::{Decimals, Field, Held, SignPlace};
use exact_units::units::{Hertz, Ratio};
use sw_sound::{Spectrum, channel_name};
use ve_theme::segments::{self, Segment, Segments};
use ve_theme::{Tip, Tokens};

/// The lowest level drawn, in dB at full scale: a bin of no power, digital silence, sits on it.
const FLOOR_DB: f64 = -160.0;
/// A frequency in the readout: to a tenth of a hertz, three decimals at most, in the one prefix of the axis.
const FREQUENCY: Field = Field::live(Decimals::DownTo { step: -1, most: 3 }).sign(SignPlace::WhenNegative);
/// A level in the readout, in dBFS: tenths.
const LEVEL: Field = Field::live(Decimals::Places(1)).prefix(Prefix::Unit);
/// A label of an axis: as many decimals as its grid needs.
const AXIS: Field = Field::still(Decimals::Places(12));
/// Most decimals of a sample rate in the heading.
const RATE_DECIMALS: usize = 6;
/// What a mark of an axis is rounded to, as a share of its unit: finer than any grid, coarser than a float's noise.
const PER_UNIT: f64 = 1e6;
/// Most pixel columns the line is reduced to: past any screen's width.
const COLUMNS_MAX: f32 = 16_384.0;
/// The multiples of a decade a log axis labels.
const LOG_LABELS: [f64; 3] = [1.0, 2.0, 5.0];

/// Height of the toolbar's rows, points.
const TOOLBAR_PX: f32 = 24.0;

/// A segment of the toolbar.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    /// Keeps the span shown.
    Hold,
    /// The FFT's size.
    Fft,
    /// The window of each frame.
    Window,
    /// Frequency on a log axis.
    LogFrequency,
    /// The table on the clipboard.
    Copy,
    /// The window that writes it to a file.
    Export,
    /// The window that makes a picture of the view.
    Picture,
}

/// The toolbar: Hold, the FFT's size, the window and the log axis, each with what it does. `computing` says that a
/// change shows once the computation ends, `off` why a way out of the view cannot be taken now. The one clicked.
pub(super) fn toolbar(ui: &mut egui::Ui, look: &mut Look, (computing, off): (bool, Off<'_>)) -> Option<Take> {
    let tokens = Tokens::of_ui(ui);
    let foot = egui::Stroke::new(tokens.stroke.thin, tokens.colors.line);
    let mut take = None;
    segments::strip(ui, TOOLBAR_PX, (tokens.colors.surface, foot), |ui| {
        let out = tools(*look, off).show(ui);
        match out.picked {
            Some(Tool::Copy) => take = Some(Take::Copy),
            Some(Tool::Export) => take = Some(Take::Export),
            Some(Tool::Picture) => take = Some(Take::Picture),
            Some(Tool::Hold) => look.hold = !look.hold,
            Some(Tool::LogFrequency) => look.log_frequency = !look.log_frequency,
            Some(Tool::Fft | Tool::Window) | None => {}
        }
        if let Some(button) = out.segment(&Tool::Fft) {
            egui::Popup::menu(button).show(|ui| fft_menu(ui, &mut look.fft));
        }
        if let Some(button) = out.segment(&Tool::Window) {
            egui::Popup::menu(button).show(|ui| {
                for window in Window::ALL {
                    let option = ui.selectable_value(&mut look.window, window, window.name());
                    Tip::new(window.name()).text(window.hover()).show(option);
                }
            });
        }
        if computing {
            ui.add_space(tokens.space.s);
            let spinner = ui.add(egui::Spinner::new().size(TOOLBAR_PX - tokens.space.s));
            Tip::new("Computing").text("Computing the spectrum").show(spinner);
        }
    });
    take
}

/// The toolbar's segments as `look` stands; `off` is why a way out cannot be taken.
fn tools(look: Look, off: Off<'_>) -> Segments<Tool> {
    let hold = Segment::text(
        "Hold",
        "Keeps the span shown while you select others on the timeline. Off, the view computes the spectrum of each new \
         selection.",
    );
    let fft = Segment::text(
        format!("FFT {}", look.fft.points().get()),
        "The FFT's size in points: the frequency resolution is the sample rate over it.",
    );
    let window = Segment::text(look.window.name(), "The window each frame is weighed by before its FFT.");
    let log = Segment::text(
        "Log frequency",
        "Frequency on a log axis, each decade as wide: low tones get room. Off, a linear axis from 0 Hz to half the \
         sample rate; of complex samples, from minus half of it.",
    );
    Segments::new("spectrum.tools")
        .toggles([(Tool::Hold, hold, look.hold)])
        .menus([(Tool::Fft, fft), (Tool::Window, window)])
        .toggles([(Tool::LogFrequency, log, look.log_frequency)])
        .actions(
            [
                (Take::Copy, Tool::Copy),
                (Take::Export, Tool::Export),
                (Take::Picture, Tool::Picture),
            ]
            .map(|(take, tool)| (tool, Segment::text(take.name(), take.about()).off_because(off(take)))),
        )
        .in_bar(TOOLBAR_PX)
}

/// The FFT's sizes, `picked` marked.
fn fft_menu(ui: &mut egui::Ui, picked: &mut FftSize) {
    for size in FftSize::all() {
        let points = size.points().get();
        let about = format!(
            "Frames of {points} samples: {} frequency bins, finer in frequency as it grows. A span shorter than a \
             frame takes the largest power of two it holds.",
            points / 2 + 1
        );
        let name = format!("{points} points");
        let option = ui.selectable_value(picked, size, name.as_str());
        Tip::new(name).text(about).show(option);
    }
}

/// The level of each channel of `spectrum` against frequency, as `look` draws it; those of a `sound` are named by side.
/// The part of the axes shown is `held`, or the one the person moved it to. The plot's response, for its menu, and that
/// part.
pub(super) fn spectrum_plot(
    ui: &mut egui::Ui,
    (spectrum, sound): (&Spectrum, bool),
    (look, held): (Look, Option<PlotBounds>),
) -> (egui::Response, PlotBounds) {
    let tokens = Tokens::of_ui(ui);
    let colours = [tokens.colors.accent, tokens.colors.accent_alt];
    let colour = |channel: usize| {
        colours
            .get(channel)
            .copied()
            .unwrap_or_else(|| tokens.colors.cat[channel % tokens.colors.cat.len()])
    };
    let log = look.log_frequency;
    let count = spectrum.channels.len();
    let names: Vec<String> = (0..count).map(|c| channel_name(c, (count, sound))).collect();
    let half = spectrum.hertz() / 2.0;
    let low = if spectrum.complex && !log { -half } else { spectrum.bin_width() };
    let ends = [if spectrum.complex { -half } else { 0.0 }, half];
    let mut plot = Plot::new(("spectrum.plot", log))
        .y_axis_label("Level (dBFS)")
        .x_axis_formatter(move |mark, _| axis_frequency(mark.value, (log, ends)))
        .y_axis_formatter(|mark, _| axis_level(mark.value))
        .label_formatter(move |position| Some(readout(position, (log, ends))))
        .allow_boxed_zoom(true)
        .allow_double_click_reset(true)
        .include_y(0.0)
        .include_x(axis_of(low, log))
        .include_x(axis_of(half, log));
    if log {
        plot = plot.x_grid_spacer(log_grid);
    }
    if names.len() > 1 {
        plot = plot.legend(Legend::default());
    }
    let lanes = crate::linked::lane_theme(ui).colors.bg;
    ui.painter().rect_filled(ui.available_rect_before_wrap(), 0.0, lanes);
    ui.visuals_mut().extreme_bg_color = lanes;
    let shown = plot.show(ui, |plot_ui| {
        if let Some(held) = held {
            plot_ui.set_plot_bounds(held);
        }
        let bounds = held.unwrap_or_else(|| plot_ui.plot_bounds());
        let view = View {
            from: bounds.min()[0],
            to: bounds.max()[0],
            columns: columns_of(plot_ui.transform().frame().width()),
        };
        for (channel, powers) in spectrum.channels.iter().enumerate() {
            let points = points_of(spectrum, powers, (log, view));
            let name = names.get(channel).map_or("", String::as_str);
            plot_ui.line(Line::new(name, PlotPoints::from(points)).color(colour(channel)).width(1.0));
        }
    });
    (shown.response, *shown.transform.bounds())
}

/// The part of the frequency axis on screen, in the plot's x, and the pixel columns it takes.
#[derive(Clone, Copy, Debug)]
struct View {
    from: f64,
    to: f64,
    columns: usize,
}

/// The pixel columns of a plot `width` points wide, one at least.
fn columns_of(width: f32) -> usize {
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a screen's width, at least 1")]
    let columns = width.clamp(1.0, COLUMNS_MAX) as usize;
    columns
}

/// The points of a channel's `powers` in `view`: frequency (its log10 on a `log` axis, which starts above 0 Hz) and level in
/// dBFS. Where a pixel column holds several bins, only its lowest and its highest are given, so an FFT of millions of
/// points draws as fast as a small one and no peak is lost.
fn points_of(spectrum: &Spectrum, powers: &[f32], (log, view): (bool, View)) -> Vec<[f64; 2]> {
    let point = |bin: usize| {
        let level = powers.get(bin).map_or(FLOOR_DB, |power| sw_sound::level(*power).max(FLOOR_DB));
        [axis_of(spectrum.frequency(bin), log), level]
    };
    let first = if log { spectrum.zero_bin() + 1 } else { 0 };
    let zero = spectrum.zero_bin() as f64;
    let bin_at = |x: f64| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a float cast saturates; cut to the bins"
        )]
        let bin = (hertz_of(x, log) / spectrum.bin_width() + zero) as usize;
        bin.clamp(first, powers.len().max(first))
    };
    // A bin more on each side: the line goes on to the plot's edges.
    let (low, high) = (bin_at(view.from).saturating_sub(1).max(first), (bin_at(view.to) + 2).min(powers.len()));
    if high.saturating_sub(low) <= view.columns * 2 {
        return (low..high).map(point).collect();
    }
    let step = (view.to - view.from) / view.columns as f64;
    let mut points = Vec::with_capacity(view.columns * 2 + 2);
    let mut from = low;
    for column in 1..=view.columns {
        let to = if column == view.columns {
            high
        } else {
            bin_at(view.from + step * column as f64).max(from)
        };
        if let Some((a, b)) = extremes(powers.get(from..to).unwrap_or_default()) {
            points.push(point(from + a));
            if a != b {
                points.push(point(from + b));
            }
        }
        from = to;
    }
    points
}

/// The places of the lowest and the highest of `powers`, the earlier first; `None` without any.
fn extremes(powers: &[f32]) -> Option<(usize, usize)> {
    let mut values = powers.iter().copied().enumerate();
    let first = values.next()?;
    let (low, high) = values.fold((first, first), |(low, high), value| {
        (if value.1 < low.1 { value } else { low }, if value.1 > high.1 { value } else { high })
    });
    Some((low.0.min(high.0), low.0.max(high.0)))
}

/// Where `hz` stands on the frequency axis: its log10 on a `log` one.
fn axis_of(hz: f64, log: bool) -> f64 {
    if log { hz.log10() } else { hz }
}

/// The frequency a plot's `x` stands for, in hertz.
fn hertz_of(x: f64, log: bool) -> f64 {
    if log { 10f64.powf(x) } else { x }
}

/// The hover readout at `position`: the frequency and the level of the bin nearest the pointer, with its channel's
/// name, else those under the pointer. On the axis from `ends[0]` to `ends[1]` hertz every readout is as wide.
fn readout(position: &HoverPosition<'_>, (log, ends): (bool, [f64; 2])) -> String {
    let (name, at) = match position {
        HoverPosition::NearDataPoint { plot_name, position, .. } => (*plot_name, position),
        HoverPosition::Elsewhere { position } => ("", position),
    };
    let mut held = Held::new();
    FREQUENCY.range(&mut held, ends[0], ends[1], &Hertz::EXPR);
    let frequency = FREQUENCY.show(&mut held, Some(hertz_of(at.x, log)), &Hertz::EXPR).to_string();
    let mut held = Held::new();
    LEVEL.range(&mut held, FLOOR_DB, 0.0, &Ratio::EXPR);
    let level = LEVEL.show(&mut held, Some(at.y), &Ratio::EXPR).number().to_string();
    let text = format!("{frequency}  {level} dBFS");
    if name.is_empty() { text } else { format!("{name}\n{text}") }
}

/// A label of the frequency axis at `x`: a linear axis from `ends[0]` to `ends[1]` hertz has one prefix; on a log one
/// each decade has its own, and only its 1, 2 and 5 are named.
fn axis_frequency(x: f64, (log, ends): (bool, [f64; 2])) -> String {
    let hz = hertz_of(x, log);
    let mut held = Held::new();
    if log {
        let decade = 10f64.powf(x.floor());
        let named = LOG_LABELS.iter().any(|m| ((hz / decade) - m).abs() < 1e-6);
        if !named {
            return String::new();
        }
    } else {
        AXIS.range(&mut held, ends[0], ends[1], &Hertz::EXPR);
    }
    AXIS.show(&mut held, Some(without_noise(hz)), &Hertz::EXPR).to_string()
}

/// A label of the level axis at `db`.
fn axis_level(db: f64) -> String {
    let field = AXIS.prefix(Prefix::Unit);
    field.show(&mut Held::new(), Some(without_noise(db)), &Ratio::EXPR).number().to_string()
}

/// `mark`, a multiple of a grid's step, free of the float's noise.
fn without_noise(mark: f64) -> f64 {
    (mark * PER_UNIT).round() / PER_UNIT
}

/// `value` with [RATE_DECIMALS] decimals at most and no trailing zeros.
pub(super) fn trimmed(value: f64) -> String {
    let text = format!("{value:.RATE_DECIMALS$}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The grid of a log frequency axis: a strong line at each decade, a fainter one at each of its multiples 2 to 9.
fn log_grid(input: GridInput) -> Vec<GridMark> {
    let (low, high) = input.bounds;
    let mut marks = Vec::new();
    let mut decade = low.floor();
    while decade <= high {
        marks.push(GridMark { value: decade, step_size: 1.0 });
        for multiple in 2..=9 {
            let value = decade + f64::from(multiple).log10();
            if (low..=high).contains(&value) {
                marks.push(GridMark { value, step_size: 0.1 });
            }
        }
        decade += 1.0;
    }
    marks
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::ww_si::Count;
    use sw_api_types::ww_si::exact_units::Ratio64;
    use sw_capture::{Tick, TickSpan};

    /// The ends of the axis of a sound at 48 kHz, in hertz.
    const SOUND: [f64; 2] = [0.0, 24_000.0];

    #[test]
    fn a_log_axis_names_the_one_two_and_five_of_each_decade() {
        let label = |x: f64| axis_frequency(x, (true, SOUND));
        assert_eq!(label(2.0), "100 Hz");
        assert_eq!(label(3.0 + 2f64.log10()), "2 kHz");
        assert_eq!(label(3.0 + 3f64.log10()), "");
    }

    #[test]
    fn a_linear_axis_has_one_prefix_and_no_float_noise() {
        let label = |hz: f64| axis_frequency(hz, (false, SOUND));
        assert_eq!(label(500.0), "0.5 kHz");
        assert_eq!(label(3.0 * 1_000.1), "3.0003 kHz");
        assert_eq!(axis_frequency(-5_000.0, (false, [-24_000.0, 24_000.0])), "\u{2212}5 kHz");
        assert_eq!(axis_level(-20.0), "\u{2212}20");
        assert_eq!(axis_level(-0.1 - 0.2), "\u{2212}0.3");
    }

    #[test]
    fn a_readout_keeps_its_width_and_its_prefix_over_the_whole_axis() {
        let at = |hz: f64, db: f64| {
            let position = egui_plot::PlotPoint::new(hz, db);
            readout(&HoverPosition::Elsewhere { position }, (false, SOUND))
        };
        assert_eq!(at(991.0, -31.4), "\u{2007}0.991 kHz  \u{2007}\u{2212}31.4 dBFS");
        let wide = at(12_345.6, -120.0);
        assert_eq!(wide, "12.346 kHz  \u{2212}120.0 dBFS");
        for (hz, db) in [(0.0, 0.0), (999.9, -9.9), (1_000.1, -10.1), (23_999.0, -159.9)] {
            assert_eq!(at(hz, db).chars().count(), wide.chars().count(), "{hz} Hz at {db} dBFS");
        }
    }

    #[test]
    fn a_log_grid_marks_decades_and_their_multiples() {
        let marks = log_grid(GridInput { bounds: (1.0, 2.0), base_step_size: 0.01 });
        assert_eq!(marks.iter().filter(|m| m.step_size == 1.0).count(), 2);
        assert_eq!(marks.iter().filter(|m| m.step_size == 0.1).count(), 8);
    }

    #[test]
    fn millions_of_bins_draw_as_two_points_a_column_and_keep_the_peak() {
        let mut powers = vec![1e-6f32; (1 << 22) + 1];
        powers[1_234_567] = 1.0;
        let spectrum = Spectrum {
            rate: Ratio64::int(48_000).expect("a rate"),
            complex: false,
            fft: Count::new(1 << 23),
            frames: Count::new(1),
            samples: Count::new(1 << 23),
            held: Count::new(1 << 23),
            span: TickSpan::new(Tick(0), Tick(1)).expect("in order"),
            channels: Vec::new(),
        };
        let hz = spectrum.frequency(1_234_567);
        for (log, from) in [(false, 0.0), (true, 1.0)] {
            let view = View { from, to: axis_of(24_000.0, log), columns: 800 };
            let points = points_of(&spectrum, &powers, (log, view));
            assert!(points.len() <= 1600, "{} points", points.len());
            assert!(points.contains(&[axis_of(hz, log), 0.0]), "the peak");
            assert!(points.is_sorted_by(|a, b| a[0] < b[0]), "in order of frequency");
        }
        let near = View { from: hz - 0.1, to: hz + 0.1, columns: 800 };
        assert!((35..45).contains(&points_of(&spectrum, &powers, (false, near)).len()), "zoomed in, every bin");
    }
}
