//! The memory of a program: all its variables together stay under a limit.
//!
//! Rhai bounds each value and the count of variables, but not their sum. Its one hook that sees the variables runs at
//! a `let`, so [Looks] puts a `let` of its own at the start of each loop and each function, and before each statement
//! that calls something: a function sees only its own variables, so what its caller holds is counted before the call.
//! There [Memory] looks: most of the time it only counts the values that could be large, and it walks them when those
//! could pass the limit. In a loop it walks again only what the loop can change ([loops]), and a walk counts as steps.
//!
//! Between two looks, one statement can still fill the variables it names, each up to Rhai's limit of one value.

mod loops;

use crate::engine::{Failed, compile, names_after_a_dot};
use crate::meter::{Meter, Over};
use loops::{At, Found, Loops};
use rhai::grain::Program;
use rhai::{AST, Array, Blob, Dynamic, Engine, EvalAltResult, FnPtr, Map, Position, Scope, Token};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use sw_script::{Fault, FaultKind, Limits, Steps};
use sw_script_api::TextPlace;
use ww_si::Count;
use ww_si::units::Byte;

/// Deepest nesting of lists, maps and captured values.
pub const DEPTH_MAX: u32 = 2_000;
/// Bytes of a value that holds nothing: its own, and its part of what a list keeps free.
const PLAIN: u64 = 32;
/// Bytes of an entry of a map beside its value: its name and its part of the tree.
const ENTRY: u64 = 80;
/// Bytes of a map that is not empty beside its entries: it takes room for eleven at once.
const MAP: u64 = 450;
/// Values walked that count as one step.
const VALUES_PER_STEP: u64 = 16;
/// Most looks between two walks in a text whose closures capture: one kept in a list hides what it holds from a count.
const LOOKS_MAX: u32 = 64;

/// Why values are not walked to their end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// They hold more than asked for.
    Large,
    /// They are nested deeper than [DEPTH_MAX].
    Deep,
}

/// The size of values, walked through lists, maps and what closures captured. A captured value counts once.
struct Walk {
    bytes: u64,
    max: u64,
    /// The captured values seen, by their address: a closure can capture itself.
    // spirit-level: allow(exact-units-plain-number) addresses, compared and nothing else
    seen: BTreeSet<usize>,
    /// The values met.
    // spirit-level: allow(exact-units-plain-number) a count of values, turned into steps
    values: u64,
    /// Whether a function or a captured value was met: what it holds can change from elsewhere.
    is_open: bool,
}

impl Walk {
    fn new(bytes: u64, max: u64) -> Self {
        Self { bytes, max, seen: BTreeSet::new(), values: 0, is_open: false }
    }

    /// Adds a variable, and gives its bytes; `is_open` is about it alone.
    fn variable(&mut self, value: &Dynamic) -> Result<u64, Refused> {
        let before = self.bytes;
        self.is_open = false;
        self.value(value, 0)?;
        Ok(self.bytes - before)
    }

    fn add(&mut self, bytes: u64) -> Result<(), Refused> {
        self.bytes = self.bytes.saturating_add(bytes);
        if self.bytes > self.max { Err(Refused::Large) } else { Ok(()) }
    }

    fn value(&mut self, value: &Dynamic, depth: u32) -> Result<(), Refused> {
        if depth > DEPTH_MAX {
            return Err(Refused::Deep);
        }
        self.values += 1;
        self.add(PLAIN)?;
        if value.is_shared() {
            self.is_open = true;
            // one that is being written now is passed over: the next walk sees it
            let Some(inner) = value.read_lock::<Dynamic>() else { return Ok(()) };
            if self.seen.insert(std::ptr::from_ref::<Dynamic>(&inner).addr()) {
                self.value(&inner, depth + 1)?;
            }
            return Ok(());
        }
        if let Some(list) = value.read_lock::<Array>() {
            return list.iter().try_for_each(|item| self.value(item, depth + 1));
        }
        if let Some(map) = value.read_lock::<Map>() {
            self.add(if map.is_empty() { 0 } else { MAP })?;
            return map.iter().try_for_each(|(name, item)| {
                self.add(ENTRY + name.len() as u64)?;
                self.value(item, depth + 1)
            });
        }
        if let Some(function) = value.read_lock::<FnPtr>() {
            self.is_open = true;
            return function.iter_curry().try_for_each(|captured| self.value(captured, depth + 1));
        }
        self.add(plain(value))
    }
}

