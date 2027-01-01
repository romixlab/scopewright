//! What the Spectrum view reads in numbers: the cursors and what lies between them, the tones, which of them are
//! harmonics, and how clean the fundamental is.

use crate::chart::CURSORS;
use crate::compute::{Excess, Lines};
use crate::look::Look;
use exact_units::format::{Decimals, Field, Held, SignPlace};
use exact_units::units::{Hertz, Ratio};
use exact_units::{Prefix, Unit as _};
use sw_sound::{Figures, Power, Spectrum, Tone, ToneIs, channel_name};
use ve_chart::Series;
use ve_theme::props::{Facts, ListRow, ListView, ScalarField, hint, notice};
use ve_theme::{Tip, Tokens};

/// A frequency in the readout: to a tenth of a hertz, four decimals at most, in the one prefix of the axis.
const FREQUENCY: Field = Field::live(Decimals::DownTo { step: -1, most: 4 }).sign(SignPlace::WhenNegative);
/// A level in the readout, in dB: tenths.
const LEVEL: Field = Field::live(Decimals::Places(1)).prefix(Prefix::Unit);
/// The levels a readout keeps room for, in dB.
const LEVELS: [f64; 2] = [-160.0, 0.0];
/// Most decimals of a sample rate in the heading.
const RATE_DECIMALS: usize = 6;
/// The width of a cursor's field, in points.
const FIELD_PX: f32 = 116.0;

/// `value` with [RATE_DECIMALS] decimals at most and no trailing zeros.
pub(super) fn trimmed(value: f64) -> String {
    let text = format!("{value:.RATE_DECIMALS$}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// `hertz` on an axis with these `ends`, every one as wide.
fn frequency(hertz: f64, ends: [f64; 2]) -> String {
    let mut held = Held::new();
    FREQUENCY.range(&mut held, ends[0], ends[1], &Hertz::EXPR);
    FREQUENCY.show(&mut held, Some(hertz), &Hertz::EXPR).to_string()
}

/// `db` in tenths, every one as wide.
fn level(db: f64) -> String {
    let mut held = Held::new();
    LEVEL.range(&mut held, LEVELS[0], LEVELS[1], &Ratio::EXPR);
    LEVEL.show(&mut held, Some(db), &Ratio::EXPR).number().to_string()
}

/// `power`, a ratio, in dB.
fn decibels(power: Power) -> f64 {
    10.0 * power.get().log10()
}

/// The frequency of `tone` to a tenth of a hertz, in a prefix of its own as on the ticks: `62.5 Hz`, `1.5 kHz`.
fn tone_frequency(tone: &Tone) -> String {
    ve_chart::Unit::new("Hz").text((tone.frequency.get() * 10.0).round() / 10.0)
}

/// What `tone` is called: H1 is the fundamental, H2 twice it.
pub(super) fn tone_name(tone: &Tone) -> String {
    match tone.is {
        ToneIs::Fundamental => "H1".to_owned(),
        ToneIs::Harmonic(times) => format!("H{times}"),
        ToneIs::Other => tone_frequency(tone),
    }
}

/// A limit passed, in words.
pub(super) fn words_of_excess(excess: &Excess) -> String {
    let at = ve_chart::Unit::new("Hz").text(excess.at.round());
    format!("Over the limit by {:.1} dB at {at}", excess.by)
}

/// The level of `line`, a channel of `spectrum`, at `hertz`; `None` beyond its ends.
pub(super) fn level_at(line: &Series, spectrum: &Spectrum, hertz: f64) -> Option<f64> {
    let bin = (hertz / spectrum.bin_width() + spectrum.zero_bin() as f64).round();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "0 or more, a float cast saturates"
    )]
    let bin = (bin >= 0.0).then_some(bin as usize)?;
    (bin < line.len()).then(|| line.point(bin)[1])
}

