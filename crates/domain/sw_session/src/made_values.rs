//! What a caller tells of a track to make and of its items (SCR-1), as the session makes and keeps them: units, exact
//! periods, and values as the items of a script ([ScriptItemOwned]).

use crate::made::{MadePayload, NewKind, NewMade, NewSeries};
use crate::made_blocks::{PlainElement, PlainSeries};
use core::num::{NonZeroU16, NonZeroU32};
use sw_api_types::cut_text;
use sw_capture_api::{
    MADE_CHANNELS_MAX, MADE_PERIOD_MAX, MADE_PERIOD_MIN, MadeItemOwned, MadeValueOwned, NewTrackOwned, SampledOwned, TrackKind,
};
use sw_device_capture::TrackShape;
use sw_items::script::{FieldValueOwned, ScriptFieldOwned, ScriptItemOwned, UNIT_MAX, Verdict};
use ww_api::prelude::{DeserializeShrinkWrap as _, MaxLen, SerializeShrinkWrapOwned as _};
use ww_quantity::{DynQuantity, DynUnit, parse_quantity, same_quantity, whole_number};
use ww_si::exact_units::{Ratio64, Unit};
use ww_si::units::Ratio;
use ww_si::ww_numeric::NumericValue;
use ww_si::{AnyQuantity, AnyQuantityOwned, Magnitude, Nanos, Prefix};

/// The field of an item that holds its value.
const VALUE_FIELD: &str = "value";
/// Longest number written out in full in an item's title, in bytes; a longer one is written with an exponent.
const NUMBER_TEXT_MAX: usize = 24;
/// The nanoseconds of a second.
const NANOS_A_SECOND: Ratio64 = Ratio64::int(1_000_000_000).expect("above zero");

/// Why a track is not made as told, or its items do not go on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unmade {
    /// What is told is wrong, in words.
    Why(String),
    /// A series without its pace.
    NotPaced,
    /// A period that is no time or rate, or too short, too long or not exact.
    BadPeriod,
    /// A value the track does not hold.
    WrongValue,
    /// What was told does not encode, or the track's own unit does not read.
    Internal(String),
}

impl core::fmt::Display for Unmade {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Why(why) | Self::Internal(why) => f.write_str(why),
            Self::NotPaced => f.write_str("a series names its start and its period"),
            Self::BadPeriod => f.write_str("the period is no time or rate a series is made with"),
            Self::WrongValue => f.write_str("the track does not hold such a value"),
        }
    }
}

impl core::error::Error for Unmade {}

/// `track` as the session makes it.
///
/// # Errors
///
/// [Unmade] for a blank name, a text that is no unit, and a kind or a pace that is not made.
pub fn new_made(track: &NewTrackOwned) -> Result<NewMade, Unmade> {
    if track.name.trim().is_empty() {
        return Err(Unmade::Why("its name is empty".to_owned()));
    }
    let text = track.unit.trim();
    let unit = Some(text).filter(|unit| unit.len() <= UNIT_MAX).and_then(|unit| TrackUnit::read(unit).ok());
    let unit = unit.ok_or_else(|| Unmade::Why(format!("{} is no unit", cut_text::<UNIT_MAX>(text).as_str())))?;
    let kind = match track.kind {
        TrackKind::Series => {
            let sampled = track.sampled.as_ref().ok_or(Unmade::NotPaced)?;
            NewKind::Series(Box::new(new_series(sampled, &unit)?))
        }
        kind => events_kind(kind, track.sampled.is_some()).map_err(|why| Unmade::Why(why.to_owned()))?,
    };
    Ok(NewMade { name: track.name.trim().to_owned(), kind, unit: unit.text })
}

/// What a track of `kind`, which is no series, holds, or why it is not made: one that `is_sampled` neither.
fn events_kind(kind: TrackKind, is_sampled: bool) -> Result<NewKind, &'static str> {
    let made = match kind {
        TrackKind::Points => NewKind::Points,
        TrackKind::Spans => NewKind::Spans,
        TrackKind::State => NewKind::State,
        TrackKind::Grid => return Err("a grid is made by an analysis alone"),
        TrackKind::Series | TrackKind::Unknown(_) => return Err("a kind of a later version"),
    };
    if is_sampled { Err("only a Series is `sampled`") } else { Ok(made) }
}

