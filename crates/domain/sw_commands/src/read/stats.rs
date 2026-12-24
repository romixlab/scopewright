//! What a track holds over a range: its counts, statistics by its kind, and one measurement.

use super::{Opened, Reply, find, name, ticks, time, unread};
use crate::state::Session;
use core::cmp::Reverse;
use core::ops::Range;
use std::collections::BTreeMap;
use sw_api_types::{SessionSpan, TimeRange, TrackRef};
use sw_capture::Tick;
use sw_capture::eventfull_store::StoreError;
use sw_capture_api::{
    CaptureError, DwellOwned, KindStatsOwned, Measure, MeasurementOwned, SCAN_MAX, STATS_TOP_MAX, TrackKind, TrackSummaryOwned,
    TypeCountOwned,
};
use sw_reader::{ALL_TIME, Signal, length_of};
use sw_session_host::calls::invalid;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::exact_units::Unit;
use ww_si::units::{Item, Per, Second};
use ww_si::ww_numeric::NumericValue;
use ww_si::{AnyQuantityOwned, Count, Nanos, Prefix, SIExprOwned};

/// What `track` holds over `range`, or over all of it.
pub(crate) fn summary(session: &Session, track: TrackRef, range: Option<TimeRange>) -> Reply<TrackSummaryOwned> {
    let placed = find(session, track)?;
    let opened = Opened::new(&placed)?;
    let range = range.map_or(ALL_TIME, ticks);
    opened.summary(&range).map_err(|e| unread(&e))
}

/// Measures `track` over `range`.
pub(crate) fn measure(session: &Session, track: TrackRef, range: TimeRange, measure: Measure) -> Reply<MeasurementOwned> {
    let placed = find(session, track)?;
    let opened = Opened::new(&placed)?;
    let range = ticks(range);
    match measure {
        Measure::Mean => opened.measure_signal(&range, Signal::mean),
        Measure::Min => opened.measure_signal(&range, Signal::min),
        Measure::Max => opened.measure_signal(&range, Signal::max),
        Measure::Rms => opened.measure_signal(&range, Signal::rms),
        Measure::Integral => opened.measure_signal(&range, Signal::integral),
        Measure::Count | Measure::Duration | Measure::Rate => opened.measure_items(&range, measure),
        Measure::Unknown(_) => Err(invalid(2, "a measure of a later version")),
    }
}