/// The bytes a text or a run of bytes holds; 0 for every other value.
fn plain(value: &Dynamic) -> u64 {
    let text = value.as_immutable_string_ref().map(|text| text.len());
    let length = text.ok().or_else(|| value.read_lock::<Blob>().map(|bytes| bytes.len()));
    length.unwrap_or(0) as u64
}

/// The bytes `value` holds, when at most `max`.
pub fn size(value: &Dynamic, max: Count<Byte, u64>) -> Result<Count<Byte, u64>, Refused> {
    let mut walk = Walk::new(0, max.get());
    walk.value(value, 0)?;
    Ok(Count::new(walk.bytes))
}

/// The most bytes one list or map holds within `limits`: Rhai counts what is nested in it too.
pub fn value_max(limits: &Limits) -> Count<Byte, u64> {
    let items = u64::from(limits.list_max.get()) * PLAIN;
    let entries = u64::from(limits.map_max.get()) * (PLAIN + ENTRY + MAP);
    Count::new(items + entries + u64::from(limits.text_max.get()))
}

/// What the variables of one function hold.
#[derive(Default)]
struct Level {
    bytes: u64,
    /// Whether they were walked; else `bytes` is the most they can hold.
    is_walked: bool,
    /// The outermost loop of the last look; 0 outside of loops.
    // spirit-level: allow(exact-units-plain-number) the number of a loop, compared and nothing else
    in_loop: usize,
    /// The bytes of the variables that loop keeps, as walked in it, by their place in the scope.
    kept: BTreeMap<usize, u64>,
}

/// What is known of the variables at the last looks.
#[derive(Default)]
struct Seen {
    /// Looks since the last walk.
    // spirit-level: allow(exact-units-plain-number) a count of looks, compared with its limit
    since: u32,
    /// Values walked in all.
    // spirit-level: allow(exact-units-plain-number) a count of values, turned into steps
    walked: u64,
    /// Each function that runs, the outermost first.
    levels: Vec<Level>,
}

/// The memory of one program.
pub struct Memory {
    max: AtomicU64,
    /// The bytes it holds outside its variables: the tracks an analysis made.
    outside: AtomicU64,
    value_max: u64,
    /// Whether a closure captures: what it holds is in no limit of Rhai.
    captures: bool,
    loops: Loops,
    meter: Arc<Meter>,
    seen: Mutex<Seen>,
}

impl Memory {
    /// Bounds the variables of the programs `engine` runs to `limits`; `looks` were put into the text.
    fn install(engine: &mut Engine, limits: &Limits, looks: &mut Looks, meter: Arc<Meter>) -> Arc<Self> {
        let memory = Arc::new(Self {
            max: AtomicU64::new(limits.memory_max.get()),
            outside: AtomicU64::new(0),
            value_max: value_max(limits).get(),
            captures: looks.captures,
            loops: std::mem::take(&mut looks.loops),
            meter,
            seen: Mutex::default(),
        });
        let looking = memory.clone();
        #[expect(deprecated, reason = "Rhai marks this hook as one that may change; its version is pinned")]
        engine.on_def_var(move |is_running, variable, context| {
            if is_running {
                looking.look(context.scope(), context.call_level(), variable.name())?;
            }
            Ok(true)
        });
        memory
    }

