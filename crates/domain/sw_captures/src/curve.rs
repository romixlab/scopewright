//! An analog channel: a curve in volts.

use crate::recording::CLOCK;
use core::num::{NonZeroU16, NonZeroU32};
use eventfull_reader_module::api::{Amount, FoundTrackOwned};
use std::sync::LazyLock;
use sw_capture::SeriesTrack;
use sw_items::definitions::{SOURCE_API_HASH, SOURCE_BUNDLE};
use sw_items::tape::FILE_DIMENSION;
use ww_si::exact_units::Ratio64;
use ww_si::units::Sample;
use ww_si::{Count, Magnitude};
use ww_tape::samples::Scalar;
use ww_tape::{Element, ItemsOwned, TrackDefOwned, TrackKindOwned, TrackNum, TypeRefOwned};

/// The ticks of a second: the clock counts nanoseconds.
pub(crate) const NANOS_A_SECOND: Ratio64 = Ratio64::int(1_000_000_000).expect("above zero");
/// The crate the units are of.
const UNITS_CRATE: &str = "exact_units";
/// The volt in it.
const VOLT: &str = "units::Volt";

/// The unit of a curve: the volt, as the definitions of the app's items define it. `None` where they do not name its crate.
static VOLTS: LazyLock<Option<TypeRefOwned>> = LazyLock::new(|| {
    let bundle = ww_self::snapshot::decode(SOURCE_BUNDLE).ok()?;
    let krate = bundle.ext_crates.into_iter().find(|krate| krate.crate_id == UNITS_CRATE)?;
    Some(TypeRefOwned {
        bundle: SOURCE_API_HASH.to_vec(),
        krate,
        path: VOLT.to_owned(),
        wire: None,
    })
});

/// An analog channel of a file.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Curve {
    /// The number of its track.
    pub number: TrackNum,
    /// Its name, which no other curve of the file has.
    pub name: String,
    /// The nanoseconds from one sample to the next.
    pub period: Ratio64,
    /// Its samples.
    pub samples: Count<Sample, u64>,
}

impl Curve {
    /// Its track, in the file `file_name`.
    pub(crate) fn track(&self, file_name: &str) -> FoundTrackOwned {
        let shape = (NonZeroU16::MIN, Element::of_scalar(Scalar::F32));
        let mut def = series((self.number, &self.name), file_name, shape, self.period);
        if let ItemsOwned::Numbers { unit, .. } = &mut def.items {
            unit.clone_from(&VOLTS);
        }
        let amount = Some(Amount::Stated(self.samples.get()));
        FoundTrackOwned { def, amount }
    }
}

/// The track `number` of samples called `label`, in the file `file_name`.
pub(crate) fn series(
    (number, label): (TrackNum, &str),
    file_name: &str,
    (channels, element): (NonZeroU16, Element),
    period: Ratio64,
) -> TrackDefOwned {
    let shape = SeriesTrack {
        label,
        dimensions: &[(FILE_DIMENSION, file_name)],
        channels,
        element,
        rate: NonZeroU32::MIN,
        scale: Magnitude::ONE,
    };
    let mut def = shape.def(number.get(), CLOCK.get(), NANOS_A_SECOND);
    // a rate that is no whole number of hertz has a period all the same
    if let TrackKindOwned::Series(grid) = &mut def.kind {
        grid.period = period;
    }
    def
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_definitions_of_the_items_have_the_volt() {
        let volts = VOLTS.as_ref().expect("the crate of units is named");
        assert_eq!((volts.krate.crate_id.as_str(), volts.path.as_str()), ("exact_units", "units::Volt"));
    }
}
