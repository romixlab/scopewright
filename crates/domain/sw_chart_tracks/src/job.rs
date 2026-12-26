//! Reading the tracks of a chart a step at a time, and computing it.

use crate::figure::Figure;
use crate::offers::{def_of, shows};
use crate::pairing::Pairing;
use crate::preset::{Preset, field, item_type};
use crate::protocol::{self, Said, Words};
use crate::timing::{self, Lanes};
use crate::{ChartKind, Fields, From, NoChart, Spec, radio, words};
use core::time::Duration;
use eventfull_chart_inputs::{BusRead, BusSource, ExchangeRead, ItemAt, MESSAGES_MAX, Receiver, Source, Step, When};
use eventfull_core::ItemRef;
use eventfull_store::HeldRun;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use sw_api_types::{RunId, TrackId, TrackRef};
use sw_capture::{Captures, Tick, TickSpan, Ticks};
use sw_describe::Describers;
use ww_snapshots::Resolver;

/// Items of a track read between two looks whether to stop.
pub const READ_A_STEP: usize = 65_536;
/// Messages of a ladder at most, those the kind draws.
const LADDER_MAX: usize = ve_chart_kinds::protocol::MESSAGES_MAX;
/// Digits of the floats in the words of an item, as its lane writes them.
const DIGITS: u8 = 6;

/// What a chart is computed from.
#[derive(Clone)]
pub struct Asked {
    /// The project its tracks are in.
    pub captures: Captures,
    /// What it shows.
    pub spec: Spec,
    /// The words of the items.
    pub describers: Arc<Describers>,
    /// The definitions of items whose run carries none.
    pub snapshots: Option<&'static Resolver>,
}

impl core::fmt::Debug for Asked {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Asked").field("spec", &self.spec).finish_non_exhaustive()
    }
}

/// How far a job is, and whether it is to stop: shared with the thread it runs on.
#[derive(Debug, Default)]
pub struct Progress {
    stopped: AtomicBool,
    read: AtomicU64,
}

impl Progress {
    /// Stops the job at its next step.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }

    /// Whether it was asked to stop.
    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    /// Items read since it started.
    pub fn read(&self) -> u64 {
        self.read.load(Ordering::Relaxed)
    }

    /// Adds `items` just read.
    pub(crate) fn add(&self, items: u64) {
        self.read.fetch_add(items, Ordering::Relaxed);
    }
}

/// A chart being read and computed.
///
/// It keeps what it read: run again after its run has grown it reads the new items alone.
pub struct Job {
    asked: Asked,
    run: RunId,
    /// From the clock of the tracks to the session's.
    shift: Ticks,
    reading: Reading,
    /// The sealed items of its tracks at the last run; `None` before one.
    sealed: Option<u64>,
    /// The words of the items named by their lane, each read once.
    named: HashMap<(TrackId, u64), String>,
}

/// The read of the tracks.
enum Reading {
    Messages {
        read: Box<ExchangeRead>,
        pairing: Pairing,
    },
    /// Frames whose sender alone is known.
    Frames(Box<BusRead>),
    /// A signal, and the clock line of an eye.
    Timing(Box<Lanes>),
    /// A radio signal.
    Radio(Box<radio::Lanes>),
}

impl core::fmt::Debug for Job {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Job")
            .field("asked", &self.asked)
            .field("shift", &self.shift)
            .finish_non_exhaustive()
    }
}

impl Job {
    /// The job that computes what is `asked`; it has read nothing yet.
    ///
    /// # Errors
    ///
    /// [NoChart] for tracks the project lacks, or that do not have what the chart needs; [NoChart::NoTrack] for a chart that is
    /// of a file, which [crate::chart_of_file] makes.
    pub fn new(asked: Asked) -> Result<Self, NoChart> {
        let store = asked.captures.store();
        let spec = &asked.spec;
        let first = spec.from.first().ok_or(NoChart::NoTrack)?.track;
        for from in &spec.from {
            shows(store, from.track, (spec.kind, &from.fields))?;
        }
        if spec.from.len() > spec.kind.tracks_max() {
            let why = match spec.kind {
                ChartKind::Eye => "An eye is read from the lane of the signal, and a second one that is its clock line.",
                _ => "This chart is read from one track.",
            };
            return Err(NoChart::Lacks(spec.kind, why));
        }
        let held = store.read_run(first.run)?;
        let shift = shift_of(&asked.captures, first);
        let span = spec.span.and_then(|span| moved(span, Ticks(shift.0.saturating_neg())));
        let reading = reading(&asked, &held, span)?;
        Ok(Self {
            run: first.run,
            shift,
            reading,
            sealed: None,
            named: HashMap::new(),
            asked,
        })
    }