    /// Lets the cleanup of a program at its limit run: it may hold as much again.
    pub fn go_on(&self) {
        let max = self.max.load(Ordering::Relaxed);
        self.max.store(max.saturating_mul(2), Ordering::Relaxed);
        *self.seen.lock().unwrap_or_else(PoisonError::into_inner) = Seen::default();
    }

    /// Counts `bytes` that the program holds outside its variables from now on. `false` when those alone are too many:
    /// the caller ends the program. The next look counts them with the variables.
    #[must_use]
    pub fn hold(&self, bytes: Count<Byte, u64>) -> bool {
        let outside = self.outside.load(Ordering::Relaxed).saturating_add(bytes.get());
        self.outside.store(outside, Ordering::Relaxed);
        let fits = outside <= self.max.load(Ordering::Relaxed);
        if !fits {
            self.meter.over(Over::Made);
        }
        fits
    }

    /// Whether `value`, which a script keeps between its calls and no look sees, is within the limit by itself; the
    /// caller ends the script when it is not.
    #[must_use]
    pub fn keeps(&self, value: &Dynamic) -> bool {
        let at_most = match value.read_lock::<Map>() {
            Some(map) => map.iter().fold(PLAIN + MAP, |sum, (name, item)| {
                sum.saturating_add(ENTRY + name.len() as u64).saturating_add(self.at_most(item, true))
            }),
            None => self.at_most(value, true),
        };
        let max = self.max.load(Ordering::Relaxed);
        if at_most <= max && !self.captures {
            return true;
        }
        let walked = size(value, Count::new(max));
        if let Err(why) = walked {
            self.meter.over(if why == Refused::Deep { Over::Depth } else { Over::Memory });
        }
        walked.is_ok()
    }

    /// Notes the loop of the look `name` in `own`, and whether what is kept there is true now.
    fn turn(&self, own: &mut Level, name: &str) -> bool {
        // a `let` that could be after the loop knows nothing of the variables
        let Some(number) = self.loops.of_look(name) else { return self.loops.defines(own.in_loop, name) };
        if number == 0 || number != own.in_loop {
            *own = Level { in_loop: number, ..Level::default() };
        }
        number > 0
    }

    /// Ends the program when its variables, `scope` those of the function at `level`, hold too much. It defines `name`
    /// now, a look or a variable of the text.
    // spirit-level: allow(exact-units-plain-number) Rhai's depth of calls, used as a place in `levels`
    fn look(&self, scope: &Scope<'_>, level: usize, name: &str) -> Result<(), Failed> {
        let outside = self.outside.load(Ordering::Relaxed);
        let max = self.max.load(Ordering::Relaxed).saturating_sub(outside);
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.levels.resize_with(level + 1, Level::default);
        let mut own = seen.levels.pop().unwrap_or_default();
        let is_in_loop = self.turn(&mut own, name);
        let known = |own: &Level, place: usize| own.kept.get(&place).copied().filter(|_| is_in_loop);
        let bytes = places(scope).fold(0_u64, |sum, (place, _, value)| {
            sum.saturating_add(known(&own, place).unwrap_or_else(|| self.at_most(value, true)))
        });
        let outer = |all: bool| {
            let counted = seen.levels.iter().filter(|level| all || level.is_walked);
            counted.fold(0_u64, |sum, level| sum.saturating_add(level.bytes))
        };
        let is_known = !self.captures || seen.since < LOOKS_MAX;
        if is_known && outer(true).saturating_add(bytes) <= max {
            seen.since += u32::from(self.captures);
            seen.levels.push(Level { bytes, is_walked: false, ..own });
            return Ok(());
        }
        // outer functions that were not walked are left out: together they were within the limit when they were counted,
        // so all of them hold at most twice the limit
        let outer = outer(false);
        let mut walk = Walk::new(outer, max);
        let walked = places(scope).try_for_each(|(place, name, value)| {
            if let Some(bytes) = known(&own, place) {
                return walk.add(bytes);
            }
            let bytes = walk.variable(value)?;
            if is_in_loop && !walk.is_open && self.loops.keeps(own.in_loop, name) {
                own.kept.insert(place, bytes);
            }
            Ok(())
        });
        let steps = (seen.walked % VALUES_PER_STEP + walk.values) / VALUES_PER_STEP;
        seen.walked = seen.walked.saturating_add(walk.values);
        seen.since = 0;
        seen.levels.push(Level { bytes: walk.bytes.saturating_sub(outer), is_walked: true, ..own });
        // counting steps can wait for a person who holds the run
        drop(seen);
        if let Err(why) = walked {
            self.meter.over(match why {
                Refused::Deep => Over::Depth,
                Refused::Large if outside > 0 => Over::Made,
                Refused::Large => Over::Memory,
            });
        } else if self.meter.spend(Steps::new(steps)) {
            return Ok(());
        }
        Err(EvalAltResult::ErrorTerminated(Dynamic::UNIT, Position::NONE).into())
    }