/// The series of `sampled`, its numbers in `unit`.
fn new_series(sampled: &SampledOwned, unit: &TrackUnit) -> Result<NewSeries, Unmade> {
    let channels = NonZeroU16::new(sampled.channels).filter(|channels| channels.get() <= MADE_CHANNELS_MAX);
    let channels = channels.ok_or_else(|| Unmade::Why(format!("1 to {MADE_CHANNELS_MAX} channels, not {}", sampled.channels)))?;
    let scale = unit
        .one
        .prefix
        .magnitude()
        .ok_or_else(|| Unmade::Why("the prefix of its unit is no number".to_owned()))?;
    Ok(NewSeries {
        start: sampled.start,
        period: period_of(&sampled.period).ok_or(Unmade::BadPeriod)?,
        channels,
        scale,
        unit: unit.one.unit.named_symbol().map(|_| unit.one.unit.name()),
    })
}

/// The plain series of `sampled`, each number kept as `element`.
///
/// # Errors
///
/// [Unmade::BadPeriod] for a pace that is not a whole number of samples a second, [Unmade::Why] for no channel or more
/// than `channels_max`.
pub fn plain_series(sampled: &SampledOwned, (element, channels_max): (PlainElement, u16)) -> Result<PlainSeries, Unmade> {
    let channels = NonZeroU16::new(sampled.channels).filter(|channels| channels.get() <= channels_max);
    let channels = channels.ok_or_else(|| Unmade::Why(format!("1 to {channels_max} channels, not {}", sampled.channels)))?;
    let period = period_of(&sampled.period).ok_or(Unmade::BadPeriod)?;
    let (rate, part) = NANOS_A_SECOND.checked_div(period).ok_or(Unmade::BadPeriod)?.parts();
    let rate = u32::try_from(rate).ok().filter(|_| part == 1).and_then(NonZeroU32::new);
    Ok(PlainSeries {
        start: sampled.start,
        rate: rate.ok_or(Unmade::BadPeriod)?,
        channels,
        element,
    })
}

/// The nanoseconds from one sample to the next that `quantity` says exactly, as a time or as samples a second. `None` for
/// another quantity, one of too many digits, or one outside [MADE_PERIOD_MIN] to [MADE_PERIOD_MAX].
fn period_of(quantity: &AnyQuantityOwned) -> Option<Ratio64> {
    let given = dynamic(quantity).ok()?;
    let period = if is_of(&given, "1 s") {
        NANOS_A_SECOND.checked_mul(in_whole_units(&given)?)?
    } else if is_of(&given, "1 Hz") {
        NANOS_A_SECOND.checked_div(in_whole_units(&given)?)?
    } else {
        return None;
    };
    is_pace(period).then_some(period)
}

/// Whether `given` is a quantity of the kind of `one`.
fn is_of(given: &DynQuantity, one: &str) -> bool {
    parse_quantity(one, None).is_ok_and(|one| same_quantity(&given.unit, &one.unit))
}

/// `given` in seconds or hertz: with the factors of its prefix and its unit, exact.
fn in_whole_units(given: &DynQuantity) -> Option<Ratio64> {
    let of = |magnitude: Option<Magnitude>| Ratio64::of_magnitude(&magnitude?);
    ratio(&given.value)?
        .checked_mul(of(given.prefix.magnitude())?)?
        .checked_mul(of(given.unit.magnitude())?)
}

/// Whether samples may be `period` nanoseconds apart: [MADE_PERIOD_MIN] to [MADE_PERIOD_MAX].
fn is_pace(period: Ratio64) -> bool {
    let (num, den) = period.parts();
    let bound = |limit: Nanos<u64>| u128::from(limit.get()) * u128::from(den);
    (bound(MADE_PERIOD_MIN)..=bound(MADE_PERIOD_MAX)).contains(&u128::from(num))
}

/// `number`, zero or above, as a ratio of whole numbers: a float by its shortest decimal text, so 0.1 is a tenth. `None`
/// below zero, and where the parts are too long.
fn ratio(number: &NumericValue) -> Option<Ratio64> {
    if let Some(whole) = number.to_i128() {
        return Ratio64::new(u64::try_from(whole).ok()?, 1);
    }
    let text = number.to_f64().to_string();
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    Ratio64::new(format!("{whole}{part}").parse().ok()?, 10_u64.checked_pow(u32::try_from(part.len()).ok()?)?)
}

/// The unit of a track's values.
struct TrackUnit {
    /// One of it.
    one: DynQuantity,
    /// As the track was made with: "V"; empty for plain numbers.
    text: String,
}