/// The line the cursors and the tones are read on: the average while it is drawn, else the level.
fn read_line(lines: &Lines, channel: usize) -> Option<&Series> {
    lines.average.get(channel).or_else(|| lines.level.get(channel))
}

/// The level a cursor at `hertz` reads of `channel`, in words; `None` beyond the line's ends.
pub(super) fn level_at_cursor((spectrum, lines): (&Spectrum, &Lines), channel: usize, hertz: f64) -> Option<String> {
    let level = level_at(read_line(lines, channel)?, spectrum, hertz)?;
    Some(format!("{level:.1} {}", lines.reference.unit()).replace('-', "\u{2212}"))
}

/// The cursors as text: each with its frequency and level, then B less A. Empty without a cursor.
pub(super) fn cursors_text((spectrum, lines): (&Spectrum, &Lines), look: &Look) -> String {
    let unit = lines.reference.unit();
    let read = look.cursors.map(|at| {
        let at = at?;
        Some((at, read_line(lines, look.channel).and_then(|line| level_at(line, spectrum, at))))
    });
    let said = |read: Option<f64>, unit: &str| read.map_or_else(|| "no level".to_owned(), |read| format!("{} {unit}", level(read)));
    let mut parts: Vec<String> = read
        .iter()
        .zip(CURSORS)
        .filter_map(|(read, name)| {
            let (at, level) = (*read)?;
            Some(format!("{name} {}  {}", frequency(at, lines.across), said(level, unit)))
        })
        .collect();
    if let [Some(a), Some(b)] = read {
        let apart = a.1.zip(b.1).map(|(a, b)| b - a);
        let half = lines.across[1] - lines.across[0];
        parts.push(format!("B \u{2212} A {}  {}", frequency(b.0 - a.0, [-half, half]), said(apart, "dB")));
    }
    parts.join("   ")
}

/// The row of the cursors: where each is, to type too, the levels there and what lies between.
pub(super) fn cursors(ui: &mut egui::Ui, (spectrum, lines): (&Spectrum, &Lines), look: &mut Look) {
    if look.cursors == [None; 2] {
        hint(ui, "Click the chart for cursor A, Shift and click for cursor B.");
        return;
    }
    let text = cursors_text((spectrum, lines), look);
    ui.horizontal_wrapped(|ui| {
        for (at, name) in look.cursors.iter_mut().zip(CURSORS) {
            let Some(hertz) = at else { continue };
            let field = ScalarField::new(hertz).unit("Hz").decimals(1).width(FIELD_PX);
            let field = field.range(lines.across[0]..=lines.across[1]).speed(spectrum.bin_width());
            ui.add(field.id_salt(("spectrum.cursor", name)).tooltip(format!("The frequency of cursor {name}")));
            let clear = Tip::new(format!("Take cursor {name} away")).show(ui.small_button(format!("× {name}")));
            if clear.clicked() {
                *at = None;
            }
        }
        let about = "The frequency of each cursor and the level of the bin there, on the average while that is drawn, then \
                     how far B is from A.";
        Tip::new("Cursors").text(about).show(ui.monospace(text));
    });
}

/// The limits passed, each as a line that says where and by how much.
pub(super) fn passed(ui: &mut egui::Ui, lines: &Lines) {
    for excess in &lines.passed {
        notice(ui, ve_theme::Tone::Crit, words_of_excess(excess));
    }
}

