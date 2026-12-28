//! The functions that make data in blocks, from [sw_script::signals].
//!
//! What goes on from call to call (`random`, `noise`, `pulse_width`, `low_pass`) is a value with a `next`; copies of it go
//! on together, as those of a stream do.

use crate::bytes::Cost;
use crate::engine::{Failed, Meter, fail};
use crate::value::span;
use rhai::{Array, Blob, Dynamic, Engine, FLOAT, INT, Map, NativeCallContext, Position};
use std::sync::{Arc, Mutex, PoisonError};
use sw_api_types::SessionTime;
use sw_script::signals::{self, LowPass, Noise, Picture, PulseWidth, Random, SignalError};
use ww_quantity::DynQuantity;
use ww_si::Count;
use ww_si::units::Byte;

/// The context of a call.
type Cx<'a> = NativeCallContext<'a>;

/// Bytes a value holds beside its lists.
const HELD: u64 = 128;

/// What goes on from call to call, in every copy a script makes of it.
struct Going<T>(Arc<Mutex<T>>);

impl<T> Clone for Going<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Going<T> {
    fn new(of: T) -> Self {
        Self(Arc::new(Mutex::new(of)))
    }

    fn with<R>(&self, work: impl FnOnce(&mut T) -> R) -> R {
        work(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// The bytes `value` holds when it is one of these.
pub fn held(value: &Dynamic) -> Option<Count<Byte, u64>> {
    let of = |lists: usize| Count::new(HELD + lists as u64);
    if let Some(noise) = value.read_lock::<Going<Noise>>() {
        return Some(of(noise.with(|noise| noise.held())));
    }
    if let Some(picture) = value.read_lock::<Arc<Picture>>() {
        return Some(of(picture.held()));
    }
    let is_small = value.is::<Going<Random>>() || value.is::<Going<PulseWidth>>() || value.is::<Going<LowPass>>();
    is_small.then(|| of(0))
}

/// Gives `engine` the functions. Their work counts as steps of `meter`.
pub fn register(engine: &mut Engine, meter: &Arc<Meter>) {
    engine
        .register_type_with_name::<Going<Random>>("random")
        .register_type_with_name::<Going<Noise>>("noise")
        .register_type_with_name::<Going<PulseWidth>>("pulse_width")
        .register_type_with_name::<Going<LowPass>>("low_pass")
        .register_type_with_name::<Arc<Picture>>("picture");
    let cost = Cost::new(meter);
    randoms(engine, &cost);
    noises(engine, &cost);
    noise_of_a_picture(engine, &cost);
    times(engine, &cost);
    pictures(engine, &cost);
    paths(engine, &cost);
    lists(engine, &cost);
    levels(engine, &cost);
}

/// `error` of a function called at `at`: the script may catch it.
fn failed(error: &SignalError, at: Position) -> Failed {
    fail(error.to_string(), at)
}

/// The number `value` is, whole or not.
fn number(value: &Dynamic, at: Position) -> Result<f64, Failed> {
    #[expect(clippy::cast_precision_loss, reason = "a whole number a script puts among numbers with a point")]
    let whole = |whole: INT| whole as f64;
    let number = value.as_float().or_else(|_| value.as_int().map(whole));
    number.map_err(|found| fail(format!("a list of numbers, not of {found}"), at))
}

/// The numbers of `list`, paid for as they are read.
fn numbers(list: &Array, cost: &Cost, at: Position) -> Result<Vec<f64>, Failed> {
    cost.steps(signals::length_work(list.len()), at)?;
    list.iter().map(|value| number(value, at)).collect()
}

/// `numbers` as a list, paid for as it is made.
fn listed(numbers: Vec<f64>, cost: &Cost, at: Position) -> Result<Array, Failed> {
    cost.steps(signals::length_work(numbers.len()), at)?;
    Ok(numbers.into_iter().map(Dynamic::from_float).collect())
}

/// `random(seed)`: its next number, and its next many.
fn randoms(engine: &mut Engine, cost: &Cost) {
    engine.register_fn("random", |seed: INT| Going::new(Random::new(seed)));
    engine.register_fn("next", |random: &mut Going<Random>| random.with(Random::number));
    let cost = cost.clone();
    engine.register_fn("next", move |cx: Cx<'_>, random: &mut Going<Random>, count: INT| -> Result<Array, Failed> {
        let at = cx.call_position();
        let numbers = random.with(|random| random.numbers(Count::new(count))).map_err(|error| failed(&error, at))?;
        listed(numbers, &cost, at)
    });
}

/// `noise(seed, points, hop)` and its next block.
fn noises(engine: &mut Engine, cost: &Cost) {
    let paying = cost.clone();
    engine.register_fn("noise", move |cx: Cx<'_>, seed: INT, points: INT, hop: INT| -> Result<Going<Noise>, Failed> {
        let at = cx.call_position();
        let noise = Noise::new(seed, points, hop).map_err(|error| failed(&error, at))?;
        paying.steps(noise.work().map_err(|error| failed(&error, at))?, at)?;
        Ok(Going::new(noise))
    });
    let cost = cost.clone();
    engine.register_fn("next", move |cx: Cx<'_>, noise: &mut Going<Noise>, amplitudes: Array| -> Result<Array, Failed> {
        let at = cx.call_position();
        let amplitudes = numbers(&amplitudes, &cost, at)?;
        let block = noise.with(|noise| {
            cost.steps(noise.work().map_err(|error| failed(&error, at))?, at)?;
            noise.block(&amplitudes).map_err(|error| failed(&error, at))
        })?;
        listed(block, &cost, at)
    });
}

