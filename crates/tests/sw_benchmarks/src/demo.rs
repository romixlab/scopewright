//! `session.demo` with its data made by the Rust scenes and by the script `demo data` (SCR-13), and where the time goes.

use crate::timed::{Book, Timed};
use futures_lite::future::block_on;
use std::fmt::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_actors::{Actors, Settings as ActorSettings};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::Session as _;
use sw_commands::Commands;
use sw_script::Language;
use sw_script_process::Processes;
use sw_script_rhai::Rhai;
use sw_session_host::{Clock as _, SystemClock, Threads};
use sw_settings::project_keys::Base;
use sw_settings::{ScriptsSettings, Settings};
use wire_weaver::CallContext;

/// How often each is opened, in a session of its own.
const OPENS: usize = 5;

/// How long one demo took to open, its data made by a script of `language` or by the scenes.
fn opened(language: Option<Arc<dyn Language>>) -> Duration {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("bench", ActorSettings::default(), clock.now()).expect("the person joins");
    let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [7; 16]);
    let mut settings = Settings::default();
    settings.start.script_tour = true;
    commands.use_settings(Base::new(settings, &[]));
    if let Some(language) = language {
        commands.use_scripts(language, ScriptsSettings::default());
    }
    let served = commands.served();
    let from = Instant::now();
    block_on(served.session().demo(&CallContext::local())).expect("the demo opens");
    from.elapsed()
}

/// The shortest and the longest of some opens, with the book of the shortest.
fn opens(language: Option<Arc<dyn Language>>) -> (Duration, Duration, Book) {
    let timed = language.map(|inner| Arc::new(Timed::new(inner)));
    let mut took: Vec<(Duration, Book)> = (0..OPENS)
        .map(|_| {
            let whole = opened(timed.clone().map(|timed| timed as Arc<dyn Language>));
            (whole, timed.as_ref().map(|timed| timed.take()).unwrap_or_default())
        })
        .collect();
    took.sort_by_key(|(whole, _)| *whole);
    let longest = took.last().expect("some").0;
    let (shortest, book) = took.swap_remove(0);
    (shortest, longest, book)
}

/// The tables: each way's time, and the parts of the shortest open of each script.
pub(crate) fn run() -> String {
    let worker = std::env::current_exe().expect("the program's own path").with_file_name(sw_script_process::WORKER);
    let mut ways: Vec<(&str, Option<Arc<dyn Language>>)> =
        vec![("the Rust scenes", None), ("the script, in this process", Some(Arc::new(Rhai)))];
    if worker.is_file() {
        ways.push((
            "the script, in a worker as in the app",
            Some(Arc::new(Processes::new(Arc::new(Rhai), Some(worker)))),
        ));
    }
    let mut table = "| The demo's data from | Shortest | Longest |\n|---|---:|---:|\n".to_owned();
    let mut parts = String::new();
    for (from, language) in ways {
        let is_script = language.is_some();
        let (shortest, longest, book) = opens(language);
        writeln!(table, "| {from} | {} | {} |", millis(shortest), millis(longest)).expect("a string");
        if is_script {
            parts.push_str(&parts_of(from, shortest, &book));
        }
    }
    format!("{table}{parts}")
}

fn millis(time: Duration) -> String {
    format!("{:.0} ms", time.as_secs_f64() * 1_000.0)
}

/// Where the time of one open went: the script by itself, its calls by command, what comes before and after it, and when
/// each part of the data was begun.
fn parts_of(from: &str, whole: Duration, book: &Book) -> String {
    let mut table = format!("\n| Of {from} | Calls | Time |\n|---|---:|---:|\n");
    let called: Duration = book.calls.values().map(|(_, took)| *took).sum();
    let mut row = |what: &str, calls: usize, took| writeln!(table, "| {what} | {calls} | {} |", millis(took)).expect("a string");
    row("the script itself, and the way to its host", 0, book.run.saturating_sub(called));
    for (path, (calls, took)) in &book.calls {
        row(path, *calls, *took);
    }
    row("before and after the script", 0, whole.saturating_sub(book.run));
    let begun: Vec<String> = book.made.iter().map(|at| millis(*at)).collect();
    writeln!(table, "\nIts parts begin at {}, and it ends at {}.", begun.join(", "), millis(book.run)).expect("a string");
    table
}
