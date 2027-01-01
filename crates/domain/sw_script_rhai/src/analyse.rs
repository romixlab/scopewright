//! An analysis (SCR-4): `fn analyse(input, settings)` reads a series over whole spans and makes tracks.

use crate::bytes;
use crate::engine::{Failed, Meter, compile, engine, fail, fault, limit_values, meter};
use crate::item::item;
use crate::value::{from_script, number_in, to_script};
use rhai::grain::Vm;
use rhai::{Array, Dynamic, Engine, EvalAltResult, FLOAT, INT, ImmutableString, Map, NativeCallContext, Position, Scope};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_api_types::SessionTime;
use sw_script::analysis::{MADE_MAX, Spend, TRACKS_MAX, UNIT_MAX};
use sw_script::{Fault, FaultKind, Go, Limits, MadeData, MadeTrack, Samples, Spread, Stats, Steps, Value};
use ww_quantity::DynQuantity;

/// The function an analysis has.
pub const ANALYSE: &str = "analyse";
/// The function that names its settings and what each is unless another is given; an analysis may have none.
const SETTINGS: &str = "settings";

/// Entries of the map that tells one crossing: `at` and `rising`.
const EDGE_ENTRIES: usize = 2;

/// Why a track of items takes no value.
const NO_VALUES: &str = "this track holds items: give it a unit for values";

/// The series, as the script holds it.
#[derive(Clone)]
struct Input {
    samples: Arc<dyn Samples>,
    /// Counts what is read as steps of the script.
    meter: Arc<Meter>,
    /// Most crossings answered at once: their maps are within the limit of one value.
    edges_max: usize,
}

/// All tracks a run made.
type Made = Arc<Mutex<Vec<MadeTrack>>>;

/// One of them, as the script holds it.
#[derive(Clone)]
struct Track {
    made: Made,
    // spirit-level: allow(exact-units-plain-number) a place in the Vec of `made`, used for nothing else
    index: usize,
}

fn locked(made: &Made) -> MutexGuard<'_, Vec<MadeTrack>> {
    made.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `text` over `samples`.
pub fn run(
    text: &str,
    samples: &Arc<dyn Samples>,
    settings: &Value,
    limits: &Limits,
    go: Arc<dyn Fn() -> Go + Send + Sync>,
) -> Result<Vec<MadeTrack>, Fault> {
    let limits = limits.of_an_analysis();
    let mut engine = engine(&limits);
    let meter = meter(&mut engine, limits.steps_max, move |_| go());
    bytes::register(&mut engine, &meter);
    let (_, program) = compile(&engine, text)?;
    let made = Made::default();
    register(&mut engine, &made);
    let input = Input {
        samples: samples.clone(),
        meter: meter.clone(),
        edges_max: limits.map_max.get() as usize / EDGE_ENTRIES,
    };
    let arguments = (Dynamic::from(input), to_script(settings.clone()));
    let mut vm = Vm::new(&engine);
    let ran = vm.call_fn::<Dynamic>(&mut Scope::new(), &program, ANALYSE, arguments);
    ran.map(|_| ()).map_err(|error| fault(error, &meter))?;
    let mut tracks = std::mem::take(&mut *locked(&made));
    for track in &mut tracks {
        match &mut track.data {
            MadeData::Series { points, spread, .. } => {
                points.sort_by_key(|(at, _)| at.raw());
                spread.sort_by_key(|spread| spread.at.raw());
            }
            MadeData::Items(items) => items.sort_by_key(|((from, _), _)| from.raw()),
        }
    }
    Ok(tracks)
}

