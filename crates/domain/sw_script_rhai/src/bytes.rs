//! The functions over runs of bytes and texts, from [sw_script::bytes].
//!
//! `rest.take_lines()`, `rest.take(n)` and `rest.take_until(byte)` change the buffer in place. Rhai gives a function
//! called as `take_lines(this.rest)` a copy, so that form is an error. It calls both forms alike, and only its hook for
//! a missing function tells them apart. So the registered functions refuse, and the hook does what a method asks.

use crate::engine::{Failed, Meter, fail};
use rhai::{Blob, Dynamic, Engine, EvalAltResult, FLOAT, INT, Map, Module, NativeCallContext, Position};
use std::any::TypeId;
use std::sync::{Arc, Mutex, PoisonError};
use sw_script::Steps;
use sw_script::bytes::{self, BytesError, Crc};

/// The context of a call.
type Cx<'a> = NativeCallContext<'a>;

/// The functions that change their buffer, each with what it takes beside it.
const CUTS: [(&str, bool); 3] = [("take_lines", false), ("take", true), ("take_until", true)];

/// How much work one step of the machine stands for.
#[derive(Clone, Copy)]
enum Work {
    /// Each byte is looked at, or written as text.
    Read,
    /// The bytes are only moved.
    Move,
    /// Each byte goes bit by bit through a CRC.
    Bits,
}

impl Work {
    /// How many bytes make one step.
    const fn share(self) -> usize {
        match self {
            Self::Read => 8,
            Self::Move => 64,
            Self::Bits => 1,
        }
    }
}

/// Counts the work of the functions as steps of the script.
#[derive(Clone)]
pub struct Cost(Arc<Meter>);

impl Cost {
    /// Counts on `meter`.
    pub fn new(meter: &Arc<Meter>) -> Self {
        Self(meter.clone())
    }

    /// Counts `steps`; an error ends the script, and it cannot catch that.
    pub fn steps(&self, steps: Steps, at: Position) -> Result<(), Failed> {
        if self.0.spend(steps) {
            Ok(())
        } else {
            Err(EvalAltResult::ErrorTerminated(().into(), at).into())
        }
    }

    /// Counts work over `length` bytes; an error ends the script, and it cannot catch that. Work that looks at each byte
    /// once may be counted after it: a run of bytes has a limit.
    fn pay(&self, work: Work, length: usize, at: Position) -> Result<(), Failed> {
        self.steps(Steps::new(u64::try_from(length.div_ceil(work.share())).unwrap_or(u64::MAX)), at)
    }
}

/// Gives `engine` the functions over bytes. Their work counts as steps of `meter`.
pub fn register(engine: &mut Engine, meter: &Arc<Meter>) {
    let cost = Cost::new(meter);
    integers_of_a_loop(engine);
    cuts(engine, &cost);
    finds(engine, &cost);
    numbers(engine);
    checksums(engine, &cost);
    any_crc(engine, &cost);
    frames(engine, &cost);
    texts(engine, &cost);
}

/// `error` of a function called at `at`: the script may catch it.
fn failed(error: &BytesError, at: Position) -> Failed {
    fail(error.to_string(), at)
}

/// Lets `for byte in data` give integers. Rhai's own loop gives a type that equals no integer.
fn integers_of_a_loop(engine: &mut Engine) {
    let mut module = Module::new();
    module.set_iter(TypeId::of::<Blob>(), |data| {
        Box::new(data.cast::<Blob>().into_iter().map(|byte| Dynamic::from(INT::from(byte))))
    });
    engine.register_global_module(module.into());
}

