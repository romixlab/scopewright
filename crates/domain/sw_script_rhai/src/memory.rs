//! The memory of a program: all its variables together stay under a limit.
//!
//! Rhai bounds each value and the count of variables, but not their sum. Its one hook that sees the variables runs at
//! a `let`, so [Looks] puts a `let` of its own at the start of each loop and each function, and before each statement
//! that calls something: a function sees only its own variables, so what its caller holds is counted before the call.
//! There [Memory] looks: most of the time it only counts the values that could be large, and it walks them when those
//! could pass the limit.
//!
//! Between two looks, one statement can still fill the variables it names, each up to Rhai's limit of one value.

use crate::engine::{Failed, compile, names_after_a_dot};
use crate::meter::{Meter, Over};
use rhai::grain::Program;
use rhai::{AST, ASTNode, Array, Blob, Dynamic, Engine, EvalAltResult, FnPtr, Map, Position, Scope, Stmt, Token};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use sw_script::{Fault, FaultKind, Limits};
use sw_script_api::TextPlace;
use ww_si::Count;
use ww_si::units::Byte;

/// Deepest nesting of lists, maps and captured values.
pub const DEPTH_MAX: u32 = 2_000;
/// Bytes of a value that holds nothing: its own, and its part of what a list keeps free.
const PLAIN: u64 = 32;
/// Bytes of an entry of a map beside its value: its name and its part of the tree.
const ENTRY: u64 = 64;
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
}

impl Walk {
    fn add(&mut self, bytes: u64) -> Result<(), Refused> {
        self.bytes = self.bytes.saturating_add(bytes);
        if self.bytes > self.max { Err(Refused::Large) } else { Ok(()) }
    }