impl TrackUnit {
    /// The unit `text` names; plain numbers when it is empty.
    fn read(text: &str) -> Result<Self, String> {
        let one = if text.is_empty() {
            DynQuantity::new(Prefix::Unit, whole_number(1), DynUnit::from_expr(&<Ratio as Unit>::EXPR))
        } else {
            parse_quantity(&format!("1 {text}"), None)?
        };
        // A point such as 1 °C is no unit: numbers on it do not scale.
        if one.value != whole_number(1) || one.origin.is_some() || one.to_si_f64().is_none() {
            return Err(format!("{text} is no unit"));
        }
        Ok(Self { one, text: text.to_owned() })
    }

    /// `quantity` as a number of this unit.
    fn number(&self, quantity: &AnyQuantityOwned) -> Result<f64, Unmade> {
        let given = dynamic(quantity).map_err(Unmade::Internal)?;
        if !same_quantity(&given.unit, &self.one.unit) {
            return Err(Unmade::Why(format!("{} does not convert to {}", unit_text(&given), unit_text(&self.one))));
        }
        let number = if given.unit == self.one.unit && given.prefix == self.one.prefix {
            Some(given.value.to_f64())
        } else {
            given.to_si_f64().zip(self.one.to_si_f64()).map(|(given, one)| rounded(given / one))
        };
        number.filter(|number| number.is_finite()).ok_or(Unmade::WrongValue)
    }
}

/// `quantity` with its unit resolved, or what went wrong in words.
fn dynamic(quantity: &AnyQuantityOwned) -> Result<DynQuantity, String> {
    let unread = |error| format!("the quantity does not encode: {error:?}");
    let bytes = quantity.to_ww_bytes_owned().map_err(unread)?;
    let any = AnyQuantity::from_ww_bytes(&bytes).map_err(unread)?;
    Ok(DynQuantity::new(any.prefix, any.value, DynUnit::from_si_expr(&any.unit, &ww_si::units::TABLE)))
}

/// The unit of `quantity` with its prefix: "mA".
fn unit_text(quantity: &DynQuantity) -> String {
    let text = format!("{}{}", quantity.prefix.symbol(), quantity.unit.symbol());
    if text.is_empty() { "a plain number".to_owned() } else { text }
}

/// `number` to 15 digits, all an `f64` keeps for sure: 3300 mV is 3.3 V, not 3.3000000000000003 V.
fn rounded(number: f64) -> f64 {
    format!("{number:.14e}").parse().unwrap_or(number)
}

/// `items` as a track of `shape`, its values in the unit `unit` names, holds them.
///
/// # Errors
///
/// [Unmade] for a value the track does not hold.
pub fn payloads(items: &[MadeItemOwned], shape: TrackShape, unit: &str) -> Result<Vec<MadePayload>, Unmade> {
    let unit = TrackUnit::read(unit).map_err(Unmade::Internal)?;
    items.iter().map(|item| payload(item, shape, &unit)).collect()
}

/// `item` as a track of `shape` and `unit` holds it.
fn payload(item: &MadeItemOwned, shape: TrackShape, unit: &TrackUnit) -> Result<MadePayload, Unmade> {
    let (title, value) = match &item.value {
        MadeValueOwned::Quantity(quantity) => {
            let number = unit.number(quantity)?;
            let unit = MaxLen::new(unit.text.clone()).expect("the track was made with a unit of at most UNIT_MAX");
            (number_text(number, &unit), FieldValueOwned::Number { value: number, unit })
        }
        MadeValueOwned::Text(text) => {
            if !matches!(shape, TrackShape::Points | TrackShape::State) {
                return Err(Unmade::WrongValue);
            }
            (text.to_string(), FieldValueOwned::Text(text.clone()))
        }
        MadeValueOwned::Unknown(_) => return Err(Unmade::Why("a kind of value of a later version".to_owned())),
    };
    let field = ScriptFieldOwned {
        name: MaxLen::new(VALUE_FIELD.to_owned()).expect("a short name"),
        value,
    };
    let told = ScriptItemOwned {
        title: cut_text(&title),
        verdict: Verdict::Unchecked,
        values: MaxLen::new(vec![field]).expect("one value"),
        bytes: MaxLen::new(Vec::new()).expect("no bytes"),
    };
    let bytes = told.to_ww_bytes_owned();
    let bytes = bytes.map_err(|error| Unmade::Internal(format!("the item does not encode: {error:?}")))?;
    Ok(MadePayload { start: item.at, end: item.end, bytes })
}