impl Opened<'_> {
    /// Measures the numbers of the track with `of`.
    fn measure_signal(&self, range: &Range<Tick>, of: fn(&Signal) -> Option<AnyQuantityOwned>) -> Reply<MeasurementOwned> {
        self.scannable(range)?;
        let signal = Signal::over(&self.reader, &self.decoder, range, self.written.end).map_err(|e| unread(&e))?;
        let measured = signal.and_then(|signal| Some((of(&signal)?, signal)));
        let (value, signal) = measured.ok_or(CallError::Api(CaptureError::NotMeasurable))?;
        Ok(MeasurementOwned {
            value,
            samples: signal.samples(),
            range: time_range(signal.covered()),
        })
    }

    /// Measures how many items lie in `range` and how they lie, which any track has.
    fn measure_items(&self, range: &Range<Tick>, measure: Measure) -> Reply<MeasurementOwned> {
        let items = self.reader.count(range).map_err(|e| unread(&e))?;
        let start = range.start.max(self.written.start);
        let covered = start..range.end.min(self.written.end).max(start);
        let value = match measure {
            Measure::Duration => {
                let length = self.length(range).map_err(|e| unread(&e))?;
                AnyQuantityOwned {
                    prefix: Prefix::Nano,
                    value: NumericValue::I64(length.get()),
                    unit: unit::<Second>(),
                }
            }
            Measure::Rate => {
                if covered.is_empty() {
                    return Err(CallError::Api(CaptureError::NotMeasurable));
                }
                #[expect(clippy::cast_precision_loss, reason = "a count of items in memory is far below 2^53")]
                let rate = items.get() as f64 / length_of(&covered).get();
                AnyQuantityOwned {
                    prefix: Prefix::Unit,
                    value: NumericValue::F64(rate),
                    unit: unit::<Per<Item, Second>>(),
                }
            }
            _ => AnyQuantityOwned {
                prefix: Prefix::Unit,
                value: NumericValue::U64(items.get()),
                unit: unit::<Item>(),
            },
        };
        Ok(MeasurementOwned {
            value,
            samples: Count::new(items.get()),
            range: time_range(&covered),
        })
    }

    /// From the start of the first item in `range` to the end of the last.
    fn length(&self, range: &Range<Tick>) -> Result<SessionSpan, StoreError> {
        let first = self.reader.items(range)?.next().transpose()?;
        let last = self.reader.last_at(Tick(range.end.0.saturating_sub(1)))?;
        let length = first.zip(last).map_or(0, |(first, last)| last.end.0.saturating_sub(first.start.0));
        Ok(Nanos::new(length.max(0)))
    }

    fn summary(&self, range: &Range<Tick>) -> Result<TrackSummaryOwned, StoreError> {
        let items = self.reader.count(range)?;
        let (first, last) = if items == Count::new(0) {
            (None, None)
        } else {
            let first = self.reader.items(range)?.next().transpose()?;
            (first, self.reader.last_at(Tick(range.end.0.saturating_sub(1)))?)
        };
        let stats = if items.get() > SCAN_MAX as u64 { None } else { self.stats(range)? };
        Ok(TrackSummaryOwned {
            info: self.info.clone(),
            items,
            first: first.map(|item| time(item.start)),
            last: last.map(|item| time(item.start)),
            stats,
        })
    }

    fn stats(&self, range: &Range<Tick>) -> Result<Option<KindStatsOwned>, StoreError> {
        match self.info.kind {
            TrackKind::Series => {
                let signal = Signal::over(&self.reader, &self.decoder, range, self.written.end)?;
                Ok(signal.and_then(|signal| Some(KindStatsOwned::Series { min: signal.min()?, max: signal.max()?, mean: signal.mean()? })))
            }
            TrackKind::Points => self.by_type(range),
            TrackKind::State => self.by_value(range),
            TrackKind::Spans => self.by_length(range),
            TrackKind::Grid | TrackKind::Unknown(_) => Ok(None),
        }
    }

    fn by_type(&self, range: &Range<Tick>) -> Result<Option<KindStatsOwned>, StoreError> {
        let mut types = BTreeMap::<String, u64>::new();
        for item in self.reader.items(range)? {
            let item = item?;
            let value = self.decoder.decode(&item);
            match types.get_mut(value.type_name()) {
                Some(items) => *items += 1,
                None => {
                    types.insert(value.type_name().to_owned(), 1);
                }
            }
        }
        let top = top(types)
            .into_iter()
            .map(|(of, items)| TypeCountOwned { name: name(&of), items: Count::new(items) });
        let by_type: Vec<_> = top.collect();
        Ok((!by_type.is_empty()).then(|| KindStatsOwned::Points { by_type: MaxLen::new(by_type).expect("cut to STATS_TOP_MAX") }))
    }

    /// How long each value held: the one in effect at the start too, the last one until the range or the recording
    /// ends.
    fn by_value(&self, range: &Range<Tick>) -> Result<Option<KindStatsOwned>, StoreError> {
        let mut held = BTreeMap::<String, i64>::new();
        let mut hold = |value: String, span: Range<Tick>| {
            let total = held.entry(value).or_default();
            *total = total.saturating_add(span.end.0.saturating_sub(span.start.0).max(0));
        };
        let before = range.start.0.checked_sub(1).map(|at| self.reader.last_at(Tick(at))).transpose()?.flatten();
        let mut current = before.map(|item| (self.decoder.decode(&item).line(), range.start));
        for item in self.reader.items(range)? {
            let item = item?;
            if let Some((value, since)) = current.take() {
                hold(value, since..item.start);
            }
            current = Some((self.decoder.decode(&item).line(), item.start));
        }
        if let Some((value, since)) = current {
            hold(value, since..range.end.min(self.written.end));
        }
        let top = top(held)
            .into_iter()
            .map(|(value, total)| DwellOwned { value: name(&value), total: Nanos::new(total) });
        let by_value: Vec<_> = top.collect();
        Ok((!by_value.is_empty()).then(|| KindStatsOwned::State { by_value: MaxLen::new(by_value).expect("cut to STATS_TOP_MAX") }))
    }

    fn by_length(&self, range: &Range<Tick>) -> Result<Option<KindStatsOwned>, StoreError> {
        let mut lengths: Option<(i64, i64)> = None;
        for item in self.reader.items(range)? {
            let item = item?;
            let length = item.end.0.saturating_sub(item.start.0);
            let (longest, total) = lengths.unwrap_or_default();
            lengths = Some((longest.max(length), total.saturating_add(length)));
        }
        Ok(lengths.map(|(longest, total)| KindStatsOwned::Spans { longest: Nanos::new(longest), total: Nanos::new(total) }))
    }
}

/// The [STATS_TOP_MAX] largest of `totals`, largest first; equal ones by name.
fn top<T: Ord + Copy>(totals: BTreeMap<String, T>) -> Vec<(String, T)> {
    let mut all: Vec<_> = totals.into_iter().collect();
    all.sort_by_key(|(_, total)| Reverse(*total));
    all.truncate(STATS_TOP_MAX);
    all
}

/// `U` as a quantity names its unit.
fn unit<U: Unit>() -> SIExprOwned {
    SIExprOwned::from(U::EXPR)
}

fn time_range(range: &Range<Tick>) -> TimeRange {
    TimeRange { start: time(range.start), end: time(range.end) }
}