    fn value(&mut self, value: &Dynamic, depth: u32) -> Result<(), Refused> {
        if depth > DEPTH_MAX {
            return Err(Refused::Deep);
        }
        self.add(PLAIN)?;
        if value.is_shared() {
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
            return map.iter().try_for_each(|(name, item)| {
                self.add(ENTRY + name.len() as u64)?;
                self.value(item, depth + 1)
            });
        }
        if let Some(function) = value.read_lock::<FnPtr>() {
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
    let mut walk = Walk { bytes: 0, max: max.get(), seen: BTreeSet::new() };
    walk.value(value, 0)?;
    Ok(Count::new(walk.bytes))
}

/// The most bytes one list or map holds within `limits`: Rhai counts what is nested in it too.
pub fn value_max(limits: &Limits) -> Count<Byte, u64> {
    let items = u64::from(limits.list_max.get()) * PLAIN;
    let entries = u64::from(limits.map_max.get()) * (PLAIN + ENTRY);
    Count::new(items + entries + u64::from(limits.text_max.get()))
}

/// What the variables of one function hold.
#[derive(Clone, Copy, Default)]
struct Level {
    bytes: u64,
    /// Whether they were walked; else `bytes` is the most they can hold.
    is_walked: bool,
}

/// What is known of the variables at the last looks.
#[derive(Default)]
struct Seen {
    /// Looks since the last walk.
    // spirit-level: allow(exact-units-plain-number) a count of looks, compared with its limit
    since: u32,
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
    meter: Arc<Meter>,
    seen: Mutex<Seen>,
}

impl Memory {
    /// Bounds the variables of the programs `engine` runs to `limits`; `looks` were put into the text.
    pub fn install(engine: &mut Engine, limits: &Limits, looks: &Looks, meter: Arc<Meter>) -> Arc<Self> {
        let memory = Arc::new(Self {
            max: AtomicU64::new(limits.memory_max.get()),
            outside: AtomicU64::new(0),
            value_max: value_max(limits).get(),
            captures: looks.captures,
            meter,
            seen: Mutex::default(),
        });
        let looking = memory.clone();
        #[expect(deprecated, reason = "Rhai marks this hook as one that may change; its version is pinned")]
        engine.on_def_var(move |is_running, _, context| {
            if is_running {
                looking.look(context.scope(), context.call_level())?;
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

    /// Ends the program when its variables, `scope` those of the function at `level`, hold too much.
    // spirit-level: allow(exact-units-plain-number) Rhai's depth of calls, used as a place in `levels`
    fn look(&self, scope: &Scope<'_>, level: usize) -> Result<(), Failed> {
        let outside = self.outside.load(Ordering::Relaxed);
        let max = self.max.load(Ordering::Relaxed).saturating_sub(outside);
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.levels.resize(level + 1, Level::default());
        let outer = |seen: &Seen, all: bool| {
            let counted = seen.levels[..level].iter().filter(|level| all || level.is_walked);
            counted.fold(0_u64, |sum, level| sum.saturating_add(level.bytes))
        };
        let bytes = scope.iter_raw().fold(0_u64, |sum, (_, _, value)| sum.saturating_add(self.at_most(value, true)));
        let is_known = !self.captures || seen.since < LOOKS_MAX;
        if is_known && outer(&seen, true).saturating_add(bytes) <= max {
            seen.since += u32::from(self.captures);
            seen.levels[level] = Level { bytes, is_walked: false };
            return Ok(());
        }
        // outer functions that were not walked are left out: together they were within the limit when they were counted,
        // so all of them hold at most twice the limit
        let outer = outer(&seen, false);
        let mut walk = Walk { bytes: outer, max, seen: BTreeSet::new() };
        if let Err(why) = scope.iter_raw().try_for_each(|(_, _, value)| walk.value(value, 0)) {
            self.meter.over(match why {
                Refused::Deep => Over::Depth,
                Refused::Large if outside > 0 => Over::Made,
                Refused::Large => Over::Memory,
            });
            return Err(EvalAltResult::ErrorTerminated(Dynamic::UNIT, Position::NONE).into());
        }
        seen.levels[level] = Level { bytes: walk.bytes.saturating_sub(outer), is_walked: true };
        seen.since = 0;
        Ok(())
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
            return captured.fold(PLAIN, |sum, held| sum.saturating_add(if follows { self.at_most(held, false) } else { self.value_max }));
        }
        let holds = value.read_lock::<Array>().is_some_and(|list| !list.is_empty())
            || value.read_lock::<Map>().is_some_and(|map| !map.is_empty());
        if holds { self.value_max } else { PLAIN + plain(value) }
    }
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
    let (looked, looks) = Looks::put(text, &ast, ends)?;
    let (_, program) = compile(engine, &looked).map_err(|fault| looks.fault(fault))?;
    let memory = Memory::install(engine, limits, &looks, meter.clone());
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
}

impl Looks {
    /// `text` with a look at the start of each loop and each function and after the semicolons `ends`, and where they
    /// are. `ast` is the tree of `text`.
    fn put(text: &str, ast: &AST, ends: Vec<(u32, u32)>) -> Result<(String, Self), Fault> {
        let (mut places, captures) = braces(ast);
        places.extend(ends.into_iter().map(|end| (end, true)));
        let mut name = "look".to_owned();
        while text.contains(&name) {
            name.push('_');
        }
        let look = format!("{{let {name}=();}}");
        let mut looks = Self {
            // spirit-level: allow(as-cast) a few characters: the name is shorter than the text, whose length is bounded
            width: look.len() as u32,
            follows: BTreeMap::new(),
            captures,
        };
        let mut looked = String::with_capacity(text.len());
        let mut at = TextPlace { line: 1, column: 0 };
        for letter in text.chars() {
            at.column += 1;
            looked.push(letter);
            if let Some(is_needed) = places.remove(&(at.line, at.column)) {
                if letter == '{' || letter == ';' {
                    looked.push_str(&look);
                    looks.follows.entry(at.line).or_default().push(at.column);
                } else if is_needed {
                    return Err(unseen(at));
                }
            }
            if letter == '\n' {
                at = TextPlace { line: at.line + 1, column: 0 };
            }
        }
        match places.into_iter().find(|(_, is_needed)| *is_needed) {
            Some(((line, column), _)) => Err(unseen(TextPlace { line, column })),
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

/// The places of the opening braces of loops (`true`) and functions in `ast`, and whether a closure in it captures. A
/// function may be an expression without a brace.
fn braces(ast: &AST) -> (BTreeMap<(u32, u32), bool>, bool) {
    let mut braces = BTreeMap::new();
    let mut captures = false;
    for function in ast.iter_fn_def() {
        if let Some(at) = place(function.body.start_position()) {
            braces.insert(at, false);
        }
    }
    ast.walk(&mut |path: &[ASTNode<'_>]| {
        let body = match path.last() {
            Some(ASTNode::Stmt(Stmt::While(parts, _) | Stmt::Do(parts, ..))) => &parts.body,
            Some(ASTNode::Stmt(Stmt::For(parts, _))) => &parts.2.body,
            Some(ASTNode::Stmt(Stmt::Share(_))) => {
                captures = true;
                return true;
            }
            _ => return true,
        };
        // an empty loop adds nothing
        if let Some(at) = place(body.position()).filter(|_| !body.is_empty()) {
            braces.insert(at, true);
        }
        true
    });
    (braces, captures)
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
        assert_eq!(text.matches("{let look=();}").count(), 4, "{text}");
        assert!(text.contains("loop {{let look=();} break; }"), "after the brace: {text}");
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
        assert!(text.contains("{let look_=();}"), "{text}");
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
