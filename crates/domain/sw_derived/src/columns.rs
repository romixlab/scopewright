//! The columns of the rows of a track, as a stored table has them.

use eventfull_core::ClockKey;
use eventfull_dataset::{Column, ColumnKind, Columns, DatasetError, Role, TEXT_BYTES_MAX, Unit, Values};
use eventfull_time::Tick;
use std::sync::Arc;
use sw_capture::ClockPlace;
use sw_data::derive::column_names;
use sw_export::Cell;
use sw_export::api::{CellsOwned, ColumnOwned, Kind, Role as Part};
use ww_tape::Element;

/// The whole numbers up to this one, and down to its opposite, are exact in a cell.
const EXACT_MAX: i128 = 1 << 53;
/// The powers of ten that are exact in a cell.
const TENS: [f64; 23] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
];
/// How a no is written, and a yes.
const FLAGS: [&str; 2] = ["no", "yes"];

/// The clock that the times of a table are on.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RowClock {
    pub(crate) clock: ClockKey,
    /// Where it sits on that of the session, which the source tells times on.
    pub(crate) place: ClockPlace,
}

/// The columns taken of a source, and what becomes of their cells.
#[derive(Debug)]
pub(crate) struct Taken {
    /// Those of the table.
    pub(crate) columns: Columns,
    /// The place in the source of each, and what its cells are there.
    from: Vec<(usize, Kind)>,
    place: ClockPlace,
    /// The texts of a no and a yes, shared by all cells.
    flags: [Arc<str>; 2],
}

/// What of the cells a table does not hold as they were.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Lost {
    /// Whole numbers too large to be exact.
    pub(crate) rounded: u64,
    /// Texts and bytes too long for a cell.
    pub(crate) cut: u64,
}

impl Taken {
    /// Those of `all` at `places`, with their times on `times`.
    pub(crate) fn of(all: &[ColumnOwned], places: &[usize], times: RowClock) -> Result<Self, DatasetError> {
        let taken: Vec<(usize, &ColumnOwned)> = places.iter().filter_map(|at| Some((*at, all.get(*at)?))).collect();
        let names = column_names(taken.iter().map(|(_, column)| column.name.as_str()));
        let columns = taken.iter().zip(&names).enumerate();
        let columns = columns.map(|(place, ((_, from), name))| {
            let kind = stored(from.kind, times.clock).ok_or_else(|| DatasetError::Kind {
                column: from.name.clone(),
                holds: "values of a kind this version does not know",
                asked: "what a table holds",
            })?;
            let is_number = matches!(kind, ColumnKind::Number { .. });
            let role = match (from.role, &kind) {
                // the first column says where a row is: when it starts, or its frequency
                (Part::Start, _) => Role::Independent,
                (_, ColumnKind::Number { .. }) if place == 0 => Role::Independent,
                (_, ColumnKind::Text | ColumnKind::Choice(_)) => Role::Label,
                _ => Role::Measured,
            };
            let unit = if is_number { Unit::from(from.unit.as_str()) } else { Unit::none() };
            Ok(Column { unit, ..Column::new(name, kind) }.role(role))
        });
        Ok(Self {
            columns: Columns::new(columns.collect::<Result<_, DatasetError>>()?)?,
            from: taken.iter().map(|(at, column)| (*at, column.kind)).collect(),
            place: times.place,
            flags: FLAGS.map(Arc::from),
        })
    }

    /// The first `rows` rows of `block`, as cells of the table.
    pub(crate) fn cells(&self, block: &[CellsOwned], rows: usize, lost: &mut Lost) -> Vec<Values> {
        let columns = self.from.iter().zip(self.columns.iter());
        let each = columns.map(|((at, kind), column)| {
            let cells = (0..rows).map(|row| block.get(*at).map_or(Cell::NotRecorded, |cells| Cell::of(*kind, cells, row)));
            match &column.kind {
                ColumnKind::Number { .. } => Values::Numbers(cells.map(|cell| number(&cell, lost).unwrap_or(f64::NAN)).collect()),
                ColumnKind::Time(_) => Values::Times(cells.map(|cell| Some(self.on_clock(time(cell)?))).collect()),
                _ => Values::Texts(cells.map(|cell| self.text(&cell, lost)).collect()),
            }
        });
        each.collect()
    }

    /// `at`, a time of the session, on the clock of the table.
    fn on_clock(&self, at: Tick) -> Tick {
        self.place.search_floor(at)
    }

    fn text(&self, cell: &Cell<'_>, lost: &mut Lost) -> Option<Arc<str>> {
        match cell {
            Cell::Bool(flag) => {
                let [no, yes] = &self.flags;
                Some(Arc::clone(if *flag { yes } else { no }))
            }
            Cell::Text(text) => {
                let start = text.get(..text.floor_char_boundary(TEXT_BYTES_MAX)).unwrap_or_default();
                lost.cut += u64::from(start.len() < text.len());
                Some(Arc::from(start))
            }
            Cell::Bytes(bytes) => {
                // two digits a byte
                let start = bytes.get(..TEXT_BYTES_MAX / 2).unwrap_or(bytes);
                lost.cut += u64::from(start.len() < bytes.len());
                Some(hex(start).into())
            }
            _ => None,
        }
    }
}