/// The tones and the figures of the fundamental beside or under the chart, at most `height` points for the list. `read`
/// is the frequency read on the chart: its tone is marked. The frequency of the tone under the pointer.
pub(super) fn tones(ui: &mut egui::Ui, (lines, sound): (&Lines, bool), look: &mut Look, (read, height): (Option<f64>, f32)) -> Option<f64> {
    channel(ui, (lines.level.len(), sound), &mut look.channel);
    let unit = lines.reference.of_tones().unit();
    let fundamental = lines.tones.fundamental().map(|tone| decibels(tone.power));
    let mut under = None;
    if lines.tones.tones.is_empty() {
        hint(ui, "No tone stands out of the noise.");
        return None;
    }
    ListView::new("spectrum.tones").max_height(height).show(ui, |list| {
        for tone in &lines.tones.tones {
            let at = tone.frequency.get();
            let db = decibels(tone.power);
            let name = match tone.is {
                ToneIs::Other => "Tone".to_owned(),
                _ => tone_name(tone),
            };
            let below = fundamental.map_or(0.0, |first| db - first);
            let trail = format!("{} {unit}  {} dBc", level(db + lines.of_tones), level(below));
            let is_read = read.is_some_and(|read| (read - at).abs() <= lines.least * 2.0);
            let row = ListRow::new(format!("{name}  {}", tone_frequency(tone))).trail(trail).selected(is_read);
            let row = list.row(row.tooltip(about_tone(tone)));
            if row.hovered() {
                under = Some(at);
            }
            if row.clicked() {
                look.cursors[usize::from(list.ui().input(|input| input.modifiers.shift))] = Some(at);
            }
            row.context_menu(|ui| tone_menu(ui, look, (tone.is, at)));
        }
    });
    if look.fundamental.is_some() && ui.link("Count from the strongest tone").clicked() {
        look.fundamental = None;
    }
    if let Some(figures) = &lines.tones.figures {
        facts(ui, figures, (lines.of_tones, unit));
    }
    under
}

/// What a row of the list says on hover.
fn about_tone(tone: &Tone) -> String {
    let is = match tone.is {
        ToneIs::Fundamental => "The fundamental, from which harmonics are counted.".to_owned(),
        ToneIs::Harmonic(times) => format!("Harmonic {times} of the fundamental: {times} times its frequency."),
        ToneIs::Other => "A tone that is no harmonic of the fundamental.".to_owned(),
    };
    format!(
        "{is} Its power is that of its whole peak, then how it stands to the fundamental (dBc). A click puts cursor A \
         there, Shift and a click cursor B; the right button chooses the fundamental."
    )
}

/// The menu of a tone.
fn tone_menu(ui: &mut egui::Ui, look: &mut Look, (is, at): (ToneIs, f64)) {
    let off = (is == ToneIs::Fundamental).then_some("It is the fundamental now");
    let button = ve_theme::menu::LinkButton::new("Count harmonics from it");
    let button = button
        .tooltip("Takes this tone as the fundamental and follows it as it moves")
        .disabled_because(off);
    if ui.add(button).clicked() {
        look.fundamental = Some(at);
        ui.close();
    }
    cursor_entries(ui, look, at);
}

/// The menu entries that put a cursor at `hertz`.
pub(super) fn cursor_entries(ui: &mut egui::Ui, look: &mut Look, hertz: f64) {
    for (at, name) in look.cursors.iter_mut().zip(CURSORS) {
        let button = ve_theme::menu::LinkButton::new(format!("Cursor {name} here"));
        if ui.add(button.tooltip(format!("Puts cursor {name} at this frequency"))).clicked() {
            *at = Some(hertz);
            ui.close();
        }
    }
}

/// The choice of the channel whose tones are listed, where there are several.
fn channel(ui: &mut egui::Ui, (count, sound): (usize, bool), picked: &mut usize) {
    if count < 2 {
        *picked = 0;
        return;
    }
    *picked = (*picked).min(count - 1);
    ui.horizontal_wrapped(|ui| {
        for channel in 0..count {
            let name = channel_name(channel, (count, sound));
            let option = ui.selectable_value(picked, channel, name.as_str());
            Tip::new(name).text("Lists the tones of this channel; the cursors read it too").show(option);
        }
    });
}

