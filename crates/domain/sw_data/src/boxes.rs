//! A box of a grid, reduced to the size asked for (DATA-4).

use crate::rows::{ENVELOPE_JSON_MAX, NUMBER_JSON_MAX, json_len};
use crate::tables::{data_error, refused};
use core::ops::Range;
use eventfull_dataset::{Axis, CellBox, GridSource, PlaceIndex, ReadPart};
use sw_api_types::LimitError;
use sw_data_api::{AXES_MAX, AxisSpan, BoxAxisOwned, BoxQueryOwned, CELLS_MAX, CellBoxOwned, DATA_REPLY_MAX, DataError, TableError};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Index};

/// Most cells read at once: the memory a reduced box of any size takes.
const READ_MAX: u64 = 1 << 18;

/// Most cells one answer is made of: a larger box is asked for in parts.
pub const CELLS_READ_MAX: u32 = 1 << 24;

/// The places of one axis that a box takes, `each` of them reduced to one.
#[derive(Debug, Clone)]
struct Span {
    from: u32,
    to: u32,
    each: u32,
}

impl Span {
    /// How many places the answer has along it.
    fn places(&self) -> u32 {
        (self.to - self.from).div_ceil(self.each)
    }

    /// The places of the grid that place `at` of the answer stands for.
    fn stands_for(&self, at: u32) -> Range<u32> {
        let from = self.from.saturating_add(at.saturating_mul(self.each));
        from..from.saturating_add(self.each).min(self.to)
    }
}

/// The cells of `grid` that `query` asks for, in at most [DATA_REPLY_MAX] bytes of JSON: of a complex grid the real parts.
///
/// A cell that stands for several is the mean of those that are not missing. It reads every cell of the box, however far the
/// answer is reduced: call it on a thread of its own.
///
/// # Errors
///
/// [TableError::Axis] for another number of spans than the grid has axes, [TableError::Empty] for a span with nothing in it,
/// [LimitError::TooMany] where the axes after the first alone ask for more than a reply holds, and for a box of more than
/// [CELLS_READ_MAX] cells, [DataError::Damaged] for
/// cells that do not read.
pub fn answer(grid: &dyn GridSource, query: &BoxQueryOwned) -> Result<CellBoxOwned, DataError> {
    let axes = grid.axes();
    let names: usize = axes.iter().map(|axis| json_len(axis.name()) + 64).sum();
    let room = DATA_REPLY_MAX.saturating_sub(ENVELOPE_JSON_MAX + names) / NUMBER_JSON_MAX;
    let room = u64::try_from(room.min(CELLS_MAX)).unwrap_or(u64::MAX);
    let mut spans = if query.spans.is_empty() {
        all_of(axes, room)
    } else {
        spans(axes, &query.spans)?
    };
    let asked: u64 = product(&spans);
    let next = cut_first(&mut spans, room)?;
    let places = axes.iter().zip(&spans).map(|(axis, span)| places(axis, span)).collect::<Result<Vec<_>, _>>()?;
    let reads = spans.iter().fold(1, |all: u64, span| all.saturating_mul(u64::from(span.to - span.from)));
    if reads > u64::from(CELLS_READ_MAX) {
        return Err(DataError::Limit { limit: LimitError::TooMany { max: CELLS_READ_MAX } });
    }
    let cells = means(grid, &spans)?;
    let left_out = asked.saturating_sub(product(&spans));
    Ok(CellBoxOwned {
        axes: MaxLen::<_, AXES_MAX>::new(places).map_err(|_too_many| DataError::Damaged)?,
        cells: MaxLen::new(cells).expect("cut to CELLS_MAX"),
        left_out: Count::new(left_out),
        next: next.map(Index::new),
    })
}

/// The cells of an answer with `spans`.
fn product(spans: &[Span]) -> u64 {
    spans.iter().fold(1, |all: u64, span| all.saturating_mul(u64::from(span.places())))
}

/// The numbers of an answer with `spans`: its cells and where their places are.
fn numbers(spans: &[Span]) -> u64 {
    spans.iter().fold(product(spans), |all, span| all.saturating_add(u64::from(span.places())))
}

/// All of every axis, the longest reduced to half its places until it fits.
fn all_of(axes: &[Axis], room: u64) -> Vec<Span> {
    let mut spans: Vec<Span> = axes.iter().map(|axis| Span { from: 0, to: axis.count(), each: 1 }).collect();
    while numbers(&spans) > room {
        let Some(longest) = spans.iter_mut().filter(|span| span.places() > 1).max_by_key(|span| span.places()) else {
            break;
        };
        longest.each = longest.each.saturating_mul(2);
    }
    spans
}

/// What `asked` takes of `axes`.
fn spans(axes: &[Axis], asked: &[AxisSpan]) -> Result<Vec<Span>, DataError> {
    if asked.len() != axes.len() {
        return Err(refused(TableError::Axis));
    }
    let span = |(axis, asked): (&Axis, &AxisSpan)| {
        let from = asked.from.get();
        let to = asked.to.map_or(axis.count(), |to| to.get().min(axis.count()));
        if to <= from || asked.at_most.get() == 0 {
            return Err(refused(TableError::Empty));
        }
        Ok(Span { from, to, each: (to - from).div_ceil(asked.at_most.get()) })
    };
    axes.iter().zip(asked).map(span).collect()
}