/// What the cells of a column of `kind` are stored as; `None` for a kind of a newer version.
fn stored(kind: Kind, clock: ClockKey) -> Option<ColumnKind> {
    let number = |stored| ColumnKind::Number { stored };
    let stored = match kind {
        Kind::Bool => ColumnKind::Choice(FLAGS.into_iter().map(Arc::from).collect()),
        Kind::Int { min, max } => number(element(min, max)),
        Kind::F32 => number(Element::F32),
        Kind::Decimal { .. } | Kind::Ratio { .. } | Kind::F64 => number(Element::F64),
        Kind::Text { .. } | Kind::Bytes { .. } => ColumnKind::Text,
        Kind::Time => ColumnKind::Time(clock),
        Kind::Unknown(_) => return None,
    };
    Some(stored)
}

/// The smallest type that holds the whole numbers from `min` to `max`, as far as a cell holds them exactly.
fn element(min: i128, max: i128) -> Element {
    const WHOLE: [(Element, i128, i128); 6] = [
        (Element::U8, 0, u8::MAX as i128),
        (Element::I8, i8::MIN as i128, i8::MAX as i128),
        (Element::U16, 0, u16::MAX as i128),
        (Element::I16, i16::MIN as i128, i16::MAX as i128),
        (Element::U32, 0, u32::MAX as i128),
        (Element::I32, i32::MIN as i128, i32::MAX as i128),
    ];
    let fits = WHOLE.iter().find(|(_, least, most)| min >= *least && max <= *most);
    fits.map_or(Element::F64, |(element, ..)| *element)
}

/// The number of `cell`, a yes as 1 and a no as 0; `None` for one without a number.
pub(crate) fn number(cell: &Cell<'_>, lost: &mut Lost) -> Option<f64> {
    let value = match *cell {
        Cell::Bool(flag) => f64::from(u8::from(flag)),
        Cell::Int(value) => {
            lost.rounded += u64::from(!(-EXACT_MAX..=EXACT_MAX).contains(&value));
            value as f64
        }
        Cell::Decimal { mantissa, exponent } => decimal(mantissa, exponent),
        Cell::Ratio { num, den } => num as f64 / den as f64,
        Cell::F32(value) => f64::from(value),
        Cell::F64(value) => value,
        _ => return None,
    };
    (!value.is_nan()).then_some(value)
}

/// The number nearest to `mantissa` times ten to the `exponent`.
fn decimal(mantissa: i128, exponent: i8) -> f64 {
    let ten = TENS.get(usize::from(exponent.unsigned_abs()));
    match ten.filter(|_| (-EXACT_MAX..=EXACT_MAX).contains(&mantissa)) {
        // one step from two exact numbers is rounded once
        Some(ten) if exponent < 0 => mantissa as f64 / ten,
        Some(ten) => mantissa as f64 * ten,
        None => format!("{mantissa}e{exponent}").parse().unwrap_or(f64::NAN),
    }
}

/// The time of `cell`.
pub(crate) fn time(cell: Cell<'_>) -> Option<Tick> {
    match cell {
        Cell::Time(at) => Some(Tick(at)),
        _ => None,
    }
}

/// `bytes` as digits.
fn hex(bytes: &[u8]) -> String {
    let digits = bytes.iter().flat_map(|byte| [byte >> 4, byte & 15]);
    digits.filter_map(|digit| char::from_digit(u32::from(digit), 16)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_numbers_are_stored_in_the_smallest_type_that_holds_them() {
        assert_eq!(element(0, 255), Element::U8);
        assert_eq!(element(-1, 255), Element::I16);
        assert_eq!(element(0, i128::from(u32::MAX)), Element::U32);
        assert_eq!(element(0, i128::from(u64::MAX)), Element::F64, "past what a cell holds exactly");
    }

    #[test]
    fn a_decimal_is_the_nearest_number() {
        assert!((decimal(33, -1) - 3.3).abs() < f64::EPSILON);
        assert!((decimal(1, -30) - 1e-30).abs() < 1e-45);
        assert!((decimal(5, 3) - 5000.0).abs() < f64::EPSILON);
    }

    #[test]
    fn a_number_that_is_rounded_is_counted_and_none_is_missing() {
        let mut lost = Lost::default();
        assert_eq!(number(&Cell::Int(1 << 53), &mut lost), Some(9_007_199_254_740_992.0));
        assert_eq!(lost.rounded, 0);
        assert!(number(&Cell::Int((1 << 53) + 1), &mut lost).is_some());
        assert_eq!(lost.rounded, 1);
        assert_eq!(number(&Cell::NotRecorded, &mut lost), None);
        assert_eq!(number(&Cell::F64(f64::NAN), &mut lost), None);
    }

    #[test]
    fn bytes_are_written_as_digits() {
        assert_eq!(hex(&[0, 0x1f, 0xff]), "001fff");
    }
}
