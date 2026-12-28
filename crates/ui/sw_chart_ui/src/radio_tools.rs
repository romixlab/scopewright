//! The settings of constellation, spectral mask and waterfall.

use crate::timing_tools::{CHANNELS_MAX, channel, pair};
use crate::tip;
use crate::tools::{DRAG, MICRO, time};
use sw_chart_tracks::{ChartKind, Figure, MASK_POINTS_MAX, MODULATIONS, MaskReference, POINTS, RadioSettings, Spec};
use ve_theme::Tip;

/// The time of a symbol when it is switched on and no chart tells one, in seconds.
const SYMBOL: f64 = 1e-6;
/// How far over the highest level a new mask lies, in decibels.
const OVER: f64 = 3.0;
/// The smallest step of a frequency by a point of a drag, in hertz.
const HERTZ_STEP: f64 = 1.0;
/// The step of a level by a point of a drag, in decibels.
pub(crate) const LEVEL_STEP: f64 = 0.1;
/// How high the list of a mask's points grows before it scrolls, in points.
const MASK_HEIGHT_MAX: f32 = 200.0;
/// Bandwidths there can be, in hertz.
const BANDWIDTHS: core::ops::RangeInclusive<f64> = 1e-6..=1e12;

/// The settings of the chart of a radio signal `wanted`; `figure` is the one shown now.
pub(crate) fn ui(ui: &mut egui::Ui, wanted: &mut Spec, figure: Option<&Figure>) {
    let kind = wanted.kind;
    let settings = &mut wanted.settings.radio;
    match kind {
        ChartKind::Constellation => symbols(ui, settings, figure),
        ChartKind::Waterfall => {
            points(ui, settings);
            colours(ui, settings, figure);
        }
        _ => {
            points(ui, settings);
            bandwidth(ui, settings, figure);
            mask(ui, settings, figure);
        }
    }
    channel(ui, &mut settings.channel);
    quadrature(ui, (kind, settings));
}

/// The number called `name` that was read of the chart shown.
pub(crate) fn told(figure: Option<&Figure>, name: &str) -> Option<f64> {
    figure?.read.pointer(name)?.as_f64()
}

/// What a constellation is held against, and when its symbols are.
fn symbols(ui: &mut egui::Ui, settings: &mut RadioSettings, figure: Option<&Figure>) {
    ui.horizontal_wrapped(|ui| {
        let _name = ui.label("Modulation");
        for (scheme, _, name) in MODULATIONS {
            let about = "The points that can be sent. The error of each symbol is that to the nearest of them.";
            if tip(name, about, ui.add(egui::Button::selectable(settings.scheme == scheme, name))).clicked() {
                settings.scheme = scheme;
            }
        }
    });
    let about = "The exact time of one symbol. Its middle is found where the error is the least. Off: each sample is one symbol.";
    let found = told(figure, "/symbol_s").unwrap_or(SYMBOL);
    let before = settings.symbol;
    time(ui, ("Symbol time", about), (&mut settings.symbol, found), MICRO);
    if settings.symbol != before {
        // a clock given exactly was of the old time
        settings.symbol_start = None;
    }
    let about = "On: the symbols are scaled to the mean power of the points, for a receiver without a scale. Off: a wrong gain counts as \
                 error.";
    let _shown = tip("Scale", about, ui.checkbox(&mut settings.levelled, "Scale to the points"));
    let about = "On: errors are in parts of the outermost point. Off: of the root mean square of all points.";
    let _shown = tip("Reference", about, ui.checkbox(&mut settings.of_peak, "Error of the peak"));
}