/// The settings `text` names, a map of name and value; [Value::Unit] for a text that names none.
///
/// The text runs under [Limits::of_settings], and reaches neither an input nor a track.
pub fn settings(text: &str, limits: &Limits, go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<Value, Fault> {
    let mut engine = engine(limits);
    let meter = meter(&mut engine, limits.of_settings().steps_max, move |_| go());
    bytes::register(&mut engine, &meter);
    let (ast, program) = compile(&engine, text)?;
    if !ast.iter_functions().any(|function| function.name == SETTINGS && function.params.is_empty()) {
        return Ok(Value::Unit);
    }
    // only now: the rest of the text may hold a larger table
    limit_values(&mut engine, &limits.of_settings());
    let mut vm = Vm::new(&engine);
    let ran = vm.call_fn::<Dynamic>(&mut Scope::new(), &program, SETTINGS, ());
    let given = ran.map_err(|error| fault(error, &meter))?;
    let refused = |message: String| Fault { kind: FaultKind::Script, at: None, message };
    match from_script(&given).map_err(refused)? {
        settings @ Value::Map(_) => Ok(settings),
        _ => Err(refused("`settings` gives a map, such as #{ level: \"1.65 V\" }".to_owned())),
    }
}

impl Input {
    /// What `read` gives, its work counted as steps; an error once the script ended, and it cannot catch that.
    fn read<T>(&self, at: Position, read: impl FnOnce(&dyn Samples, Spend<'_>) -> T) -> Result<T, Failed> {
        let given = read(&*self.samples, &|steps: Steps| self.meter.spend(steps));
        if self.meter.ended().is_some() {
            return Err(EvalAltResult::ErrorTerminated(Dynamic::UNIT, at).into());
        }
        Ok(given)
    }

    fn stats(&self, (from, to): (SessionTime, SessionTime), at: Position) -> Result<Stats, Failed> {
        let stats = self.read(at, |samples, spend| samples.stats(from, to, spend))?;
        stats.ok_or_else(|| fail("the input has no sample in this span", at))
    }

    fn edges(&self, span: (SessionTime, SessionTime), level: FLOAT, at: Position) -> Result<Array, Failed> {
        let edges = self.read(at, |samples, spend| samples.edges(span, level, self.edges_max + 1, spend))?;
        if edges.len() > self.edges_max {
            let why = format!("more than {} crossings in this span: read it in shorter ones", self.edges_max);
            return Err(fail(why, at));
        }
        let map = |edge: sw_script::Edge| Map::from([("at".into(), Dynamic::from(edge.at)), ("rising".into(), edge.rising.into())]);
        Ok(edges.into_iter().map(|edge| map(edge).into()).collect())
    }

    /// The crossings of `level`, a quantity of the input's own kind.
    fn edges_of(&self, (from, to): (SessionTime, SessionTime), level: &DynQuantity, at: Position) -> Result<Array, Failed> {
        let level = number_in(level, self.samples.unit()).map_err(|why| fail(why, at))?;
        self.edges((from, to), level, at)
    }
}

/// What a track that holds `data` is, for an error.
fn told(data: &MadeData) -> String {
    match data {
        MadeData::Series { unit, .. } => format!("values in \"{unit}\""),
        MadeData::Items(_) => "items".to_owned(),
    }
}

/// Whether both hold the same: items, or values of one unit.
fn is_alike(a: &MadeData, b: &MadeData) -> bool {
    match (a, b) {
        (MadeData::Series { unit: a, .. }, MadeData::Series { unit: b, .. }) => a == b,
        (MadeData::Items(_), MadeData::Items(_)) => true,
        _ => false,
    }
}

/// The track `name`; the first call of a name makes it, a series when it has a unit. A later call names the same.
fn track(made: &Made, name: &str, data: MadeData, at: Position) -> Result<Track, Failed> {
    let mut tracks = locked(made);
    let index = match tracks.iter().position(|track| track.name == name) {
        Some(index) if is_alike(&tracks[index].data, &data) => index,
        Some(index) => {
            let (held, asked) = (told(&tracks[index].data), told(&data));
            return Err(fail(format!("the track \"{name}\" holds {held}, not {asked}: give the other one its own name"), at));
        }
        None if tracks.len() >= TRACKS_MAX => return Err(fail(format!("an analysis makes at most {TRACKS_MAX} tracks"), at)),
        None => {
            if matches!(&data, MadeData::Series { unit, .. } if unit.len() > UNIT_MAX) {
                return Err(fail(format!("the symbol of a unit has at most {UNIT_MAX} bytes"), at));
            }
            tracks.push(MadeTrack { name: name.to_owned(), data });
            tracks.len() - 1
        }
    };
    Ok(Track { made: made.clone(), index })
}

impl Track {
    /// Lets `add` put one more on the track; an error where it is full.
    fn add(&self, at: Position, add: impl FnOnce(&mut MadeData) -> Result<(), &'static str>) -> Result<(), Failed> {
        let mut tracks = locked(&self.made);
        let track = tracks.get_mut(self.index).ok_or_else(|| fail("the track is gone", at))?;
        let held = match &track.data {
            MadeData::Series { points, .. } => points.len(),
            MadeData::Items(items) => items.len(),
        };
        // before it is kept: the script may catch this
        if held >= MADE_MAX {
            return Err(fail(format!("a track holds at most {MADE_MAX} values"), at));
        }
        add(&mut track.data).map_err(|why| fail(why, at))
    }

    fn put(&self, time: SessionTime, value: f64, at: Position) -> Result<(), Failed> {
        self.add(at, |data| match data {
            MadeData::Series { points, .. } => {
                points.push((time, value));
                Ok(())
            }
            MadeData::Items(_) => Err(NO_VALUES),
        })
    }

    /// Puts the mean of `input` over `span` at its start, and keeps how far the samples lie from it.
    fn average(&self, input: &Input, span: (SessionTime, SessionTime), at: Position) -> Result<(), Failed> {
        let unit = input.samples.unit();
        // before the input is read: a mean under another unit would be a wrong value
        self.add(at, |data| match data {
            MadeData::Series { unit: own, .. } if own == unit => Ok(()),
            MadeData::Series { .. } => Err("this track has another unit than the input: make it with `input.unit`"),
            MadeData::Items(_) => Err(NO_VALUES),
        })?;
        let stats = input.stats(span, at)?;
        self.add(at, |data| match data {
            MadeData::Series { points, spread, .. } => {
                points.push((span.0, stats.mean));
                spread.extend(stats.deviation.map(|deviation| Spread { at: span.0, mean: stats.mean, deviation }));
                Ok(())
            }
            MadeData::Items(_) => Err(NO_VALUES),
        })
    }

    fn item(&self, (from, to): (SessionTime, SessionTime), (title, values): (&str, &Map), at: Position) -> Result<(), Failed> {
        let item = item(title, values).map_err(|why| fail(why, at))?;
        let to = if to.raw() < from.raw() { from } else { to };
        self.add(at, |data| match data {
            MadeData::Items(items) => {
                items.push(((from, to), item));
                Ok(())
            }
            MadeData::Series { .. } => Err("this track holds values: make one without a unit for items"),
        })
    }
}

fn register(engine: &mut Engine, made: &Made) {
    type Cx<'a> = NativeCallContext<'a>;
    type T = SessionTime;
    engine.register_type_with_name::<Input>("input").register_type_with_name::<Track>("track");
    engine.register_get("start", |input: &mut Input| {
        input.samples.span().map_or(Dynamic::UNIT, |(from, _)| Dynamic::from(from))
    });
    engine.register_get("end", |input: &mut Input| input.samples.span().map_or(Dynamic::UNIT, |(_, to)| Dynamic::from(to)));
    engine.register_get("unit", |input: &mut Input| input.samples.unit().to_owned());
    engine.register_fn("mean", |cx: Cx<'_>, input: &mut Input, from: T, to: T| {
        input.stats((from, to), cx.call_position()).map(|stats| stats.mean)
    });
    engine.register_fn("min", |cx: Cx<'_>, input: &mut Input, from: T, to: T| {
        input.stats((from, to), cx.call_position()).map(|stats| stats.min)
    });
    engine.register_fn("max", |cx: Cx<'_>, input: &mut Input, from: T, to: T| {
        input.stats((from, to), cx.call_position()).map(|stats| stats.max)
    });
    engine.register_fn("edges", |cx: Cx<'_>, input: &mut Input, from: T, to: T, level: FLOAT| {
        input.edges((from, to), level, cx.call_position())
    });
    engine.register_fn("edges", |cx: Cx<'_>, input: &mut Input, from: T, to: T, level: INT| {
        input.edges((from, to), level as FLOAT, cx.call_position())
    });
    engine.register_fn("edges", |cx: Cx<'_>, input: &mut Input, from: T, to: T, level: DynQuantity| {
        input.edges_of((from, to), &level, cx.call_position())
    });
    let making = made.clone();
    engine.register_fn("track", move |cx: Cx<'_>, name: ImmutableString, unit: ImmutableString| {
        let data = MadeData::Series { unit: unit.to_string(), points: Vec::new(), spread: Vec::new() };
        track(&making, &name, data, cx.call_position())
    });
    let making = made.clone();
    engine.register_fn("track", move |cx: Cx<'_>, name: ImmutableString| {
        track(&making, &name, MadeData::Items(Vec::new()), cx.call_position())
    });
    // a count of something is a value like any other
    engine.register_fn("put", |cx: Cx<'_>, track: &mut Track, at: T, value: INT| {
        track.put(at, value as FLOAT, cx.call_position())
    });
    engine.register_fn("put", |cx: Cx<'_>, track: &mut Track, at: T, value: FLOAT| track.put(at, value, cx.call_position()));
    engine.register_fn("average", |cx: Cx<'_>, track: &mut Track, input: Input, from: T, to: T| {
        track.average(&input, (from, to), cx.call_position())
    });
    engine.register_fn("item", |cx: Cx<'_>, track: &mut Track, from: T, to: T, title: ImmutableString, values: Map| {
        track.item((from, to), (&title, &values), cx.call_position())
    });
}