/// `next_column(picture, column, low, loud, quiet)` of a noise.
fn noise_of_a_picture(engine: &mut Engine, cost: &Cost) {
    type Drawn = Arc<Picture>;
    let cost = cost.clone();
    engine.register_fn(
        "next_column",
        move |cx: Cx<'_>, noise: &mut Going<Noise>, picture: Drawn, column: INT, low: INT, loud: FLOAT, quiet: FLOAT| {
            let at = cx.call_position();
            let block = noise.with(|noise| {
                cost.steps(noise.work().map_err(|error| failed(&error, at))?, at)?;
                let block = noise.column((&picture, column), low, (loud, quiet));
                block.map_err(|error| failed(&error, at))
            })?;
            listed(block, &cost, at)
        },
    );
}

/// `evenly(from, apart, count)`: times of the session.
fn times(engine: &mut Engine, cost: &Cost) {
    let cost = cost.clone();
    engine.register_fn(
        "evenly",
        move |cx: Cx<'_>, from: SessionTime, apart: DynQuantity, count: INT| -> Result<Array, Failed> {
            let at = cx.call_position();
            let apart = span(&apart).map_err(|why| fail(why, at))?;
            let times = signals::evenly(from, apart, Count::new(count)).map_err(|error| failed(&error, at))?;
            cost.steps(signals::length_work(times.len()), at)?;
            Ok(times.into_iter().map(Dynamic::from).collect())
        },
    );
}

/// `fill_outline(rings, columns, rows)` and the cells of a column.
fn pictures(engine: &mut Engine, cost: &Cost) {
    let paying = cost.clone();
    engine.register_fn(
        "fill_outline",
        move |cx: Cx<'_>, rings: Array, columns: INT, rows: INT| -> Result<Arc<Picture>, Failed> {
            let at = cx.call_position();
            let ring = |ring: &Dynamic| {
                let ring = ring.read_lock::<Array>().ok_or_else(|| fail("an outline is a list of rings", at))?;
                numbers(&ring, &paying, at)
            };
            let rings = rings.iter().map(ring).collect::<Result<Vec<_>, _>>()?;
            let points = rings.iter().map(Vec::len).sum::<usize>() / 2;
            paying.steps(Picture::work((columns, rows), points).map_err(|error| failed(&error, at))?, at)?;
            Picture::of_outline(&rings, (columns, rows)).map(Arc::new).map_err(|error| failed(&error, at))
        },
    );
    let cost = cost.clone();
    engine.register_fn("cells", move |cx: Cx<'_>, picture: &mut Arc<Picture>, column: INT| -> Result<Array, Failed> {
        let at = cx.call_position();
        listed(picture.cells(column).map_err(|error| failed(&error, at))?, &cost, at)
    });
}

