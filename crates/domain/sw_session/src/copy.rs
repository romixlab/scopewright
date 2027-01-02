//! A track of one run copied onto another (SCR-1): its definition, its hints and where its items come from as they
//! are, its items as a reader gives them, or what the signals of a bank are. The copy keeps the track's id, so it shows on the same lane.

use std::sync::Arc;
use sw_api_types::eventfull_core::{ItemsOwned, TrackKindOwned};
use sw_capture::eventfull_store::describe::is_grid;
use sw_capture::eventfull_store::{
    BankOptions, BankWriter, EventsWriter, Instants, Refused, SeriesChain, SeriesWriter, Store, StoreError, StoreWriter, describe,
};
use sw_capture::{Capture, CaptureError, RunId, Tick, TickSpan, TrackHints, TrackId};
use sw_device_capture::bundle_hash;
use ww_si::exact_units::Ratio64;
use ww_si::units::Byte;
use ww_si::{Count, Magnitude};
use ww_tape::samples::Scalar;
use ww_tape::series::is_gap;
use ww_tape::{ClockNum, Sample, TrackDefOwned, TrackNum, TrackRepeat};

/// Most bytes of samples a copy holds before it writes them.
const PENDING_MAX: usize = 1 << 16;

/// Bytes a store keeps of an item of an events track besides its payload: its times, its flags and its length.
const EVENT_HEAD: Count<Byte, u64> = Count::new(24);

/// What a copy of a track is made from, besides its items.
#[derive(Clone, Debug)]
pub struct TrackCopy {
    def: TrackDefOwned,
    hints: Option<TrackHints>,
    /// Where its items come from, name and value.
    origins: Vec<(String, String)>,
    /// The bundle its item type is in, by hash.
    bundle: Option<(Vec<u8>, Arc<[u8]>)>,
    /// Where its source was lost, on its run's clock, in order: until when, or to its next item.
    gaps: Vec<(Tick, Option<Tick>)>,
}

impl TrackCopy {
    /// What `store` holds of track `track` of run `run` now; `None` when the run has no such track.
    ///
    /// # Errors
    ///
    /// [StoreError] when the definitions of the run cannot be read.
    pub fn of(store: &Store, run: RunId, track: TrackId) -> Result<Option<Self>, StoreError> {
        let described = store.described(run)?;
        let Some(def) = described.track_by_id(track) else { return Ok(None) };
        let hash = bundle_of(&def.items).filter(|hash| !hash.is_empty());
        let bundle = hash
            .and_then(|hash| described.bundles.get(hash))
            .map(|bytes| (bundle_hash(bytes), Arc::clone(bytes)));
        let mut def = def.clone();
        if let Some((hash, _)) = &bundle {
            // versions up to 0.37 may have named it by the hash its device told
            name_bundle(&mut def.items, hash);
        }
        let mut gaps: Vec<_> = store.gaps(run, track).iter().map(|gap| (gap.start(), Some(gap.end()))).collect();
        gaps.extend(store.open_gap(run, track).map(|from| (from, None)));
        gaps.sort_by_key(|(from, _)| *from);
        Ok(Some(Self {
            def,
            hints: described.hints.get(&track).copied(),
            origins: described.track_origins.get(&track).cloned().unwrap_or_default(),
            bundle,
            gaps,
        }))
    }

    /// The track's id, the copy's too.
    pub fn id(&self) -> TrackId {
        describe::track_def_id(&self.def)
    }

    /// Whether [CopyWriter::new] takes it: not a grid, such as a spectrogram, nor a state of many keys, nor bytes.
    pub fn is_copied(&self) -> bool {
        let numbers = matches!(self.def.items, ItemsOwned::Numbers { .. });
        match &self.def.kind {
            TrackKindOwned::Series(_) => numbers && !is_grid(&self.def),
            TrackKindOwned::Events(_) => !matches!(self.def.repeat, TrackRepeat::Keyed(_)),
            TrackKindOwned::Levels(_) => true,
            TrackKindOwned::Bytes | TrackKindOwned::Unknown(_) => false,
        }
    }

    /// About how many bytes a store keeps of each item besides its payload; a series keeps its samples alone.
    pub fn item_head(&self) -> Count<Byte, u64> {
        match self.def.kind {
            TrackKindOwned::Series(_) => Count::new(0),
            TrackKindOwned::Events(_) | TrackKindOwned::Bytes | TrackKindOwned::Levels(_) | TrackKindOwned::Unknown(_) => EVENT_HEAD,
        }
    }

    /// Whether the items of `other` fit on a copy of this one.
    pub fn is_like(&self, other: &Self) -> bool {
        let kinds = match (&self.def.kind, &other.def.kind) {
            (TrackKindOwned::Series(one), TrackKindOwned::Series(two)) => one.channels.0 == two.channels.0 && one.period == two.period,
            (one, two) => one == two,
        };
        kinds && self.def.items == other.def.items && self.def.repeat == other.def.repeat
    }

