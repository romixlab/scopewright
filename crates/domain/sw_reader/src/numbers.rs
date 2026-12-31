//! What a sample of a series of numbers says: its channels, or the cells of a time step of a grid, in the unit of the
//! track.

use crate::series::value_bytes;
use crate::value::{ItemField, ItemNumber, ratio};
use core::fmt::Write as _;
use serde_json::Value as Json;
use ww_quantity::{DynQuantity, DynUnit};
use ww_si::ww_numeric::NumericValue;
use ww_si::{Magnitude, Prefix};
use ww_tape::samples::Scalar;
use ww_tape::{AxisCoordsOwned, FixedAxisOwned, ItemsOwned, Ratio64, SampleShape, TrackDefOwned, TrackKindOwned, TypeRefOwned};

/// Significant digits a 32-bit float holds.
const DIGITS_F32: usize = 7;
/// Significant digits a scaled integer of at most 32 bits is written with: more than it holds, fewer than show the
/// rounding of the scale.
const DIGITS_SCALED: usize = 12;
/// Significant digits a 64-bit float holds.
const DIGITS_F64: usize = 15;
/// The crate of the units this app knows.
const UNITS_CRATE: &str = "ww_si";

/// The numbers of a series, as its track defines them.
#[derive(Clone, Debug)]
pub(crate) struct Numbers {
    scalar: Scalar,
    /// The numbers of one sample, or of one cell of a grid.
    lanes: usize,
    /// The numbers per channel: 2 for an I/Q pair.
    parts: usize,
    /// The stored number that stands for zero.
    zero: Option<Ratio64>,
    unit: Unit,
    /// The axes of a grid; empty for plain samples.
    axes: Vec<Axis>,
}

/// The unit of numbers, and how it is written after one.
#[derive(Clone, Debug)]
struct Unit {
    text: String,
    /// `None` for one this app cannot count in.
    known: Option<DynUnit>,
}

#[derive(Clone, Debug)]
struct Axis {
    of: FixedAxisOwned,
    unit: Unit,
}

/// A number as it is stored.
#[derive(Clone, Copy, Debug)]
enum Stored {
    Whole(i128),
    Float(f64),
    Flag(bool),
}

/// The numbers of one item.
#[derive(Debug)]
pub(crate) struct Sampled<'a> {
    of: &'a Numbers,
    scale: Magnitude,
    stored: Vec<Stored>,
}

impl Unit {
    fn of(unit: Option<&TypeRefOwned>) -> Self {
        let Some(unit) = unit else {
            return Self { text: String::new(), known: Some(ratio()) };
        };
        // a unit made of others names each of them with its module
        let name = unit.path.replace("units::", "");
        let known = (unit.krate.crate_id == UNITS_CRATE).then(|| DynUnit::from_name(&name).ok()).flatten();
        Self { text: known.as_ref().map_or(name, DynUnit::symbol), known }
    }

    /// `number` with this unit: a number where the unit has no text.
    fn field(&self, name: String, number: f64, digits: usize) -> ItemField {
        ItemField::new(name, self.json(rounded(number, digits)))
    }

    fn json(&self, number: f64) -> Json {
        match serde_json::Number::from_f64(number) {
            Some(number) if self.text.is_empty() => Json::Number(number),
            Some(_) | None if self.text.is_empty() => Json::String(number.to_string()),
            _ => Json::String(format!("{number} {}", self.text)),
        }
    }
}

impl Numbers {
    /// The numbers the series `def` holds; `None` for a track of anything else.
    pub(crate) fn of(def: &TrackDefOwned) -> Option<Self> {
        let (TrackKindOwned::Series(series), ItemsOwned::Numbers { element, unit }) = (&def.kind, &def.items) else {
            return None;
        };
        let axes = series.axes.iter().map(|axis| Axis { of: axis.clone(), unit: Unit::of(axis.unit.as_ref()) });
        Some(Self {
            scalar: element.scalar(),
            lanes: usize::try_from(SampleShape::new(*element, series.channels.0).lanes()?).ok()?,
            parts: usize::try_from(element.parts.0).ok()?,
            zero: element.zero,
            unit: Unit::of(unit.as_ref()),
            axes: axes.collect(),
        })
    }

    /// How many channels of one number each a sample has: none for pairs and for a grid.
    pub(crate) fn channels(&self) -> usize {
        if self.axes.is_empty() && self.parts == 1 { self.lanes } else { 0 }
    }