/// How many samples a frame of a spectrum has.
fn points(ui: &mut egui::Ui, settings: &mut RadioSettings) {
    ui.horizontal(|ui| {
        let _name = ui.label("Samples a frame");
        let shown = settings.points.map_or_else(|| "usual".to_owned(), |points| points.to_string());
        let list = egui::ComboBox::from_id_salt("chart.points").selected_text(shown);
        let list = list.show_ui(ui, |ui| {
            let _usual = ui.selectable_value(&mut settings.points, None, "usual");
            let [least, most] = POINTS.map(u32::ilog2);
            for points in (least..=most).map(|power| 1_u32 << power) {
                let _points = ui.selectable_value(&mut settings.points, Some(points), points.to_string());
            }
        });
        let about = "How many samples each spectrum is made of. More tell frequencies apart that are closer, fewer tell moments apart that \
                     are closer.";
        let _shown = tip("Samples a frame", about, list.response);
    });
}

/// Over how many hertz each level is summed.
fn bandwidth(ui: &mut egui::Ui, settings: &mut RadioSettings, figure: Option<&Figure>) {
    let about = "Over how many hertz the power of each level is summed, as a rule for the mask says it. Off: one step of the spectrum.";
    let usual = told(figure, "/bandwidth_hz").unwrap_or(HERTZ_STEP);
    ui.horizontal(|ui| {
        let mut is_set = settings.bandwidth.is_some();
        if tip("Bandwidth", about, ui.checkbox(&mut is_set, "Bandwidth")).changed() {
            settings.bandwidth = is_set.then_some(usual);
        }
        let mut width = settings.bandwidth.unwrap_or(usual);
        let off = (!is_set).then_some("Switch it on to set the bandwidth.");
        let speed = width * DRAG;
        let field = egui::DragValue::new(&mut width).range(BANDWIDTHS).speed(speed).suffix(" Hz");
        if Tip::new("Bandwidth").text(about).off_because(off).show(ui.add_enabled(is_set, field)).changed() {
            settings.bandwidth = Some(width);
        }
    });
}

/// The mask: its points, and what they count from.
fn mask(ui: &mut egui::Ui, settings: &mut RadioSettings, figure: Option<&Figure>) {
    let about = "The highest level allowed at each frequency, in straight lines from point to point. The parts over it are marked.";
    let mut has_mask = !settings.mask.is_empty();
    if tip("Mask", about, ui.checkbox(&mut has_mask, "Mask")).changed() {
        settings.mask = if has_mask { new_mask(figure) } else { Vec::new() };
        settings.mirrored = false;
    }
    if !has_mask {
        return;
    }
    // one side of a mask begins at its middle
    let least = if settings.mirrored { 0.0 } else { f64::MIN };
    mask_points(ui, (&mut settings.mask, least));
    let about = "On: the points are of the side above the middle, and hold for the one below it too.";
    if tip("Both sides", about, ui.checkbox(&mut settings.mirrored, "Same below the middle")).changed() && settings.mirrored {
        settings.mask = above(&settings.mask);
    }
    ui.horizontal(|ui| {
        let about = "The frequency that those of the mask count from. 0 Hz is the middle of a signal with I and Q.";
        let _name = ui.label("Middle");
        let speed = step(settings.center);
        let field = egui::DragValue::new(&mut settings.center).speed(speed).suffix(" Hz");
        let _shown = tip("Middle of the mask", about, ui.add(field));
    });
    reference(ui, &mut settings.reference, figure);
}

/// What the levels of the mask count from.
fn reference(ui: &mut egui::Ui, reference: &mut MaskReference, figure: Option<&Figure>) {
    ui.horizontal(|ui| {
        let _name = ui.label("Levels from");
        let highest = told(figure, "/mask/reference").unwrap_or(0.0);
        let level = match *reference {
            MaskReference::Of(level) => level,
            _ => highest,
        };
        let choices = [
            (MaskReference::Absolute, "0 dB", "The levels of the mask are in the unit of the spectrum."),
            (
                MaskReference::Highest,
                "the highest",
                "The levels count from the highest level of the spectrum within the mask.",
            ),
            (
                MaskReference::Of(level),
                "a level",
                "The levels count from this level, such as the power of the carrier measured before.",
            ),
        ];
        for (choice, name, about) in choices {
            if tip(name, about, ui.add(egui::Button::selectable(*reference == choice, name))).clicked() {
                *reference = choice;
            }
        }
        if let MaskReference::Of(level) = reference {
            let field = egui::DragValue::new(level).speed(LEVEL_STEP).suffix(" dB");
            let _shown = tip("Level", "The level that the mask counts from.", ui.add(field));
        }
    });
}

