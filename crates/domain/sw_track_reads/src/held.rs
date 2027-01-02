//! The tracks the session holds: of every run of its tapes, written now, closed or saved in a project opened again,
//! and of the runs an analysis wrote. Each is told by the definition its run carries (TL-7).
//!
//! The tapes are locked only to note which runs there are ([Held::of]); their definitions are read after.

use super::clocks::Clocks;
use super::in_file::InFile;
use super::numbers::NoNumbers;
use super::{TrackHost, marks, name, tick, unknown, unread};
use core::cmp::Reverse;
use core::ops::Range;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use sw_api_types::{LookupError, RoleOwned, RunId, SourceRefOwned, TapeId, TrackId, TrackRef};
use sw_capture::eventfull_store::describe::{Described, is_grid, track_def_id};
use sw_capture::eventfull_store::{RunSnapshot, Store, StoreError, Tracks};
use sw_capture::{ClockKey, ClockPlace, DEVICE_DIMENSION, StoreNote, Tick, TrackNames, is_taken_off};
use sw_capture_api::{COMPUTED_FROM_MAX, TrackInfoOwned, TrackKind};
use sw_describe::Describers;
use sw_device_capture::{DeviceSource, TrackShape};
use sw_devices::Feed;
use sw_items::act::WHO_LABEL;
use sw_items::i2c::{BUS_DIMENSION, I2C_LABEL};
use sw_items::spi::SPI_LABEL;
use sw_reader::{ItemDecoder, TrackSource, UncertaintyFrom, spreads};
use sw_session::{Run, Tapes, made_shape};
use sw_session_clock::Placement;
use sw_session_host::recorders::source_ref;
use wire_weaver::call::Error;
use wire_weaver::shrink_wrap::DeserializeShrinkWrapOwned as _;
use ww_api::prelude::MaxLen;
use ww_self::ApiBundleOwned;
use ww_tape::{Ends, EventsDef, ItemsOwned, TrackDefOwned, TrackKindOwned, TrackRepeat};

/// The runs of the session, and the store that holds them.
pub struct Held {
    store: Arc<Store>,
    placement: Arc<Placement>,
    /// The timeline's lanes, which name the tracks.
    lanes: Arc<Tracks>,
    /// Which runs show each track on the timeline, the lowest layer first.
    shown: BTreeMap<TrackId, Vec<RunId>>,
    /// The runs of the tapes, oldest tape first, then those on no tape.
    runs: Vec<HeldRun>,
}

/// One run, as the tapes tell it.
pub struct HeldRun {
    /// The run.
    pub id: RunId,
    pub(super) tape: Option<TapeId>,
    /// The name of the file it read, for the run of a file (FILE-4).
    pub(super) file: Option<String>,
    /// The session still writes it, a decoder's run too.
    open: bool,
    /// When it began, and how long it was written: to its end, or to now. `None` for a run on no tape.
    pub(super) written: Option<Range<Tick>>,
    /// The APIs of its devices known already, by the hash the run names each by.
    apis: Apis,
}

/// APIs decoded, by hash; `None` for one that does not decode.
type Apis = BTreeMap<Vec<u8>, Option<Arc<ApiBundleOwned>>>;

/// Which of two recordings of a source counts where both say a number of the same time, the greater one: that on the higher layer
/// of the timeline, then one that shows there at all, then the first in the list of the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Precedence {
    /// The lowest layer is 0; `None` for a recording that does not show.
    layer: Option<usize>,
    place: Reverse<usize>,
}

impl Precedence {
    /// That of the recording at `place` in the list of the session, which does not show on the timeline.
    pub const fn of_place(place: usize) -> Self {
        Self { layer: None, place: Reverse(place) }
    }
}