/// The functions that cut the front off a buffer.
fn cuts(engine: &mut Engine, cost: &Cost) {
    // where the script called: the hook is not told
    let called = Arc::new(Mutex::new(Position::NONE));
    for (name, has_argument) in CUTS {
        let mut types = vec![TypeId::of::<Blob>()];
        if has_argument {
            types.push(TypeId::of::<INT>());
        }
        let calling = called.clone();
        engine.register_raw_fn(name, types, move |cx: Cx<'_>, _: &mut [&mut Dynamic]| -> Result<Dynamic, Failed> {
            let at = cx.call_position();
            *calling.lock().unwrap_or_else(PoisonError::into_inner) = at;
            let argument = if has_argument { ".." } else { "" };
            Err(fail(format!("`{name}` changes its buffer, so call it as `rest.{name}({argument})`"), at))
        });
    }
    let cost = cost.clone();
    #[expect(deprecated, reason = "Rhai marks this hook as one that may change; its version is pinned")]
    engine.on_missing_function(move |name, args, is_method, cx| {
        let is_cut = CUTS.iter().any(|(cut, has_argument)| *cut == name && args.len() == 1 + usize::from(*has_argument));
        if !is_method || !is_cut {
            return Ok(None);
        }
        let at = *called.lock().unwrap_or_else(PoisonError::into_inner);
        cut(name, args, cx.engine(), &cost, at)
    });
}

/// Does the cut `name` in the buffer that `args` start with; `None` when they are not what it takes.
fn cut(name: &str, args: &mut [&mut Dynamic], engine: &Engine, cost: &Cost, at: Position) -> Result<Option<Dynamic>, Failed> {
    let Some((buffer, others)) = args.split_first_mut() else {
        return Ok(None);
    };
    let argument = others.first().map(|argument| argument.as_int());
    let (true, Ok(argument)) = (buffer.is_blob(), argument.unwrap_or(Ok(0))) else {
        return Ok(None);
    };
    if buffer.is_read_only() {
        return Err(EvalAltResult::ErrorNonPureMethodCallOnConstant(name.to_owned(), at).into());
    }
    let Some(mut rest) = buffer.write_lock::<Blob>() else {
        return Ok(None);
    };
    let length = rest.len();
    cost.pay(if name == "take_lines" { Work::Read } else { Work::Move }, length, at)?;
    let given = |data: Option<Blob>| data.map_or(Dynamic::UNIT, Dynamic::from_blob);
    let taken = match name {
        "take_lines" => {
            // the machine measures no answer of its hook, so the limits are kept here
            let lines = bytes::take_lines(&mut rest, limit(engine.max_array_size()), limit(engine.max_string_size()));
            lines.map(|lines| Dynamic::from_array(lines.into_iter().map(Into::into).collect()))
        }
        "take" => bytes::take(&mut rest, argument).map(given),
        _ => match bytes::byte(argument) {
            Ok(last) => {
                let front = bytes::take_until(&mut rest, last);
                // it looked no further than the byte it found
                cost.pay(Work::Read, front.as_ref().map_or(length, Vec::len), at)?;
                Ok(given(front))
            }
            Err(error) => Err(error),
        },
    };
    taken.map(Some).map_err(|error| failed(&error, at))
}

/// A limit of the engine, where 0 means none.
fn limit(of_engine: usize) -> usize {
    if of_engine == 0 { usize::MAX } else { of_engine }
}