    /// Where its source was lost, on its run's clock, in order: until when, or to its next item.
    pub fn gaps(&self) -> &[(Tick, Option<Tick>)] {
        &self.gaps
    }
}

/// The hash of the bundle that holds the type of `items`.
fn bundle_of(items: &ItemsOwned) -> Option<&[u8]> {
    match items {
        ItemsOwned::WireWeaver { bundle, .. } => Some(bundle),
        ItemsOwned::ShrinkWrap(ty) => Some(&ty.bundle),
        ItemsOwned::Numbers { unit, .. } => unit.as_ref().map(|ty| ty.bundle.as_slice()),
        ItemsOwned::RawBytes | ItemsOwned::Foreign(_) | ItemsOwned::Unknown(_) => None,
    }
}

/// Names the bundle that holds the type of `items` by `hash`.
fn name_bundle(items: &mut ItemsOwned, hash: &[u8]) {
    match items {
        ItemsOwned::WireWeaver { bundle, item, .. } => {
            *bundle = hash.to_vec();
            if let Some(ty) = item {
                ty.bundle = hash.to_vec();
            }
        }
        ItemsOwned::ShrinkWrap(ty) => ty.bundle = hash.to_vec(),
        ItemsOwned::Numbers { unit, .. } => {
            if let Some(ty) = unit {
                ty.bundle = hash.to_vec();
            }
        }
        ItemsOwned::RawBytes | ItemsOwned::Foreign(_) | ItemsOwned::Unknown(_) => {}
    }
}

/// Writes the items of a track [Self::new] added, in order of start.
pub struct CopyWriter {
    kind: Kind,
}

enum Kind {
    Events(EventsCopy),
    Series(SeriesCopy),
    Bank(Box<BankWriter>),
}

struct EventsCopy {
    writer: EventsWriter,
    /// Past the end and the start of every item so far: a gap starts no earlier.
    reached: Tick,
}

struct SeriesCopy {
    writer: SeriesWriter,
    scalar: Scalar,
    period: Ratio64,
    /// What a stored number is worth now.
    scale: Magnitude,
    /// Where the last sample stands.
    last: Option<Tick>,
    /// Samples not written yet, little-endian, each on the grid of the one before.
    pending: Vec<u8>,
}

/// Adds what goes before the track `copy` is of: the bundle of its item type and its hints.
fn add_described(writer: &mut StoreWriter, copy: &TrackCopy) -> Result<(), CaptureError> {
    if let Some((hash, bundle)) = &copy.bundle {
        writer.add_bundle(hash, bundle)?;
    }
    if let Some(hints) = copy.hints {
        writer.hint(copy.id(), hints)?;
    }
    Ok(())
}

/// Adds the track `def`, with the writer its kind takes.
fn add_kind(writer: &mut StoreWriter, def: &TrackDefOwned) -> Result<Kind, CaptureError> {
    Ok(match (&def.kind, &def.items) {
        (TrackKindOwned::Series(series), ItemsOwned::Numbers { element, .. }) => Kind::Series(SeriesCopy {
            // the first sample says where it starts
            writer: writer.add_series_track(def, Tick(0), None, SeriesChain::Own)?,
            scalar: element.scalar(),
            period: series.period,
            scale: series.scale,
            last: None,
            pending: Vec::new(),
        }),
        (TrackKindOwned::Levels(_), _) => {
            // two changes of a signal at one time stay two
            let options = BankOptions { instants: Instants::Every, ..BankOptions::default() };
            Kind::Bank(Box::new(writer.add_bank_track(def, Tick(0), options)?))
        }
        _ => Kind::Events(EventsCopy { writer: writer.add_events_track(def)?, reached: Tick(i64::MIN) }),
    })
}

impl core::fmt::Debug for CopyWriter {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let kind = match self.kind {
            Kind::Events(_) => "events",
            Kind::Series(_) => "series",
            Kind::Bank(_) => "bank",
        };
        f.debug_struct("CopyWriter").field("kind", &kind).finish_non_exhaustive()
    }
}

impl CopyWriter {
    /// Adds to `capture` a track like the one `copy` is of, without items yet. A relation to another track is not kept: that track
    /// may not be in this run.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store refuses the track: one the run has already, or of a kind
    /// [TrackCopy::is_copied] tells is not copied.
    pub fn new(capture: &mut Capture, copy: &TrackCopy) -> Result<Self, CaptureError> {
        let (writer, clock) = capture.writer();
        Self::on(writer, clock, copy)
    }

