//! Scripts in Rhai: what they may use, and one of each kind against what it runs on in the app.

mod analyses;
mod bytes;
mod checks;
mod decoders;
mod effects;
mod ends;
mod examples;
mod gate;
mod limits;
mod programs;
mod table;
mod values;

use std::sync::Arc;
use sw_script::{FakeHost, Fault, Host, Language, Limits};
use sw_script_rhai::Rhai;

/// Runs `text` on `host` within `limits`.
fn run_within(text: &str, host: &Arc<FakeHost>, limits: &Limits) -> Result<(), Fault> {
    let host: Arc<dyn Host> = host.clone();
    Rhai.run(text, &host, limits)
}

/// Runs `text` on `host`.
fn run(text: &str, host: &Arc<FakeHost>) -> Result<(), Fault> {
    run_within(text, host, &Limits::default())
}

/// The lines `text` prints.
fn printed(text: &str) -> Vec<String> {
    let host = Arc::new(FakeHost::default());
    run(text, &host).expect("it runs");
    host.lines()
}