/// `find`, for bytes, a text and one byte, with and without a start.
fn finds(engine: &mut Engine, cost: &Cost) {
    let paying = cost.clone();
    let find = move |data: &[u8], wanted: &[u8], from: INT, at: Position| -> Result<INT, Failed> {
        let found = bytes::find(data, wanted, from).map_err(|error| failed(&error, at))?;
        let start = usize::try_from(from).unwrap_or(usize::MAX);
        let looked_at = match found {
            Some(place) => place.saturating_sub(start).saturating_add(wanted.len()),
            None => data.len().saturating_sub(start),
        };
        paying.pay(Work::Read, looked_at.saturating_add(wanted.len()), at)?;
        Ok(found.and_then(|place| INT::try_from(place).ok()).unwrap_or(-1))
    };
    let one = |byte: INT, at: Position| bytes::byte(byte).map(|byte| [byte]).map_err(|error| failed(&error, at));

    let look = find.clone();
    engine.register_fn("find", move |cx: Cx<'_>, data: &mut Blob, wanted: Blob| look(data, &wanted, 0, cx.call_position()));
    let look = find.clone();
    engine.register_fn("find", move |cx: Cx<'_>, data: &mut Blob, wanted: Blob, from: INT| {
        look(data, &wanted, from, cx.call_position())
    });
    let look = find.clone();
    engine.register_fn("find", move |cx: Cx<'_>, data: &mut Blob, wanted: &str| {
        look(data, wanted.as_bytes(), 0, cx.call_position())
    });
    let look = find.clone();
    engine.register_fn("find", move |cx: Cx<'_>, data: &mut Blob, wanted: &str, from: INT| {
        look(data, wanted.as_bytes(), from, cx.call_position())
    });
    let look = find.clone();
    engine.register_fn("find", move |cx: Cx<'_>, data: &mut Blob, byte: INT| {
        let at = cx.call_position();
        look(data, &one(byte, at)?, 0, at)
    });
    engine.register_fn("find", move |cx: Cx<'_>, data: &mut Blob, byte: INT, from: INT| {
        let at = cx.call_position();
        find(data, &one(byte, at)?, from, at)
    });
}

/// Registers functions that read a `$from` at a place with `$read` and give it as a `$to`.
macro_rules! number {
    ($engine:ident, $($name:literal: $from:ty, $read:ident => $to:ty;)*) => {$(
        $engine.register_fn($name, |cx: Cx<'_>, data: &mut Blob, at: INT| -> Result<$to, Failed> {
            let held = bytes::array(data, at).map_err(|error| failed(&error, cx.call_position()))?;
            Ok(<$to>::from(<$from>::$read(held)))
        });
    )*};
}

/// The numbers at a place. There is no `u64`: a script's integer has a sign.
fn numbers(engine: &mut Engine) {
    number! { engine,
        "u8": u8, from_le_bytes => INT;
        "i8": i8, from_le_bytes => INT;
        "u16_le": u16, from_le_bytes => INT;
        "u16_be": u16, from_be_bytes => INT;
        "i16_le": i16, from_le_bytes => INT;
        "i16_be": i16, from_be_bytes => INT;
        "u32_le": u32, from_le_bytes => INT;
        "u32_be": u32, from_be_bytes => INT;
        "i32_le": i32, from_le_bytes => INT;
        "i32_be": i32, from_be_bytes => INT;
        "i64_le": i64, from_le_bytes => INT;
        "i64_be": i64, from_be_bytes => INT;
        "f32_le": f32, from_le_bytes => FLOAT;
        "f32_be": f32, from_be_bytes => FLOAT;
        "f64_le": f64, from_le_bytes => FLOAT;
        "f64_be": f64, from_be_bytes => FLOAT;
    }
    engine.register_fn("bits", |cx: Cx<'_>, data: &mut Blob, at: INT, from: INT, width: INT| {
        bytes::field(data, at, from, width).map_err(|error| failed(&error, cx.call_position()))
    });
}

/// Registers `name` over bytes and over the bytes of a text.
fn over_both<T: Clone + Send + Sync + 'static>(
    engine: &mut Engine,
    cost: &Cost,
    name: &str,
    function: impl Fn(&[u8]) -> T + Clone + Send + Sync + 'static,
) {
    let (paying, over) = (cost.clone(), function.clone());
    engine.register_fn(name, move |cx: Cx<'_>, data: &mut Blob| -> Result<T, Failed> {
        paying.pay(Work::Read, data.len(), cx.call_position())?;
        Ok(over(data))
    });
    let paying = cost.clone();
    engine.register_fn(name, move |cx: Cx<'_>, text: &str| -> Result<T, Failed> {
        paying.pay(Work::Read, text.len(), cx.call_position())?;
        Ok(function(text.as_bytes()))
    });
}