    /// The most bytes `value` can hold, without a walk: of a closure what it captured, when it `follows` it. One kept in
    /// a list is not seen.
    fn at_most(&self, value: &Dynamic, follows: bool) -> u64 {
        if value.is_shared() {
            let inner = value.read_lock::<Dynamic>();
            return inner.map_or(self.value_max, |inner| self.unshared(&inner, follows));
        }
        self.unshared(value, follows)
    }

    fn unshared(&self, value: &Dynamic, follows: bool) -> u64 {
        if let Some(function) = value.read_lock::<FnPtr>() {
            let captured = function.iter_curry();
            let at_most = |held| if follows { self.at_most(held, false) } else { self.value_max };
            return captured.fold(PLAIN, |sum, held| sum.saturating_add(at_most(held)));
        }
        let holds = value.read_lock::<Array>().is_some_and(|list| !list.is_empty())
            || value.read_lock::<Map>().is_some_and(|map| !map.is_empty());
        if holds { self.value_max } else { PLAIN + plain(value) }
    }
}

/// The variables of `scope`, each with its place from the first, which stays while it lives. Rhai gives the last first.
fn places<'s>(scope: &'s Scope<'_>) -> impl Iterator<Item = (usize, &'s str, &'s Dynamic)> {
    (0..scope.len()).rev().zip(scope.iter_raw()).map(|(place, (name, _, value))| (place, name, value))
}

/// `text` compiled for `engine`, which then ends it when its variables pass `limits`. A place of the program is one of
/// the text with looks: [Looks::written] gives it back.
pub fn compile_watched(
    engine: &mut Engine,
    text: &str,
    limits: &Limits,
    meter: &Arc<Meter>,
) -> Result<(Program<'static>, Arc<Memory>, Looks), Fault> {
    let calls = Arc::new(Mutex::new(Calls::default()));
    let (noting, names) = (calls.clone(), names_after_a_dot());
    #[expect(deprecated, reason = "Rhai marks this hook as one that may change; its version is pinned")]
    engine.on_parse_token(move |token, at, state| {
        let token = names(token, at, state);
        noting.lock().unwrap_or_else(PoisonError::into_inner).note(&token, at);
        token
    });
    let compiled = compile(engine, text);
    #[expect(deprecated, reason = "Rhai marks this hook as one that may change; its version is pinned")]
    engine.on_parse_token(names_after_a_dot());
    let (ast, _) = compiled?;
    let ends = std::mem::take(&mut calls.lock().unwrap_or_else(PoisonError::into_inner).ends);
    let (looked, mut looks) = Looks::put(text, &ast, ends)?;
    let (_, program) = compile(engine, &looked).map_err(|fault| looks.fault(fault))?;
    let memory = Memory::install(engine, limits, &mut looks, meter.clone());
    Ok((program, memory, looks))
}

/// The statements of a text that call something, found from its tokens as the parser reads them.
#[derive(Default)]
struct Calls {
    /// The semicolon last read, until a call follows it.
    end: Option<(u32, u32)>,
    is_name: bool,
    /// The semicolons before a statement with a call.
    ends: Vec<(u32, u32)>,
}

