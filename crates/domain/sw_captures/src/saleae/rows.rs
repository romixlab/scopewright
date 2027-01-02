//! A CSV file, which has a column for each channel: looked through once for the steps of its times, then written.

use super::csv::{Columns, CsvError, Level, Lines};
use super::input::{Input, PIECE, Stretch};
use super::times::{Common, start};
use super::{Found, Plan, refused};
use crate::lane::{Changes, Lane, Line};
use crate::recording::{Channels, fits, tick};
use crate::told::Told;
use eventfull_reader_module::signal::GapCause;
use eventfull_reader_module::{Desk, Recording, Result as ReadResult};
use sw_capture::{Tick, Ticks};
use ww_si::exact_units::Ratio64;
use ww_si::units::Sample;
use ww_si::{Bytes, Count, Index, Nanos};

/// The samples of a curve that are written at once.
const SAMPLES: Count<Sample, u32> = Count::new(64 << 10);
/// The nanoseconds from sample to sample of a file with one sample.
const PERIOD_ALONE: Ratio64 = Ratio64::int(1_000_000).expect("above zero");

/// Why a file is refused that does not end on the timeline.
const TOO_LONG: &str = "it is longer than the timeline, some 292 years";

/// What was wrong with the lines of a file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Wrong {
    /// Lines that are no row, or too long.
    damaged: u64,
    /// Rows whose time is not behind that of the row before.
    back: u64,
}

/// Reads the rows of a file in order, without those that are damaged or go back.
struct Rows<'c> {
    columns: &'c Columns,
    file: Stretch,
    lines: Lines,
    /// Whether the first line, which names the columns, was met.
    is_begun: bool,
    last: Option<i64>,
    wrong: Wrong,
}

/// A row: its time and the values of its channels.
type Row<T> = (Nanos<i64>, Vec<T>);

impl<'c> Rows<'c> {
    fn new(columns: &'c Columns, size: Bytes<u64>) -> Self {
        Self {
            columns,
            file: Stretch::new(Bytes::new(0), size, size),
            lines: Lines::default(),
            is_begun: false,
            last: None,
            wrong: Wrong::default(),
        }
    }

    /// The rows in the next piece of the file, each read by `read`; `None` behind its end.
    async fn next<T>(
        &mut self,
        input: &mut Input<'_, '_>,
        read: impl Fn(&Columns, &str, &mut Vec<T>) -> Option<Nanos<i64>>,
    ) -> ReadResult<Option<Vec<Row<T>>>> {
        let Some((bytes, is_last)) = self.file.next(input).await? else {
            return Ok(None);
        };
        let mut rows = Vec::new();
        let Self { columns, lines, is_begun, last, wrong, .. } = self;
        lines.feed(&bytes, is_last, |line| {
            if !core::mem::replace(is_begun, true) {
                return;
            }
            let mut values = Vec::with_capacity(columns.names.len());
            let Some(at) = read(columns, line, &mut values) else {
                wrong.damaged += 1;
                return;
            };
            if last.is_some_and(|last| at.get() <= last) {
                wrong.back += 1;
                return;
            }
            *last = Some(at.get());
            rows.push((at, values));
        });
        Ok(Some(rows))
    }

    /// Tells what was wrong.
    fn tell(&self, told: &mut Told) {
        let damaged = self.wrong.damaged + self.lines.long().get();
        if damaged > 0 {
            told.left_out(format!("Damaged lines, without a time or a value for each channel: {damaged}."));
        }
        if self.wrong.back > 0 {
            told.left_out(format!("Lines whose time is not behind that of the line before: {}.", self.wrong.back));
        }
    }
}

/// The columns of a file that begins with `head`; the file may go on behind it where it is not `whole`.
///
/// # Errors
///
/// [CsvError] when it is no CSV export of Logic 2 that is read.
pub(crate) fn columns(head: &[u8], is_whole: bool) -> Result<Columns, CsvError> {
    let mut first = Vec::new();
    Lines::default().feed(head, is_whole, |line| {
        if first.len() < 2 {
            first.push(line.to_owned());
        }
    });
    let mut lines = first.iter().map(String::as_str);
    Columns::read(lines.next().unwrap_or_default(), lines.next().unwrap_or_default())
}

/// Finds the channels of a file.
pub(super) async fn find(desk: &mut Desk) -> ReadResult<Found> {
    let size = desk.size();
    let head = desk.bytes(0, size.min(PIECE.get())).await?;
    let columns = columns(&head, size <= PIECE.get()).map_err(|error| refused(&error))?;
    if columns.is_digital {
        find_digital(desk, columns).await
    } else {
        find_analog(desk, columns).await
    }
}