    /// What one item is called: a sample, or a time step of a grid.
    pub(crate) fn name(&self) -> &'static str {
        if self.axes.is_empty() { "sample" } else { "step" }
    }

    /// The numbers in `payload`, each worth `scale` in the unit; `None` when their count is not that of an item.
    pub(crate) fn decode(&self, payload: &[u8], scale: Magnitude) -> Option<Sampled<'_>> {
        let cells = self
            .axes
            .iter()
            .try_fold(1_usize, |cells, axis| cells.checked_mul(usize::try_from(axis.of.extent.0).ok()?))?;
        let size = value_bytes(self.scalar);
        let expected = cells.checked_mul(self.lanes)?.checked_mul(size)?;
        let stored = payload.chunks_exact(size).map(|bytes| self.stored(bytes));
        (payload.len() == expected).then(|| Sampled { of: self, scale, stored: stored.collect() })
    }

    fn stored(&self, bytes: &[u8]) -> Stored {
        let mut wide = [0; 8];
        for (to, from) in wide.iter_mut().zip(bytes) {
            *to = *from;
        }
        let raw = u64::from_le_bytes(wide);
        // the bits above the ones stored are the sign of a signed number
        let unused = u64::BITS.saturating_sub(u32::try_from(value_bytes(self.scalar)).unwrap_or(8).saturating_mul(8));
        match self.scalar {
            Scalar::I8 | Scalar::I16 | Scalar::I32 | Scalar::I64 => Stored::Whole(i128::from((raw << unused).cast_signed() >> unused)),
            Scalar::U8 | Scalar::U16 | Scalar::U32 | Scalar::U64 => Stored::Whole(i128::from(raw)),
            Scalar::F32 => {
                let [a, b, c, d, ..] = wide;
                Stored::Float(f64::from(f32::from_le_bytes([a, b, c, d])))
            }
            Scalar::F64 => Stored::Float(f64::from_bits(raw)),
            Scalar::Bool => Stored::Flag(raw != 0),
        }
    }

    /// The significant digits its numbers are written with.
    fn digits(&self) -> usize {
        match self.scalar {
            Scalar::F32 => DIGITS_F32,
            Scalar::F64 | Scalar::I64 | Scalar::U64 => DIGITS_F64,
            _ => DIGITS_SCALED,
        }
    }

    /// The name of number `lane` of a sample: by its channel, and by its part of a pair.
    fn lane(&self, lane: usize) -> String {
        let parts = self.parts.max(1);
        let part = match (parts, lane % parts) {
            (1, _) => String::new(),
            (2, 0) => "i".to_owned(),
            (2, _) => "q".to_owned(),
            (_, part) => format!("part[{part}]"),
        };
        match (self.lanes > parts, part.is_empty()) {
            (true, true) => format!("channel[{}]", lane / parts),
            (true, false) => format!("channel[{}].{part}", lane / parts),
            (false, false) => part,
            (false, true) => ItemField::WHOLE.to_owned(),
        }
    }

    /// Where cell `cell` of a time step lies: its coordinate, named by its axis where there are several.
    fn place(&self, cell: usize) -> String {
        let mut rest = cell;
        let mut places = Vec::with_capacity(self.axes.len());
        for axis in self.axes.iter().rev() {
            let extent = (axis.of.extent.0 as usize).max(1);
            let text = axis.place(rest % extent);
            places.push(if self.axes.len() == 1 {
                text
            } else {
                format!("{}={text}", axis.of.name)
            });
            rest /= extent;
        }
        places.reverse();
        places.join(" ")
    }
}

impl Axis {
    fn place(&self, cell: usize) -> String {
        let at = match &self.of.coords {
            AxisCoordsOwned::Regular { origin, step } => {
                i64::try_from(cell).ok().and_then(|cell| origin.checked_add(step.checked_mul(cell)?))
            }
            AxisCoordsOwned::Listed(all) => all.get(cell).copied(),
            AxisCoordsOwned::Unknown(_) => None,
        };
        let Some(at) = at else { return format!("cell {cell}") };
        #[expect(clippy::cast_precision_loss, reason = "rounded to fewer digits than an f64 holds")]
        let at = rounded(at as f64 * self.of.scale.to_f64(), DIGITS_SCALED);
        if self.unit.text.is_empty() {
            at.to_string()
        } else {
            format!("{at} {}", self.unit.text)
        }
    }
}