/// Shortens the first axis until the answer has at most `room` numbers. Where it goes on, once it was cut.
fn cut_first(spans: &mut [Span], room: u64) -> Result<Option<u32>, DataError> {
    if numbers(spans) <= room {
        return Ok(None);
    }
    let Some((first, others)) = spans.split_first_mut() else {
        return Err(DataError::Damaged);
    };
    // each place along the first axis adds its own cells and its place
    let each = product(others).saturating_add(1);
    let fixed = numbers(others).saturating_sub(product(others));
    let fits = u32::try_from(room.saturating_sub(fixed) / each).unwrap_or(u32::MAX);
    if fits == 0 {
        return Err(DataError::Limit {
            limit: LimitError::TooMany { max: u32::try_from(room).unwrap_or(u32::MAX) },
        });
    }
    let next = first.from.saturating_add(fits.saturating_mul(first.each));
    if next < first.to {
        first.to = next;
        return Ok(Some(next));
    }
    Ok(None)
}

/// Where the places of the answer are along `axis`.
fn places(axis: &Axis, span: &Span) -> Result<BoxAxisOwned, DataError> {
    let at = |place: u32| axis.at(PlaceIndex::new(place)).ok_or(DataError::Damaged);
    let middle = |place: u32| {
        let of = span.stands_for(place);
        let (first, last) = (at(of.start)?, at(of.end.saturating_sub(1))?);
        Ok(if of.len() == 1 { first } else { first.midpoint(last) })
    };
    let places = (0..span.places()).map(middle).collect::<Result<Vec<_>, DataError>>()?;
    Ok(BoxAxisOwned {
        name: MaxLen::new(axis.name().to_owned()).map_err(|_too_long| DataError::Damaged)?,
        places: MaxLen::new(places).map_err(|_too_many| DataError::Damaged)?,
        reduced: Count::new(span.each),
    })
}

/// The sum and the number of the cells that one of the answer stands for.
#[derive(Debug, Clone, Copy, Default)]
struct Mean {
    sum: f64,
    /// The mean so far, less exact: it stands in where the sum passes the largest number.
    so_far: f64,
    of: u64,
}

impl Mean {
    fn add(&mut self, cell: f64) {
        self.sum += cell;
        let before = self.of as f64;
        self.of += 1;
        let now = self.of as f64;
        self.so_far = self.so_far * (before / now) + cell / now;
    }

    /// `None` where no cell is, and where one has no end: a reply holds no such number.
    fn get(self) -> Option<f64> {
        let exact = self.sum / self.of as f64;
        let mean = if exact.is_finite() { exact } else { self.so_far };
        (self.of > 0 && mean.is_finite()).then_some(mean)
    }
}

/// The cells of the answer, the last axis the fastest.
fn means(grid: &dyn GridSource, spans: &[Span]) -> Result<Vec<Option<f64>>, DataError> {
    let mut all = vec![Mean::default(); usize::try_from(product(spans)).map_err(|_too_many| DataError::Damaged)?];
    let mut wanted = vec![spans.iter().map(|span| span.from..span.to).collect::<Vec<_>>()];
    while let Some(part) = wanted.pop() {
        if let Some((one, other)) = halves(&part) {
            wanted.push(other);
            wanted.push(one);
            continue;
        }
        let cells = grid.cells(&CellBox::new(part.clone()), ReadPart::First).map_err(|error| data_error(&error))?;
        let mut at: Vec<u32> = part.iter().map(|side| side.start).collect();
        for cell in cells {
            if !cell.is_nan() {
                all.get_mut(place_of(spans, &at)).ok_or(DataError::Damaged)?.add(cell);
            }
            step(&mut at, &part);
        }
    }
    Ok(all.into_iter().map(Mean::get).collect())
}

/// `part` in two along its longest side; `None` for one that is small enough to be read at once.
#[expect(clippy::type_complexity, reason = "the two halves of a box, each a range per axis")]
fn halves(part: &[Range<u32>]) -> Option<(Vec<Range<u32>>, Vec<Range<u32>>)> {
    let cells = part.iter().fold(1, |all: u64, side| all.saturating_mul(u64::from(side.end - side.start)));
    if cells <= READ_MAX {
        return None;
    }
    let (longest, side) = part.iter().enumerate().max_by_key(|(_, side)| side.end - side.start)?;
    let middle = side.start + (side.end - side.start) / 2;
    let with = |side: Range<u32>| {
        let mut half = part.to_vec();
        if let Some(cut) = half.get_mut(longest) {
            *cut = side;
        }
        half
    };
    Some((with(side.start..middle), with(middle..side.end)))
}

/// Where the cell at `at` of the grid is in the answer.
fn place_of(spans: &[Span], at: &[u32]) -> usize {
    let place = |all: usize, (span, at): (&Span, &u32)| all * span.places() as usize + ((at - span.from) / span.each) as usize;
    spans.iter().zip(at).fold(0, place)
}

/// Goes to the next cell of `part`, the last axis the fastest.
fn step(at: &mut [u32], part: &[Range<u32>]) {
    for (at, side) in at.iter_mut().zip(part).rev() {
        *at += 1;
        if *at < side.end {
            return;
        }
        *at = side.start;
    }
}
