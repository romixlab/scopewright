//! The rate and bits of a sound card (REC-14): the first ones for a card nobody has set yet, and a card's formats as the
//! choices of an input.
//!
//! A person chooses a rate and bits; the container, the channels and the sample kind follow from what the card takes.

use crate::lock::locked;
use eventfull_audio_in::{Format, Period, Periods, Rate, SampleKind};
use std::sync::{Arc, Mutex};
use sw_api::sw_session_api::{InputBlock, InputFormat, InputRate};
use ww_si::Count;
use ww_si::units::{Bit, Byte};

/// The rate a sound card nobody has set yet records at, 48 kHz until [Self::set] says another; a clone is the same.
#[derive(Debug, Clone)]
pub struct DefaultRate(Arc<Mutex<Rate>>);

impl Default for DefaultRate {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Rate::new(48_000))))
    }
}

impl DefaultRate {
    /// Has the next recordings of such cards take `rate`.
    pub fn set(&self, rate: Rate) {
        *locked(&self.0) = rate;
    }

    /// The rate now.
    pub(super) fn get(&self) -> Rate {
        *locked(&self.0)
    }
}

/// Bits a 32-bit float carries exactly: a card that gives floats carries no more signal than an integer of these.
const FLOAT_BITS: Count<Bit, u8> = Count::new(24);
/// Bits a 64-bit float carries exactly.
const DOUBLE_BITS: Count<Bit, u8> = Count::new(53);
/// Thousandths of a hertz in a hertz: an [InputRate] counts them.
const MILLI: u64 = 1_000;

/// The bits of a sample of `format` that carry signal, whatever its container holds.
pub(super) fn real_bits(format: &Format) -> Count<Bit, u8> {
    match format.kind {
        SampleKind::Float if format.container.get() > 32 => DOUBLE_BITS,
        SampleKind::Float => FLOAT_BITS,
        SampleKind::Int | SampleKind::Unknown(_) => format.valid,
    }
}

/// The format a card nobody has set yet records at: the rate `wanted`, else the nearest above it, else the nearest below;
/// there every channel and the most real bits. `None` for a card that takes no format.
pub(super) fn first(formats: &[Format], wanted: Rate) -> Option<Format> {
    let rates = || formats.iter().map(|format| format.rate);
    let above = rates().filter(|rate| *rate >= wanted).min();
    let rate = above.or_else(|| rates().max())?;
    best(whole(formats).filter(|format| format.rate == rate))
}

/// The formats with every channel the card gives at their rate: a recording leaves none out.
fn whole(formats: &[Format]) -> impl Iterator<Item = &Format> {
    let more = move |format: &Format| formats.iter().any(|other| other.rate == format.rate && other.channels > format.channels);
    formats.iter().filter(move |format| !more(format))
}

/// The best of `formats` of one rate and as many channels: the most real bits, then integers, then the smallest container.
fn best<'a>(formats: impl Iterator<Item = &'a Format>) -> Option<Format> {
    let rank = |format: &&Format| {
        let whole = format.kind == SampleKind::Int;
        (real_bits(format), whole, core::cmp::Reverse(format.container.get()))
    };
    formats.max_by_key(rank).copied()
}

/// The format of the card for the rate and bits `asked`, the most bits where it names none; `None` when the card takes no
/// such format with every channel.
pub(super) fn of(formats: &[Format], asked: &InputFormat) -> Option<Format> {
    best(whole(formats).filter(|format| {
        let bits = asked.bits.is_none_or(|bits| bits == real_bits(format));
        bits && rate(format.rate) == asked.rate
    }))
}

/// `rate` as an input tells it.
pub(super) fn rate(rate: Rate) -> InputRate {
    InputRate::new(u64::from(rate.get()).saturating_mul(MILLI))
}

/// The rates and bits `formats` have with every channel, each once, by rate and then by bits.
pub(super) fn offered(formats: &[Format]) -> Vec<(Rate, Count<Bit, u8>)> {
    let mut offered: Vec<_> = whole(formats).map(|format| (format.rate, real_bits(format))).collect();
    offered.sort_unstable();
    offered.dedup();
    offered
}

/// `format` in blocks of `period`, as an input tells what it records at.
pub(super) fn told(format: &Format, period: Period) -> InputFormat {
    let block = match period {
        Period::Default | Period::Unknown(_) => InputBlock::Default,
        Period::Minimum => InputBlock::Shortest,
        Period::Asked { period } => InputBlock::Asked { length: period },
    };
    InputFormat { rate: rate(format.rate), bits: Some(real_bits(format)), block }
}

/// The period of `block` on a card of `periods`; `None` for blocks shorter than the card's shortest.
pub(super) fn period(block: InputBlock, periods: Periods) -> Option<Period> {
    match block {
        InputBlock::Default => Some(Period::Default),
        InputBlock::Shortest => Some(Period::Minimum),
        InputBlock::Asked { length } => (length >= periods.min).then_some(Period::Asked { period: length }),
        InputBlock::Unknown(_) => None,
    }
}

