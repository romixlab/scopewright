//! Every number that the devices of a project told over a range of time, each as its samples there (FILE-33).
//!
//! It is for a look at all tracks at once, such as which of them moved, and not for measuring one: a track with many items is
//! looked at in even steps.

use super::held::{Found, PlacedRun};
use super::numbers::NumberPick;
use super::{Held, Opened, Reply, TrackHost, marks, ticks, time, unread};
use core::ops::Range;
use std::collections::HashMap;
use sw_api_types::{SessionTime, SourceRefOwned, TimeRange};
use sw_capture::Tick;
use sw_reader::{ItemColumns, ItemDecoder, ItemValue, PlacedItem};
use ww_si::units::Item;
use ww_si::{Count, Index};

/// Most numbers one read tells of.
pub const SERIES_MAX: usize = 2_000;
/// Most samples of a number from one recording.
pub const SAMPLES_MAX: Count<Item, u64> = Count::new(2_048);

/// The numbers of a project over a range.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NumbersOver {
    /// Each number that has a sample there.
    pub series: Vec<NumberSeries>,
    /// Whether there are more than [SERIES_MAX].
    pub is_cut: bool,
}

/// One number of a source over a range.
#[derive(Clone, Debug, PartialEq)]
pub struct NumberSeries {
    /// The source.
    pub source: SourceRefOwned,
    /// Its other names: a binding may have one of them.
    pub other_names: Vec<SourceRefOwned>,
    /// Which number of its items.
    pub pick: NumberPick,
    /// The symbol of the unit it counts in, with its prefix; empty where the track tells none.
    pub unit: String,
    /// When each sample began and its number, in order. The first is the one in effect as the range begins, told at its start.
    pub samples: Vec<(SessionTime, f64)>,
}

impl NumberSeries {
    /// Whether `source` names its source.
    pub fn is_of(&self, source: &SourceRefOwned) -> bool {
        self.source == *source || self.other_names.contains(source)
    }
}

/// Reads every number of the devices of `session` over `range`. It reads from disk where the project is a file: a window calls it
/// off its thread. A track that does not read is logged and left out.
///
/// # Errors
///
/// An internal error when the store does not read.
pub fn numbers_over(session: &impl TrackHost, range: TimeRange) -> Reply<NumbersOver> {
    let mut held = Held::of(session)?;
    let mut over = Over {
        range: ticks(range),
        places: HashMap::new(),
        all: NumbersOver::default(),
    };
    for run in held.runs_from(None)? {
        // a recording that began later, or ended before, says nothing there
        let is_after = run.outside(over.range.end) == Some(super::NoNumbers::BeforeFirst);
        if is_after || run.outside(over.range.start) == Some(super::NoNumbers::Ended) {
            continue;
        }
        match held.place(session, run) {
            Ok(placed) => {
                for found in &placed.found {
                    // what does not read is logged where it fails
                    let _logged = over.track(&held, (&placed, found));
                }
            }
            Err(error) => marks::not_read(&error),
        }
    }
    let Over { mut all, .. } = over;
    // several recordings of a source are read one after another
    for series in &mut all.series {
        series.samples.sort_by_key(|(at, _)| *at);
    }
    Ok(all)
}

/// A read of every number.
struct Over {
    range: Range<Tick>,
    /// Where each number is in `all`.
    places: HashMap<(SourceRefOwned, NumberPick), usize>,
    all: NumbersOver,
}

impl Over {
    /// Takes the numbers of the track `found` of `run`.
    fn track(&mut self, held: &Held, (run, found): (&PlacedRun, &Found)) -> Reply<()> {
        let Some((from, source)) = run.source(found).zip(found.source()) else {
            return Ok(());
        };
        let opened = Opened::open(found, (from, held.clock_place(found)?), run.written.as_ref())?;
        // a file's recording is on no tape, so only its track tells that it ended before
        if opened.ended(run, found).is_some_and(|end| self.range.start > end) {
            return Ok(());
        }
        let before = opened.reader.last_at(self.range.start).map_err(|error| unread(&error))?;
        let columns = opened.decoder.fields();
        let reads = Reads {
            decoder: opened.decoder,
            columns: &columns,
            source,
            found,
            is_series: found.series,
        };
        if let Some(item) = before {
            self.item(&reads, (self.range.start, &item));
        }
        if opened.reader.count(&self.range).map_err(|error| unread(&error))?.get() <= SAMPLES_MAX.get() {
            self.each_item(&opened, &reads)
        } else {
            self.in_steps(&opened, &reads)
        }
    }