    /// What it computes.
    pub fn spec(&self) -> &Spec {
        &self.asked.spec
    }

    /// Takes `spec` in place of its own; `false` where that reads something else, which is a new job.
    pub fn take(&mut self, spec: &Spec) -> bool {
        let own = &self.asked.spec;
        let is_same = (own.kind, own.span, &own.from) == (spec.kind, spec.span, &spec.from)
            && own.settings.timing.reads() == spec.settings.timing.reads()
            && own.settings.radio.reads() == spec.settings.radio.reads();
        if is_same {
            self.asked.spec = spec.clone();
        }
        is_same
    }

    /// Whether its tracks hold items that the last [Self::run] did not find; true before one.
    ///
    /// # Errors
    ///
    /// [NoChart::Store] when the run does not read.
    pub fn has_grown(&self) -> Result<bool, NoChart> {
        let held = self.asked.captures.store().read_run(self.run)?;
        Ok(self.sealed != Some(self.sealed_in(&held)?))
    }

    /// How many items its tracks have sealed in `held`.
    fn sealed_in(&self, held: &HeldRun) -> Result<u64, NoChart> {
        self.asked.spec.from.iter().try_fold(0_u64, |all, from| {
            let track = from.track.track;
            Ok(all.saturating_add(held.chain_of(track).sealed_end(track)?.items))
        })
    }

    /// Reads what its run has sealed since the last call, and computes the chart of all it has read.
    ///
    /// # Errors
    ///
    /// [NoChart::Stopped] when `progress` says to stop, [NoChart::Empty] while there is nothing to draw, or why the read
    /// or the chart failed.
    pub fn run(&mut self, progress: &Progress) -> Result<Figure, NoChart> {
        let held = self.asked.captures.store().read_run(self.run)?;
        // before the read: what is sealed meanwhile is told again at the worst
        let sealed = self.sealed_in(&held)?;
        self.read(&held, progress)?;
        self.sealed = Some(sealed);
        self.draw(&held, progress)
    }

    /// Reads all that `held` has sealed.
    fn read(&mut self, held: &HeldRun, progress: &Progress) -> Result<(), NoChart> {
        let chain = held.chain_of(self.asked.spec.from.first().ok_or(NoChart::NoTrack)?.track.track);
        loop {
            if progress.is_stopped() {
                return Err(NoChart::Stopped);
            }
            let Step { read, ahead } = match &mut self.reading {
                Reading::Messages { read, .. } => read.step(chain, READ_A_STEP)?,
                Reading::Frames(read) => read.step(chain, READ_A_STEP)?,
                Reading::Timing(lanes) => return lanes.read(held, progress),
                Reading::Radio(lanes) => return lanes.read(held, progress),
            };
            progress.add(read);
            if ahead == 0 {
                return Ok(());
            }
        }
    }

    fn draw(&mut self, held: &HeldRun, progress: &Progress) -> Result<Figure, NoChart> {
        let spec = &self.asked.spec;
        let mut words = Lane { asked: &self.asked, held, named: &mut self.named, progress };
        let place = (self.run, self.shift);
        let track = spec.from.first().ok_or(NoChart::NoTrack)?.track.track;
        match &self.reading {
            Reading::Messages { read, pairing } => {
                let mut said = Said::of(read.exchange()?);
                pairing.apply(&mut said.exchange.messages);
                match spec.kind {
                    ChartKind::AnswerTimes => protocol::answer_times(said, &spec.settings, (place, &mut words)),
                    _ => protocol::ladder(said, &spec.settings, (place, &mut words)),
                }
            }
            Reading::Frames(read) => match spec.kind {
                ChartKind::BusLoad => protocol::bus_load((read.bus(), track), (&spec.settings, preset_of(&self.asked)), place),
                _ => protocol::ladder(Said::to_all(read.bus(), track), &spec.settings, (place, &mut words)),
            },
            Reading::Timing(lanes) => timing::draw(lanes, (spec.kind, &spec.settings.timing), place),
            Reading::Radio(lanes) => radio::draw(lanes, (spec.kind, &spec.settings.radio), (place, progress)),
        }
    }
}

