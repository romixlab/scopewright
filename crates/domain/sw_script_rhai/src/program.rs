//! A program: it runs once, calls commands, and ends with its `on_end`.

use crate::bytes;
use crate::data;
use crate::engine::{Failed, compile, engine, fail, fault, meter};
use crate::functions;
use crate::node::{self, Reach};
use crate::signals;
use crate::value::span;
use crate::waits;
use rhai::grain::{Program, SharedProgram, Vm};
use rhai::{CallFnOptions, Dynamic, Engine, FnPtr, INT, Map, NativeCallContext, Scope};
use std::sync::{Arc, Mutex, PoisonError};
use sw_api_types::SessionTime;
use sw_script::{Fault, Host, Limits};
use sw_script_api::RunProgress;
use ww_quantity::DynQuantity;
use ww_si::Count;

/// The function a script gave to `on_end`, the last one given.
type AtEnd = Arc<Mutex<Option<FnPtr>>>;

/// Runs `text`, then its `on_end`, also after an error and a stop.
pub fn run(text: &str, host: &Arc<dyn Host>, limits: &Limits) -> Result<(), Fault> {
    let mut engine = engine(limits);
    let looking = host.clone();
    let meter = meter(&mut engine, limits.steps_max, move |steps| looking.step(steps));
    bytes::register(&mut engine, &meter);
    signals::register(&mut engine, &meter);
    let (ast, program) = compile(&engine, text)?;
    let reach = Reach::new(host.clone(), meter.clone());
    node::register(&mut engine, &reach, text, functions::names(&ast));
    waits::register(&mut engine, &reach);
    let kept = data::register(&mut engine, &reach);
    let at_end = AtEnd::default();
    register(&mut engine, &reach, &at_end);
    let program = program.into_shared();
    let mut vm = Vm::new(&engine);
    let ran = vm.eval_with_callbacks(&mut Scope::new(), &program);
    let ran = ran.map(|_| ()).map_err(|error| fault(error, &meter));
    let given = at_end.lock().unwrap_or_else(PoisonError::into_inner).take();
    if given.is_some() || kept.is_open() {
        host.ending();
        meter.go_on();
    }
    let ended = given.map_or(Ok(()), |given| call_end(&mut vm, &program, &given).map_err(|error| fault(error, &meter)));
    // the first error is the one that matters; that of an `on_end` after it is told in the output, as what the script
    // switched on may still be on
    if let (Err(_), Err(ended)) = (&ran, &ended) {
        host.print(&format!("`on_end` failed: {ended}"));
    }
    // after `on_end`, which may still add a row
    let finished = kept.end().map_err(|error| fault(error, &meter));
    if let (Err(_), Err(finished)) = (ran.as_ref().and(ended.as_ref()), &finished) {
        host.print(&format!("a table was not finished: {finished}"));
    }
    ran.and(ended).and(finished)
}

/// Calls the function given to `on_end`, with what it captured.
fn call_end(vm: &mut Vm<'_>, program: &SharedProgram, given: &FnPtr) -> Result<(), Failed> {
    let program: &Program<'_> = program;
    let options = CallFnOptions::new().eval_ast(false);
    let captured = given.curry().to_vec();
    vm.call_fn_with_options::<Dynamic>(options, &mut Scope::new(), program, given.fn_name(), captured)
        .map(|_| ())
}

/// Gives `engine` what only a program has: time, output, progress, `safe` and `on_end`.
fn register(engine: &mut Engine, reach: &Reach, at_end: &AtEnd) {
    type Cx<'a> = NativeCallContext<'a>;
    let printing = reach.host.clone();
    engine.on_print(move |text| printing.print(text));
    let clock = reach.host.clone();
    engine.register_fn("now", move || clock.now());
    let sleeping = reach.clone();
    engine.register_fn("sleep", move |cx: Cx<'_>, time: DynQuantity| {
        let at = cx.call_position();
        let time = span(&time).map_err(|why| fail(why, at))?;
        sleeping.act(at, |host| host.sleep(time))
    });
    let sleeping = reach.clone();
    engine.register_fn("sleep_until", move |cx: Cx<'_>, until: SessionTime| {
        sleeping.act(cx.call_position(), |host| host.sleep_until(until))
    });
    let telling = reach.host.clone();
    engine.register_fn("progress", move |done: INT, of: INT| {
        let count = |value: INT| Count::new(u64::try_from(value).unwrap_or(0));
        telling.progress(RunProgress { done: count(done), of: count(of) });
    });
    // the check read its values from the text, and the app sets them: there is nothing to do here
    engine.register_fn("safe", |_: Map| {});
    let given = at_end.clone();
    engine.register_fn("on_end", move |function: FnPtr| {
        *given.lock().unwrap_or_else(PoisonError::into_inner) = Some(function);
    });
}