/// One track of a run.
pub struct Found {
    /// What the track is.
    pub info: TrackInfoOwned,
    /// What a binding finds it by where no device wrote it: a track of a file.
    in_file: Option<InFile>,
    pub(super) decoder: ItemDecoder,
    /// The key of the clock its items count; `None` for one its run does not define.
    pub(super) clock: Option<ClockKey>,
    /// Whether it holds a series of numbers, not events.
    pub(super) series: bool,
    /// Whether the store holds what was written of it so far, so that it is read from there while its run is open: a series
    /// and a bank of signals, not events.
    stored: bool,
    /// Whether its items come at a pace, so that a late one is worth a word: samples, and not a number a device tells
    /// when it changes.
    pub(super) paced: bool,
    /// Whether a caller made it and gave its items their times (SCR-1).
    pub(super) made: bool,
    /// Who says how far off its values may be, with what decodes the deviations of its means (TL-387).
    pub(super) uncertain: Option<(UncertaintyFrom, ItemDecoder)>,
}

impl Found {
    /// What its numbers are found by: the stream of its device, else its file and its label.
    pub(super) fn source(&self) -> Option<&SourceRefOwned> {
        self.info.source.as_ref().or(self.in_file.as_ref().map(|file| &file.source))
    }

    /// Each name that its numbers are found by: a track of a file has two.
    pub(super) fn names(&self) -> impl Iterator<Item = &SourceRefOwned> {
        let of_device = self.info.source.as_ref();
        let in_file = self.in_file.as_ref().filter(|_| of_device.is_none());
        of_device.into_iter().chain(in_file.into_iter().flat_map(InFile::names))
    }

    /// Whether `source` names it.
    pub(super) fn is_named(&self, source: &SourceRefOwned) -> bool {
        self.names().any(|name| name == source)
    }
}

impl HeldRun {
    fn of(tape: TapeId, run: &Run, now: Tick) -> Self {
        // a device that tells no hash has its API named by one of its own in the run
        let named = run.devices().iter().filter(|device| !device.source.hash.is_empty());
        Self {
            id: run.id(),
            tape: Some(tape),
            file: run.file().map(str::to_owned),
            open: run.is_written(),
            written: Some(tick(run.opened())..run.end().map_or(now, tick)),
            apis: named.map(|device| (device.source.hash.clone(), Some(Arc::clone(&device.source.api)))).collect(),
        }
    }

    /// Why no item of the run is in effect at `at`, as far as the time it was written tells; `None` where one may be.
    pub(super) fn outside(&self, at: Tick) -> Option<NoNumbers> {
        let written = self.written.as_ref()?;
        if at < written.start {
            Some(NoNumbers::BeforeFirst)
        } else {
            (!self.open && at > written.end).then_some(NoNumbers::Ended)
        }
    }

    fn on_no_tape(id: RunId, open: bool) -> Self {
        Self {
            id,
            tape: None,
            file: None,
            open,
            written: None,
            apis: Apis::new(),
        }
    }
}

impl Held {
    /// Which the track `found` is of two that say a number of the same time; its run is at `place` in the list of the session.
    pub(super) fn precedence(&self, found: &Found, place: usize) -> Precedence {
        let track = found.info.track;
        let layers = self.shown.get(&track.track);
        // a run put there more than once counts where it lies highest
        let layer = layers.and_then(|runs| runs.iter().rposition(|run| *run == track.run));
        Precedence { layer, place: Reverse(place) }
    }

    /// The runs `session` holds now.
    ///
    /// # Errors
    ///
    /// An internal error when the store does not read.
    pub fn of(session: &impl TrackHost) -> super::Reply<Self> {
        let now = Tick(session.clock().now().raw());
        let (captures, mut runs) = {
            let tapes = session.tapes();
            (tapes.captures().clone(), of_tapes(&tapes, now))
        };
        let (store, placement) = (Arc::clone(captures.store()), captures.placement());
        let lanes = captures.lanes().map_err(|error| unread(&error))?;
        let on_tapes: BTreeSet<RunId> = runs.iter().map(|run| run.id).collect();
        let written = store.snapshot().map_err(|error| unread(&error))?.runs;
        let kept = store.project().state();
        // the project's state does not have the results kept in memory alone, which the timeline shows (TL-230)
        let unsaved = store.unsaved_runs().into_iter().filter_map(|id| Some((id, store.run_state(id)?)));
        let mut others: BTreeMap<RunId, _> = kept.runs.iter().map(|(id, run)| (*id, run.clone())).collect();
        others.extend(unsaved);
        let is_there = |id: &RunId| !on_tapes.contains(id) && !is_taken_off(&kept, *id);
        let others = others.into_iter().filter(|(id, run)| !run.hidden && !run.removed && is_there(id));
        runs.extend(others.map(|(id, _)| HeldRun::on_no_tape(id, written.contains_key(&id))));
        let shown = store.all_layers().into_iter();
        let shown = shown.map(|(track, layers)| (track, layers.iter().map(|layer| layer.run).collect())).collect();
        Ok(Self { store, placement, lanes, shown, runs })
    }

