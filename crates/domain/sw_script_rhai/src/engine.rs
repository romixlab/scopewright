//! The engine of `sw_script_engine` with the app's values, and its errors as the faults the app knows.

use crate::{node, signals, value};
use rhai::grain::Program;
use rhai::{AST, Dynamic, Engine, Position};
use std::ops::ControlFlow;
use std::sync::Arc;
use sw_script::host::STEPS_PER_LOOK;
use sw_script::{Fault, FaultKind, Go, Limits, Steps};
use sw_script_api::TextPlace;
use sw_script_engine as shared;
pub use sw_script_engine::{Failed, Meter, end, fail};
use ww_si::Count;
use ww_si::units::Byte;

const _: () = assert!(
    shared::STEPS_PER_LOOK.get() == STEPS_PER_LOOK.get(),
    "the engine asks as often as a host is told it does"
);

/// The part of `limits` that the language holds.
fn of_language(limits: &Limits) -> shared::Limits {
    shared::Limits {
        calls_max: limits.calls_max,
        text_max: limits.text_max,
        list_max: limits.list_max,
        map_max: limits.map_max,
        variables_max: limits.variables_max,
        functions_max: limits.functions_max,
        nesting_max: limits.nesting_max,
    }
}

/// The bytes a value of the app's own types holds.
fn held(value: &Dynamic) -> Option<Count<Byte, u64>> {
    node::held(value).or_else(|| signals::held(value))
}

/// An engine that keeps `limits`, without a way out of the script. Its steps are the [Meter]'s, which every caller
/// that runs a text installs.
pub fn engine(limits: &Limits) -> Engine {
    let mut engine = shared::engine(&of_language(limits), held);
    value::register(&mut engine);
    engine
}

/// Bounds the scripts of `engine` to `steps_max` between two calls of [Meter::restart], and asks `look` whether to go on.
pub fn meter(engine: &mut Engine, steps_max: Steps, look: impl Fn(Steps) -> Go + Send + Sync + 'static) -> Arc<Meter> {
    let asked = move |steps| match look(steps) {
        Go::On => ControlFlow::Continue(()),
        Go::End => ControlFlow::Break(()),
    };
    Meter::install(engine, steps_max, Box::new(asked))
}

/// Lets no value of `engine` be larger than `limits` say from now on, neither in a text it compiles nor in one it runs.
pub fn limit_values(engine: &mut Engine, limits: &Limits) {
    shared::limit_values(engine, &of_language(limits));
}

/// The syntax tree of `text`, one whose check and compilation take a bounded time.
pub fn read(engine: &Engine, text: &str) -> Result<AST, Fault> {
    shared::read(engine, text).map_err(of_app)
}

/// `text` read and compiled to bytecode.
pub fn compile(engine: &Engine, text: &str) -> Result<(AST, Program<'static>), Fault> {
    shared::compile(engine, text).map_err(of_app)
}

/// `position` as a place of the text.
pub fn place(position: Position) -> Option<TextPlace> {
    shared::place(position).map(of_text)
}

/// `error` as the fault that ended a script.
pub fn fault(error: Failed, meter: &Meter) -> Fault {
    of_app(shared::fault(error, meter))
}

fn of_text(at: shared::Place) -> TextPlace {
    TextPlace { line: at.line, column: at.column }
}

fn of_app(fault: shared::Fault) -> Fault {
    let kind = match fault.kind {
        shared::FaultKind::Stopped => FaultKind::Stopped,
        shared::FaultKind::Script => FaultKind::Script,
        shared::FaultKind::Limit => FaultKind::Limit,
    };
    Fault { kind, at: fault.at.map(of_text), message: fault.message }
}