/// `nearest_points` and `points_along`, of lists of points.
fn paths(engine: &mut Engine, cost: &Cost) {
    let paying = cost.clone();
    engine.register_fn("nearest_points", move |cx: Cx<'_>, a: Array, b: Array| -> Result<Array, Failed> {
        let at = cx.call_position();
        let (a, b) = (numbers(&a, &paying, at)?, numbers(&b, &paying, at)?);
        let work = signals::pairs_work(a.len() / 2, b.len() / 2).map_err(|error| failed(&error, at))?;
        paying.steps(work, at)?;
        let (of_a, of_b) = signals::nearest_points(&a, &b).map_err(|error| failed(&error, at))?;
        let place = |place: usize| Dynamic::from_int(INT::try_from(place).unwrap_or(INT::MAX));
        Ok(vec![place(of_a), place(of_b)])
    });
    let paying = cost.clone();
    engine.register_fn("points_along", move |cx: Cx<'_>, path: Array, count: INT| -> Result<Map, Failed> {
        let at = cx.call_position();
        let along = signals::points_along(&numbers(&path, &paying, at)?, Count::new(count)).map_err(|error| failed(&error, at))?;
        let of = |axis: usize| listed(along.iter().map(|point| point[axis]).collect(), &paying, at);
        Ok(Map::from([("x".into(), of(0)?.into()), ("y".into(), of(1)?.into())]))
    });
}

/// `straight_between` and `scaled`, of lists of numbers.
fn lists(engine: &mut Engine, cost: &Cost) {
    let paying = cost.clone();
    engine.register_fn("straight_between", move |cx: Cx<'_>, list: Array, steps: INT| -> Result<Array, Failed> {
        let at = cx.call_position();
        let between = signals::straight_between(&numbers(&list, &paying, at)?, steps).map_err(|error| failed(&error, at))?;
        listed(between, &paying, at)
    });
    let cost = cost.clone();
    engine.register_fn("scaled", move |cx: Cx<'_>, list: Array, factor: FLOAT, offset: FLOAT| -> Result<Array, Failed> {
        let at = cx.call_position();
        listed(signals::scaled(&numbers(&list, &cost, at)?, (factor, offset)), &cost, at)
    });
}

/// `pulse_width(period)`, `low_pass(cutoff, rate, held)` and their next blocks.
fn levels(engine: &mut Engine, cost: &Cost) {
    engine.register_fn("pulse_width", |cx: Cx<'_>, period: INT| -> Result<Going<PulseWidth>, Failed> {
        PulseWidth::new(Count::new(period))
            .map(Going::new)
            .map_err(|error| failed(&error, cx.call_position()))
    });
    let paying = cost.clone();
    engine.register_fn("next", move |cx: Cx<'_>, output: &mut Going<PulseWidth>, duties: Array| -> Result<Blob, Failed> {
        let at = cx.call_position();
        let duties = numbers(&duties, &paying, at)?;
        let levels = output.with(|output| output.levels(&duties)).map_err(|error| failed(&error, at))?;
        paying.steps(signals::length_work(levels.len()), at)?;
        Ok(levels)
    });
    engine.register_fn(
        "low_pass",
        |cx: Cx<'_>, cutoff: FLOAT, rate: FLOAT, held: FLOAT| -> Result<Going<LowPass>, Failed> {
            LowPass::new((cutoff, rate), held)
                .map(Going::new)
                .map_err(|error| failed(&error, cx.call_position()))
        },
    );
    let paying = cost.clone();
    engine.register_fn(
        "next",
        move |cx: Cx<'_>, filter: &mut Going<LowPass>, levels: Blob, every: INT, first: INT| -> Result<Array, Failed> {
            let at = cx.call_position();
            paying.steps(signals::length_work(levels.len()), at)?;
            let samples = levels.into_iter().map(f64::from);
            let given = filter.with(|filter| filter.filtered(samples, (every, first))).map_err(|error| failed(&error, at))?;
            listed(given, &paying, at)
        },
    );
    let cost = cost.clone();
    engine.register_fn(
        "next",
        move |cx: Cx<'_>, filter: &mut Going<LowPass>, samples: Array, every: INT, first: INT| -> Result<Array, Failed> {
            let at = cx.call_position();
            let samples = numbers(&samples, &cost, at)?.into_iter();
            let given = filter.with(|filter| filter.filtered(samples, (every, first))).map_err(|error| failed(&error, at))?;
            listed(given, &cost, at)
        },
    );
}
