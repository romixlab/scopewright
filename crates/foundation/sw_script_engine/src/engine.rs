//! The engine every script runs in: its limits, what it leaves out, and its errors as faults.

use crate::fault::{Fault, FaultKind, place};
use crate::limits::Limits;
use crate::meter::Meter;
use crate::sizes::HeldBytes;
use crate::{nested, work};
use rhai::grain::{Compiler, Program};
use rhai::{AST, Engine, EvalAltResult, FLOAT, INT, OptimizationLevel, Position, Token, TokenizeState};
use std::sync::atomic::{AtomicBool, Ordering};
use ww_si::Count;
use ww_si::units::Item;

/// Names after a dot that mean something to Rhai: they stay what they are.
const KEPT: [&str; 6] = ["call", "curry", "eval", "is_shared", "this", "Fn"];

/// An error inside the engine.
pub type Failed = Box<EvalAltResult>;

/// An engine that keeps `limits`, without a way out of the script. Its steps are the [Meter]'s, which every caller
/// that runs a text installs. `held` gives the bytes a value of a type of the caller holds.
#[must_use]
pub fn engine(limits: &Limits, held: HeldBytes) -> Engine {
    let size = |count: Count<Item, u32>| count.get() as usize;
    let mut engine = Engine::new();
    limit_values(&mut engine, limits);
    engine
        .set_max_call_levels(size(limits.calls_max))
        .set_max_variables(size(limits.variables_max))
        .set_max_functions(size(limits.functions_max))
        .set_max_expr_depths(size(limits.nesting_max), size(limits.nesting_max))
        .set_fail_on_invalid_map_property(true)
        // the text runs as it is written, and nothing of it before it runs
        .set_optimization_level(OptimizationLevel::None)
        .disable_symbol("eval")
        // what a function pointer holds is in no limit of Rhai
        .disable_symbol("curry")
        .on_print(|_| {})
        .on_debug(|_, _, _| {});
    #[expect(deprecated, reason = "Rhai marks this hook as one that may change; its version is pinned")]
    engine.on_parse_token(names_after_a_dot());
    // the language's own `sleep` blocks the thread where no stop reaches it
    engine.register_fn("sleep", |_: INT| no_sleep());
    engine.register_fn("sleep", |_: FLOAT| no_sleep());
    nested::register(&mut engine, limits, held);
    engine
}

fn no_sleep() -> Result<(), Failed> {
    Err(fail("a script does not sleep", Position::NONE))
}

/// Lets no value of `engine` be larger than `limits` say from now on, neither in a text it compiles nor in one it runs.
pub fn limit_values(engine: &mut Engine, limits: &Limits) {
    engine
        .set_max_string_size(limits.text_max.get() as usize)
        .set_max_array_size(limits.list_max.get() as usize)
        .set_max_map_size(limits.map_max.get() as usize);
}

/// Reads each word after a dot as a name, also one that Rhai keeps for itself: `session.new`, `updates.switch`.
fn names_after_a_dot() -> impl Fn(Token, Position, &TokenizeState) -> Token + Send + Sync + 'static {
    let is_after_dot = AtomicBool::new(false);
    move |token, _, _| {
        let is_dot = matches!(token, Token::Period | Token::Elvis);
        // the tokens of one text come in order, on one thread
        if !is_after_dot.swap(is_dot, Ordering::Relaxed) || matches!(token, Token::Identifier(_)) {
            return token;
        }
        let word = token.to_string();
        let is_word = word.starts_with(|first: char| first.is_ascii_alphabetic()) && !KEPT.contains(&word.as_str());
        if is_word { Token::Identifier(Box::new(word.into())) } else { token }
    }
}

/// What is said of a text that costs too much before it runs.
const TOO_MUCH: &str = "this text has too many constants, names or cases, so it cannot run: shorten it, or split it into several scripts";

/// The syntax tree of `text`, one whose check and compilation take a bounded time.
///
/// # Errors
///
/// What is wrong with the text, or that it costs too much to read.
pub fn read(engine: &Engine, text: &str) -> Result<AST, Fault> {
    let ast = engine.compile(text).map_err(|error| Fault {
        kind: FaultKind::Script,
        at: place(error.position()),
        message: error.err_type().to_string(),
    })?;
    work::is_bounded(&ast).map_err(|at| Fault {
        kind: FaultKind::Limit,
        at: place(at),
        message: TOO_MUCH.to_owned(),
    })?;
    Ok(ast)
}

/// `text` read and compiled to bytecode.
///
/// # Errors
///
/// Those of [read].
pub fn compile(engine: &Engine, text: &str) -> Result<(AST, Program<'static>), Fault> {
    let ast = read(engine, text)?;
    let program = Compiler::new().compile(&ast);
    Ok((ast, program))
}

/// The error of a script: the script may catch it.
pub fn fail(message: impl Into<String>, at: Position) -> Failed {
    EvalAltResult::ErrorRuntime(message.into().into(), at).into()
}

/// The end of a script that was stopped: the script may not catch it.
pub fn end(meter: &Meter, at: Position) -> Failed {
    meter.stopped();
    EvalAltResult::ErrorTerminated(().into(), at).into()
}
