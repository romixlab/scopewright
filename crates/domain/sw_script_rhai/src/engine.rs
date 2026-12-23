//! The engine every script runs in: its limits, what it leaves out, and its errors as faults.

use crate::meter::Meter;
use crate::{bytes, value};
use rhai::grain::{Compiler, Program};
use rhai::{AST, Engine, EvalAltResult, OptimizationLevel, Position};
use sw_script::{Fault, FaultKind, Limits};
use sw_script_api::TextPlace;
use ww_si::Count;
use ww_si::units::Item;

/// An error inside the engine.
pub type Failed = Box<EvalAltResult>;

/// An engine that keeps `limits`, without a way out of the script. Its steps are the [Meter]'s, which every caller
/// that runs a text installs.
pub fn engine(limits: &Limits) -> Engine {
    let size = |count: Count<Item, u32>| count.get() as usize;
    let mut engine = Engine::new();
    engine
        .set_max_call_levels(size(limits.calls_max))
        .set_max_string_size(limits.text_max.get() as usize)
        .set_max_array_size(size(limits.list_max))
        .set_max_map_size(size(limits.map_max))
        .set_max_variables(size(limits.variables_max))
        .set_max_functions(size(limits.functions_max))
        .set_max_expr_depths(size(limits.nesting_max), size(limits.nesting_max))
        .set_fail_on_invalid_map_property(true)
        // the text runs as it is written, and nothing of it before it runs
        .set_optimization_level(OptimizationLevel::None)
        .disable_symbol("eval")
        .on_print(|_| {})
        .on_debug(|_, _, _| {});
    value::register(&mut engine);
    bytes::register(&mut engine);
    engine
}

/// `text` read and compiled to bytecode.
pub fn compile(engine: &Engine, text: &str) -> Result<(AST, Program<'static>), Fault> {
    let ast = engine.compile(text).map_err(|error| Fault {
        kind: FaultKind::Script,
        at: place(error.position()),
        message: error.err_type().to_string(),
    })?;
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
        Some(FaultKind::Stopped) => Fault { kind: FaultKind::Stopped, at, message: "stopped".to_owned() },
        Some(kind) => Fault {
            kind,
            at,
            message: "too many steps without a command or a wait".to_owned(),
        },
        None => {
            let kind = if is_limit { FaultKind::Limit } else { FaultKind::Script };
            Fault { kind, at, message: message(&error) }
        }
    }
}

/// What `error` says: the text itself for one the script or a command gave.
fn message(error: &EvalAltResult) -> String {
    match error {
        EvalAltResult::ErrorRuntime(value, _) if value.is_string() => value.to_string(),
        error => error.to_string(),
    }
}