impl Sampled<'_> {
    /// Its fields: each number of a sample, what the cells of a time step come to.
    pub(crate) fn fields(&self) -> Vec<ItemField> {
        if self.of.axes.is_empty() {
            let numbered = self.stored.iter().enumerate();
            return numbered.map(|(lane, stored)| self.field(self.of.lane(lane), *stored)).collect();
        }
        let cells = self.stored.len() / self.of.lanes.max(1);
        let mut fields = vec![ItemField::new("cells".to_owned(), Json::from(cells))];
        // only cells of one number each have a least and a most
        if self.of.lanes == 1 {
            self.over_cells(&mut fields);
        }
        fields
    }

    /// The least, the most and the mean of the cells that hold a number.
    fn over_cells(&self, fields: &mut Vec<ItemField>) {
        let numbers = self.stored.iter().enumerate().filter_map(|(cell, stored)| Some((cell, self.number_of(*stored)?)));
        let numbers = numbers.filter(|(_, number)| number.is_finite());
        let mut least = f64::INFINITY;
        let mut most: Option<(usize, f64)> = None;
        let (mut sum, mut count) = (0.0, 0.0);
        for (cell, number) in numbers {
            least = least.min(number);
            if most.is_none_or(|(_, most)| number > most) {
                most = Some((cell, number));
            }
            sum += number;
            count += 1.0;
        }
        let Some((cell, most)) = most else { return };
        let (unit, digits) = (&self.of.unit, self.of.digits());
        fields.push(unit.field("least".to_owned(), least, digits));
        fields.push(unit.field("most".to_owned(), most, digits));
        fields.push(ItemField::new("most_at".to_owned(), Json::String(self.of.place(cell))));
        fields.push(unit.field("mean".to_owned(), sum / count, digits));
    }

    /// The item in one line: a number alone, else its fields.
    pub(crate) fn line(&self) -> String {
        let fields = self.fields();
        if let [field] = fields.as_slice()
            && field.name == ItemField::WHOLE
        {
            return field.text();
        }
        let mut line = self.of.name().to_owned();
        for field in fields {
            write!(line, " {}={}", field.name, field.text()).expect("a String takes any text");
        }
        line
    }

    /// Its number, where it is one in a unit this app counts in.
    pub(crate) fn number(&self) -> Option<DynQuantity> {
        let [stored] = self.stored.as_slice() else { return None };
        if !self.of.axes.is_empty() {
            return None;
        }
        let number = NumericValue::F64(self.number_of(*stored)?);
        Some(DynQuantity::new(Prefix::Unit, number, self.of.unit.known.clone()?))
    }

    /// Whether it holds one number and no more.
    pub(crate) fn is_alone(&self) -> bool {
        self.stored.len() == 1 && self.of.axes.is_empty()
    }

    /// The number of `channel`; `None` for bits, pairs and the cells of a grid.
    pub(crate) fn channel(&self, channel: usize) -> Option<ItemNumber<'_>> {
        let stored = self.stored.get(channel).filter(|_| channel < self.of.channels())?;
        Some(ItemNumber {
            number: self.number_of(*stored)?,
            unit: self.of.unit.text.as_str().into(),
        })
    }

    fn field(&self, name: String, stored: Stored) -> ItemField {
        let unit = &self.of.unit;
        match stored {
            Stored::Flag(flag) => ItemField::new(name, Json::Bool(flag)),
            Stored::Whole(whole) if self.of.zero.is_none() && self.scale == Magnitude::ONE => {
                let value = match (i64::try_from(whole), u64::try_from(whole)) {
                    _ if !unit.text.is_empty() => Json::String(format!("{whole} {}", unit.text)),
                    (Ok(whole), _) => Json::from(whole),
                    (Err(_), Ok(whole)) => Json::from(whole),
                    (Err(_), Err(_)) => Json::String(whole.to_string()),
                };
                ItemField::new(name, value)
            }
            Stored::Whole(_) | Stored::Float(_) => unit.field(name, self.number_of(stored).unwrap_or(f64::NAN), self.of.digits()),
        }
    }

    /// What `stored` is worth in the unit; `None` for a yes or no.
    fn number_of(&self, stored: Stored) -> Option<f64> {
        #[expect(
            clippy::cast_precision_loss,
            reason = "a number of more than 53 bits is told to the digits an f64 holds"
        )]
        let raw = match stored {
            Stored::Whole(whole) => whole as f64,
            Stored::Float(float) => float,
            Stored::Flag(_) => return None,
        };
        #[expect(clippy::cast_precision_loss, reason = "the zero of an integer of at most 32 bits")]
        let zero = self.of.zero.map_or(0.0, |zero| zero.parts().0 as f64 / zero.parts().1 as f64);
        Some((raw - zero) * self.scale.to_f64())
    }
}

