//! Scripts in Rhai: what they may use, and one of each kind against what it runs on in the app.

mod analyses;
mod bytes;
mod check_examples;
mod checks;
mod data;
mod decoders;
mod demo_data;
mod effects;
mod ends;
mod entry_examples;
mod examples;
mod files;
mod filters;
mod gate;
mod lane_filters;
mod limits;
mod looks;
mod names;
mod programs;
mod ready;
mod safe;
mod shapes;
mod signals;
mod start_loop;
mod start_page;
mod table;
mod tour;
mod tracks;
mod values;

use std::sync::Arc;
use sw_script::{FakeHost, Fault, Host, Language, Limits};
use sw_script_rhai::Rhai;

/// A track in a script, with a run and a track as a store numbers them.
const TRACK: &str =
    r#"#{ run: #{ nonce: 506381209866536711, record: from_hex("ec1532f097f7600a6cfc4ea357d61933") }, track: "10494662206438248775" }"#;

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