/// The words of items as their lanes have them.
struct Lane<'j> {
    asked: &'j Asked,
    held: &'j HeldRun,
    named: &'j mut HashMap<(TrackId, u64), String>,
    progress: &'j Progress,
}

impl Words for Lane<'_> {
    fn name(&mut self, item: ItemAt) -> Result<Option<String>, NoChart> {
        if self.progress.is_stopped() {
            return Err(NoChart::Stopped);
        }
        let from = self.asked.spec.from.iter().find(|from| from.track.track == item.track);
        let preset = preset_at(self.asked, item.track);
        let is_named = match (from.map(|from| &from.fields), preset) {
            (Some(Fields::Named { name, .. }), _) => name.is_some(),
            (_, preset) => preset.is_none_or(Preset::has_names),
        };
        if is_named {
            return Ok(None);
        }
        let key = (item.track, item.ordinal);
        if let Some(name) = self.named.get(&key) {
            return Ok(Some(name.clone()));
        }
        let read = self.held.chain_of(item.track).event_reads(item.track)?.get(item.ordinal)?;
        let said = |payload: &[u8], flags| match preset {
            Some(preset) => preset.words(payload, (flags, DIGITS), &self.asked.describers),
            None => line_of(self.asked, from?.track, (payload, flags)),
        };
        let name = read.and_then(|read| said(&read.payload, read.flags));
        let name = name.unwrap_or_default();
        self.named.insert(key, name.clone());
        Ok(Some(name))
    }

    fn partner(&self, said: String) -> String {
        match preset_of(self.asked) {
            Some(preset) => preset.partner(said),
            None => said,
        }
    }

    fn notes(&self) -> Vec<String> {
        match preset_of(self.asked) {
            Some(Preset::Can) => vec!["A CAN frame does not name its sender: each column is an identifier.".to_owned()],
            Some(Preset::UartLink) => vec!["What a line says first after the other counts as its answer.".to_owned()],
            _ => Vec::new(),
        }
    }
}

/// The line the lane of `track` writes for an item, by the describer of its type.
fn line_of(asked: &Asked, track: TrackRef, (payload, flags): (&[u8], u32)) -> Option<String> {
    let def = def_of(asked.captures.store(), track)?;
    let ty = item_type(&def)?;
    let told = asked.describers.of(&ty.krate.crate_id, &ty.path)?.describe(payload, flags, DIGITS)?;
    Some(words::name(&told.line))
}

/// The preset the first track is read by.
fn preset_of(asked: &Asked) -> Option<Preset> {
    preset_at(asked, asked.spec.from.first()?.track.track)
}

/// The preset `track` is read by; `None` for named fields.
fn preset_at(asked: &Asked, track: TrackId) -> Option<Preset> {
    let from = asked.spec.from.iter().find(|from| from.track.track == track)?;
    match &from.fields {
        Fields::Known => Preset::of(&def_of(asked.captures.store(), from.track)?),
        Fields::Preset(preset) => Some(*preset),
        Fields::Named { .. } => None,
    }
}

/// The read of what is `asked` in `held`, over `span` of the tracks' clock.
fn reading(asked: &Asked, held: &HeldRun, span: Option<TickSpan>) -> Result<Reading, NoChart> {
    let spec = &asked.spec;
    let resolve = |version: &_| asked.snapshots.and_then(|resolver| resolver.snapshot(version));
    let first = spec.from.first().ok_or(NoChart::NoTrack)?;
    if spec.kind.is_of_timing() {
        return Ok(Reading::Timing(Box::new(Lanes::new(held, spec, span, &resolve)?)));
    }
    if spec.kind.is_of_radio() {
        return Ok(Reading::Radio(Box::new(radio::Lanes::new(held, spec, span)?)));
    }
    messages(asked, held, (first, span))
}

/// The read of the messages or frames of what is `asked`, whose first track is `first`.
fn messages(asked: &Asked, held: &HeldRun, (first, span): (&From, Option<TickSpan>)) -> Result<Reading, NoChart> {
    let spec = &asked.spec;
    let resolve = |version: &_| asked.snapshots.and_then(|resolver| resolver.snapshot(version));
    let chain = held.chain_of(first.track.track);
    if spec.from.iter().any(|from| !std::ptr::eq(held.chain_of(from.track.track), chain)) {
        return Err(NoChart::Apart);
    }
    let preset = preset_of(asked);
    if spec.kind == ChartKind::BusLoad || (preset == Some(Preset::Can) && spec.from.len() == 1) {
        let source = bus_source(first, preset).ok_or(NoChart::NoPreset)?;
        return Ok(Reading::Frames(Box::new(BusRead::new(chain, &source, span, &resolve)?)));
    }
    let (sources, pairing) = sources(asked)?;
    let read = ExchangeRead::new(chain, &sources, (span, messages_max(spec.kind)), &resolve)?;
    Ok(Reading::Messages { read: Box::new(read), pairing })
}