/// A flat mask over all of the spectrum shown, a little above its highest level.
fn new_mask(figure: Option<&Figure>) -> Vec<[f64; 2]> {
    let level = told(figure, "/highest/level").map_or(0.0, |level| (level + OVER).round());
    let line = figure.and_then(|figure| match &figure.chart.panes.first()?.layers.first()?.mark {
        ve_chart::Mark::Line(line) if line.len() > 1 => Some([line.point(0)[0], line.point(line.len() - 1)[0]]),
        _ => None,
    });
    let [from, to] = line.unwrap_or([0.0, 1.0]);
    vec![[from, level], [to, level]]
}

/// The part of `mask` from 0 Hz up, so that it can stand for both sides.
fn above(mask: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut above: Vec<[f64; 2]> = mask.iter().copied().filter(|point| point[0] >= 0.0).collect();
    // the limit at the middle itself
    if let Some(pair) = mask.windows(2).find(|pair| pair[0][0] < 0.0 && pair[1][0] > 0.0) {
        let share = -pair[0][0] / (pair[1][0] - pair[0][0]);
        above.insert(0, [0.0, pair[0][1] + share * (pair[1][1] - pair[0][1])]);
    }
    if above.len() > 1 && above.first().map(|point| point[0]) < above.last().map(|point| point[0]) {
        return above;
    }
    // all of it lies below: turned over
    let mut turned: Vec<[f64; 2]> = mask.iter().rev().map(|[at, level]| [-at, *level]).collect();
    turned.retain(|point| point[0] >= 0.0);
    turned
}

/// The points of a mask from the frequency `least` up, each with its frequency and level, and what adds and removes one.
fn mask_points(ui: &mut egui::Ui, (mask, least): (&mut Vec<[f64; 2]>, f64)) {
    let mut removed = None;
    let mut added = None;
    let few = (mask.len() <= 2).then_some("A mask has two points at least. Switch it off to have none.");
    let many = (mask.len() >= MASK_POINTS_MAX).then(|| format!("A mask has {MASK_POINTS_MAX} points at most."));
    let list = egui::ScrollArea::vertical().id_salt("chart.mask").max_height(MASK_HEIGHT_MAX);
    list.show(ui, |ui| {
        for n in 0..mask.len() {
            // between its neighbours, so that the frequencies stay in order; the ends stay apart
            let low = n.checked_sub(1).map_or(least, |before| mask[before][0]);
            let high = mask.get(n + 1).map_or(f64::MAX, |after| after[0]);
            let mut wanted = mask[n];
            ui.horizontal(|ui| {
                let _number = ui.label(format!("{}", n + 1));
                let speed = step(wanted[0]);
                let field = egui::DragValue::new(&mut wanted[0]).range(low..=high).speed(speed).suffix(" Hz");
                let about = "The frequency of this point, from the middle of the mask. Two points at one frequency are a step.";
                let _shown = tip("Frequency", about, ui.add(field));
                let field = egui::DragValue::new(&mut wanted[1]).speed(LEVEL_STEP).suffix(" dB");
                let _shown = tip("Level", "The highest level allowed there.", ui.add(field));
                let add = ui.add_enabled(many.is_none(), egui::Button::new("+"));
                if add.clicked() {
                    added = Some(n);
                }
                let _shown = Tip::new("Add a point").text("A new point after this one.").off_because(many.as_deref()).show(add);
                let remove = ui.add_enabled(few.is_none(), egui::Button::new("\u{2212}"));
                if remove.clicked() {
                    removed = Some(n);
                }
                let _shown = Tip::new("Remove").text("Takes this point out of the mask.").off_because(few).show(remove);
            });
            let mut changed = mask.clone();
            changed[n] = wanted;
            if has_width(&changed) {
                *mask = changed;
            }
        }
    });
    if let Some(n) = added {
        // half way to the next one, or a step at the end
        let next = mask.get(n + 1).copied().unwrap_or(mask[n]);
        mask.insert(n + 1, [f64::midpoint(mask[n][0], next[0]), f64::midpoint(mask[n][1], next[1])]);
    }
    if let Some(n) = removed {
        let mut rest = mask.clone();
        rest.remove(n);
        if has_width(&rest) {
            *mask = rest;
        }
    }
}