async fn find_digital(desk: &mut Desk, columns: Columns) -> ReadResult<Found> {
    let size = Bytes::new(desk.size());
    let (mut rows, mut common) = (Rows::new(&columns, size), Common::default());
    let mut before: Option<Vec<Level>> = None;
    while let Some(piece) = rows.next(&mut Input::Found(desk), |columns, line, levels| columns.levels(line, levels)).await? {
        for (at, levels) in piece {
            // the last row stands at the end of the capture, and mostly changes nothing
            if before.as_ref() == Some(&levels) {
                common.until(at);
            } else {
                common.change(at);
            }
            before = Some(levels);
        }
    }
    let first = common.first().ok_or_else(|| refused(&CsvError::Empty))?;
    let mut told = Told::default();
    rows.tell(&mut told);
    let grid = common.grid();
    let start = start(first, &mut told);
    let samples = Count::new(grid.at(common.length()).get().saturating_add(1));
    if !fits(start, grid.period, samples) {
        return Err(refused(&TOO_LONG));
    }
    let lines = columns.names.iter().zip(0..=u8::MAX);
    let lines = lines.map(|(name, number)| Line { number: Index::new(number), name: name.clone() });
    let lane = Lane {
        lines: lines.collect(),
        rate: grid.rate(),
        // the times are those of the changes
        early: Ticks(0),
        samples,
    };
    let end = tick(start, grid.period, Index::new(samples.get()));
    let channels = Channels { lane: Some(lane), curves: vec![] };
    Ok(Found {
        channels,
        told,
        plan: Plan::Levels { columns, first, start, end },
    })
}

/// The steps from sample to sample of an analog file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Steps {
    first: Option<i64>,
    last: i64,
    samples: Count<Sample, u64>,
    /// The shortest step, and the sum and the number of those like it.
    least: u64,
    sum: u64,
    alike: u64,
}

impl Steps {
    /// The next sample is at `at`, behind the one before.
    fn sample(&mut self, at: Nanos<i64>) {
        let at = at.get();
        self.samples = self.samples.saturating_add(Count::new(1));
        if self.first.is_none() {
            (self.first, self.last) = (Some(at), at);
            return;
        }
        let step = at.abs_diff(self.last).max(1);
        self.last = at;
        // a step half as long again is a pause, and where a step is that much shorter the others were pauses
        if self.alike == 0 || step.saturating_mul(3) < self.least.saturating_mul(2) {
            (self.least, self.sum, self.alike) = (step, step, 1);
        } else if step <= self.least.saturating_add(self.least / 2).saturating_add(1) {
            self.least = self.least.min(step);
            self.sum = self.sum.saturating_add(step);
            self.alike += 1;
        }
    }

    /// The samples.
    fn samples(&self) -> Count<Sample, u64> {
        self.samples
    }

    /// The nanoseconds from one sample to the next: the mean without the pauses.
    fn period(&self) -> Ratio64 {
        Ratio64::new(self.sum, self.alike).filter(|_| self.sum > 0).unwrap_or(PERIOD_ALONE)
    }
}

async fn find_analog(desk: &mut Desk, columns: Columns) -> ReadResult<Found> {
    let size = Bytes::new(desk.size());
    let (mut rows, mut steps) = (Rows::new(&columns, size), Steps::default());
    while let Some(piece) = rows.next(&mut Input::Found(desk), |columns, line, volts| columns.volts(line, volts)).await? {
        piece.iter().for_each(|(at, _)| steps.sample(*at));
    }
    let first = steps.first.map(Nanos::new).ok_or_else(|| refused(&CsvError::Empty))?;
    let mut told = Told::default();
    rows.tell(&mut told);
    let start = start(first, &mut told);
    let period = steps.period();
    if !fits(start, period, steps.samples()) {
        return Err(refused(&TOO_LONG));
    }
    let mut channels = Channels::default();
    columns.names.iter().for_each(|name| channels.curve(name, period, steps.samples()));
    Ok(Found {
        channels,
        told,
        plan: Plan::Volts { columns, period, first, start },
    })
}

