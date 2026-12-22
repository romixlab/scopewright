//! A burst of a bursts track as a person and an agent read it (TL-15, AI-20): its peak and spectral centroid, its
//! class by whether it was cut, every feature the detector found. Its fields are those features in their units, by
//! the names a rate's filter reads (TL-17).

use eventfull_view::decode::{BURST_ENERGY_UNIT, burst_about, float};
use sw_describe::{Describe, Description, FieldValue, Holds, ItemKind};
use sw_producers::bursts::{BURST_CRATE, BURST_PATH, Burst};
use ww_api::shrink_wrap::DeserializeShrinkWrap as _;

/// Class of a burst that ended where the signal went quiet.
pub const BURST_WHOLE: u8 = 0;
/// Class of a burst cut at the longest burst, or where the input ends or breaks off.
pub const BURST_CUT: u8 = 1;

/// Tells a [Burst] in shrink_wrap bytes, as a bursts track stores it.
#[derive(Clone, Copy, Debug, Default)]
pub struct BurstDescriber;

/// `ratio` of full scale in dB: 20 log10 of an amplitude.
fn db_of_amplitude(ratio: f32) -> f64 {
    20.0 * f64::from(ratio).log10()
}

/// A burst's quantities: name, value, unit. Peak is a ratio of full scale; energy is the square at full scale 1 times
/// seconds.
fn fields(burst: &Burst) -> [(&'static str, f64, &'static str); 5] {
    [
        ("peak", f64::from(burst.peak.get()), ""),
        ("rise", f64::from(burst.rise.get()), "s"),
        ("energy", f64::from(burst.energy.get()), BURST_ENERGY_UNIT),
        ("centroid", f64::from(burst.centroid.get()), "Hz"),
        ("ratio", f64::from(burst.ratio.get()), ""),
    ]
}

impl Describe for BurstDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: BURST_CRATE, path: BURST_PATH }
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "bursts",
            hover: "Each stretch of the signal that stands out by its level.",
        })
    }

    fn describe(&self, payload: &[u8], _flags: u32, digits: u8) -> Option<Description> {
        let burst = Burst::from_ww_bytes(payload).ok()?;
        let peak = float(db_of_amplitude(burst.peak.get()), digits).to_string();
        let centroid = float(f64::from(burst.centroid.get()) / 1_000.0, digits).to_string();
        let class = if burst.cut { BURST_CUT } else { BURST_WHOLE };
        let mut told = Description::new(format!("{peak} dBFS, {centroid} kHz"), format!("{peak} dBFS"), class);
        told.row("peak", peak).unit("dBFS");
        told.row("rise", float(f64::from(burst.rise.get()) * 1_000.0, digits).to_string()).unit("ms");
        told.row("energy", float(f64::from(burst.energy.get()), digits).to_string()).unit(BURST_ENERGY_UNIT);
        told.row("centroid", centroid).unit("kHz");
        let ratio = burst.ratio.get();
        if ratio > 0.0 {
            told.row("over background", float(10.0 * f64::from(ratio).log10(), digits).to_string()).unit("dB");
        } else {
            told.row("over background", "not measured: no ratio criterion, or the background was not ready".to_owned());
        }
        if burst.cut {
            told.row("cut", "at the longest burst, or where the input ends or breaks off".to_owned()).mark();
        }
        for (name, value, unit) in fields(&burst) {
            told.field(name, FieldValue::Number { value, unit });
        }
        told.field("cut", FieldValue::Flag(burst.cut));
        Some(told)
    }

    fn about(&self, name: &str) -> Option<&str> {
        burst_about(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::ww_si::Fixed;
    use ww_api::shrink_wrap::SerializeShrinkWrap as _;

    fn payload(cut: bool) -> Vec<u8> {
        let burst = Burst {
            peak: Fixed::try_new(0.25).expect("a number"),
            rise: Fixed::try_new(0.000_5).expect("a number"),
            energy: Fixed::try_new(0.000_01).expect("a number"),
            centroid: Fixed::try_new(12_000.0).expect("a number"),
            ratio: Fixed::try_new(100.0).expect("a number"),
            cut,
        };
        let mut buf = [0u8; 64];
        burst.to_ww_bytes(&mut buf).expect("a burst encodes").to_vec()
    }

    fn told(cut: bool) -> Description {
        BurstDescriber.describe(&payload(cut), 0, 3).expect("a burst")
    }

    #[test]
    fn a_burst_is_told_by_its_peak_and_centroid_and_classed_when_cut() {
        let whole = told(false);
        assert_eq!((whole.line.as_str(), whole.short.as_str()), ("−12 dBFS, 12 kHz", "−12 dBFS"));
        assert_eq!(whole.class, BURST_WHOLE);
        assert_eq!(told(true).class, BURST_CUT);
        assert!(BurstDescriber.describe(&[0xff], 0, 3).is_none(), "a payload that is no burst is told as none");
    }

    #[test]
    fn its_rows_tell_every_feature() {
        let names: Vec<_> = told(true).rows().iter().map(|row| row.name).collect();
        assert_eq!(names, ["peak", "rise", "energy", "centroid", "over background", "cut"]);
    }

    #[test]
    fn its_fields_are_its_quantities_by_the_names_a_filter_reads() {
        let cut = told(true);
        let names: Vec<_> = cut.fields().iter().map(|field| field.name).collect();
        assert_eq!(names, ["peak", "rise", "energy", "centroid", "ratio", "cut"]);
        let numbers: Vec<_> = cut.numbers().map(|(name, _, unit)| (name, unit)).collect();
        assert_eq!(numbers, [("peak", ""), ("rise", "s"), ("energy", "FS²·s"), ("centroid", "Hz"), ("ratio", "")]);
        assert_eq!(cut.numbers().next().map(|(_, value, _)| value), Some(0.25));
    }

    #[test]
    fn each_of_its_fields_says_what_it_measures() {
        let cut = told(true);
        let bare: Vec<_> = cut
            .fields()
            .iter()
            .map(|field| field.name)
            .filter(|name| BurstDescriber.about(name).is_none())
            .collect();
        assert_eq!(bare, Vec::<&str>::new(), "fields with no description");
        assert_eq!(BurstDescriber.about("no such field"), None);
    }
}