/// Whether the first frequency of `mask` is under the last.
fn has_width(mask: &[[f64; 2]]) -> bool {
    mask.first().zip(mask.last()).is_some_and(|(first, last)| first[0] < last[0])
}

/// How much `frequency` changes by a point of a drag.
pub(crate) fn step(frequency: f64) -> f64 {
    (frequency.abs() * DRAG).max(HERTZ_STEP)
}

/// The levels with the faintest and the strongest colour.
fn colours(ui: &mut egui::Ui, settings: &mut RadioSettings, figure: Option<&Figure>) {
    let about = "The levels with the faintest and the strongest colour. Off: from the middle level, which is the noise where signals take \
                 less than half of the picture, to the highest.";
    let low = told(figure, "/middle_level").unwrap_or(-100.0).round();
    let high = told(figure, "/strongest/level").unwrap_or(0.0).round().max(low + 1.0);
    let mut is_set = settings.colours.is_some();
    if tip("Colours", about, ui.checkbox(&mut is_set, "Levels of the colours")).changed() {
        settings.colours = is_set.then_some([low, high]);
    }
    if let Some(colours) = &mut settings.colours {
        pair(ui, ("Levels", about), (colours, LEVEL_STEP), [f64::MIN, f64::MAX]);
    }
}

/// The channel that is Q.
fn quadrature(ui: &mut egui::Ui, (kind, settings): (ChartKind, &mut RadioSettings)) {
    let about = match kind {
        ChartKind::Constellation => {
            "Only for lanes without complex samples: the channel that is Q, the one above being I. Off: the channel after it."
        }
        _ => {
            "Only for lanes without complex samples: the channel that is Q, the one above being I. The spectrum then has frequencies \
             below 0 too. Off: the channel is a signal of its own."
        }
    };
    ui.horizontal(|ui| {
        let next = settings.channel.saturating_add(1);
        let mut is_set = settings.quadrature.is_some();
        if tip("Q channel", about, ui.checkbox(&mut is_set, "Q channel")).changed() {
            settings.quadrature = is_set.then_some(next);
        }
        let mut number = settings.quadrature.unwrap_or(next).saturating_add(1);
        let off = (!is_set).then_some("Switch it on to choose the channel.");
        let field = egui::DragValue::new(&mut number).range(1..=CHANNELS_MAX);
        if Tip::new("Q channel").text(about).off_because(off).show(ui.add_enabled(is_set, field)).changed() {
            settings.quadrature = Some(number.saturating_sub(1));
        }
    });
    if settings.quadrature == Some(settings.channel) {
        // I and Q are never one channel
        settings.quadrature = Some(if settings.channel == 0 { 1 } else { settings.channel - 1 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_side_of_a_mask_starts_at_its_middle() {
        assert_eq!(above(&[[-2.0, -40.0], [2.0, 0.0]]), [[0.0, -20.0], [2.0, 0.0]]);
        assert_eq!(above(&[[-2.0, -40.0], [-1.0, 0.0]]), [[1.0, 0.0], [2.0, -40.0]]);
        assert_eq!(above(&[[0.0, 1.0], [2.0, 0.0]]), [[0.0, 1.0], [2.0, 0.0]]);
    }
}
