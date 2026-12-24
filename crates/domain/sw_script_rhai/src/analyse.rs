//! An analysis (SCR-4): `fn analyse(input, settings)` reads a series over whole spans and makes tracks.

use crate::bytes;
use crate::engine::{Failed, compile, engine, fail, fault, limit_values};
use crate::item::item;
use crate::memory::{Memory, compile_watched};
use crate::meter::Meter;
use crate::value::{from_script, number_in, to_script};
use rhai::grain::Vm;
use rhai::{Array, Dynamic, Engine, EvalAltResult, FLOAT, INT, ImmutableString, Map, NativeCallContext, Position, Scope};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_api_types::SessionTime;
use sw_items::script::{FieldValueOwned, ScriptFieldOwned, ScriptItemOwned};
use sw_script::analysis::{MADE_MAX, Spend, TRACKS_MAX, UNIT_MAX};
use sw_script::{Fault, FaultKind, Go, Limits, MadeData, MadeTrack, Samples, Stats, Steps, Value};
use ww_quantity::DynQuantity;
use ww_si::Count;
use ww_si::units::Byte;

/// The function an analysis has.
pub const ANALYSE: &str = "analyse";
/// The function that names its settings and what each is unless another is given; an analysis may have none.
const SETTINGS: &str = "settings";

/// Entries of the map that tells one crossing: `at` and `rising`.
const EDGE_ENTRIES: usize = 2;
/// Bytes of one value of a series on a made track. A list that grows keeps as much free again.
const POINT: Count<Byte, u64> = Count::new(2 * size_of::<(SessionTime, f64)>() as u64);
/// Bytes of one item on a made track beside what it holds, with as much kept free.
const ITEM: Count<Byte, u64> = Count::new(2 * size_of::<((SessionTime, SessionTime), ScriptItemOwned)>() as u64);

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
struct Making {
    tracks: Mutex<Vec<MadeTrack>>,
    /// Counts them with the variables of the script.
    memory: Arc<Memory>,
}

type Made = Arc<Making>;

/// One of them, as the script holds it.
#[derive(Clone)]
struct Track {
    made: Made,
    // spirit-level: allow(exact-units-plain-number) a place in the Vec of `made`, used for nothing else
    index: usize,
}

fn locked(made: &Made) -> MutexGuard<'_, Vec<MadeTrack>> {
    made.tracks.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Counts `bytes` more on the tracks of `made`, before they are kept; an error ends the script, and it cannot catch that.
fn hold(made: &Made, bytes: Count<Byte, u64>, at: Position) -> Result<(), Failed> {
    if made.memory.hold(bytes) {
        Ok(())
    } else {
        Err(EvalAltResult::ErrorTerminated(Dynamic::UNIT, at).into())
    }
}