/// `number` to `digits` significant digits.
fn rounded(number: f64, digits: usize) -> f64 {
    let text = format!("{number:.*e}", digits.saturating_sub(1));
    text.parse().unwrap_or(number)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(scalar: Scalar, lanes: usize, parts: usize) -> Numbers {
        let unit = Unit { text: String::new(), known: Some(ratio()) };
        Numbers { scalar, lanes, parts, zero: None, unit, axes: Vec::new() }
    }

    fn volts(numbers: Numbers) -> Numbers {
        let volt = DynUnit::from_name("Volt").expect("a unit of ww_si");
        Numbers { unit: Unit { text: volt.symbol(), known: Some(volt) }, ..numbers }
    }

    fn told(numbers: &Numbers, payload: &[u8], scale: Magnitude) -> Vec<(String, String)> {
        let sampled = numbers.decode(payload, scale).expect("one item");
        sampled.fields().iter().map(|field| (field.name.clone(), field.text())).collect()
    }

    fn named(fields: &[(&str, &str)]) -> Vec<(String, String)> {
        fields.iter().map(|(name, text)| ((*name).to_owned(), (*text).to_owned())).collect()
    }

    #[test]
    fn a_whole_number_at_scale_one_is_exact() {
        let numbers = numbers(Scalar::U64, 1, 1);
        assert_eq!(told(&numbers, &u64::MAX.to_le_bytes(), Magnitude::ONE), named(&[("value", "18446744073709551615")]));
    }

    #[test]
    fn a_scaled_number_reads_in_its_unit() {
        let numbers = volts(numbers(Scalar::I16, 1, 1));
        let payload = (-1_234_i16).to_le_bytes();
        assert_eq!(told(&numbers, &payload, Magnitude::pow10(-3)), named(&[("value", "-1.234 V")]));
        let sampled = numbers.decode(&payload, Magnitude::pow10(-3)).expect("one sample");
        let number = sampled.number().expect("a number").to_si_f64().expect("of a known unit");
        assert!((number + 1.234).abs() < 1e-12, "{number}");
    }

    #[test]
    fn a_float_shows_no_more_digits_than_it_holds() {
        let numbers = numbers(Scalar::F32, 1, 1);
        assert_eq!(told(&numbers, &0.1_f32.to_le_bytes(), Magnitude::ONE), named(&[("value", "0.1")]));
        assert_eq!(told(&numbers, &f32::NAN.to_le_bytes(), Magnitude::ONE), named(&[("value", "NaN")]));
    }

    #[test]
    fn channels_and_pairs_are_named_and_have_no_number() {
        let pairs = numbers(Scalar::I8, 4, 2);
        let expected = [
            ("channel[0].i", "1"),
            ("channel[0].q", "-1"),
            ("channel[1].i", "2"),
            ("channel[1].q", "-2"),
        ];
        assert_eq!(told(&pairs, &[1, 255, 2, 254], Magnitude::ONE), named(&expected));
        assert!(pairs.decode(&[1, 2, 3, 4], Magnitude::ONE).expect("one sample").number().is_none());
        assert_eq!(
            told(&numbers(Scalar::U8, 2, 1), &[3, 4], Magnitude::ONE),
            named(&[("channel[0]", "3"), ("channel[1]", "4")])
        );
    }

    #[test]
    fn a_time_step_of_a_grid_tells_its_cells_in_short() {
        let hertz = DynUnit::from_name("Hertz").expect("a unit of ww_si");
        let axis = FixedAxisOwned {
            name: "f".to_owned(),
            extent: 3.into(),
            tile_extent: 3.into(),
            unit: None,
            scale: Magnitude::ONE,
            coords: AxisCoordsOwned::Regular { origin: 0, step: 50 },
            downsample: false,
        };
        let axes = vec![Axis {
            of: axis,
            unit: Unit { text: hertz.symbol(), known: Some(hertz) },
        }];
        let grid = Numbers { axes, ..numbers(Scalar::I16, 1, 1) };
        let payload: Vec<u8> = [-3_i16, 9, 0].iter().flat_map(|cell| cell.to_le_bytes()).collect();
        let expected = [
            ("cells", "3"),
            ("least", "-3.0"),
            ("most", "9.0"),
            ("most_at", "50 Hz"),
            ("mean", "2.0"),
        ];
        assert_eq!(told(&grid, &payload, Magnitude::ONE), named(&expected));
        assert!(grid.decode(&payload[1..], Magnitude::ONE).is_none(), "a part of an item is none");
    }
}