/// Writes the levels of a digital file that begins at `first`, and lasts from `start` to `end` on the timeline.
pub(super) async fn write_digital(
    (out, size): (&mut Recording<'_>, Bytes<u64>),
    (columns, lane): (&Columns, &Lane),
    first: Nanos<i64>,
    (start, end): (Tick, Tick),
) -> ReadResult<()> {
    if Lane::is_wanted(out) {
        let mut rows = Rows::new(columns, size);
        let mut changes = Changes::new(Count::new(columns.names.len() as u32));
        while let Some(piece) = rows.next(&mut Input::Written(out), |columns, line, levels| columns.levels(line, levels)).await? {
            for (at, levels) in piece {
                changes.go(out, Tick(at.get().saturating_sub(first.get()).saturating_add(start.0))).await?;
                // X says that the level is not known
                let levels = levels.into_iter().map(|level| level.ok_or(GapCause::NotRecorded));
                changes.levels().iter_mut().zip(levels).for_each(|(now, level)| *now = level);
            }
        }
        changes.end(out, end).await?;
    }
    lane.mark(out, (start, end)).await
}

/// Writes the curves of an analog file that begins at `first`, and at `start` on the timeline.
pub(super) async fn write_analog(
    (out, size): (&mut Recording<'_>, Bytes<u64>),
    (columns, channels): (&Columns, &Channels),
    period: Ratio64,
    (first, start): (Nanos<i64>, Tick),
    told: &mut Told,
) -> ReadResult<()> {
    let mut curves = Curves {
        channels,
        waiting: vec![Vec::new(); channels.curves.len()],
        period,
        step: tick(Tick(0), period, Index::new(1)).0.saturating_add(1),
        base: start,
        samples: Count::new(0),
        pauses: 0,
    };
    if start.0 > 0 {
        curves.start(out, start).await?;
    }
    let mut rows = Rows::new(columns, size);
    while let Some(piece) = rows.next(&mut Input::Written(out), |columns, line, volts| columns.volts(line, volts)).await? {
        for (at, volts) in piece {
            let at = at.get().saturating_sub(first.get()).saturating_add(start.0);
            curves.row(out, Tick(at), &volts).await?;
        }
    }
    curves.flush(out).await?;
    if curves.pauses > 0 {
        told.note(format!("Pauses between the samples, which are kept: {}.", curves.pauses));
    }
    Ok(())
}

/// The curves of a file, which have a sample each at the same times.
struct Curves<'c> {
    channels: &'c Channels,
    waiting: Vec<Vec<f32>>,
    /// The nanoseconds from one sample to the next.
    period: Ratio64,
    /// How many ticks after it is due a sample may come without a pause before it.
    step: i64,
    /// Where the samples since the last pause begin.
    base: Tick,
    /// How many there are since.
    samples: Count<Sample, u64>,
    /// The pauses between the samples.
    pauses: u64,
}

impl Curves<'_> {
    /// Goes on at `at`.
    async fn start(&mut self, out: &mut Recording<'_>, at: Tick) -> ReadResult<()> {
        self.flush(out).await?;
        (self.base, self.samples) = (at, Count::new(0));
        for curve in &self.channels.curves {
            if out.wants(curve.number) {
                out.start_samples(curve.number, at).await?;
            }
        }
        Ok(())
    }

    /// Takes the sample at `at`, behind a pause where it comes later than it is due.
    async fn row(&mut self, out: &mut Recording<'_>, at: Tick, volts: &[f32]) -> ReadResult<()> {
        let due = tick(self.base, self.period, Index::new(self.samples.get()));
        if at.0 > due.0.saturating_add(self.step) {
            self.pauses += 1;
            self.start(out, at).await?;
        }
        self.sample(out, volts).await
    }

    async fn sample(&mut self, out: &mut Recording<'_>, volts: &[f32]) -> ReadResult<()> {
        self.samples = self.samples.saturating_add(Count::new(1));
        self.waiting.iter_mut().zip(volts).for_each(|(waiting, volts)| waiting.push(*volts));
        if self.waiting.first().is_some_and(|waiting| waiting.len() >= SAMPLES.get() as usize) {
            self.flush(out).await?;
        }
        Ok(())
    }

    async fn flush(&mut self, out: &mut Recording<'_>) -> ReadResult<()> {
        for (curve, waiting) in self.channels.curves.iter().zip(&mut self.waiting) {
            if !waiting.is_empty() && out.wants(curve.number) {
                out.samples(curve.number, waiting).await?;
            }
            waiting.clear();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(times: &[i64]) -> ((u64, u64), u64) {
        let mut steps = Steps::default();
        times.iter().for_each(|at| steps.sample(Nanos::new(*at)));
        (steps.period().parts(), steps.samples().get())
    }

    #[test]
    fn the_period_is_the_mean_without_the_pauses() {
        assert_eq!(steps(&[0, 42, 83, 125]), ((125, 3), 4), "24 MHz in whole nanoseconds");
        assert_eq!(steps(&[0, 9_000, 9_010, 9_020, 50_000]), ((10, 1), 5), "a pause first and last");
        assert_eq!(steps(&[7]), ((1_000_000, 1), 1));
    }
}
