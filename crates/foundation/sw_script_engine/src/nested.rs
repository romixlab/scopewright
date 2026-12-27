//! Lists and maps told, compared and mapped without an end of the thread's stack or a panic of the language.
//!
//! Rhai's own versions go as deep as a value is nested, print what a closure captured even when it captured itself, and
//! put a shared value into the list `map` gives, where its size check panics. The functions here take their place.

use crate::engine::Failed;
use crate::limits::Limits;
use crate::sizes::{HeldBytes, Refused, size, value_max};
use rhai::{Array, Dynamic, Engine, EvalAltResult, FnPtr, INT, ImmutableString, Map, NativeCallContext, Position};
use ww_si::Count;
use ww_si::units::Byte;

/// Deepest nesting that is told, compared or given to a command.
pub const NESTED_MAX: u32 = 64;

type Cx<'a> = NativeCallContext<'a>;

/// Whether `value` is nested at most [NESTED_MAX] deep.
#[must_use]
pub fn is_shallow(value: &Dynamic) -> bool {
    is_within(value, NESTED_MAX)
}

fn is_within(value: &Dynamic, left: u32) -> bool {
    let within = |item: &Dynamic| left > 0 && is_within(item, left - 1);
    if let Some(list) = value.read_lock::<Array>() {
        return list.iter().all(within);
    }
    value.read_lock::<Map>().is_none_or(|map| map.values().all(within))
}

/// The error of a value too deep or too large: `what` of it.
fn too_large(what: &str) -> Failed {
    EvalAltResult::ErrorDataTooLarge(what.to_owned(), Position::NONE).into()
}

/// A text that stops growing at its limit.
struct Told {
    text: String,
    max: usize,
    is_cut: bool,
}

impl Told {
    fn new(max: Count<Byte, u32>) -> Self {
        Self { text: String::new(), max: max.get() as usize, is_cut: false }
    }

    fn add(&mut self, part: &str) {
        self.is_cut |= self.text.len() + part.len() > self.max;
        if !self.is_cut {
            self.text.push_str(part);
        }
    }

    /// Adds `value` as a script would write it.
    fn value(&mut self, cx: &Cx<'_>, value: &mut Dynamic, left: u32) {
        if self.is_cut {
            return;
        }
        if let Some(mut list) = value.write_lock::<Array>() {
            return self.list(cx, &mut list, left);
        }
        if let Some(mut map) = value.write_lock::<Map>() {
            return self.map(cx, &mut map, left);
        }
        if let Some(function) = value.read_lock::<FnPtr>() {
            return self.add(&function_name(&function));
        }
        let told = cx.call_native_fn_raw("to_debug", true, &mut [value]);
        match told.map(Dynamic::into_immutable_string) {
            Ok(Ok(told)) => self.add(&told),
            _ => self.add(value.type_name()),
        }
    }

    fn list(&mut self, cx: &Cx<'_>, list: &mut Array, left: u32) {
        if left == 0 {
            return self.add("[…]");
        }
        self.add("[");
        for (nth, item) in list.iter_mut().enumerate() {
            if self.is_cut {
                return;
            }
            self.add(if nth == 0 { "" } else { ", " });
            self.value(cx, item, left - 1);
        }
        self.add("]");
    }

    fn map(&mut self, cx: &Cx<'_>, map: &mut Map, left: u32) {
        if left == 0 {
            return self.add("#{…}");
        }
        self.add("#{");
        for (nth, (name, item)) in map.iter_mut().enumerate() {
            if self.is_cut {
                return;
            }
            self.add(if nth == 0 { "" } else { ", " });
            self.add(&format!("{name:?}: "));
            self.value(cx, item, left - 1);
        }
        self.add("}");
    }

    /// Adds `value` as JSON; what JSON has no form for is a text.
    fn json(&mut self, cx: &Cx<'_>, value: &mut Dynamic, left: u32) -> Result<(), Failed> {
        if left == 0 {
            return Err(too_large("Depth of a value"));
        }
        if self.is_cut {
            return Err(too_large("Length of string"));
        }
        if let Some(mut list) = value.write_lock::<Array>() {
            return self.json_list(cx, &mut list, left);
        }
        if let Some(mut map) = value.write_lock::<Map>() {
            return self.json_map(cx, &mut map, left);
        }
        self.json_plain(cx, value, left);
        Ok(())
    }

    fn json_list(&mut self, cx: &Cx<'_>, list: &mut Array, left: u32) -> Result<(), Failed> {
        self.add("[");
        for (nth, item) in list.iter_mut().enumerate() {
            self.add(if nth == 0 { "" } else { ", " });
            self.json(cx, item, left - 1)?;
        }
        self.add("]");
        Ok(())
    }