    /// Its runs, those before the one that holds `after` left out.
    ///
    /// # Errors
    ///
    /// [LookupError::UnknownTrack] when no run holds `after`.
    pub fn runs_from(&mut self, after: Option<TrackRef>) -> super::Reply<Vec<HeldRun>> {
        let mut runs = core::mem::take(&mut self.runs);
        if let Some(after) = after {
            let at = runs.iter().position(|run| run.id == after.run);
            runs.drain(..at.ok_or_else(|| unknown(LookupError::UnknownTrack))?);
        }
        Ok(runs)
    }

    /// The tracks of `run`: of its devices, then the lanes of acts, its I2C and SPI buses, and any other, each by number. Late
    /// items are in the track they belong to, so the run that keeps them has none of its own.
    ///
    /// # Errors
    ///
    /// [StoreError] when its definitions cannot be read.
    pub fn tracks(&self, run: &mut HeldRun, describers: &Describers) -> Result<Vec<Found>, StoreError> {
        let described = self.store.described(run.id)?;
        if described.notes.iter().any(|note| matches!(note, StoreNote::Backfill { .. })) {
            return Ok(Vec::new());
        }
        let computed_from = self.inputs_of(run.id);
        let names = self.store.clock_names();
        let called = TrackNames::of(&described);
        let mut found: Vec<(u8, Found)> = Vec::with_capacity(described.tracks.len());
        // the numbers of a feed beside the track it filled, which the store reads for itself
        let mut own: BTreeSet<TrackId> = described.own_tracks().collect();
        let spreads = spreads(&described);
        // the deviations of means are told with the means
        own.extend(spreads.values());
        for def in described.tracks.values().filter(|def| !own.contains(&track_def_id(def))) {
            let api = api_of(def, &described.bundles, &mut run.apis);
            let source = api.as_ref().and_then(|api| match DeviceSource::stored(def, Arc::clone(api)) {
                Ok(source) => source,
                Err(error) => {
                    marks::api_not_read(&error);
                    None
                }
            });
            let id = track_def_id(def);
            let decoder = ItemDecoder::of_def(def, source.as_ref(), api.as_ref(), describers);
            let uncertain = UncertaintyFrom::of(def, decoder.accuracy(), &spreads);
            let uncertain = uncertain.map(|from| (from, deviations(from, &described, describers)));
            let on_timeline = self.shown.get(&id).is_some_and(|runs| runs.contains(&run.id));
            let info = TrackInfoOwned {
                track: TrackRef { run: run.id, track: id },
                source: source_of(def, source.as_ref()),
                name: name(&called.name(self.lanes.get(id), def)),
                file: run.file.as_deref().map(name),
                computed_from: MaxLen::new(computed_from.clone()).expect("cut to COMPUTED_FROM_MAX"),
                kind: kind_of(def, source.as_ref()),
                tape: run.tape,
                open: run.open,
                on_timeline,
            };
            let found_here = Found {
                in_file: InFile::of(|name| dimension(def, name), &def.label),
                info,
                decoder,
                clock: described.clocks.get(&def.clock.0.0).map(|clock| names.name(run.id, clock.key())),
                series: matches!(def.kind, TrackKindOwned::Series(_)),
                stored: matches!(def.kind, TrackKindOwned::Series(_) | TrackKindOwned::Levels(_)),
                paced: is_paced(def, source.as_ref()),
                made: made_shape(|name| dimension(def, name)).is_some(),
                uncertain,
            };
            found.push((place_in_list(def, source.is_some()), found_here));
        }
        found.sort_by_key(|(place, _)| *place);
        Ok(found.into_iter().map(|(_, found)| found).collect())
    }