    /// As [Self::new], into the run of `writer`, whose times are those of `clock` there.
    ///
    /// # Errors
    ///
    /// As [Self::new].
    pub fn on(writer: &mut StoreWriter, clock: ClockNum, copy: &TrackCopy) -> Result<Self, CaptureError> {
        let number = writer.next_track_number()?;
        if !copy.is_copied() {
            return Err(StoreError::Refused(Refused::WrongKind { number }).into());
        }
        let def = TrackDefOwned {
            number: TrackNum::new(number),
            clock,
            owner: [0; 32],
            relations: Vec::new(),
            defined_twice: false,
            ..copy.def.clone()
        };
        add_described(writer, copy)?;
        let kind = add_kind(writer, &def)?;
        if !copy.origins.is_empty() {
            writer.origin(copy.id(), &copy.origins)?;
        }
        Ok(Self { kind })
    }

    /// What writes a bank of signals, which takes levels and no items; `None` for any other track.
    pub fn bank(&mut self) -> Option<&mut BankWriter> {
        match &mut self.kind {
            Kind::Bank(bank) => Some(bank),
            Kind::Events(_) | Kind::Series(_) => None,
        }
    }

    /// Writes an item over `(start, end)` as a reader gives it: of a series its values little-endian, each stored
    /// number worth `scale`. A sample less than a period after the last is left out: two runs held the same stretch.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store refuses the item, or the track is a bank ([Self::bank]).
    pub fn push(&mut self, (start, end): (Tick, Tick), flags: u32, payload: &[u8], scale: Option<Magnitude>) -> Result<(), CaptureError> {
        match &mut self.kind {
            Kind::Events(events) => {
                events.writer.push(start, end, flags, payload)?;
                events.reached = events.reached.max(end).max(Tick(start.0.saturating_add(1)));
                Ok(())
            }
            Kind::Series(series) => series.push(start, payload, scale),
            Kind::Bank(bank) => Err(StoreError::Refused(Refused::WrongKind { number: bank.number() }).into()),
        }
    }

    /// Says the source was lost from `from` until `to`, or until the next item. A series tells it by the times of its
    /// samples.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store refuses the gap.
    pub fn gap(&mut self, from: Tick, to: Option<Tick>) -> Result<(), CaptureError> {
        let Kind::Events(events) = &mut self.kind else { return Ok(()) };
        // an item written late may last into the gap
        let from = from.max(events.reached);
        match to {
            None => {
                events.writer.gap_from(from)?;
            }
            Some(to) => {
                if let Some(span) = TickSpan::new(from, to).filter(|span| !span.is_instant()) {
                    events.writer.gap_over(span)?;
                }
            }
        }
        Ok(())
    }

    /// Makes every item final.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the store cannot write them.
    pub fn finish(self) -> Result<(), CaptureError> {
        match self.kind {
            Kind::Events(mut events) => events.writer.seal()?,
            Kind::Series(mut series) => {
                series.flush()?;
                series.writer.seal()?;
            }
            Kind::Bank(mut bank) => bank.seal()?,
        }
        Ok(())
    }
}

impl SeriesCopy {
    fn push(&mut self, at: Tick, values: &[u8], scale: Option<Magnitude>) -> Result<(), CaptureError> {
        let scale = scale.unwrap_or(self.scale);
        if self.last.is_some_and(|last| self.is_within(last, at)) {
            return Ok(());
        }
        if self.last.is_none_or(|last| is_gap(self.period, last.0, at.0)) {
            self.flush()?;
            self.writer.restart(at, scale)?;
        } else if scale != self.scale {
            self.flush()?;
            self.writer.rescale(scale)?;
        }
        self.scale = scale;
        self.last = Some(at);
        self.pending.extend_from_slice(values);
        if self.pending.len() >= PENDING_MAX {
            self.flush()?;
        }
        Ok(())
    }

    /// Whether `at` lies less than a period, rounded down, after `last`.
    fn is_within(&self, last: Tick, at: Tick) -> bool {
        let (ticks, over) = self.period.parts();
        let whole = ticks.checked_div(over).unwrap_or(0).max(1);
        i128::from(at.0) - i128::from(last.0) < i128::from(whole)
    }

    /// Writes the samples held.
    // spirit-level: allow(function-complexity) one number type per kind of sample, a split would scatter them
    fn flush(&mut self) -> Result<(), CaptureError> {
        match self.scalar {
            Scalar::I8 => self.write::<i8, 1>(),
            Scalar::I16 => self.write::<i16, 2>(),
            Scalar::I32 => self.write::<i32, 4>(),
            Scalar::I64 => self.write::<i64, 8>(),
            Scalar::U8 => self.write::<u8, 1>(),
            Scalar::U16 => self.write::<u16, 2>(),
            Scalar::U32 => self.write::<u32, 4>(),
            Scalar::U64 => self.write::<u64, 8>(),
            Scalar::F32 => self.write::<f32, 4>(),
            Scalar::F64 => self.write::<f64, 8>(),
            Scalar::Bool => self.write::<bool, 1>(),
        }
    }