    fn json_map(&mut self, cx: &Cx<'_>, map: &mut Map, left: u32) -> Result<(), Failed> {
        self.add("{");
        for (nth, (name, item)) in map.iter_mut().enumerate() {
            self.add(if nth == 0 { "" } else { ", " });
            self.quoted(name);
            self.add(":");
            self.json(cx, item, left - 1)?;
        }
        self.add("}");
        Ok(())
    }

    /// Adds a `value` that holds no other.
    fn json_plain(&mut self, cx: &Cx<'_>, value: &mut Dynamic, left: u32) {
        if value.is_unit() {
            self.add("null");
        } else if let Some(text) = value.read_lock::<ImmutableString>() {
            self.quoted(&text);
        } else if value.is_bool() || value.is_int() || value.as_float().is_ok_and(f64::is_finite) {
            self.value(cx, value, left);
        } else {
            let mut told = Self { text: String::new(), max: self.max, is_cut: false };
            told.value(cx, value, left);
            self.quoted(&told.text);
        }
    }

    /// Adds `text` in quotes as JSON has them.
    fn quoted(&mut self, text: &str) {
        self.add("\"");
        for letter in text.chars() {
            if self.is_cut {
                return;
            }
            match letter {
                '"' => self.add("\\\""),
                '\\' => self.add("\\\\"),
                letter if letter.is_control() => self.add(&format!("\\u{:04x}", u32::from(letter))),
                letter => self.add(letter.encode_utf8(&mut [0; 4])),
            }
        }
        self.add("\"");
    }

    /// The text, with a mark at its end when it was cut.
    fn done(mut self) -> String {
        if self.is_cut {
            // the mark takes the place of what it needs
            let end = self.text.floor_char_boundary(self.max.saturating_sub('…'.len_utf8()));
            self.text.truncate(end);
            self.text.push('…');
        }
        self.text
    }
}

/// A function as a text: what it captured is left out, it may be the function itself.
fn function_name(function: &FnPtr) -> String {
    format!("Fn({})", function.fn_name())
}

/// Whether `a` equals `b`, nested at most `left` deep. Values of two types differ.
fn is_equal(cx: &Cx<'_>, a: &mut Dynamic, b: &mut Dynamic, left: u32) -> Result<bool, Failed> {
    if left == 0 {
        return Err(too_large("Depth of a value"));
    }
    if let Some(mut a) = a.write_lock::<Array>() {
        let Some(mut b) = b.write_lock::<Array>() else { return Ok(false) };
        return lists_equal(cx, &mut a, &mut b, left);
    }
    if let Some(mut a) = a.write_lock::<Map>() {
        let Some(mut b) = b.write_lock::<Map>() else { return Ok(false) };
        return maps_equal(cx, &mut a, &mut b, left);
    }
    let is_one_type = a.type_id() == b.type_id();
    match cx.call_native_fn_raw("==", true, &mut [a, b]) {
        Ok(same) => Ok(same.as_bool().unwrap_or(false)),
        Err(error) if matches!(*error, EvalAltResult::ErrorFunctionNotFound(..)) && !is_one_type => Ok(false),
        Err(error) => Err(error),
    }
}