/// Most messages a chart of `kind` reads.
const fn messages_max(kind: ChartKind) -> usize {
    match kind {
        ChartKind::MessageLadder => LADDER_MAX,
        _ => MESSAGES_MAX,
    }
}

/// Where the frames of `from` come from, by the fields named for it or by `preset`; `None` without either.
fn bus_source(from: &From, preset: Option<Preset>) -> Option<BusSource> {
    let track = from.track.track;
    match &from.fields {
        Fields::Named { sender, .. } => Some(BusSource { track, owner: field(sender) }),
        Fields::Known | Fields::Preset(_) => Some(preset?.owner(track)),
    }
}

/// Where the messages of what is `asked` come from, and how a question finds its answer.
fn sources(asked: &Asked) -> Result<(Vec<Source>, Pairing), NoChart> {
    let mut pairing = Pairing::None;
    let mut sources = Vec::with_capacity(asked.spec.from.len());
    for from in &asked.spec.from {
        let track = from.track.track;
        sources.push(match (&from.fields, preset_at(asked, track)) {
            (fields @ Fields::Named { .. }, _) => named_source(track, fields),
            (_, Some(preset)) => {
                let (source, pairs) = preset.source(track);
                pairing = pairs;
                source
            }
            (_, None) => return Err(NoChart::NoPreset),
        });
    }
    Ok((sources, pairing))
}

/// The messages of `track` by the fields named for it.
fn named_source(track: TrackId, fields: &Fields) -> Source {
    let Fields::Named { sender, receiver, name, id, asks, answers } = fields else {
        unreachable!("only fields that are named come here")
    };
    let when = |names: &Vec<String>| {
        if names.is_empty() {
            When::Never
        } else {
            When::Named(names.clone())
        }
    };
    Source {
        track,
        from: field(sender),
        to: receiver.as_deref().map_or(Receiver::All, |path| Receiver::One(field(path))),
        name: name.as_deref().map_or_else(|| eventfull_chart_inputs::Words::Always(String::new()), field),
        id: id.clone(),
        asks: when(asks),
        answers: when(answers),
        fault: None,
    }
}

/// The ticks from the clock of `track` to the session's; none for a clock that is not placed on it.
fn shift_of(captures: &Captures, track: TrackRef) -> Ticks {
    let store = captures.store();
    let key = || {
        let described = store.described(track.run).ok()?;
        let def = described.track_by_id(track.track)?;
        let clock = described.clocks.get(&def.clock.get())?;
        captures.placement().shift(store.clock_names().name(track.run, clock.key()))
    };
    key().unwrap_or(Ticks(0))
}

/// When `item` of the project of `captures` starts, on the session's clock; `None` where it does not read.
pub fn start_of(captures: &Captures, item: ItemRef) -> Option<Tick> {
    let held = captures.store().read_run(item.run).ok()?;
    let found = held.chain_of(item.track).event_reads(item.track).ok()?.get(item.ordinal).ok()??;
    Some(placed(Tick(found.start), shift_of(captures, TrackRef { run: item.run, track: item.track })))
}

/// `span` with `by` added to its ends, cut at the clock's ends; `None` where nothing is left of it.
fn moved(span: TickSpan, by: Ticks) -> Option<TickSpan> {
    let end = |tick: Tick| Tick(tick.0.saturating_add(by.0));
    TickSpan::new(end(span.start()), end(span.end()))
}

/// `origin` of the tracks' clock on the session's.
pub(crate) fn placed(origin: Tick, shift: Ticks) -> Tick {
    Tick(origin.0.saturating_add(shift.0))
}

/// The note of where the time 0 of a chart lies.
pub(crate) fn origin_note(origin: Tick) -> String {
    if origin.0 == 0 {
        return "0 s is the start of the session.".to_owned();
    }
    let sign = if origin.0 < 0 { "-" } else { "" };
    format!("0 s is {sign}{} of the session.", words::length(Duration::from_nanos(origin.0.unsigned_abs())))
}
