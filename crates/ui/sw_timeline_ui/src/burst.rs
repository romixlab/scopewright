//! How the timeline writes a burst of a bursts lane (TL-15): its peak and spectral centroid, its colour by whether it
//! was cut, its tooltip with every feature the detector found. Its cells are those features in their units, for the
//! event table (TL-18), and its numbers the five quantities, for the histogram (TL-19), by the names a rate's filter
//! reads (TL-17).

use eventfull_view::Texts;
use eventfull_view::card::Mark;
use eventfull_view::decode::{Cells, Decoder, NumberField, Tooltip, float};
use sw_capture::Burst;
use ww_api::shrink_wrap::DeserializeShrinkWrap as _;

/// Colour category of a burst that ended where the signal went quiet.
const BURST_WHOLE: u8 = 0;
/// Colour category of a burst cut at the longest burst, or where the input ends or breaks off.
const BURST_CUT: u8 = 1;

/// Reads a burst's payload: a [Burst] in shrink_wrap bytes, as a bursts track stores it.
pub(crate) struct BurstDecoder;

fn burst_of(payload: &[u8]) -> Option<Burst> {
    Burst::from_ww_bytes(payload).ok()
}

/// `ratio` of full scale, or of power, in dB: 20 log10 of an amplitude.
fn db_of_amplitude(ratio: f32) -> f64 {
    20.0 * f64::from(ratio).log10()
}

/// A burst's quantities: name, value, unit. Peak is a ratio of full scale; energy is the square at full scale 1 times
/// seconds, written in seconds.
fn fields(burst: &Burst) -> [(&'static str, f64, &'static str); 5] {
    [
        ("peak", f64::from(burst.peak.get()), ""),
        ("rise", f64::from(burst.rise.get()), "s"),
        ("energy", f64::from(burst.energy.get()), "s"),
        ("centroid", f64::from(burst.centroid.get()), "Hz"),
        ("ratio", f64::from(burst.ratio.get()), ""),
    ]
}

fn category_of(burst: &Burst) -> u8 {
    if burst.cut { BURST_CUT } else { BURST_WHOLE }
}

impl Decoder for BurstDecoder {
    fn labels(&self, payload: &[u8], _flags: u32, digits: u8, out: &mut Texts) {
        let Some(burst) = burst_of(payload) else { return };
        let peak = float(db_of_amplitude(burst.peak.get()), digits);
        let centroid = float(f64::from(burst.centroid.get()) / 1_000.0, digits);
        out.list_fmt(format_args!("{peak} dBFS, {centroid} kHz"));
        out.list_fmt(format_args!("{peak} dBFS"));
    }

    fn category(&self, payload: &[u8], _flags: u32) -> Option<u8> {
        burst_of(payload).map(|burst| category_of(&burst))
    }

    fn tooltip(&self, payload: &[u8], _flags: u32, digits: u8, out: &mut Tooltip) {
        let Some(burst) = burst_of(payload) else { return };
        let mark = Mark::Category(category_of(&burst));
        out.title(format_args!("{}", if burst.cut { "Burst, cut" } else { "Burst" }), mark);
        out.row("peak", format_args!("{}", float(db_of_amplitude(burst.peak.get()), digits))).unit("dBFS");
        out.row("rise", format_args!("{}", float(f64::from(burst.rise.get()) * 1_000.0, digits))).unit("ms");
        out.row("energy", format_args!("{}", float(f64::from(burst.energy.get()), digits))).unit("FS² s");
        out.row("centroid", format_args!("{}", float(f64::from(burst.centroid.get()) / 1_000.0, digits)))
            .unit("kHz");
        let ratio = burst.ratio.get();
        if ratio > 0.0 {
            out.row("over background", format_args!("{}", float(10.0 * f64::from(ratio).log10(), digits)))
                .unit("dB");
        } else {
            out.row("over background", format_args!("not measured: no ratio criterion, or the background was not ready"));
        }
        if burst.cut {
            out.row("cut", format_args!("at the longest burst, or where the input ends or breaks off"))
                .mark(mark);
        }
    }

    fn cells(&self, payload: &[u8], _flags: u32, out: &mut Cells) -> bool {
        let Some(burst) = burst_of(payload) else { return false };
        for (name, value, unit) in fields(&burst) {
            out.number(name, value, unit);
        }
        out.flag("cut", burst.cut);
        true
    }

    fn numbers(&self, payload: &[u8], _flags: u32, out: &mut Vec<NumberField>) {
        if let Some(burst) = burst_of(payload) {
            out.extend(fields(&burst).iter().map(|&(name, _, unit)| NumberField::with_unit(name, unit)));
        }
    }

    fn number(&self, payload: &[u8], _flags: u32, path: &str) -> Option<f64> {
        let burst = burst_of(payload)?;
        fields(&burst).iter().find(|(name, ..)| *name == path).map(|&(_, value, _)| value)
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

    fn labels(payload: &[u8]) -> Vec<String> {
        let mut texts = Texts::default();
        let start = texts.list_start();
        BurstDecoder.labels(payload, 0, 3, &mut texts);
        texts.list(texts.list_since(start)).map(str::to_owned).collect()
    }

    #[test]
    fn a_burst_is_labelled_by_its_peak_and_centroid_and_coloured_when_cut() {
        assert_eq!(labels(&payload(false)), ["−12 dBFS, 12 kHz", "−12 dBFS"], "its peak, then alone for a narrow span");
        assert_eq!(BurstDecoder.category(&payload(false), 0), Some(BURST_WHOLE));
        assert_eq!(BurstDecoder.category(&payload(true), 0), Some(BURST_CUT));
        assert!(labels(&[0xff]).is_empty(), "a payload that is no burst draws no label");
    }

    #[test]
    fn the_tooltip_tells_every_feature() {
        let mut tooltip = Tooltip::default();
        tooltip.item(0);
        BurstDecoder.tooltip(&payload(true), 0, 3, &mut tooltip);
        let item = tooltip.items().next().expect("one item");
        let names: Vec<_> = item.lines().map(|(name, _)| name.to_owned()).collect();
        assert_eq!(names, ["peak", "rise", "energy", "centroid", "over background", "cut"]);
    }

    #[test]
    fn its_cells_and_numbers_are_its_quantities_by_the_names_a_filter_reads() {
        let mut cells = Cells::default();
        assert!(BurstDecoder.cells(&payload(true), 0, &mut cells), "a burst fills its cells");
        let names: Vec<_> = cells.iter().map(|cell| cell.name.to_owned()).collect();
        assert_eq!(names, ["peak", "rise", "energy", "centroid", "ratio", "cut"]);
        let mut numbers = Vec::new();
        BurstDecoder.numbers(&payload(false), 0, &mut numbers);
        let paths: Vec<_> = numbers.iter().map(|n| n.path.as_str()).collect();
        assert_eq!(paths, ["peak", "rise", "energy", "centroid", "ratio"]);
        assert_eq!(BurstDecoder.number(&payload(false), 0, "peak"), Some(0.25));
        assert_eq!(BurstDecoder.number(&payload(false), 0, "loudness"), None);
        assert!(!BurstDecoder.cells(&[0xff], 0, &mut Cells::default()), "no burst, no cells");
    }
}
