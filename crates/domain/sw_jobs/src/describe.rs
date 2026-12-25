//! A burst of a bursts track as a person and an agent read it (TL-15, AI-20): its peak and spectral centroid, its
//! class by whether it was cut, every feature the detector found. Its fields are those features in their units, by
//! the names a rate's filter reads (TL-17).

use eventfull_view::decode::{BURST_ENERGY_UNIT, burst_about, float};
use sw_describe::{Decimals, Describe, Description, FieldDef, FieldValue, Holds, ItemKind};
use sw_producers::bursts::{BURST_CRATE, BURST_PATH, Burst};
use ww_api::shrink_wrap::DeserializeShrinkWrap as _;

/// Class of a burst that ended where the signal went quiet.
pub const BURST_WHOLE: u8 = 0;
/// Class of a burst cut at the longest burst, or where the input ends or breaks off.
pub const BURST_CUT: u8 = 1;

/// The fields of a burst: its quantities as [fields] gives them, and whether it was cut.
const FIELDS: &[FieldDef] = &[
    FieldDef::number("peak", ""),
    FieldDef::number("rise", "s"),
    FieldDef::number("energy", BURST_ENERGY_UNIT),
    FieldDef::number("centroid", "Hz"),
    FieldDef::number("ratio", ""),
    FieldDef::flag("cut"),
];

/// Tells a [Burst] in shrink_wrap bytes, as a bursts track stores it.
#[derive(Clone, Copy, Debug, Default)]
pub struct BurstDescriber;

/// The decimals of a level and of a frequency in its prefix: `−12.4 dBFS`, `3.7 kHz`.
const TENTHS: Decimals = Decimals::Places(1);
/// The decimals of a time: `1.1 ms`, and none below 1 µs.
const TIME: Decimals = Decimals::DownTo { step: -6, most: 1 };
/// The digits of an energy, which spans many powers of ten.
const ENERGY: Decimals = Decimals::significant(3);

/// `ratio` of full scale in dB: 20 log10 of an amplitude.
fn db_of_amplitude(ratio: f64) -> f64 {
    20.0 * ratio.log10()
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

/// Adds the feature `name` of a burst to `told`: a row in a card's words, and the field as the burst holds it.
fn feature(told: &mut Description, name: &'static str, measured: FieldValue) {
    let FieldValue::Number { value, .. } = measured else { return };
    match name {
        "peak" => {
            told.number(name, &FieldValue::Number { value: db_of_amplitude(value), unit: "dBFS".into() }, TENTHS)
                .key();
            told.field(name, measured);
        }
        "ratio" => {
            // 0 where the detector measured no background
            if value > 0.0 {
                let over = FieldValue::Number { value: 10.0 * value.log10(), unit: "dB".into() };
                told.number("over background", &over, TENTHS).main();
            }
            told.field(name, measured);
        }
        "energy" => {
            told.measured(name, measured, ENERGY);
        }
        "rise" => {
            told.measured(name, measured, TIME).main();
        }
        _ => {
            told.measured(name, measured, TENTHS).main();
        }
    }
}

impl Describe for BurstDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: BURST_CRATE, path: BURST_PATH }
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        Some(FIELDS)
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "bursts",
            hover: "Each stretch of the signal that stands out by its level.",
        })
    }

    fn describe(&self, payload: &[u8], _flags: u32, digits: u8) -> Option<Description> {
        let burst = Burst::from_ww_bytes(payload).ok()?;
        let peak = float(db_of_amplitude(f64::from(burst.peak.get())), digits).to_string();
        let centroid = float(f64::from(burst.centroid.get()) / 1_000.0, digits).to_string();
        let class = if burst.cut { BURST_CUT } else { BURST_WHOLE };
        let told = Description::new(format!("{peak} dBFS, {centroid} kHz"), format!("{peak} dBFS"), class);
        let mut told = told.titled(if burst.cut { "burst, cut" } else { "burst" }.to_owned()).like("burst".to_owned());
        for (name, value, unit) in fields(&burst) {
            feature(&mut told, name, FieldValue::Number { value, unit: unit.into() });
        }
        if burst.cut {
            told.row("cut", "yes".to_owned()).mark().in_title();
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
    use sw_describe::{Place, Tone};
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
        let cut = told(true);
        let rows: Vec<_> = cut.rows().iter().map(|row| (&*row.name, format!("{} {}", row.text, row.unit), row.place)).collect();
        let expected = [
            ("peak", "−12.0 dBFS", Place::Key(Tone::Plain)),
            ("rise", "500 µs", Place::Main),
            ("energy", "10.00e−6 FS²·s", Place::Rest),
            ("centroid", "12.0 kHz", Place::Main),
            ("over background", "20.0 dB", Place::Main),
            ("cut", "yes ", Place::Title),
        ];
        assert_eq!(rows, expected.map(|(name, text, place)| (name, text.to_owned(), place)));
        assert_eq!(cut.title.as_deref(), Some("burst, cut"));
        assert_eq!(told(false).title.as_deref(), Some("burst"));
        assert!(told(false).rows().iter().all(|row| row.name != "cut"), "a whole burst says nothing of a cut");
    }

    #[test]
    fn its_fields_are_its_quantities_by_the_names_a_filter_reads() {
        let cut = told(true);
        let names: Vec<_> = cut.fields().iter().map(|field| &*field.name).collect();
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
            .map(|field| &*field.name)
            .filter(|name| BurstDescriber.about(name).is_none())
            .collect();
        assert_eq!(bare, Vec::<&str>::new(), "fields with no description");
        assert_eq!(BurstDescriber.about("no such field"), None);
    }

    #[test]
    fn it_declares_every_field_it_tells() {
        let told = told(true);
        let declared: Vec<_> = FIELDS.iter().map(|def| def.name).collect();
        let named: Vec<_> = told.fields().iter().map(|field| &*field.name).collect();
        assert_eq!(declared, named);
        assert!(told.fields().iter().all(|field| FIELDS.iter().any(|def| def.takes(field))), "{told:?}");
    }
}
