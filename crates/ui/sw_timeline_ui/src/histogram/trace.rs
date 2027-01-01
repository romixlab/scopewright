//! The values a histogram counts against the time of their events: the trace beside the histogram, and the values of
//! events that another view points at.

use eventfull_view::histogram::Quantity;
use sw_capture::eventfull_store::{JoinedReads, LateSeen, StoreError};
use sw_linked_ui::linked::Reading;
use ve_chart::Series;

/// How much a trace grows before its line is made again, as a share of it: a long one is not made in every frame.
const GROWN_BY: usize = 64;

/// The time and the value of each event read, in the order of the track.
#[derive(Debug, Default)]
pub(super) struct Trace {
    /// The next event to read, by its place among all of the track.
    next: u64,
    /// The late events read last: where others came before `next`, all is read anew.
    seen: LateSeen,
    /// The start of the first event, in ticks: the line's times count from it.
    origin: Option<i64>,
    /// The start of the event before `next`, for a gap.
    last_start: Option<i64>,
    /// Seconds from the first event.
    times: Vec<f64>,
    values: Vec<f64>,
    series: Option<Series>,
}

impl Trace {
    /// Reads at most `events_max` events not read yet, and makes the line anew once it grew enough or is whole; true
    /// once it read every one there is.
    ///
    /// # Errors
    ///
    /// The store refused a read; the next call goes on from there.
    pub(super) fn catch_up(
        &mut self,
        reading: &Reading,
        quantity: &Quantity,
        reads: &JoinedReads<'_>,
        events_max: u64,
    ) -> Result<bool, StoreError> {
        self.stand(reads)?;
        let end = reads.end().min(self.next.saturating_add(events_max));
        if let Quantity::Field(field) = quantity {
            for item in reads.iter_items(self.next..end)? {
                let item = item?;
                let value = reading.decoder.number(&item.payload, item.flags, &field.path);
                self.add(reading, (item.ordinal, item.start), value);
            }
        } else {
            self.read_times((reading, reads), *quantity == Quantity::Gap, end)?;
        }
        let whole = self.next >= reads.end();
        let made = self.series.as_ref().map_or(0, Series::len);
        let grown = self.times.len() - made;
        if grown > 0 && (whole || grown > made / GROWN_BY) {
            self.series = Series::new(self.times.clone(), self.values.clone()).ok();
        }
        Ok(whole)
    }

    /// Goes to the next event to read: to the first one where a late event came before those read, and past those dropped.
    fn stand(&mut self, reads: &JoinedReads<'_>) -> Result<(), StoreError> {
        if self.seen.changed_place(reads)?.is_some_and(|place| place < self.next) {
            *self = Self { seen: self.seen, ..Self::default() };
        }
        let first = reads.first().unwrap_or(0);
        if self.next < first {
            (self.next, self.last_start) = (first, None);
        }
        Ok(())
    }

    /// Reads the gaps before the events up to `end`, or their durations.
    fn read_times(&mut self, (reading, reads): (&Reading, &JoinedReads<'_>), is_gap: bool, end: u64) -> Result<(), StoreError> {
        for times in reads.iter_times(self.next..end)? {
            let times = times?;
            let (from, to) = if is_gap {
                (self.last_start, times.start)
            } else {
                (Some(times.start), times.end)
            };
            let value = from.and_then(|from| reading.seconds_between(from, to));
            self.add(reading, (times.ordinal, times.start), value);
        }
        Ok(())
    }

    /// Takes in event `ordinal`, which starts at tick `start`, with its value where it carries one.
    fn add(&mut self, reading: &Reading, (ordinal, start): (u64, i64), value: Option<f64>) {
        let origin = *self.origin.get_or_insert(start);
        if let Some((at, value)) = reading.seconds_between(origin, start).zip(value) {
            self.times.push(at);
            self.values.push(value);
        }
        (self.next, self.last_start) = (ordinal + 1, Some(start));
    }

    /// The line, once a value is read.
    pub(super) fn series(&self) -> Option<&Series> {
        self.series.as_ref()
    }
}

/// The `quantity` of the event at place `ordinal`; `None` where it carries none.
///
/// # Errors
///
/// The store refused a read.
pub(super) fn value(reading: &Reading, quantity: &Quantity, reads: &JoinedReads<'_>, ordinal: u64) -> Result<Option<f64>, StoreError> {
    match quantity {
        Quantity::Field(field) => {
            let item = reads.get(ordinal)?;
            Ok(item.and_then(|item| reading.decoder.number(&item.payload, item.flags, &field.path)))
        }
        Quantity::Duration => Ok(reads.times(ordinal)?.and_then(|times| reading.seconds_between(times.start, times.end))),
        Quantity::Gap => {
            let before = ordinal.checked_sub(1).map(|before| reads.start(before)).transpose()?.flatten();
            Ok(before.zip(reads.start(ordinal)?).and_then(|(from, to)| reading.seconds_between(from, to)))
        }
    }
}