    /// [Self::flush] with the samples as numbers `T`, each of `BYTES` bytes.
    fn write<T: Sample + Send + Sync + 'static, const BYTES: usize>(&mut self) -> Result<(), CaptureError> {
        let (values, _) = self.pending.as_chunks::<BYTES>();
        let values: Vec<T> = values
            .iter()
            .map(|bytes| T::from_bits(bytes.iter().rev().fold(0, |bits, byte| (bits << 8) | u64::from(*byte))))
            .collect();
        self.pending.clear();
        if !values.is_empty() {
            self.writer.push_samples(&values)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::{NonZeroU16, NonZeroU32};
    use sw_capture::{Captures, EventsTrack, SeriesTrack};
    use sw_session_clock::SessionClock;
    use ww_tape::Element;

    fn captures() -> Captures {
        Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory")
    }

    /// The copy of the one track `id` of `run`.
    fn copy_of(captures: &Captures, run: RunId, id: TrackId) -> TrackCopy {
        TrackCopy::of(captures.store(), run, id).expect("readable").expect("the run has the track")
    }

    const TEXT: EventsTrack<'static> = EventsTrack {
        label: "text",
        dimensions: &[],
        item_crate: sw_items::ITEMS_VERSION,
        item_path: "Text",
        item_wire: sw_items::WIRE,
        spans: false,
    };

    #[test]
    fn a_copy_of_an_events_track_keeps_its_id_and_its_gap() {
        let captures = captures();
        let mut from = captures.begin(1).expect("a run");
        let (id, mut events) = from.add_events(&TEXT, TrackHints::default()).expect("a track");
        events.push(Tick(1), Tick(1), 0, b"a").expect("written");
        events.gap_over(TickSpan::new(Tick(5), Tick(9)).expect("a span")).expect("said");
        drop(events);
        let copy = copy_of(&captures, from.id(), id);
        assert!(copy.is_copied(), "text is copied");
        assert_eq!(copy.gaps(), [(Tick(5), Some(Tick(9)))], "the gap of the source");

        let mut to = captures.begin(2).expect("a run");
        let mut writer = CopyWriter::new(&mut to, &copy).expect("a track");
        writer.push((Tick(1), Tick(1)), 0, b"a", None).expect("written");
        writer.gap(Tick(5), Some(Tick(9))).expect("said");
        writer.finish().expect("final");
        let copied = copy_of(&captures, to.id(), id);
        assert!(copied.is_like(&copy), "the same track in the other run");
        assert_eq!(copied.gaps(), copy.gaps(), "with its gap");
    }

    /// Versions up to 0.37 named a device's API by the hash the device told, not always that of the bytes carried: a run
    /// takes a bundle under its own hash alone.
    #[test]
    fn a_copy_names_its_bundle_by_the_hash_of_its_bytes() {
        let captures = captures();
        let mut from = captures.begin(1).expect("a run");
        let (track, _) = from.add_events(&TEXT, TrackHints::default()).expect("a track");
        let copy = TrackCopy::of(captures.store(), from.id(), track).expect("it reads").expect("the track");
        let (hash, bytes) = copy.bundle.as_ref().expect("the run carries the bundle of its items");
        assert_eq!(*hash, bundle_hash(bytes));
        let mut items = copy.def.items.clone();
        name_bundle(&mut items, &[1; 8]);
        assert_eq!(bundle_of(&items), Some(&[1; 8][..]));
        name_bundle(&mut items, hash);
        assert_eq!(items, copy.def.items);
    }

    #[test]
    fn a_sample_two_runs_hold_is_written_once() {
        let captures = captures();
        let mut from = captures.begin(1).expect("a run");
        let shape = SeriesTrack {
            label: "level",
            dimensions: &[],
            channels: NonZeroU16::MIN,
            element: Element::I16,
            rate: NonZeroU32::new(1_000).expect("above 0"),
            scale: Magnitude::ONE,
        };
        let (id, series) = from.add_series(&shape, Tick(0), TrackHints::default()).expect("a track");
        drop(series);
        let copy = copy_of(&captures, from.id(), id);
        let mut to = captures.begin(2).expect("a run");
        let mut writer = CopyWriter::new(&mut to, &copy).expect("a track");
        for at in [0, 1_000_000, 1_000_000, 2_000_000, 9_000_000] {
            writer.push((Tick(at), Tick(at)), 0, &7_i16.to_le_bytes(), None).expect("written");
        }
        let Kind::Series(series) = &writer.kind else {
            panic!("a series is copied as one")
        };
        assert_eq!(series.last, Some(Tick(9_000_000)), "a sample after a gap starts a new stretch");
        assert_eq!(series.pending.len(), 2, "the stretch before the gap is written");
        writer.finish().expect("final");
    }
}