impl Calls {
    fn note(&mut self, token: &Token, at: Position) {
        match token {
            Token::SemiColon => self.end = place(at),
            Token::LeftParen if self.is_name => self.ends.extend(self.end.take()),
            _ => {}
        }
        self.is_name = matches!(token, Token::Identifier(_) | Token::Reserved(_));
    }
}

/// `at` as a line and a column.
fn place(at: Position) -> Option<(u32, u32)> {
    crate::engine::place(at).map(|at| (at.line, at.column))
}

/// Where looks were put into a text, to find the places of the text as it was written.
#[derive(Debug, Default)]
pub struct Looks {
    /// How long one is, in characters.
    width: u32,
    /// The columns of the braces and semicolons they follow, by line, in order.
    follows: BTreeMap<u32, Vec<u32>>,
    /// Whether the text has a closure that captures.
    captures: bool,
    /// What each loop writes, until [Memory] takes it.
    loops: Loops,
}

impl Looks {
    /// `text` with a look at the start of each loop and each function and after the semicolons `ends`, and where they
    /// are. `ast` is the tree of `text`.
    fn put(text: &str, ast: &AST, ends: Vec<(u32, u32)>) -> Result<(String, Self), Fault> {
        let mut found = Found::read(text, ast);
        let mut places = std::mem::take(&mut found.braces);
        places.extend(ends.into_iter().map(|end| (end, true)));
        let mut name = "look".to_owned();
        while text.contains(&name) {
            name.push('_');
        }
        let digits = found.parts.len().to_string().len();
        let look = |number: usize| format!("{{let {name}{number:0digits$}=();}}");
        let mut looks = Self {
            // spirit-level: allow(as-cast) a few characters: the name is shorter than the text, whose length is bounded
            width: look(0).len() as u32,
            follows: BTreeMap::new(),
            captures: found.captures,
            loops: found.loops(name.clone()),
        };
        let mut looked = String::with_capacity(text.len());
        let mut at = TextPlace { line: 1, column: 0 };
        // the functions and outermost loops around a place: where each ends, and its number
        let mut around: Vec<(At, usize)> = Vec::new();
        for letter in text.chars() {
            at.column += 1;
            looked.push(letter);
            if letter == '{' {
                around.extend(found.parts.remove(&(at.line, at.column)));
            }
            around.pop_if(|(end, _)| *end == (at.line, at.column));
            if let Some(is_needed) = places.remove(&(at.line, at.column)) {
                if letter == '{' || letter == ';' {
                    looked.push_str(&look(around.last().map_or(0, |(_, number)| *number)));
                    looks.follows.entry(at.line).or_default().push(at.column);
                } else if is_needed {
                    return Err(unseen(at));
                }
            }
            if letter == '\n' {
                at = TextPlace { line: at.line + 1, column: 0 };
            }
        }
        let missed = places.into_iter().find(|(_, is_needed)| *is_needed).map(|(at, _)| at);
        match missed.or_else(|| around.last().map(|(end, _)| *end)) {
            Some((line, column)) => Err(unseen(TextPlace { line, column })),
            None => Ok((looked, looks)),
        }
    }

    /// `fault` of the text with looks, at its place in the text as it was written.
    pub fn fault(&self, fault: Fault) -> Fault {
        Fault { at: fault.at.map(|at| self.written(at)), ..fault }
    }

    /// The place `at` of the text with looks as a place of the text as it was written.
    pub fn written(&self, at: TextPlace) -> TextPlace {
        let mut column = at.column;
        for before in self.follows.get(&at.line).into_iter().flatten() {
            if column <= *before {
                break;
            }
            // a place inside the look is what it follows
            column = column.saturating_sub(self.width).max(*before);
        }
        TextPlace { line: at.line, column }
    }
}