    /// The tracks `run` was computed from, as its record names them, the first [COMPUTED_FROM_MAX]; none for one recorded.
    fn inputs_of(&self, run: RunId) -> Vec<TrackRef> {
        let Ok(record) = self.store.run_record(run) else {
            return Vec::new();
        };
        let read = record.inputs.iter().flat_map(|input| {
            let tracks = input.tracks.iter();
            tracks.map(|read| TrackRef { run: input.run, track: read.identity.id() })
        });
        read.take(COMPUTED_FROM_MAX).collect()
    }

    /// The run whose tracks hold the items of `run`: another one for a run of late items.
    pub fn home(&self, run: RunId) -> RunId {
        sw_capture::home_of(&self.store, run)
    }

    /// The track `track`, with where its items are read from.
    pub(super) fn track(&mut self, session: &impl TrackHost, track: TrackRef) -> super::Reply<Placed> {
        let at = self.runs.iter().position(|run| run.id == track.run);
        let mut run = self.runs.swap_remove(at.ok_or_else(|| unknown(LookupError::UnknownTape))?);
        let all = self.tracks(&mut run, session.describers()).map_err(|error| unread(&error))?;
        let found = all.into_iter().find(|found| found.info.track == track);
        let found = found.ok_or_else(|| unknown(LookupError::UnknownTrack))?;
        let place = self.clock_place(&found)?;
        let written = if run.open && !found.stored {
            self.being_written(session, run.id)?
        } else {
            None
        };
        let source = match written {
            Some(source) => source,
            None => self.stored(run.id)?,
        };
        Ok(Placed { found, source, place, written: run.written })
    }

    /// Every track of `run`, with where their items are read from: its relations are read once for all of them.
    ///
    /// # Errors
    ///
    /// [StoreError] when its definitions cannot be read.
    pub(super) fn place(&self, session: &impl TrackHost, mut run: HeldRun) -> Result<PlacedRun, StoreError> {
        let found = self.tracks(&mut run, session.describers())?;
        // what does not read is logged as it fails; each track of the run says so
        let sources = self.sources(session, &run, &found).ok();
        Ok(PlacedRun { found, sources, written: run.written })
    }

    fn sources(&self, session: &impl TrackHost, run: &HeldRun, found: &[Found]) -> super::Reply<Sources> {
        let has_events = found.iter().any(|found| !found.stored);
        let written = if run.open && has_events {
            self.being_written(session, run.id)?
        } else {
            None
        };
        let needs_stored = written.is_none() || found.iter().any(|found| found.stored);
        let stored = needs_stored.then(|| self.stored(run.id)).transpose()?;
        Ok(Sources { written, stored })
    }

    /// How well the clocks of its tracks are known, against the clock of `session`.
    ///
    /// # Errors
    ///
    /// An internal error when the project's clocks do not read.
    pub(super) fn clocks(&self, session: &impl TrackHost) -> super::Reply<Clocks> {
        let (key, delays) = {
            let tapes = session.tapes();
            (tapes.captures().session().key(), tapes.captures().delays().clone())
        };
        let graph = self.store.clock_graph().map_err(|error| unread(&error))?;
        let now = Tick(session.clock().now().raw());
        Ok(Clocks { graph, key, delays, now })
    }

    /// Where the clock of the track `found` sits on the session's.
    pub(super) fn clock_place(&self, found: &Found) -> super::Reply<ClockPlace> {
        let place = found.clock.and_then(|clock| self.placement.place(clock));
        place.ok_or_else(|| Error::internal("the track's clock has no place on the session's".to_owned()).into())
    }

    /// Where nothing is known of `track` just after an item that starts at `start`, on the track's own clock, when
    /// `at` lies in it: from when, and the next item, once one came.
    pub(super) fn gap(&self, track: TrackRef, start: Tick, at: Tick) -> Option<(Tick, Option<Tick>)> {
        let holds = |from: Tick| start <= from && from <= at && at > start;
        let gaps = self.store.gaps(track.run, track.track);
        let closed = gaps.into_iter().find(|gap| holds(gap.start()) && at < gap.end());
        let closed = closed.map(|gap| (gap.start(), Some(gap.end())));
        closed.or_else(|| {
            let open = self.store.open_gap(track.run, track.track).filter(|from| holds(*from));
            open.map(|from| (from, None))
        })
    }

