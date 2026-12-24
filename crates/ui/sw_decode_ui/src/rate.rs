//! How fast a decoder decodes, in words (DEC-6).

use egui::Ui;
use exact_units::format::{Decimals, Field, Held, NoUnit, SignPlace};
use exact_units::{Fixed, Nanos, Prefix, Rounding, prefix};
use sw_api::sw_session_api::DecodeRate;
use ve_theme::{Tip, Tone};

/// The most a decoder that keeps up is behind: it reads the recording as it is written, some of a second late.
const LATE_MAX: Nanos<u64> = Nanos::new(2_000_000_000);

/// A whole number, never negative, its digits in groups of three.
const WHOLE: Field = Field::live(Decimals::Places(0)).sign(SignPlace::WhenNegative).prefix(Prefix::Unit);

/// How one reads.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Said {
    text: String,
    is_late: bool,
}

/// `rate` in words: what it decodes, what arrives, and whether it keeps up.
fn said(rate: &DecodeRate) -> Said {
    let is_late = rate.behind > LATE_MAX;
    let decoded = format!("decodes {} bytes/s", grouped(rate.decoded.get()));
    let input = match rate.arrived.get() {
        0 => "no input now".to_owned(),
        arrived => format!("input {} bytes/s", grouped(arrived)),
    };
    let ends = if is_late {
        let whole = rate.behind.to_rounded::<prefix::One, u64>(Rounding::Floor);
        format!("{} s behind", grouped(whole.map_or(u64::MAX, Fixed::get)))
    } else {
        "keeps up".to_owned()
    };
    Said { text: format!("{decoded}, {input}, {ends}"), is_late }
}

/// What the tooltip of `rate` says.
fn about(rate: &DecodeRate) -> String {
    let inside = rate.in_decoder.to_rounded::<prefix::Centi, u16>(Rounding::Floor).map_or(u16::MAX, Fixed::get);
    format!(
        "Over the last second. Of its decoding time {inside} % is in the decoder itself, the script of one written as a script; \
         the rest reads and writes the recording. Nothing is skipped: one that is behind catches up when less arrives. In a \
         script, the functions over whole bytes, such as take_lines, index_of and xor, are much faster than a loop over each byte."
    )
}

/// Shows `rate`: amber when the decoder is behind.
pub(crate) fn show(ui: &mut Ui, rate: &DecodeRate) {
    let said = said(rate);
    let shown = if said.is_late {
        ve_theme::props::notice(ui, Tone::Warn, said.text)
    } else {
        ui.label(said.text)
    };
    Tip::new("Decoding rate").text(about(rate)).show(shown);
}

/// `number` as the app writes every number, a thin space before each three digits: `40 000`.
fn grouped(number: u64) -> String {
    WHOLE.show(&mut Held::new(), Some(number), &NoUnit).number().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_units::{Count, Permille};

    fn rate(decoded: u64, arrived: u64, behind: u64) -> DecodeRate {
        DecodeRate {
            decoded: Count::new(decoded),
            arrived: Count::new(arrived),
            behind: Nanos::new(behind),
            in_decoder: Permille::new(873),
        }
    }

    #[test]
    fn one_that_is_late_says_how_much() {
        let late = said(&rate(40_000, 100_000, 12_300_000_000));
        assert_eq!(late.text, "decodes 40\u{2009}000 bytes/s, input 100\u{2009}000 bytes/s, 12 s behind");
        assert!(late.is_late, "past two seconds it is amber");
    }

    #[test]
    fn one_within_two_seconds_keeps_up() {
        let on_time = said(&rate(999, 1_000, LATE_MAX.get()));
        assert_eq!(on_time.text, "decodes 999 bytes/s, input 1\u{2009}000 bytes/s, keeps up");
        assert!(!on_time.is_late, "two seconds are not late yet");
    }

    #[test]
    fn without_input_it_says_so() {
        assert_eq!(said(&rate(0, 0, 0)).text, "decodes 0 bytes/s, no input now, keeps up");
    }

    #[test]
    fn the_tooltip_tells_the_share_of_the_decoder() {
        assert!(about(&rate(1, 1, 0)).contains("87 % is in the decoder itself"), "{}", about(&rate(1, 1, 0)));
    }

    #[test]
    fn digits_stand_in_groups_of_three() {
        assert_eq!([0, 100, 1_000, 1_234_567].map(grouped), ["0", "100", "1\u{2009}000", "1\u{2009}234\u{2009}567"]);
    }
}
