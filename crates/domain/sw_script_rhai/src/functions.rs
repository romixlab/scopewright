//! The functions of a text that the app calls one by one, as a decoder's (DEC-6) and a look's (SCR-12).

use crate::bytes;
use crate::engine::{Meter, compile, engine, fault, meter};
use rhai::grain::{Program, Vm};
use rhai::{AST, CallFnOptions, Dynamic, Engine, Scope};
use std::sync::Arc;
use sw_script::{Fault, FaultKind, Go, Limits};

/// Why a script ends that its host stopped.
const STOPPED: &str = "stopped";

/// What is asked whether a script goes on.
pub type GoOn = Arc<dyn Fn() -> Go + Send + Sync>;

/// A text, compiled once for all calls.
pub struct Functions {
    engine: Engine,
    program: Program<'static>,
    meter: Arc<Meter>,
    go: GoOn,
    names: Vec<String>,
}

impl Functions {
    /// The functions of `text`. Each call has the steps of `limits`; `register` gives the engine what is not for every script.
    pub fn new(text: &str, limits: &Limits, go: &GoOn, register: impl FnOnce(&mut Engine)) -> Result<Self, Fault> {
        let mut engine = engine(limits);
        let look = Arc::clone(go);
        let meter = meter(&mut engine, limits.steps_max, move |_| look());
        bytes::register(&mut engine, &meter);
        register(&mut engine);
        let (ast, program) = compile(&engine, text)?;
        Ok(Self { engine, program, meter, go: Arc::clone(go), names: names(&ast) })
    }

    /// Fails with `message` when the text has no function `name`.
    pub fn need(&self, name: &str, message: &str) -> Result<(), Fault> {
        if self.has(name) {
            return Ok(());
        }
        Err(Fault { kind: FaultKind::Script, at: None, message: message.to_owned() })
    }

    /// Whether the text has a function `name`.
    pub fn has(&self, name: &str) -> bool {
        self.names.iter().any(|known| known == name)
    }

    /// What counts the steps of a call.
    pub fn meter(&self) -> &Arc<Meter> {
        &self.meter
    }

    /// Calls `name` with `args` and gives what it gave; one the text does not have gives `()`. A call that used up its steps
    /// fails with `too_long`.
    pub fn call(&self, name: &str, this: Option<&mut Dynamic>, args: Vec<Dynamic>, too_long: &str) -> Result<Dynamic, Fault> {
        self.meter.begin();
        self.call_on(name, this, args, too_long)
    }

    /// As [Self::call], with the steps that are left since [Meter::begin].
    pub fn call_on(&self, name: &str, this: Option<&mut Dynamic>, args: Vec<Dynamic>, too_long: &str) -> Result<Dynamic, Fault> {
        if !self.has(name) {
            return Ok(Dynamic::UNIT);
        }
        // a short call ends before the meter asks
        if (self.go)() == Go::End {
            return Err(Fault { kind: FaultKind::Stopped, at: None, message: STOPPED.to_owned() });
        }
        let options = CallFnOptions::new().eval_ast(false);
        let options = match this {
            Some(this) => options.bind_this_ptr(this),
            None => options,
        };
        let called = Vm::new(&self.engine).call_fn_with_options::<Dynamic>(options, &mut Scope::new(), &self.program, name, args);
        called.map_err(|error| {
            let fault = fault(error, &self.meter);
            if self.meter.is_out_of_steps() {
                Fault { message: too_long.to_owned(), ..fault }
            } else {
                fault
            }
        })
    }
}

/// The names of the functions of `ast`.
pub fn names(ast: &AST) -> Vec<String> {
    ast.iter_functions().map(|function| function.name.to_owned()).collect()
}
