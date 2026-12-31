//! Scripts in Rhai, compiled to bytecode (SCR-1): programs, analyses (SCR-4), decoders (DEC-6) and looks
//! (SCR-12).
//!
//! [Rhai] is the one public type. Every engine is made in `engine`, from `sw_script_engine`, with its limits; nothing else makes one. A script
//! has no files, no network, no `eval` and no import, and reaches the app only through [sw_script::Host].
//!
//! The limits here end a script that computes, calls or prints without end. They do not bound the memory all its values
//! take together, nor how deep they nest: the process it runs in does (`sw_script_process`).

mod analyse;
mod bytes;
mod data;
mod decode;
mod engine;
mod functions;
mod item;
mod look;
mod node;
mod program;
mod signals;
mod value;
mod waits;
mod walk;

use std::sync::Arc;
use sw_decode_api::DecoderKind;
use sw_filter::{Filter, FilterError, Names};
use sw_script::{Checked, Fault, Go, Host, Language, Limits, Look, MadeTrack, Samples, Table, Value};
use sw_script_api::ScriptUse;

/// The language of Scopewright's scripts.
#[derive(Debug, Clone, Copy, Default)]
pub struct Rhai;

impl Language for Rhai {
    fn check(&self, text: &str, used_as: ScriptUse, table: &Table) -> Checked {
        walk::check(text, used_as, table)
    }

    fn run(&self, text: &str, host: &Arc<dyn Host>, limits: &Limits) -> Result<(), Fault> {
        program::run(text, host, limits)
    }

    fn analyse(
        &self,
        text: &str,
        input: &Arc<dyn Samples>,
        settings: &Value,
        limits: &Limits,
        go: Arc<dyn Fn() -> Go + Send + Sync>,
    ) -> Result<Vec<MadeTrack>, Fault> {
        analyse::run(text, input, settings, limits, go)
    }

    fn settings(&self, text: &str, limits: &Limits, go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<Value, Fault> {
        analyse::settings(text, limits, go)
    }

    fn decoder(&self, name: &str, text: &str, limits: &Limits, go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<DecoderKind, Fault> {
        decode::kind(name, text, limits, go)
    }

    fn filter(&self, text: &str, names: &dyn Names) -> Result<Filter, FilterError> {
        walk::filter::filter(text, names)
    }

    fn look(&self, text: &str, limits: &Limits, go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<Box<dyn Look>, Fault> {
        look::look(text, limits, &go)
    }
}
