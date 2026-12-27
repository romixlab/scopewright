//! `session.demo` with its data made by the Rust scenes and by the script `demo data` (SCR-13).

use futures_lite::future::block_on;
use std::fmt::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_actors::{Actors, Settings as ActorSettings};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::Session as _;
use sw_commands::Commands;
use sw_script_rhai::Rhai;
use sw_session_host::{Clock as _, SystemClock, Threads};
use sw_settings::project_keys::Base;
use sw_settings::{ScriptsSettings, Settings};
use wire_weaver::CallContext;

/// How often each is opened, in a process of its own.
const OPENS: usize = 5;

/// How long one demo took to open.
fn opened(by_script: bool) -> Duration {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("bench", ActorSettings::default(), clock.now()).expect("the person joins");
    let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [7; 16]);
    let mut settings = Settings::default();
    settings.start.script_tour = true;
    commands.use_settings(Base::new(settings, &[]));
    if by_script {
        commands.use_scripts(Arc::new(Rhai), ScriptsSettings::default());
    }
    let served = commands.served();
    let from = Instant::now();
    block_on(served.session().demo(&CallContext::local())).expect("the demo opens");
    from.elapsed()
}

/// The table of both.
pub(crate) fn run() -> String {
    let mut table = "| The demo's data from | Shortest | Longest |\n|---|---:|---:|\n".to_owned();
    for (from, by_script) in [("the Rust scenes", false), ("the script", true)] {
        let took: Vec<Duration> = (0..OPENS).map(|_| opened(by_script)).collect();
        let (shortest, longest) = (took.iter().min().expect("some"), took.iter().max().expect("some"));
        writeln!(table, "| {from} | {:.2} s | {:.2} s |", shortest.as_secs_f64(), longest.as_secs_f64()).expect("a string");
    }
    table
}