/// The bytes `item` takes on a track.
fn item_bytes(item: &ScriptItemOwned) -> Count<Byte, u64> {
    let field = |field: &ScriptFieldOwned| {
        let text = match &field.value {
            FieldValueOwned::Flag(_) | FieldValueOwned::Unknown(_) => 0,
            FieldValueOwned::Integer { unit, .. } | FieldValueOwned::Number { unit, .. } => unit.len(),
            FieldValueOwned::Text(text) => text.len(),
        };
        size_of::<ScriptFieldOwned>() + field.name.len() + text
    };
    let held = item.title.len() + item.bytes.len() + item.values.iter().map(field).sum::<usize>();
    Count::new(ITEM.get() + held as u64)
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
    let meter = Meter::install(&mut engine, limits.steps_max, Box::new(move |_| go()));
    bytes::register(&mut engine, &meter);
    let (program, memory, looks) = compile_watched(&mut engine, text, &limits, &meter)?;
    let made = Arc::new(Making { tracks: Mutex::default(), memory });
    register(&mut engine, &made);
    let input = Input {
        samples: samples.clone(),
        meter: meter.clone(),
        edges_max: limits.map_max.get() as usize / EDGE_ENTRIES,
    };
    let arguments = (Dynamic::from(input), to_script(settings.clone()));
    let mut vm = Vm::new(&engine);
    let ran = vm.call_fn::<Dynamic>(&mut Scope::new(), &program, ANALYSE, arguments);
    ran.map(|_| ()).map_err(|error| looks.fault(fault(error, &meter)))?;
    let mut tracks = std::mem::take(&mut *locked(&made));
    for track in &mut tracks {
        match &mut track.data {
            MadeData::Series { points, .. } => points.sort_by_key(|(at, _)| at.raw()),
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
    let meter = Meter::install(&mut engine, limits.of_settings().steps_max, Box::new(move |_| go()));
    let (ast, _) = compile(&engine, text)?;
    if !ast.iter_functions().any(|function| function.name == SETTINGS && function.params.is_empty()) {
        return Ok(Value::Unit);
    }
    let (program, _, looks) = compile_watched(&mut engine, text, limits, &meter)?;
    // only now: the rest of the text may hold a larger table
    limit_values(&mut engine, &limits.of_settings());
    let mut vm = Vm::new(&engine);
    let ran = vm.call_fn::<Dynamic>(&mut Scope::new(), &program, SETTINGS, ());
    let given = ran.map_err(|error| looks.fault(fault(error, &meter)))?;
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

/// The track `name`; the first call of a name makes it, a series when it has a unit.
fn track(made: &Made, name: &str, data: MadeData, at: Position) -> Result<Track, Failed> {
    let mut tracks = locked(made);
    let index = match tracks.iter().position(|track| track.name == name) {
        Some(index) => index,
        None if tracks.len() >= TRACKS_MAX => return Err(fail(format!("an analysis makes at most {TRACKS_MAX} tracks"), at)),
        None => {
            if matches!(&data, MadeData::Series { unit, .. } if unit.len() > UNIT_MAX) {
                return Err(fail(format!("the symbol of a unit has at most {UNIT_MAX} bytes"), at));
            }
            let unit = if let MadeData::Series { unit, .. } = &data { unit.len() } else { 0 };
            hold(made, Count::new((name.len() + unit) as u64), at)?;
            tracks.push(MadeTrack { name: name.to_owned(), data });
            tracks.len() - 1
        }
    };
    Ok(Track { made: made.clone(), index })
}

impl Track {
    /// Lets `add` put one more on the track, which takes `bytes`; an error where it is full.
    fn add(
        &self,
        bytes: Count<Byte, u64>,
        at: Position,
        add: impl FnOnce(&mut MadeData) -> Result<(), &'static str>,
    ) -> Result<(), Failed> {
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
        hold(&self.made, bytes, at)?;
        add(&mut track.data).map_err(|why| fail(why, at))
    }

    fn put(&self, time: SessionTime, value: f64, at: Position) -> Result<(), Failed> {
        self.add(POINT, at, |data| match data {
            MadeData::Series { points, .. } => {
                points.push((time, value));
                Ok(())
            }
            MadeData::Items(_) => Err("this track holds items: give it a unit for values"),
        })
    }

    fn item(&self, (from, to): (SessionTime, SessionTime), (title, values): (&str, &Map), at: Position) -> Result<(), Failed> {
        let item = item(title, values).map_err(|why| fail(why, at))?;
        let to = if to.raw() < from.raw() { from } else { to };
        self.add(item_bytes(&item), at, |data| match data {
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
    #[expect(clippy::cast_precision_loss, reason = "a level written without a point, far below 2^53")]
    engine.register_fn("edges", |cx: Cx<'_>, input: &mut Input, from: T, to: T, level: INT| {
        input.edges((from, to), level as FLOAT, cx.call_position())
    });
    engine.register_fn("edges", |cx: Cx<'_>, input: &mut Input, from: T, to: T, level: DynQuantity| {
        input.edges_of((from, to), &level, cx.call_position())
    });
    let making = made.clone();
    engine.register_fn("track", move |cx: Cx<'_>, name: ImmutableString, unit: ImmutableString| {
        let data = MadeData::Series { unit: unit.to_string(), points: Vec::new() };
        track(&making, &name, data, cx.call_position())
    });
    let making = made.clone();
    engine.register_fn("track", move |cx: Cx<'_>, name: ImmutableString| {
        track(&making, &name, MadeData::Items(Vec::new()), cx.call_position())
    });
    // a count of something is a value like any other
    #[expect(clippy::cast_precision_loss, reason = "a value of a series is a float")]
    engine.register_fn("put", |cx: Cx<'_>, track: &mut Track, at: T, value: INT| {
        track.put(at, value as FLOAT, cx.call_position())
    });
    engine.register_fn("put", |cx: Cx<'_>, track: &mut Track, at: T, value: FLOAT| track.put(at, value, cx.call_position()));
    engine.register_fn("item", |cx: Cx<'_>, track: &mut Track, from: T, to: T, title: ImmutableString, values: Map| {
        track.item((from, to), (&title, &values), cx.call_position())
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_si::Nanos;

    #[test]
    fn a_full_track_keeps_no_value_it_refuses() {
        let limits = Limits::default();
        let mut engine = engine(&limits);
        let meter = Meter::install(&mut engine, limits.steps_max, Box::new(|_| Go::On));
        let (_, memory, _) = compile_watched(&mut engine, "", &limits, &meter).expect("an empty text");
        let start = SessionTime::new(Nanos::new(0));
        let points = vec![(start, 0.0); MADE_MAX];
        let full = MadeTrack {
            name: "t".to_owned(),
            data: MadeData::Series { unit: String::new(), points },
        };
        let made = Arc::new(Making { tracks: Mutex::new(vec![full]), memory });
        let track = Track { made: made.clone(), index: 0 };
        drop(track.put(start, 1.0, Position::NONE).expect_err("it is full"));
        assert!(
            matches!(&locked(&made)[0].data, MadeData::Series { points, .. } if points.len() == MADE_MAX),
            "a script that catches the error adds nothing"
        );
    }
}