/// `number` with `unit` as an item's title.
fn number_text(number: f64, unit: &str) -> String {
    let mut text = number.to_string();
    if text.len() > NUMBER_TEXT_MAX {
        text = format!("{number:e}");
    }
    if unit.is_empty() { text } else { format!("{text} {unit}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::SessionTime;
    use ww_si::SIExprOwned;
    use ww_si::units::{Ampere, Hertz, Second, Volt};

    fn quantity<U: Unit>(prefix: Prefix, value: f64) -> AnyQuantityOwned {
        AnyQuantityOwned {
            prefix,
            value: NumericValue::F64(value),
            unit: SIExprOwned::from(U::EXPR),
        }
    }

    #[test]
    fn a_quantity_converts_to_the_unit_of_its_track() {
        let volts = TrackUnit::read("V").expect("a unit");
        let number = |quantity| volts.number(&quantity).expect("a voltage");
        assert_eq!(number(quantity::<Volt>(Prefix::Milli, 500.0)), 0.5, "500 mV");
        assert_eq!(number(quantity::<Volt>(Prefix::Milli, 3300.0)), 3.3, "3300 mV, without a rounding error");
        assert_eq!(number(quantity::<Volt>(Prefix::Unit, 5.0)), 5.0, "5 V");
        let millis = TrackUnit::read("mV").expect("a unit with a prefix");
        assert_eq!(millis.number(&quantity::<Volt>(Prefix::Unit, 0.5)).expect("a voltage"), 500.0, "0.5 V in mV");
    }

    #[test]
    fn a_plain_number_fits_a_track_without_a_unit_only() {
        let plain = TrackUnit::read("").expect("plain numbers");
        assert_eq!(plain.number(&quantity::<Ratio>(Prefix::Unit, 7.0)).expect("a number"), 7.0, "a plain number");
        assert!(plain.number(&quantity::<Ampere>(Prefix::Unit, 7.0)).is_err(), "7 A is no plain number");
    }

    #[test]
    fn a_period_is_exact_whatever_its_prefix_and_unit() {
        let exact = |num, den| Ratio64::new(num, den);
        assert_eq!(period_of(&quantity::<Second>(Prefix::Micro, 0.1)), exact(100, 1), "0.1 us");
        assert_eq!(period_of(&quantity::<Hertz>(Prefix::Kilo, 44.1)), exact(10_000_000, 441), "44.1 kHz");
        assert_eq!(period_of(&quantity::<Hertz>(Prefix::Unit, 3.0)), exact(1_000_000_000, 3), "3 Hz");
        assert_eq!(period_of(&quantity::<Second>(Prefix::Unit, -1.0)), None, "no time runs back");
        assert_eq!(period_of(&quantity::<Hertz>(Prefix::Unit, 0.0)), None, "0 Hz");
        assert_eq!(period_of(&quantity::<Second>(Prefix::Unit, f64::INFINITY)), None, "no number");
    }

    #[test]
    fn a_plain_series_has_a_whole_rate_and_so_many_channels() {
        let sampled = |period, channels| SampledOwned { start: SessionTime::new(Nanos::new(0)), period, channels };
        let series = |period, channels| plain_series(&sampled(period, channels), (PlainElement::Level, 8));
        let whole = series(quantity::<Hertz>(Prefix::Kilo, 500.0), 8).expect("500 kHz of 8 lines");
        assert_eq!((whole.rate.get(), whole.channels.get()), (500_000, 8));
        assert_eq!(series(quantity::<Second>(Prefix::Micro, 2.0), 1).expect("2 us").rate.get(), 500_000);
        assert_eq!(series(quantity::<Hertz>(Prefix::Unit, 0.5), 1).err(), Some(Unmade::BadPeriod));
        assert!(matches!(series(quantity::<Hertz>(Prefix::Kilo, 500.0), 9), Err(Unmade::Why(_))));
    }

    #[test]
    fn a_long_number_is_titled_with_an_exponent() {
        assert_eq!(number_text(0.5, "V"), "0.5 V", "a short number in full");
        assert_eq!(number_text(1e300, "V"), "1e300 V", "a long one with an exponent");
        assert_eq!(number_text(2.0, ""), "2", "a plain number without a unit");
    }
}
