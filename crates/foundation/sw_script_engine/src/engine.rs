//! The engine every script runs in: its limits, what it leaves out, and its errors as faults.

use crate::meter::Meter;
use crate::{nested, value, work};
use rhai::grain::{Compiler, Program};
use rhai::{AST, Engine, EvalAltResult, OptimizationLevel, Position, Token, TokenizeState};
use std::sync::atomic::{AtomicBool, Ordering};
use sw_script::{Fault, FaultKind, Limits};
use sw_script_api::TextPlace;
use ww_si::Count;
use ww_si::units::Item;

/// Names after a dot that mean something to Rhai: they stay what they are.
const KEPT: [&str; 6] = ["call", "curry", "eval", "is_shared", "this", "Fn"];

/// An error inside the engine.
pub type Failed = Box<EvalAltResult>;

/// An engine that keeps `limits`, without a way out of the script. Its steps are the [Meter]'s, which every caller
/// that runs a text installs.
pub fn engine(limits: &Limits) -> Engine {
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
    value::register(&mut engine);
    nested::register(&mut engine, limits);
    engine
}

/// Lets no value of `engine` be larger than `limits` say from now on, neither in a text it compiles nor in one it runs.
pub fn limit_values(engine: &mut Engine, limits: &Limits) {
    engine
        .set_max_string_size(limits.text_max.get() as usize)
        .set_max_array_size(limits.list_max.get() as usize)
        .set_max_map_size(limits.map_max.get() as usize);
}

/// Reads each word after a dot as a name, also one that Rhai keeps for itself: `session.new`, `updates.switch`.
pub fn names_after_a_dot() -> impl Fn(Token, Position, &TokenizeState) -> Token + Send + Sync + 'static {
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
pub fn compile(engine: &Engine, text: &str) -> Result<(AST, Program<'static>), Fault> {
    let ast = read(engine, text)?;
    let program = Compiler::new().compile(&ast);
    Ok((ast, program))
}

/// `position` as a place of the text.
pub fn place(position: Position) -> Option<TextPlace> {
    let number = |value: usize| u32::try_from(value).unwrap_or(u32::MAX);
    let line = number(position.line()?);
    Some(TextPlace { line, column: position.position().map_or(1, number) })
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

/// `error` as the fault that ended a script.
pub fn fault(mut error: Failed, meter: &Meter) -> Fault {
    let at = place(error.unwrap_inner().position()).or_else(|| place(error.position()));
    while let EvalAltResult::ErrorInFunctionCall(_, _, inner, _) = *error {
        error = inner;
    }
    error.clear_position();
    let is_limit = matches!(
        *error,
        EvalAltResult::ErrorTooManyOperations(_)
            | EvalAltResult::ErrorTooManyVariables(_)
            | EvalAltResult::ErrorStackOverflow(_)
            | EvalAltResult::ErrorDataTooLarge(..)
    );
    let is_ended = matches!(*error, EvalAltResult::ErrorTerminated(..));
    match meter.ended().filter(|_| is_ended) {
        Some(kind) => Fault { kind, at, message: meter.why().to_owned() },
        None => {
            let kind = if is_limit { FaultKind::Limit } else { FaultKind::Script };
            Fault { kind, at, message: message(&error) }
        }
    }
}

/// What `error` says, with the values it met: the text itself for one the script or a command gave.
fn message(error: &EvalAltResult) -> String {
    match error {
        EvalAltResult::ErrorRuntime(value, _) if value.is_string() => value.to_string(),
        EvalAltResult::ErrorArrayBounds(length, index, _) => format!("index {index} of a list with {length}"),
        EvalAltResult::ErrorStringBounds(length, index, _) => format!("index {index} of a text with {length} characters"),
        EvalAltResult::ErrorBitFieldBounds(length, index, _) => format!("bit {index} of a number with {length}"),
        EvalAltResult::ErrorPropertyNotFound(name, _) => format!("the map has no `{name}`"),
        EvalAltResult::ErrorFunctionNotFound(name, _) => format!("there is no function `{name}`"),
        EvalAltResult::ErrorMismatchDataType(wanted, met, _) if !wanted.is_empty() && !met.is_empty() => {
            format!("{met} where {wanted} is needed")
        }
        error => error.to_string(),
    }
}