    /// Every stretch of the track `found` over which nothing is known, on the session's clock, where its own sits at
    /// `place`; the last one may have no end yet.
    pub(super) fn gaps(&self, found: &Found, place: ClockPlace) -> Vec<(Tick, Option<Tick>)> {
        let track = found.info.track;
        let on_session = |at: Tick| place.to_session(at);
        let closed = self.store.gaps(track.run, track.track).into_iter();
        let closed = closed.map(|gap| (on_session(gap.start()), Some(on_session(gap.end()))));
        let open = self.store.open_gap(track.run, track.track).map(|from| (on_session(from), None));
        closed.chain(open).collect()
    }

    /// What the session writes of `run` now: the items of an open events track not final yet are in the writer's memory
    /// alone. `None` once it closed.
    fn being_written(&self, session: &impl TrackHost, run: RunId) -> super::Reply<Option<TrackSource>> {
        let written = written(session, run)?;
        Ok(written.map(|(run, _)| TrackSource::Written { run, cache: Arc::clone(self.store.cache()) }))
    }

    /// `run` as the project holds it.
    fn stored(&self, run: RunId) -> super::Reply<TrackSource> {
        let held = self.store.read_relations(run).map_err(|error| unread(&error))?;
        Ok(TrackSource::Stored { run, held: Box::new(held) })
    }
}

/// The tracks of one run, and what their items are read with.
pub(super) struct PlacedRun {
    pub(super) found: Vec<Found>,
    /// `None` when the run does not read.
    sources: Option<Sources>,
    /// When it was written, as [HeldRun] has it.
    pub(super) written: Option<Range<Tick>>,
}

/// Where the items of a run's tracks are read from.
struct Sources {
    /// Its events tracks while it is written.
    written: Option<TrackSource>,
    /// Every other track.
    stored: Option<TrackSource>,
}

impl PlacedRun {
    /// Where the items of its track `found` are read from; `None` when the run does not read.
    pub(super) fn source(&self, found: &Found) -> Option<&TrackSource> {
        let sources = self.sources.as_ref()?;
        let written = sources.written.as_ref().filter(|_| !found.stored);
        written.or(sources.stored.as_ref())
    }
}

/// A track found, and what its items are read with.
pub struct Placed {
    pub(super) found: Found,
    pub(super) source: TrackSource,
    /// Where its clock sits on the session's: a recording with a clock of its own has another place than its run.
    pub place: ClockPlace,
    /// When its run was written, as [HeldRun] has it.
    pub(super) written: Option<Range<Tick>>,
}

impl Placed {
    /// The type of its items, where a describer tells them.
    pub fn kind(&self) -> Option<sw_describe::ItemKind> {
        self.found.decoder.kind()
    }
}

#[cfg(any(test, feature = "test-support"))]
impl Placed {
    /// A track of a run of a test, its items told as bytes.
    pub(super) fn of_test(info: TrackInfoOwned, source: TrackSource, place: ClockPlace) -> Self {
        let found = Found {
            info,
            in_file: None,
            decoder: ItemDecoder::untyped(),
            clock: None,
            series: false,
            stored: false,
            paced: false,
            made: false,
            uncertain: None,
        };
        Self { found, source, place, written: None }
    }
}

/// What the session writes of `run` now, and whether its recording ended: it closes soon after. `None` once it closed.
///
/// # Errors
///
/// An internal error when the store does not read.
pub(super) fn written(session: &impl TrackHost, run: RunId) -> super::Reply<Option<(RunSnapshot, bool)>> {
    let store = {
        let tapes = session.tapes();
        if let Some((_, run)) = tapes.run(run) {
            return Ok(run.snapshot().map(|snapshot| (snapshot, run.end().is_some())));
        }
        Arc::clone(tapes.captures().store())
    };
    // a decoder and an analysis write runs of their own
    let snapshot = store.snapshot().map_err(|error| unread(&error))?.runs.remove(&run);
    Ok(snapshot.map(|snapshot| (snapshot, false)))
}

fn of_tapes(tapes: &Tapes, now: Tick) -> Vec<HeldRun> {
    let runs = tapes.list().iter().flat_map(|tape| tape.runs().iter().map(|run| HeldRun::of(tape.id(), run, now)));
    runs.collect()
}

