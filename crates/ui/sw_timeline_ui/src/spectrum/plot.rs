//! What the Spectrum view draws: its toolbar, and the level of each channel against frequency on egui_plot, with zoom,
//! pan and a readout of the frequency and the level under the pointer.

use super::{FftSize, Look, Window};
use egui_plot::{GridInput, GridMark, HoverPosition, Legend, Line, Plot, PlotPoints};
use sw_sound::Spectrum;
use ve_theme::Tokens;

/// The lowest level drawn, in dB at full scale: a bin of no power, digital silence, sits on it.
const FLOOR_DB: f64 = -160.0;
/// The names of the first channels of a stereo sound.
const STEREO: [&str; 2] = ["Left", "Right"];
/// Decimal digits of a level in the readout.
const LEVEL_DECIMALS: usize = 1;
/// Most decimals of a label of the frequency axis.
const AXIS_DECIMALS: usize = 6;
/// The multiples of a decade a log axis labels.
const LOG_LABELS: [f64; 3] = [1.0, 2.0, 5.0];

/// The toolbar: Hold, the FFT's size, the window and the log axis, each with what it does. `computing` says that a
/// change shows once the computation ends.
pub(super) fn toolbar(ui: &mut egui::Ui, look: &mut Look, computing: bool) {
    ui.horizontal_wrapped(|ui| {
        ui.toggle_value(&mut look.hold, "Hold").on_hover_text(
            "Keeps the span shown while you select others on the timeline. Off, the view computes the spectrum of each \
             new selection.",
        );
        egui::ComboBox::from_id_salt("spectrum.fft")
            .selected_text(format!("FFT {}", look.fft.points().get()))
            .show_ui(ui, |ui| {
                for size in FftSize::ALL {
                    let points = size.points().get();
                    ui.selectable_value(&mut look.fft, size, format!("{points} points")).on_hover_text(format!(
                        "Frames of {points} samples: {} frequency bins, finer in frequency as it grows. A span shorter \
                         than a frame takes the largest power of two it holds.",
                        points / 2 + 1
                    ));
                }
            })
            .response
            .on_hover_text("The FFT's size in points: the frequency resolution is the sample rate over it.");
        egui::ComboBox::from_id_salt("spectrum.window")
            .selected_text(look.window.name())
            .show_ui(ui, |ui| {
                for window in Window::ALL {
                    ui.selectable_value(&mut look.window, window, window.name()).on_hover_text(window.hover());
                }
            })
            .response
            .on_hover_text("The window each frame is weighed by before its FFT.");
        ui.checkbox(&mut look.log_frequency, "Log frequency").on_hover_text(
            "Frequency on a log axis, each decade as wide: low tones get room. Off, a linear axis from 0 Hz to half \
             the sample rate.",
        );
        if computing {
            ui.spinner().on_hover_text("Computing the spectrum of the selected span");
        }
    });
}

/// The level of each channel of `spectrum` against frequency, as `look` draws it.
pub(super) fn spectrum_plot(ui: &mut egui::Ui, spectrum: &Spectrum, look: Look) {
    let tokens = Tokens::of_ui(ui);
    let colours = [tokens.colors.accent, tokens.colors.accent_alt];
    let colour = |channel: usize| {
        colours
            .get(channel)
            .copied()
            .unwrap_or_else(|| tokens.colors.cat[channel % tokens.colors.cat.len()])
    };
    let log = look.log_frequency;
    let names: Vec<String> = (0..spectrum.channels.len()).map(|c| channel_name(c, spectrum.channels.len())).collect();
    let mut plot = Plot::new(("spectrum.plot", log))
        .x_axis_label("Frequency")
        .y_axis_label("Level (dBFS)")
        .x_axis_formatter(move |mark, _| axis_frequency(mark.value, log))
        .y_axis_formatter(|mark, _| format!("{}", mark.value))
        .label_formatter(move |position| Some(readout(position, log)))
        .allow_boxed_zoom(true)
        .allow_double_click_reset(true)
        .include_y(0.0);
    if log {
        plot = plot.x_grid_spacer(log_grid);
    }
    if names.len() > 1 {
        plot = plot.legend(Legend::default());
    }
    plot.show(ui, |plot_ui| {
        for (channel, powers) in spectrum.channels.iter().enumerate() {
            let points = points_of(spectrum, powers, log);
            let name = names.get(channel).map_or("", String::as_str);
            plot_ui.line(Line::new(name, PlotPoints::from(points)).color(colour(channel)).width(1.0));
        }
    });
}

