//! How far off the values of a track may be (TL-387), read beside them: from what its device declares, or from the deviations
//! that the app kept with the means it computed.

use super::held::Found;
use super::{Opened, Reply, unread};
use sw_api_types::TrackId;
use sw_capture::ClockPlace;
use sw_capture::eventfull_store::StoreError;
use sw_capture_api::{SCAN_MAX, Uncertainty, UncertaintySource};
use sw_reader::{
    Accuracy, ItemDecoder, ItemNumber, ItemValue, PlacedItem, ReadError, TrackReader, TrackSource, UncertaintyFrom, uncertainty_words,
    with_uncertainty,
};

/// What tells how far off the values of an opened track may be.
pub(super) enum Sure<'a> {
    /// Nobody.
    Unknown,
    /// The accuracy its device declares.
    Declared(Accuracy),
    /// The track of the deviations of its means.
    Spread { reader: TrackReader<'a>, decoder: &'a ItemDecoder },
}

impl<'a> Sure<'a> {
    /// What tells it of the track `found`, whose run is read from `source`, its clock at `place` on the session's.
    pub(super) fn open(found: &'a Found, source: &'a TrackSource, place: ClockPlace) -> Result<Self, ReadError> {
        Ok(match &found.uncertain {
            None => Self::Unknown,
            Some((UncertaintyFrom::Declared(accuracy), _)) => Self::Declared(*accuracy),
            Some((UncertaintyFrom::Spread(track), decoder)) => match open_spread(source, *track, place)? {
                Some(reader) => Self::Spread { reader, decoder },
                None => Self::Unknown,
            },
        })
    }

    /// How far off `number`, the value of `item`, may be.
    fn of(&self, item: &PlacedItem, number: f64) -> Result<Option<Uncertainty>, StoreError> {
        Ok(match self {
            Self::Unknown => None,
            Self::Declared(accuracy) => accuracy.of(number).map(|plus_minus| {
                let Accuracy { of_reading, fixed } = *accuracy;
                Uncertainty {
                    plus_minus,
                    source: UncertaintySource::Declared { of_reading, fixed },
                }
            }),
            Self::Spread { reader, decoder } => {
                // a mean without a deviation has none of an earlier one
                let held = reader.last_at(item.start)?.filter(|held| held.start == item.start);
                let deviation = held.and_then(|held| decoder.decode(&held).whole_number().map(|number| number.number));
                let deviation = deviation.filter(|deviation| deviation.is_finite() && *deviation >= 0.0);
                deviation.map(|plus_minus| Uncertainty { plus_minus, source: UncertaintySource::Averaged })
            }
        })
    }
}

fn open_spread(source: &TrackSource, track: TrackId, place: ClockPlace) -> Result<Option<TrackReader<'_>>, ReadError> {
    TrackReader::open(source, track, place, SCAN_MAX)
}

impl Opened<'_> {
    /// How far off `number`, the whole value of `item`, may be; `None` where nobody says so.
    pub(super) fn uncertainty(&self, item: &PlacedItem, number: &ItemNumber<'_>) -> Reply<Option<Uncertainty>> {
        self.sure.of(item, number.number).map_err(|error| unread(&error))
    }

    /// The line of `item`, whose `value` is one number, with how far off it may be, and that in words; `None` where nobody says
    /// so. What does not read is logged, and the item is told without it.
    pub(super) fn told_uncertainty(&self, item: &PlacedItem, value: &ItemValue<'_>) -> Option<(String, String)> {
        let number = value.whole_number().filter(|number| number.number.is_finite())?;
        let uncertainty = self.uncertainty(item, &number).ok().flatten()?;
        Some((line(&number, &uncertainty), words(&uncertainty, &number.unit)))
    }
}

/// The line of `number`, which may be off by `uncertainty`.
pub(super) fn line(number: &ItemNumber<'_>, uncertainty: &Uncertainty) -> String {
    with_uncertainty(number.number, uncertainty.plus_minus, &number.unit)
}

/// `uncertainty` of a number in `unit` in words, with its source.
pub(super) fn words(uncertainty: &Uncertainty, unit: &str) -> String {
    let declared = match uncertainty.source {
        UncertaintySource::Declared { of_reading, fixed } => Some(Accuracy { of_reading, fixed }),
        UncertaintySource::Averaged | UncertaintySource::Unknown(_) => None,
    };
    uncertainty_words(uncertainty.plus_minus, declared, unit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_capture::Tick;

    fn item() -> PlacedItem {
        PlacedItem {
            start: Tick(0),
            end: Tick(0),
            nth: 0,
            lasting: None,
            flags: 0,
            payload: Vec::new(),
            scale: None,
        }
    }

    #[test]
    fn a_declared_accuracy_tells_how_far_off_each_reading_is() {
        let sure = Sure::Declared(Accuracy { of_reading: 0.001, fixed: 0.002 });
        let told = sure.of(&item(), 1.0).expect("nothing is read").expect("the accuracy says it");
        assert!((told.plus_minus - 0.003).abs() < 1e-12, "{told:?}");
        assert_eq!(told.source, UncertaintySource::Declared { of_reading: 0.001, fixed: 0.002 });
        let number = ItemNumber { number: 1.204, unit: "V".into() };
        assert_eq!(line(&number, &told), "1.204 ± 0.003 V");
        let words = words(&told, "V");
        assert!(words.starts_with("± 3 mV: The accuracy the device declares"), "{words}");
    }

    #[test]
    fn without_a_source_there_is_no_uncertainty() {
        assert_eq!(Sure::Unknown.of(&item(), 1.0).expect("nothing is read"), None);
    }
}