/// The bytes a second of `format` takes.
pub(super) fn second(format: &Format) -> Count<Byte, u64> {
    // spirit-level: allow(exact-units-in-bodies) a container is whole bytes: bits, channels and a rate make bytes a second
    let frame = u64::from(format.container.get() / 8).saturating_mul(u64::from(format.channels.get()));
    Count::new(u64::from(format.rate.get()).saturating_mul(frame))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_audio_in::Container;
    use ww_si::Nanos;

    const WANTED: Rate = Rate::new(48_000);

    fn int(rate: u32, channels: u16, container: u8, valid: u8) -> Format {
        Format::int(rate, channels, Container::try_new(container).expect("a container"), valid)
    }

    fn asked(rate: u64, bits: Option<u8>) -> InputFormat {
        InputFormat {
            rate: InputRate::new(rate * MILLI),
            bits: bits.map(Count::new),
            block: InputBlock::Default,
        }
    }

    #[test]
    fn a_card_that_takes_the_rate_wanted_starts_at_it() {
        let formats = [int(44_100, 2, 16, 16), int(96_000, 2, 16, 16), int(48_000, 2, 16, 16)];
        assert_eq!(first(&formats, WANTED), Some(formats[2]), "48 kHz is wanted and taken");
    }

    #[test]
    fn a_card_without_the_rate_starts_at_the_nearest_above_else_the_nearest_below() {
        let around = [int(44_100, 2, 16, 16), int(192_000, 2, 16, 16), int(96_000, 2, 16, 16)];
        assert_eq!(first(&around, WANTED), Some(around[2]), "above goes before below, though 44.1 kHz is nearer");
        let below = [int(16_000, 1, 16, 16), int(44_100, 1, 16, 16), int(8_000, 1, 16, 16)];
        assert_eq!(first(&below, WANTED), Some(below[1]), "the nearest below");
        assert_eq!(first(&[], WANTED), None, "a card that takes nothing");
    }

    #[test]
    fn the_bits_that_carry_signal_count_not_the_container_s() {
        let formats = [int(48_000, 2, 32, 20), int(48_000, 2, 24, 24), int(48_000, 2, 16, 16)];
        assert_eq!(first(&formats, WANTED), Some(formats[1]), "24 real bits before 20 in a larger container");
        let float = Format::float(48_000, 2, Container::bounded(32));
        let whole = int(48_000, 2, 32, 24);
        assert_eq!(first(&[float, whole], WANTED), Some(whole), "a float of 32 bits carries 24");
    }

    #[test]
    fn every_channel_is_recorded() {
        let formats = [int(48_000, 1, 32, 24), int(48_000, 8, 32, 24), int(48_000, 2, 32, 24)];
        assert_eq!(first(&formats, WANTED), Some(formats[1]), "all eight channels");
        let fewer = [int(48_000, 2, 32, 24), int(48_000, 8, 16, 16)];
        assert_eq!(first(&fewer, WANTED), Some(fewer[1]), "every channel goes before more bits");
        assert_eq!(of(&fewer, &asked(48_000, Some(24))), None, "24 bits would leave six channels out");
        assert_eq!(offered(&fewer), [(WANTED, Count::new(16))], "so they are not offered");
    }

    #[test]
    fn a_rate_and_bits_name_one_format_of_the_card() {
        let formats = [int(48_000, 2, 16, 16), int(48_000, 2, 32, 24), int(96_000, 2, 32, 24)];
        assert_eq!(of(&formats, &asked(48_000, Some(16))), Some(formats[0]), "the bits asked");
        assert_eq!(of(&formats, &asked(48_000, None)), Some(formats[1]), "the most bits where none are asked");
        assert_eq!(of(&formats, &asked(96_000, Some(16))), None, "the card has no 16 bits there");
        let half = InputFormat {
            rate: InputRate::new(48_000 * MILLI + 500),
            ..asked(48_000, None)
        };
        assert_eq!(of(&formats, &half), None, "a rate between two");
    }

    #[test]
    fn the_choices_are_told_once_each_and_in_order() {
        let formats = [
            int(96_000, 2, 32, 24),
            int(48_000, 2, 32, 24),
            int(48_000, 1, 32, 24),
            int(48_000, 2, 16, 16),
        ];
        let offered: Vec<_> = offered(&formats).into_iter().map(|(rate, bits)| (rate.get(), bits.get())).collect();
        assert_eq!(offered, [(48_000, 16), (48_000, 24), (96_000, 24)], "one per rate and bits");
    }

    #[test]
    fn blocks_become_periods_and_back() {
        let periods = Periods { default: Nanos::new(10_000_000), min: Nanos::new(3_000_000) };
        let format = int(48_000, 2, 32, 24);
        let long = InputBlock::Asked { length: Nanos::new(5_000_000) };
        for block in [InputBlock::Default, InputBlock::Shortest, long] {
            let period = period(block, periods).expect("the card takes it");
            assert_eq!(told(&format, period).block, block, "told as it was asked");
        }
        let short = InputBlock::Asked { length: Nanos::new(1_000_000) };
        assert_eq!(period(short, periods), None, "shorter than the shortest");
    }

    #[test]
    fn a_second_takes_the_rate_times_the_frame() {
        assert_eq!(second(&int(48_000, 2, 32, 24)).get(), 384_000, "two channels of four bytes");
    }
}
