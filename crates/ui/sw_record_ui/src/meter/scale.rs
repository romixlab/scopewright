//! The scale a channel is drawn on: where a value stands on it and how it is written, at a width that never changes.

use egui::{FontId, Ui};
use sw_api::sw_session_api::{ChannelReadingOwned, InputScaleOwned};
use ve_theme::UiExt as _;

/// The lowest level the scale of a sound shows, in decibels below full scale.
// spirit-level: allow(exact-units-plain-number) a place on a drawn scale
const FLOOR_DB: f64 = -90.0;

/// The unit of a sound's level.
const DECIBELS: &str = "dB";

/// The unit of a bus.
const PER_SECOND: &str = "/s";

/// What the bar of a sound shows.
const SOUND_TIP: &str = "Level now, against the loudest the input can take (0 dB).\nSolid: average. Pale: peak. \
                         Line: highest peak of the last seconds.\nThe marked zone is where the loudest sounds should land.";

/// The scale a channel is drawn on.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Scale {
    /// Decibels below full scale.
    Sound,
    /// A quantity from `low` to `high`, in `unit`.
    // spirit-level: allow(exact-units-plain-number) the unit is the input's, known only when it runs
    Value { low: f64, high: f64, unit: String },
    /// Items a second, up to `high`.
    // spirit-level: allow(exact-units-plain-number) a rate that is drawn, items a second
    Items { high: f64 },
}

impl Scale {
    /// The scale the input tells, else the one of what its channel gave; a scale without ends reaches over `seen`, the
    /// lowest and the highest value so far with zero between them, and never shrinks, so a bar does not jump.
    // spirit-level: allow(exact-units-plain-number) the unit is the input's, known only when it runs
    pub(super) fn of(told: Option<&InputScaleOwned>, given: Option<&ChannelReadingOwned>, seen: (f64, f64)) -> Self {
        match (told, given) {
            (Some(InputScaleOwned::Range { low, high }), _) => Self::Value {
                low: low.to_f64(),
                high: high.to_f64(),
                unit: high.unit.to_string(),
            },
            (Some(InputScaleOwned::Items), _) | (_, Some(ChannelReadingOwned::Items { .. })) => {
                Self::Items { high: round_up(seen.1.max(10.0)) }
            }
            (_, Some(ChannelReadingOwned::Value { average, .. })) => {
                let (low, high) = around(seen);
                // A channel without a value beside others has no unit either.
                let unit = if average.to_f64().is_finite() {
                    average.unit.to_string()
                } else {
                    String::new()
                };
                Self::Value { low, high, unit }
            }
            (Some(InputScaleOwned::Open), _) => Self::Value { low: 0.0, high: 1.0, unit: String::new() },
            _ => Self::Sound,
        }
    }

    /// Where `value` stands: 0 at the low end, 1 at the high one.
    // spirit-level: allow(exact-units-plain-number) a share of the drawn scale
    pub(super) fn share(&self, value: f64) -> f32 {
        let (low, high) = match self {
            Self::Sound => (FLOOR_DB, 0.0),
            Self::Value { low, high, .. } => (*low, *high),
            Self::Items { high } => (0.0, *high),
        };
        let share = (value - low) / (high - low);
        if share.is_finite() { share.clamp(0.0, 1.0) as f32 } else { 0.0 }
    }

    /// Where a bar starts: at zero, or at the end nearest to it.
    // spirit-level: allow(exact-units-plain-number) a share of the drawn scale
    pub(super) fn start(&self) -> f32 {
        match self {
            Self::Value { .. } => self.share(0.0),
            Self::Sound | Self::Items { .. } => 0.0,
        }
    }

    pub(super) fn unit(&self) -> &str {
        match self {
            Self::Sound => DECIBELS,
            Self::Value { unit, .. } => unit,
            Self::Items { .. } => PER_SECOND,
        }
    }

    /// The digits after the point: as many whatever the value, so the number keeps its width.
    // spirit-level: allow(exact-units-plain-number) a count of digits for `format!`
    fn decimals(&self) -> usize {
        match self {
            Self::Sound => 1,
            Self::Value { low, high, .. } => decimals(high - low),
            Self::Items { .. } => 0,
        }
    }

    /// `value` as it is written on this scale.
    // spirit-level: allow(exact-units-plain-number) the unit is the input's, known only when it runs
    pub(super) fn number(&self, value: f64) -> String {
        let written = format!("{value:.digits$}", digits = self.decimals());
        // no minus before a zero
        let is_zero = written.chars().all(|c| matches!(c, '-' | '0' | '.'));
        if is_zero {
            written.replace('-', "")
        } else {
            written.replace('-', "−")
        }
    }

    /// The widest number of this scale.
    pub(super) fn widest(&self) -> String {
        match self {
            Self::Sound => self.number(-100.0),
            Self::Value { low, high, .. } => {
                let (low, high) = (self.number(*low), self.number(*high));
                if low.chars().count() > high.chars().count() { low } else { high }
            }
            Self::Items { high } => self.number(*high),
        }
    }

    pub(super) fn bar_tip(&self) -> String {
        match self {
            Self::Sound => SOUND_TIP.to_owned(),
            Self::Value { low, high, unit } => {
                let (low, high) = (self.number(*low), self.number(*high));
                format!("Value now, from {low} to {high} {unit}.\nSolid: average. Pale: highest. Line: highest of the last seconds.")
            }
            Self::Items { .. } => "Traffic now, items a second".to_owned(),
        }
    }