/// How clean the fundamental is: words of `figures`, a name, a value and what it is, each. The noise is in `unit`, `offset`
/// dB over its level at full scale.
fn words(figures: &Figures, (offset, unit): (f64, &str)) -> Vec<(&'static str, String, &'static str)> {
    // the minus sign of the list
    let tenths = |level: f64| format!("{level:.1}").replace('-', "\u{2212}");
    let share = |ratio: Power| format!("{:.4} %  ({} dB)", ratio.get().sqrt() * 100.0, tenths(decibels(ratio)));
    let none = || "none above the noise".to_owned();
    vec![
        (
            "THD",
            figures.distortion.map_or_else(none, share),
            "Total harmonic distortion: the harmonics found, together, over the fundamental.",
        ),
        (
            "THD+N",
            share(figures.distortion_and_noise),
            "Distortion and noise: all but the fundamental and 0 Hz, over the fundamental.",
        ),
        (
            "SNR",
            format!("{} dB", tenths(decibels(figures.signal_to_noise))),
            "The fundamental over the noise, harmonics and 0 Hz left out.",
        ),
        (
            "SFDR",
            figures.spurious_free.map_or_else(none, |ratio| format!("{} dB", tenths(decibels(ratio)))),
            "The range free of spurious tones: the fundamental over the next strongest tone, a harmonic too.",
        ),
        (
            "Noise",
            format!("{} {unit}", tenths(decibels(figures.noise) + offset)),
            "The noise over the whole band, together.",
        ),
    ]
}

/// The figures as facts.
fn facts(ui: &mut egui::Ui, figures: &Figures, of: (f64, &str)) {
    ui.add_space(Tokens::of_ui(ui).space.s);
    Facts::new("spectrum.figures").show(ui, |facts| {
        for (name, value, about) in words(figures, of) {
            facts.fact(name, value, about);
        }
    });
}

/// The tones, the figures and the cursors as lines of text, for a picture.
pub(super) fn notes((spectrum, lines): (&Spectrum, &Lines), look: &Look) -> Vec<String> {
    let mut notes = Vec::new();
    if !look.no_peaks {
        let unit = lines.reference.of_tones().unit();
        let tone = |tone: &Tone| {
            let at = tone_frequency(tone);
            let name = if tone.is == ToneIs::Other {
                "Tone".to_owned()
            } else {
                tone_name(tone)
            };
            format!("{name} {at} {:.1} {unit}", decibels(tone.power) + lines.of_tones)
        };
        notes.push(lines.tones.tones.iter().map(tone).collect::<Vec<_>>().join(" · "));
        if let Some(figures) = &lines.tones.figures {
            let figure = |(name, value, _): (&str, String, &str)| format!("{name} {value}");
            notes.push(words(figures, (lines.of_tones, unit)).into_iter().map(figure).collect::<Vec<_>>().join(" · "));
        }
    }
    notes.push(cursors_text((spectrum, lines), look));
    notes.retain(|note| !note.is_empty());
    notes
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ends of the axis of a sound at 48 kHz, in hertz.
    const SOUND: [f64; 2] = [0.0, 24_000.0];

    #[test]
    fn a_readout_keeps_its_width_and_its_prefix_over_the_whole_axis() {
        assert_eq!(frequency(991.0, SOUND), "\u{2007}0.9910 kHz");
        assert_eq!(level(-31.4), "\u{2007}\u{2212}31.4");
        let wide = (frequency(12_345.6, SOUND), level(-120.0));
        assert_eq!(wide, ("12.3456 kHz".to_owned(), "\u{2212}120.0".to_owned()));
        for (hz, db) in [(0.0, 0.0), (999.9, -9.9), (1_000.1, -10.1), (23_999.0, -159.9)] {
            assert_eq!(frequency(hz, SOUND).chars().count(), wide.0.chars().count(), "{hz} Hz");
            assert_eq!(level(db).chars().count(), wide.1.chars().count(), "{db} dB");
        }
    }

    #[test]
    fn a_rate_has_no_trailing_zeros() {
        assert_eq!(trimmed(48_000.0), "48000");
        assert_eq!(trimmed(11_025.5), "11025.5");
    }
}
