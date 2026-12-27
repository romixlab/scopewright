//! How many numbers of a track fell into each bin.

use crate::asked::{Asked, is_number, place_of};
use crate::columns::{Lost, number};
use crate::error::{Broken, failed};
use crate::rows::{Along, columns_of, read};
use core::ops::ControlFlow;
use eventfull_dataset::{Column, ColumnKind, Columns, Role, Unit, Values};
use eventfull_time::TickSpan;
use sw_data::derive::{Bins, Spread, column_names};
use sw_data::import::{ImportError, SinkError, TableSink as _, put};
use sw_data::tables::StoreSink;
use sw_data_api::DataError;
use sw_export::api::{CellsOwned, ColumnOwned, Kind, Role as Part};
use sw_export::{Cell, Opened};
use sw_imports::GoOn;
use sw_session_api::ExportWhatOwned;
use ww_si::units::Item;
use ww_si::{Count, Ppm};
use ww_tape::Element;

/// Most cells of a histogram: a track of very many channels takes fewer bins.
const CELLS_MAX: usize = 1 << 22;
/// The names of its first two columns.
const EDGES: [&str; 2] = ["from", "to"];
/// The name of the counts of a single list of numbers.
const COUNT: &str = "count";

/// What a histogram is made of.
pub(crate) struct Numbers<'a> {
    pub(crate) asked: &'a Asked,
    /// The export its rows are.
    pub(crate) what: &'a ExportWhatOwned,
    /// The field of events; `None` for every channel of a series.
    pub(crate) field: Option<&'a str>,
    /// The span they are read over.
    pub(crate) span: Option<TickSpan>,
}

/// A list of numbers: the place of its column, and what its cells are.
type Lists = Vec<(usize, Kind)>;

impl Numbers<'_> {
    /// Reads all numbers of `opened` for `each`, which is given the row, the list and the number, and breaks where it needs no
    /// more of that list; `half` is what of the work this read is.
    fn read(
        &self,
        mut opened: Opened,
        lists: &Lists,
        (half, go): (Half, GoOn<'_>),
        each: &mut dyn FnMut(u64, usize, Option<f64>) -> ControlFlow<()>,
    ) -> Result<(), ImportError> {
        let along = Along::of(&opened, self.span);
        let (mut lost, mut first) = (Lost::default(), 0_u64);
        let go = |done: Option<Ppm<u32>>| go(Some(half.of(done.unwrap_or_default())));
        read(&mut opened, along, &go, &mut |block, rows| {
            for (list, (at, kind)) in lists.iter().enumerate() {
                let Some(cells) = block.get(*at) else { continue };
                for row in 0..rows {
                    if each(first + row as u64, list, cell(*kind, cells, row, &mut lost)).is_break() {
                        break;
                    }
                }
            }
            first += rows as u64;
            Ok(())
        })?;
        Ok(())
    }

    /// Writes the bins of the numbers of `opened` into `sink`, `bins` of them.
    pub(crate) fn write(&self, opened: Opened, bins: Count<Item, u32>, sink: &mut StoreSink, go: GoOn<'_>) -> Result<(), ImportError> {
        let columns = self.columns(&opened).map_err(failed)?;
        let lists: Lists = columns.iter().map(|(at, column)| (*at, column.kind)).collect();
        if lists.len().saturating_mul(bins.get() as usize) > CELLS_MAX {
            return Err(failed(Broken::TooLarge("the track has too many channels for so many bins: take fewer bins")));
        }
        let (mut spread, mut rows, mut endless) = (Spread::default(), 0_u64, 0_u64);
        self.read(opened, &lists, (Half::First, go), &mut |row, _, value| {
            rows = rows.max(row + 1);
            endless += u64::from(value.is_some_and(|value| !spread.add(value)));
            ControlFlow::Continue(())
        })?;
        let nothing = || failed(Broken::Nothing("the track holds no number over the span"));
        let mut counted = spread.bins(bins, lists.len()).ok_or_else(nothing)?;
        let again = self.asked.open(self.what).map_err(failed)?;
        self.read(again, &lists, (Half::Second, go), &mut |row, list, value| {
            // a track still recorded has more by now: those rows have no bin
            if row >= rows {
                return ControlFlow::Break(());
            }
            value.into_iter().for_each(|value| counted.count(list, value));
            ControlFlow::Continue(())
        })?;
        let named: Vec<&ColumnOwned> = columns.iter().map(|(_, column)| column).collect();
        fill(sink, &named, counted).map_err(ImportError::Sink)?;
        if endless > 0 {
            sink.say(format!("{endless} numbers are infinite and in no bin."));
        }
        Ok(())
    }

    /// The columns the numbers are in, each with its place.
    fn columns(&self, opened: &Opened) -> Result<Vec<(usize, ColumnOwned)>, DataError> {
        let all = columns_of(opened);
        let Some(field) = self.field else {
            let is_one = |column: &ColumnOwned| column.role == Part::Value && is_number(column.kind);
            let numbers = all.iter().enumerate().filter(|(_, column)| is_one(column));
            return Ok(numbers.map(|(at, column)| (at, column.clone())).collect());
        };
        let fields = opened.fields();
        let of_fields = all.get(fields.clone()).unwrap_or_default();
        let at = place_of(of_fields, field)?;
        let column = of_fields.get(at).filter(|column| is_number(column.kind)).ok_or(DataError::WrongTrack)?;
        Ok(vec![(fields.start + at, column.clone())])
    }
}

/// Which of the two reads of a histogram one is.
#[derive(Clone, Copy)]
enum Half {
    /// It finds the least and the most.
    First,
    /// It counts.
    Second,
}

impl Half {
    /// The part of both that is done once `done` of this one is.
    fn of(self, done: Ppm<u32>) -> Ppm<u32> {
        let before = match self {
            Self::First => 0,
            Self::Second => 500_000,
        };
        Ppm::new(before + done.get() / 2)
    }
}

/// The number in `row` of `cells`.
fn cell(kind: Kind, cells: &CellsOwned, row: usize, lost: &mut Lost) -> Option<f64> {
    number(&Cell::of(kind, cells, row), lost)
}

/// Writes `counted`, the numbers of `lists`, into `sink`.
fn fill(sink: &mut StoreSink, lists: &[&ColumnOwned], counted: Bins) -> Result<(), SinkError> {
    // the edges have one unit: that of the numbers, where all have the same
    let unit = lists.first().map_or("", |first| first.unit.as_str());
    let unit = if lists.iter().all(|list| list.unit == unit) { unit } else { "" };
    let several = lists.iter().map(|list| list.name.as_str());
    let counts: Vec<&str> = if lists.len() == 1 { vec![COUNT] } else { several.collect() };
    let names = column_names(EDGES.into_iter().chain(counts));
    let columns = names.iter().enumerate().map(|(at, name)| match at {
        0 => Column { unit: Unit::from(unit), ..Column::number(name, "") }.role(Role::Independent),
        1 => Column { unit: Unit::from(unit), ..Column::number(name, "") }.role(Role::Label),
        _ => Column::new(name, ColumnKind::Number { stored: Element::F64 }),
    });
    sink.begin(&Columns::new(columns.collect())?)?;
    let (low, high, counts) = counted.rows();
    let counts = counts.into_iter().map(|list| Values::Numbers(list.into_iter().map(|count| count as f64).collect()));
    put(sink, [Values::Numbers(low), Values::Numbers(high)].into_iter().chain(counts).collect())
}