    pub(super) fn number_tip(&self) -> String {
        match self {
            Self::Sound => "Highest peak of the last seconds, in decibels below full scale (dB). −∞: every sample is zero.".to_owned(),
            Self::Value { unit, .. } => format!("Average now, in {unit}"),
            Self::Items { .. } => "Items a second, over the last second".to_owned(),
        }
    }
}

/// The widths of the numbers and of the units of an input, in points: the same for every channel, so its bars line up.
#[derive(Debug, Clone, Copy)]
pub(super) struct Widths {
    pub(super) number: f32,
    pub(super) unit: f32,
}

impl Widths {
    /// The widths that hold every one of `scales`, its numbers in `font`.
    pub(super) fn of(ui: &mut Ui, scales: &[Scale], font: &FontId) -> Self {
        let small = ui.tokens().type_scale.caption.font_id();
        let mut widths = Self { number: 0.0, unit: 0.0 };
        for (at, scale) in scales.iter().enumerate() {
            // most channels have the scale of the one before
            if at > 0 && scales.get(at - 1) == Some(scale) {
                continue;
            }
            widths.number = widths.number.max(text_width(ui, &scale.widest(), font));
            widths.unit = widths.unit.max(text_width(ui, scale.unit(), &small));
        }
        widths
    }
}

/// The width `text` takes in `font`, in points.
fn text_width(ui: &Ui, text: &str, font: &FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font.clone(), ui.visuals().text_color())
        .size()
        .x
        .ceil()
}

/// The digits after the point for a scale `span` long: a thousandth of an ampere of 3 A, and as fine for less.
// spirit-level: allow(exact-units-plain-number) a count of digits for `format!`
fn decimals(span: f64) -> usize {
    let magnitude = span.abs().log10().floor();
    if !magnitude.is_finite() {
        return 3;
    }
    match magnitude as i32 {
        below if below < 0 => usize::try_from(3 - below).map_or(9, |digits| digits.min(9)),
        0 | 1 => 3,
        above => usize::try_from(4 - above).unwrap_or(0),
    }
}

/// The round ends of a scale that holds the values from `lowest` to `highest`, and zero.
// spirit-level: allow(exact-units-plain-number) the unit is the input's, known only when it runs
fn around((lowest, highest): (f64, f64)) -> (f64, f64) {
    if lowest < 0.0 {
        let high = if highest > 0.0 { round_up(highest) } else { 0.0 };
        (-round_up(-lowest), high)
    } else {
        (0.0, round_up(highest))
    }
}

/// The next 1, 2 or 5 with zeros that is not below `value`; 1 for nothing.
// spirit-level: allow(exact-units-plain-number) the unit is the input's, known only when it runs
fn round_up(value: f64) -> f64 {
    if !(value.is_finite() && value > 0.0) {
        return 1.0;
    }
    let decade = 10_f64.powf(value.log10().floor());
    [1.0, 2.0, 5.0]
        .into_iter()
        .map(|step| step * decade)
        .find(|top| *top >= value)
        .unwrap_or(10.0 * decade)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volts(low: f64, high: f64) -> Scale {
        Scale::Value { low, high, unit: "V".to_owned() }
    }

    #[test]
    fn a_number_keeps_its_width() {
        assert_eq!(Scale::Sound.number(-3.04), "−3.0");
        assert_eq!(Scale::Sound.number(-0.04), "0.0");
        assert_eq!(Scale::Sound.widest(), "−100.0");
        let power = volts(0.0, 21.0);
        assert_eq!(power.number(5.02), "5.020");
        assert_eq!(power.widest(), "21.000");
        assert_eq!(volts(0.0, 3.3).number(1.65), "1.650");
        assert_eq!(volts(-10.0, 10.0).widest(), "−10.000");
        assert_eq!(volts(0.0, 0.05).number(0.012), "0.01200");
        assert_eq!(Scale::Items { high: 200.0 }.number(49.7), "50");
    }

    #[test]
    fn a_scale_without_ends_reaches_the_highest_value() {
        assert_eq!([0.0, 1.0, 1.1, 21.0, 99.0].map(round_up), [1.0, 1.0, 2.0, 50.0, 100.0]);
        assert_eq!(Scale::of(Some(&InputScaleOwned::Items), None, (0.0, 140.0)), Scale::Items { high: 200.0 });
    }

    #[test]
    fn a_scale_without_ends_reaches_below_zero() {
        assert_eq!(around((0.0, 2.5)), (0.0, 5.0));
        assert_eq!(around((-0.3, 2.5)), (-0.5, 5.0));
        assert_eq!(around((-0.3, 0.0)), (-0.5, 0.0));
        assert_eq!(volts(-0.5, 0.0).start(), 1.0, "a bar of a negative value grows from the right");
        assert_eq!(volts(-20.0, 5.0).widest(), "−20.000", "the minus has its room");
    }

    #[test]
    fn a_share_stays_on_the_scale() {
        assert_eq!(Scale::Sound.share(-90.0), 0.0);
        assert_eq!(Scale::Sound.share(-45.0), 0.5);
        assert_eq!(Scale::Sound.share(3.0), 1.0);
        assert_eq!(volts(-10.0, 10.0).start(), 0.5);
        assert_eq!(volts(0.0, 0.0).share(1.0), 0.0, "a scale with one end twice");
    }
}