fn lists_equal(cx: &Cx<'_>, a: &mut Array, b: &mut Array, left: u32) -> Result<bool, Failed> {
    if a.len() != b.len() {
        return Ok(false);
    }
    for (a, b) in a.iter_mut().zip(b) {
        if !is_equal(cx, a, b, left - 1)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn maps_equal(cx: &Cx<'_>, a: &mut Map, b: &mut Map, left: u32) -> Result<bool, Failed> {
    if a.len() != b.len() {
        return Ok(false);
    }
    for ((name, a), (other, b)) in a.iter_mut().zip(b) {
        // both are in the order of their names
        if name != other || !is_equal(cx, a, b, left - 1)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The room left for the values a function gives.
struct Room {
    left: Count<Byte, u64>,
    held: HeldBytes,
}

impl Room {
    /// `value` without what it shares, when there is room for it.
    fn take(&mut self, value: Dynamic) -> Result<Dynamic, Failed> {
        let value = value.flatten();
        let bytes = size(&value, self.left, self.held).map_err(|why| match why {
            Refused::Large => too_large("Size of a value"),
            Refused::Deep => too_large("Depth of a value"),
        })?;
        self.left = Count::new(self.left.get().saturating_sub(bytes.get()));
        Ok(value)
    }
}

/// `nth` as a script counts.
fn index(nth: usize) -> Dynamic {
    INT::try_from(nth).unwrap_or(INT::MAX).into()
}

/// Gives `engine` these functions in place of its own.
pub fn register(engine: &mut Engine, limits: &Limits, held: HeldBytes) {
    let max = limits.text_max;
    for name in ["print", "to_string", "debug", "to_debug"] {
        engine.register_fn(name, |function: &mut FnPtr| function_name(function));
        engine.register_fn(name, move |cx: Cx<'_>, list: &mut Array| {
            let mut told = Told::new(max);
            told.list(&cx, list, NESTED_MAX);
            told.done()
        });
        engine.register_fn(name, move |cx: Cx<'_>, map: &mut Map| {
            let mut told = Told::new(max);
            told.map(&cx, map, NESTED_MAX);
            told.done()
        });
    }
    engine.register_fn("to_json", move |cx: Cx<'_>, map: &mut Map| {
        let mut told = Told::new(max);
        let mut map = Dynamic::from_map(map.clone());
        told.json(&cx, &mut map, NESTED_MAX)?;
        if told.is_cut {
            Err(too_large("Length of string"))
        } else {
            Ok(told.text)
        }
    });
    engine.register_fn("==", |cx: Cx<'_>, a: &mut Array, mut b: Array| lists_equal(&cx, a, &mut b, NESTED_MAX));
    engine.register_fn("!=", |cx: Cx<'_>, a: &mut Array, mut b: Array| {
        lists_equal(&cx, a, &mut b, NESTED_MAX).map(|same| !same)
    });
    engine.register_fn("==", |cx: Cx<'_>, a: &mut Map, mut b: Map| maps_equal(&cx, a, &mut b, NESTED_MAX));
    engine.register_fn("!=", |cx: Cx<'_>, a: &mut Map, mut b: Map| maps_equal(&cx, a, &mut b, NESTED_MAX).map(|same| !same));
    register_mapping(engine, value_max(limits), held);
}

/// The rows of `columns`: a map for each place of its lists, which are of one length, with every other value in each.
fn rows_of(columns: &Map, room: &mut Room) -> Result<Array, Failed> {
    let wrong = |why: &str| -> Failed { EvalAltResult::ErrorRuntime(why.to_owned().into(), Position::NONE).into() };
    let mut count = None;
    for column in columns.values().filter_map(|column| column.read_lock::<Array>()) {
        if count.is_some_and(|count| count != column.len()) {
            return Err(wrong("the lists of `rows_of` are of one length"));
        }
        count = Some(column.len());
    }
    let count = count.ok_or_else(|| wrong("`rows_of` takes a list at least, with a value for each row"))?;
    let cell = |column: &Dynamic, nth: usize| {
        let of_row = column.read_lock::<Array>().and_then(|list| list.get(nth).cloned());
        of_row.unwrap_or_else(|| column.clone())
    };
    let row = |nth| columns.iter().map(|(name, column)| (name.clone(), cell(column, nth))).collect::<Map>();
    (0..count).map(|nth| room.take(row(nth).into())).collect()
}

/// `map`, `zip` and `rows_of`, which put what a function gives into a list or a map of at most `left`.
fn register_mapping(engine: &mut Engine, left: Count<Byte, u64>, held: HeldBytes) {
    engine.register_fn("map", move |cx: Cx<'_>, list: &mut Array, function: FnPtr| {
        let mut room = Room { left, held };
        let given = list
            .iter_mut()
            .enumerate()
            .map(|(nth, item)| room.take(function.call_raw_with_extra_args("map", &cx, Some(item), [], [index(nth)], Some(0))?));
        given.collect::<Result<Array, Failed>>()
    });
    engine.register_fn("map", move |cx: Cx<'_>, map: &mut Map, function: FnPtr| {
        let mut room = Room { left, held };
        let given = map.iter_mut().map(|(name, item)| {
            let value = function.call_raw_with_extra_args("map", &cx, Some(item), [name.clone().into()], [], Some(1))?;
            Ok((name.clone(), room.take(value)?))
        });
        given.collect::<Result<Map, Failed>>()
    });
    engine.register_fn("rows_of", move |columns: Map| rows_of(&columns, &mut Room { left, held }));
    engine.register_fn("zip", move |cx: Cx<'_>, list: &mut Array, other: Array, function: FnPtr| {
        let mut room = Room { left, held };
        let given = list.iter().zip(other).enumerate().map(|(nth, (one, two))| {
            room.take(function.call_raw_with_extra_args("zip", &cx, None, [one.clone(), two], [index(nth)], None)?)
        });
        given.collect::<Result<Array, Failed>>()
    });
}