    /// Takes the numbers of every item that starts in the range.
    fn each_item(&mut self, opened: &Opened<'_>, reads: &Reads<'_>) -> Reply<()> {
        for item in opened.reader.items(&self.range).map_err(|error| unread(&error))? {
            let item = item.map_err(|error| unread(&error))?;
            self.item(reads, (item.start, &item));
        }
        Ok(())
    }

    /// Takes the numbers of the items in effect at [SAMPLES_MAX] even steps over the range.
    fn in_steps(&mut self, opened: &Opened<'_>, reads: &Reads<'_>) -> Reply<()> {
        let step = self.range.end.0.saturating_sub(self.range.start.0) / SAMPLES_MAX.get().cast_signed();
        for nth in 1..SAMPLES_MAX.get().cast_signed() {
            let at = Tick(self.range.start.0.saturating_add(nth.saturating_mul(step)));
            if let Some(item) = opened.reader.last_at(at).map_err(|error| unread(&error))? {
                self.item(reads, (at, &item));
            }
        }
        Ok(())
    }

    /// Takes the numbers of `item`, which is in effect `at` that time.
    fn item(&mut self, reads: &Reads<'_>, (at, item): (Tick, &PlacedItem)) {
        let value = reads.decoder.decode(item);
        for (pick, number, unit) in reads.numbers(&value) {
            if !number.is_finite() {
                continue;
            }
            let key = (reads.source.clone(), pick);
            let place = match self.places.get(&key) {
                Some(place) => *place,
                None if self.all.series.len() >= SERIES_MAX => {
                    self.all.is_cut = true;
                    continue;
                }
                None => {
                    let place = self.all.series.len();
                    let (source, pick) = key.clone();
                    let other_names = reads.found.names().filter(|name| **name != source).cloned().collect();
                    self.all.series.push(NumberSeries { source, other_names, pick, unit, samples: Vec::new() });
                    self.places.insert(key, place);
                    place
                }
            };
            if let Some(series) = self.all.series.get_mut(place) {
                series.samples.push((time(at), number));
            }
        }
    }
}

/// What the items of a track are read with.
struct Reads<'a> {
    decoder: &'a ItemDecoder,
    columns: &'a ItemColumns,
    source: &'a SourceRefOwned,
    /// The track, whose other names a series tells.
    found: &'a Found,
    is_series: bool,
}

impl Reads<'_> {
    /// Each number of an item with its unit: the channels of a series, the one number an item is, or its fields.
    fn numbers(&self, value: &ItemValue<'_>) -> Vec<(NumberPick, f64, String)> {
        if self.is_series {
            let channels = (0..self.decoder.channels().get()).map(Index::new);
            let told = channels.filter_map(|channel| Some((channel, value.channel(channel)?)));
            return told
                .map(|(channel, number)| (NumberPick::Channel(channel), number.number, number.unit.into_owned()))
                .collect();
        }
        if let Some(number) = value.whole_number() {
            return vec![(NumberPick::Whole, number.number, number.unit.into_owned())];
        }
        let declared = self.columns.columns().iter().zip(self.columns.numbers(value));
        let declared = declared.filter_map(|(column, number)| {
            let number = number?;
            Some((column.name.clone(), number.number, number.unit.into_owned()))
        });
        let told = value.told_cells();
        let told = told.iter().filter_map(|(name, cell)| Some(((*name).to_owned(), cell.number()?, String::new())));
        let mut all: Vec<(NumberPick, f64, String)> = Vec::new();
        for (name, number, unit) in declared.chain(told) {
            let pick = NumberPick::Field(name);
            // a described item tells its declared fields again
            if all.iter().all(|(known, ..)| *known != pick) {
                all.push((pick, number, unit));
            }
        }
        all
    }
}