/// The name of channel `channel` of `channels`: Left and Right of a stereo sound, else its number from 1.
fn channel_name(channel: usize, channels: usize) -> String {
    match (channels, STEREO.get(channel)) {
        (2, Some(name)) => (*name).to_owned(),
        (1, _) => "Level".to_owned(),
        _ => format!("Channel {}", channel + 1),
    }
}

/// The points of a channel's `powers`: frequency (its log10 on a `log` axis, which skips 0 Hz) and level in dBFS.
fn points_of(spectrum: &Spectrum, powers: &[f32], log: bool) -> Vec<[f64; 2]> {
    let skip = usize::from(log);
    let point = |(bin, power): (usize, &f32)| {
        let hz = spectrum.frequency(bin);
        let x = if log { hz.log10() } else { hz };
        [x, sw_sound::level(*power).max(FLOOR_DB)]
    };
    powers.iter().enumerate().skip(skip).map(point).collect()
}

/// The frequency a plot's `x` stands for, in hertz.
fn hertz_of(x: f64, log: bool) -> f64 {
    if log { 10f64.powf(x) } else { x }
}

/// A frequency in words: hertz below 1 kHz, kilohertz above.
fn frequency_words(hz: f64) -> String {
    if hz.abs() < 1000.0 {
        format!("{hz:.1} Hz")
    } else {
        format!("{:.3} kHz", hz / 1000.0)
    }
}

/// The hover readout at `position`: the frequency and the level of the bin nearest the pointer, with its channel's
/// name, else those under the pointer.
fn readout(position: &HoverPosition<'_>, log: bool) -> String {
    match position {
        HoverPosition::NearDataPoint { plot_name, position, .. } => {
            let at = format!("{}, {:.*} dBFS", frequency_words(hertz_of(position.x, log)), LEVEL_DECIMALS, position.y);
            if plot_name.is_empty() { at } else { format!("{plot_name}\n{at}") }
        }
        HoverPosition::Elsewhere { position } => {
            format!("{}, {:.*} dBFS", frequency_words(hertz_of(position.x, log)), LEVEL_DECIMALS, position.y)
        }
    }
}

/// A label of the frequency axis at `x`: on a log axis only the 1, 2 and 5 of each decade are named.
fn axis_frequency(x: f64, log: bool) -> String {
    let hz = hertz_of(x, log);
    if log {
        let decade = 10f64.powf(x.floor());
        let named = LOG_LABELS.iter().any(|m| ((hz / decade) - m).abs() < 1e-6);
        if !named {
            return String::new();
        }
    }
    if hz.abs() < 1000.0 {
        format!("{} Hz", trimmed(hz))
    } else {
        format!("{} kHz", trimmed(hz / 1000.0))
    }
}

/// `value` with [AXIS_DECIMALS] decimals at most and no trailing zeros: a grid's step, free of the float's noise.
fn trimmed(value: f64) -> String {
    let text = format!("{value:.AXIS_DECIMALS$}");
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

    #[test]
    fn a_log_axis_names_the_one_two_and_five_of_each_decade() {
        assert_eq!(axis_frequency(2.0, true), "100 Hz");
        assert_eq!(axis_frequency(3.0 + 2f64.log10(), true), "2 kHz");
        assert_eq!(axis_frequency(3.0 + 3f64.log10(), true), "");
    }

    #[test]
    fn a_log_grid_marks_decades_and_their_multiples() {
        let marks = log_grid(GridInput { bounds: (1.0, 2.0), base_step_size: 0.01 });
        assert_eq!(marks.iter().filter(|m| m.step_size == 1.0).count(), 2);
        assert_eq!(marks.iter().filter(|m| m.step_size == 0.1).count(), 8);
    }
}