/// The API `def` names by its hash, decoded once for a run from the bundles it carries.
fn api_of(def: &TrackDefOwned, bundles: &BTreeMap<Vec<u8>, Arc<[u8]>>, known: &mut Apis) -> Option<Arc<ApiBundleOwned>> {
    let hash = match &def.items {
        ItemsOwned::WireWeaver { bundle, .. } => bundle,
        ItemsOwned::ShrinkWrap(ty) => &ty.bundle,
        _ => return None,
    };
    if let Some(api) = known.get(hash) {
        return api.clone();
    }
    let api = bundles.get(hash).and_then(|bytes| match ApiBundleOwned::from_ww_bytes_owned(bytes) {
        Ok(api) => Some(Arc::new(api)),
        Err(error) => {
            marks::bundle_not_read(&error);
            None
        }
    });
    known.insert(hash.clone(), api.clone());
    api
}

/// What decodes the deviations that `from` names, a track of the run `described`.
fn deviations(from: UncertaintyFrom, described: &Described, describers: &Describers) -> ItemDecoder {
    let UncertaintyFrom::Spread(track) = from else {
        return ItemDecoder::untyped();
    };
    let def = described.track_by_id(track);
    def.map_or_else(ItemDecoder::untyped, |def| ItemDecoder::of_def(def, None, None, describers))
}

/// Where a track stands in the list of its run.
fn place_in_list(def: &TrackDefOwned, of_device: bool) -> u8 {
    match def.label.as_str() {
        _ if of_device => 0,
        WHO_LABEL => 1,
        I2C_LABEL | SPI_LABEL => 2,
        _ => 3,
    }
}

fn kind_of(def: &TrackDefOwned, source: Option<&DeviceSource>) -> TrackKind {
    // a track a caller made says its kind itself (SCR-1)
    if let Some(shape) = made_shape(|name| dimension(def, name)) {
        return match shape {
            TrackShape::Points => TrackKind::Points,
            TrackShape::Spans => TrackKind::Spans,
            TrackShape::Series if matches!(def.kind, TrackKindOwned::Series(_)) => TrackKind::Series,
            // a series of events, as an app before 0.37 made them: a value that holds until the next
            TrackShape::Series | TrackShape::State => TrackKind::State,
        };
    }
    match &def.kind {
        _ if is_grid(def) => TrackKind::Grid,
        TrackKindOwned::Series(_) => TrackKind::Series,
        TrackKindOwned::Events(EventsDef { ends: Ends::Spans, .. }) => TrackKind::Spans,
        _ if def.repeat == TrackRepeat::STATE => TrackKind::State,
        // a device's series is kept as an event per sample: its API states no period
        _ if source.is_some_and(|source| source.shape() == TrackShape::Series) => TrackKind::Series,
        _ => TrackKind::Points,
    }
}

/// Whether the items of a track come at a pace.
fn is_paced(def: &TrackDefOwned, source: Option<&DeviceSource>) -> bool {
    let is_told_on_change = |source: &DeviceSource| matches!(source.stream.feed, Feed::Property { batched: false });
    let of_device = source.is_some_and(|source| source.shape() == TrackShape::Series && !is_told_on_change(source));
    of_device || matches!(def.kind, TrackKindOwned::Series(_))
}

fn dimension<'a>(def: &'a TrackDefOwned, name: &str) -> Option<&'a str> {
    let found = def.dimensions.iter().find(|dimension| dimension.name == name)?;
    Some(&found.value)
}

/// The stream or the bus of a device the track comes from; `None` for a bus with a path longer than a source's.
fn source_of(def: &TrackDefOwned, source: Option<&DeviceSource>) -> Option<SourceRefOwned> {
    if let Some(source) = source {
        return Some(source_ref(&source.role, &source.stream));
    }
    let (role, bus) = (dimension(def, DEVICE_DIMENSION)?, dimension(def, BUS_DIMENSION)?);
    Some(SourceRefOwned {
        role: RoleOwned(MaxLen::new(role.to_owned()).ok()?),
        path: MaxLen::new(bus.to_owned()).ok()?,
    })
}
