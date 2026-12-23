//! The API the channels of a converter are recorded with (ADC-1): one property per kind of value, with its unit.
//!
//! `ww_adc::Adc` answers a reading whose unit and prefix are in the channel's description, so its type tells a reader
//! of a tape no unit. Here each value is a whole number of millionths of its unit.

use std::sync::{Arc, OnceLock};
use sw_capture::Captures;
use wire_weaver::by_path::encode;
use wire_weaver::call::Error;
use ww_adc::NumericValue;
use ww_api::prelude::*;
use ww_self::ApiBundleOwned;
use ww_si::prefix::Micro;
use ww_si::units::{Ampere, Kelvin, Ratio, Volt};
use ww_si::{Fixed, Overflow, Prefix, Quantity, Rounding, SIExprOwned, Unit as _};

ww_codegen!(crate::tracks::AdcTracksApi, bundle = "no_docs");

/// The version of this crate, whose API the tracks name.
const FULL_VERSION: FullVersion<'static> = ww_api::full_version!();

/// The channels of a converter as a recording takes them.
#[ww_api_root]
#[effect(read)]
pub trait AdcTracksApi {
    /// The channels, numbered as the converter numbers them.
    ww_impl!(channel[]: ChannelApi);
}

/// One channel: it has the property of its unit alone.
#[ww_trait]
#[effect(read)]
pub trait ChannelApi {
    /// The voltage at the input.
    property!(ro+observe voltage: Fixed<Volt, Micro, i64>);
    /// The current through the input.
    property!(ro+observe current: Fixed<Ampere, Micro, i64>);
    /// The temperature at the sensor.
    property!(ro+observe temperature: Fixed<Kelvin, Micro, i64>);
    /// A value without a unit.
    property!(ro+observe ratio: Fixed<Ratio, Micro, i64>);
}

/// The id of `channel[]` in [AdcTracksApi].
pub(crate) const CHANNEL: u32 = 0;

/// What a channel measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measured {
    /// A voltage, in volts.
    Voltage,
    /// A current, in amperes.
    Current,
    /// A temperature, in kelvins.
    Temperature,
    /// A number without a unit.
    Ratio,
}

impl Measured {
    /// What a channel of `unit` measures; `None` for a unit no property has.
    pub fn of(unit: &SIExprOwned) -> Option<Self> {
        let known = [
            (Volt::EXPR, Self::Voltage),
            (Ampere::EXPR, Self::Current),
            (Kelvin::EXPR, Self::Temperature),
            (Ratio::EXPR, Self::Ratio),
        ];
        known.into_iter().find(|(expr, _)| *unit == **expr).map(|(_, measured)| measured)
    }

    /// The id of its property in [ChannelApi].
    pub fn property(self) -> u32 {
        match self {
            Self::Voltage => 0,
            Self::Current => 1,
            Self::Temperature => 2,
            Self::Ratio => 3,
        }
    }

    /// `value`, in units of `prefix`, as the bytes of its property; `None` for no number, or one past the range.
    pub(crate) fn encoded(self, prefix: Prefix, value: NumericValue) -> Option<Result<Vec<u8>, Error>> {
        // the prefix is scaled alike for every unit
        let value = Quantity::<Ratio>::from_parts(prefix, value);
        let micro: i64 = value.to_in(Prefix::Micro, Rounding::NearestEven, Overflow::Checked)?;
        Some(match self {
            Self::Voltage => encode(&Fixed::<Volt, Micro, i64>::new(micro)),
            Self::Current => encode(&Fixed::<Ampere, Micro, i64>::new(micro)),
            Self::Temperature => encode(&Fixed::<Kelvin, Micro, i64>::new(micro)),
            Self::Ratio => encode(&Fixed::<Ratio, Micro, i64>::new(micro)),
        })
    }
}

/// [AdcTracksApi] as data, decoded once.
///
/// # Panics
///
/// Never: the bundle is this crate's own, made when it was built.
pub fn api() -> Arc<ApiBundleOwned> {
    static API: OnceLock<Arc<ApiBundleOwned>> = OnceLock::new();
    let decoded = || {
        let mut bundle = ApiBundleOwned::from_ww_bytes_owned(&ADC_TRACKS_API_BUNDLE).expect("the crate's own bundle decodes");
        ww_self::generics::prepare(&mut bundle).expect("the crate's own generics instantiate");
        Arc::new(bundle)
    };
    API.get_or_init(decoded).clone()
}

/// The hash of [api], which a tape names it by.
pub fn hash() -> Vec<u8> {
    ww_self::hash::api_hash(&ADC_TRACKS_API_BUNDLE).to_vec()
}

/// `captures`, each run they begin carrying the API of the recorded channels.
pub fn carrying_channels(captures: Captures) -> Captures {
    captures.carrying(FULL_VERSION, &hash(), &ADC_TRACKS_API_BUNDLE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wire_weaver::by_path::{decode, item_at};

    #[test]
    fn each_unit_has_its_property() {
        let api = api();
        let of = |unit: &'static ww_si::UnitExpr| {
            let measured = Measured::of(&SIExprOwned::from(unit)).expect("a unit with a property");
            item_at(&api, &[CHANNEL, 0, measured.property()]).expect("a property of a channel").ident.clone()
        };
        assert_eq!(
            [of(Volt::EXPR), of(Ampere::EXPR), of(Kelvin::EXPR), of(Ratio::EXPR)],
            ["voltage", "current", "temperature", "ratio"]
        );
        assert_eq!(Measured::of(&SIExprOwned::from(ww_si::units::Watt::EXPR)), None, "no channel measures power");
    }

    #[test]
    fn a_reading_becomes_millionths_of_its_unit() {
        let micro = |prefix, value| {
            let bytes = Measured::Voltage.encoded(prefix, value)?.expect("a number encodes");
            Some(decode::<Fixed<Volt, Micro, i64>>(&bytes).expect("a voltage").get())
        };
        assert_eq!(micro(Prefix::Milli, NumericValue::I32(-3_300)), Some(-3_300_000));
        assert_eq!(micro(Prefix::Unit, NumericValue::F32(1.5)), Some(1_500_000));
        assert_eq!(micro(Prefix::Unit, NumericValue::F32(f32::NAN)), None, "no number is no sample");
        assert_eq!(micro(Prefix::Giga, NumericValue::I32(i32::MAX)), None, "past the range of the track");
    }
}