/// A loop or a statement that is not where the parser says, as in a line of more than 65,535 characters: its memory
/// could not be watched.
fn unseen(at: TextPlace) -> Fault {
    let message = "the memory of this line cannot be watched: write it on several lines".to_owned();
    Fault { kind: FaultKind::Script, at: Some(at), message }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn looked(text: &str) -> (String, Looks) {
        let engine = crate::engine::engine(&Limits::default());
        let ends = text.match_indices(';').map(|(at, _)| (1, u32::try_from(at + 1).expect("a short text")));
        let ends = ends.filter(|(_, at)| text[*at as usize..].trim_start().starts_with("call(")).collect();
        let ast = engine.compile(text).expect("it compiles");
        Looks::put(text, &ast, ends).expect("each loop is found")
    }

    #[test]
    fn a_look_is_put_into_each_loop_and_function() {
        let (text, _) = looked("fn f(x) { x }\nfor i in 0..3 { while f(i) > 5 { print(i); } }\nloop { break; }");
        assert_eq!(text.matches("{let look").count(), 4, "{text}");
        assert!(text.contains("loop {{let look2=();} break; }"), "after the brace: {text}");
    }

    #[test]
    fn a_look_is_put_before_a_statement_that_calls() {
        let mut engine = crate::engine::engine(&Limits::default());
        let mut calls = Calls::default();
        let at = |column| Position::new(1, column);
        for (token, column) in [(Token::SemiColon, 4), (Token::Identifier(Box::new("f".into())), 6), (Token::LeftParen, 7)] {
            calls.note(&token, at(column));
        }
        for (token, column) in [(Token::SemiColon, 9), (Token::LeftParen, 11), (Token::SemiColon, 14)] {
            calls.note(&token, at(column));
        }
        assert_eq!(calls.ends, [(1, 4)], "brackets alone are no call");

        let meter = Meter::install(&mut engine, sw_script::Steps::new(1_000), Box::new(|_| sw_script::Go::On));
        let text = "let a = 1; print(`x; ${a}; y(`); a += 1; print(a);";
        let (_, _, looks) = compile_watched(&mut engine, text, &Limits::default(), &meter).expect("it compiles");
        assert_eq!(looks.follows[&1], [10, 40], "after `a = 1` and `a += 1`, none inside the text");
    }

    #[test]
    fn a_look_takes_a_name_the_text_does_not_have() {
        let (text, _) = looked("let look = 1; loop { look += 1; }");
        assert!(text.contains("{let look_1=();}"), "{text}");
    }

    #[test]
    fn a_look_is_named_after_its_outermost_loop() {
        let (text, _) = looked("fn f(x) { loop { print(x); } } loop { let g = |y| { print(y); }; loop { print(g); } } call(1); call(2);");
        let numbers: Vec<_> = text.split("{let look").skip(1).map(|rest| &rest[..1]).collect();
        // the function, its loop, the loop, the closure in it, the loop in it, then outside of all; the main text counts first
        assert_eq!(numbers, ["0", "2", "1", "0", "1", "0"], "{text}");
    }

    /// Runs `text` with 10 MB for all variables: how it ended, and how many values were walked.
    fn walked(text: &str) -> (Result<(), Fault>, u64) {
        let limits = Limits { memory_max: Count::new(10_000_000), ..Limits::default() };
        let mut engine = crate::engine::engine(&limits);
        let meter = Meter::install(&mut engine, limits.steps_max, Box::new(|_| sw_script::Go::On));
        let (program, memory, _) = compile_watched(&mut engine, text, &limits, &meter).expect("it compiles");
        let program = program.into_shared();
        let ran = rhai::grain::Vm::new(&engine).eval_with_callbacks(&mut Scope::new(), &program);
        let ran = ran.map(|_| ()).map_err(|error| crate::engine::fault(error, &meter));
        let walked = memory.seen.lock().expect("no test panicked").walked;
        (ran, walked)
    }

    /// Two lists of 90,000 numbers, 5.8 MB of the 10.
    const TWO_LISTS: &str = "let a = []; a.pad(90_000, 1); let b = a; let n = 0; ";

    #[test]
    fn a_loop_walks_once_what_it_does_not_change() {
        let turns = |count: u32| {
            walked(&format!("fn same(x) {{ x }} {TWO_LISTS} for i in 0..{count} {{ let x = b[i]; n += x; same(x); }}"))
        };
        let (ten, thousand) = (turns(10), turns(1_000));
        ten.0.expect("they fit");
        thousand.0.expect("they fit");
        assert!(ten.1 >= 180_000, "the lists are walked: {}", ten.1);
        // the numbers beside the lists are met at every look
        assert!(thousand.1 - ten.1 < 180_000, "no list is walked again: {} after {}", thousand.1, ten.1);
    }

    #[test]
    fn a_loop_that_fills_lists_in_place_ends_at_the_memory() {
        let fill = "let c = [0]; let d = [0]; for i in 0..9 { if i == 3 { c[0] = a; } if i == 5 { d.push(a); } }";
        let fault = walked(&format!("{TWO_LISTS} {fill}")).0.expect_err("four lists are 11.6 MB");
        assert!(fault.message.contains("together"), "{fault:?}");
    }

    #[test]
    fn a_second_call_does_not_take_the_sizes_of_the_first() {
        let text = "fn f(v, w) { for i in 0..3 { let x = i; } v.len() } f([1], [1]) + f(a, b)";
        let fault = walked(&format!("{TWO_LISTS} {text}")).0.expect_err("the copies are 5.8 MB more");
        assert!(fault.message.contains("together"), "{fault:?}");
    }

    #[test]
    fn a_small_map_counts_the_room_it_takes() {
        let map: Dynamic = Map::from([("a".into(), Dynamic::from(1_i64))]).into();
        assert!(size(&map, Count::new(10_000)).expect("it fits").get() >= MAP, "a node of the tree");
        assert!(size(&Map::new().into(), Count::new(MAP)).is_ok(), "an empty one has none");
    }

    #[test]
    fn a_place_is_the_one_in_the_text_as_written() {
        let text = "let a = 1; loop { loop { wrong(); } }";
        let (changed, looks) = looked(text);
        for word in ["let", "wrong", "loop"] {
            let column = |text: &str| u32::try_from(text.rfind(word).expect("it is there") + 1).expect("a short text");
            let place = |column| TextPlace { line: 1, column };
            let changed = changed.replace("{let look", "{xxx look");
            assert_eq!(looks.written(place(column(&changed))), place(column(text)), "{word}");
        }
    }

    #[test]
    fn a_closure_that_captures_is_known() {
        assert!(looked("let a = 1; let f = || a + 1;").1.captures, "it uses `a`");
        assert!(!looked("let f = |a| a + 1;").1.captures, "it uses only its argument");
    }

    #[test]
    fn a_size_counts_what_is_nested_and_ends_at_its_most() {
        let text: Dynamic = "x".repeat(1_000).into();
        let list: Dynamic = vec![text.clone(), vec![text].into()].into();
        let size = |max| super::size(&list, Count::new(max));
        assert!(size(10_000).expect("it fits").get() >= 2_000, "both texts count");
        assert_eq!(size(1_500), Err(Refused::Large), "the second text is too much");
    }

    #[test]
    fn a_value_nested_too_deep_is_refused() {
        let test = || {
            let nested = (0..=DEPTH_MAX).fold(Dynamic::UNIT, |inner, _| Dynamic::from_array(vec![inner]));
            assert_eq!(size(&nested, Count::new(u64::MAX)), Err(Refused::Deep), "it ends at the depth");
        };
        // on a stack as a run's own thread has
        let thread = std::thread::Builder::new().stack_size(64 * 1024 * 1024).spawn(test);
        thread.expect("a thread starts").join().expect("the test passes");
    }
}