/// The checksums that have a name.
fn checksums(engine: &mut Engine, cost: &Cost) {
    over_both(engine, cost, "xor", |data| INT::from(bytes::xor(data)));
    over_both(engine, cost, "sum8", |data| INT::from(bytes::sum8(data)));
    over_both(engine, cost, "crc8", |data| INT::from(bytes::crc8(data)));
    over_both(engine, cost, "crc16_modbus", |data| INT::from(bytes::crc16_modbus(data)));
    over_both(engine, cost, "crc16_ccitt", |data| INT::from(bytes::crc16_ccitt(data)));
    over_both(engine, cost, "crc32", |data| INT::from(bytes::crc32(data)));
}

/// `crc(data, #{ width, poly, init, reflect, xor_out })`.
fn any_crc(engine: &mut Engine, cost: &Cost) {
    let paying = cost.clone();
    engine.register_fn("crc", move |cx: Cx<'_>, data: &mut Blob, shape: Map| -> Result<INT, Failed> {
        paying.pay(Work::Bits, data.len(), cx.call_position())?;
        Ok(crc_of(&shape, cx.call_position())?.checksum(data).into())
    });
    let paying = cost.clone();
    engine.register_fn("crc", move |cx: Cx<'_>, text: &str, shape: Map| -> Result<INT, Failed> {
        paying.pay(Work::Bits, text.len(), cx.call_position())?;
        Ok(crc_of(&shape, cx.call_position())?.checksum(text.as_bytes()).into())
    });
}

/// The CRC that `shape` describes: `width` and `poly` are needed, the others are 0 and `false` when left out.
fn crc_of(shape: &Map, at: Position) -> Result<Crc, Failed> {
    const NAMES: [&str; 5] = ["width", "poly", "init", "reflect", "xor_out"];
    if shape.keys().any(|key| !NAMES.contains(&key.as_str())) {
        return Err(fail(format!("a CRC has only {}", NAMES.join(", ")), at));
    }
    let number = |name: &str, default: Option<INT>| match shape.get(name) {
        Some(value) => value.as_int().map_err(|found| fail(format!("`{name}` of a CRC is an integer, not {found}"), at)),
        None => default.ok_or_else(|| fail(format!("a CRC needs its `{name}`"), at)),
    };
    let reflect = shape.get("reflect").map_or(Ok(false), |value| {
        value
            .as_bool()
            .map_err(|found| fail(format!("`reflect` of a CRC is true or false, not {found}"), at))
    })?;
    let (width, poly) = (number("width", None)?, number("poly", None)?);
    Crc::new(width, poly, number("init", Some(0))?, reflect, number("xor_out", Some(0))?).map_err(|error| failed(&error, at))
}

/// The frames, whose data is `()` when they are broken.
fn frames(engine: &mut Engine, cost: &Cost) {
    let frames: [(&str, fn(&[u8]) -> Option<Blob>); 2] = [("cobs_decode", bytes::cobs_decode), ("slip_decode", bytes::slip_decode)];
    for (name, decode) in frames {
        let paying = cost.clone();
        engine.register_fn(name, move |cx: Cx<'_>, frame: &mut Blob| -> Result<Dynamic, Failed> {
            paying.pay(Work::Read, frame.len(), cx.call_position())?;
            Ok(decode(frame).map_or(Dynamic::UNIT, Dynamic::from_blob))
        });
    }
}

/// Bytes as text and back.
fn texts(engine: &mut Engine, cost: &Cost) {
    over_both(engine, cost, "hex", bytes::hex);
    over_both(engine, cost, "text", bytes::text);
    let paying = cost.clone();
    engine.register_fn("from_hex", move |cx: Cx<'_>, text: &str| -> Result<Blob, Failed> {
        let at = cx.call_position();
        paying.pay(Work::Read, text.len(), at)?;
        bytes::from_hex(text).map_err(|error| failed(&error, at))
    });
    // a command's answer may hold bytes or their hexadecimal text: a script reads both the same way
    let paying = cost.clone();
    engine.register_fn("from_hex", move |cx: Cx<'_>, data: Blob| -> Result<Blob, Failed> {
        paying.pay(Work::Move, data.len(), cx.call_position())?;
        Ok(data)
    });
}
