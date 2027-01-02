//! The gate of the script that writes the demo's data, call by call.

use crate::commands::Commands;
use futures_lite::future::block_on;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_actors::{Actors, Connection, Settings};
use sw_demo_commands::gates::{Allowed, BYTES_MAX, COMMANDS, Counts, Filling, TRACKS_MAX, filling};
use sw_script::{CommandKind, Table, unasked};
use sw_session_host::{SystemClock, Threads};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathOp};

fn commands() -> Commands {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("roman", Settings::default(), sw_session_host::Clock::now(&*clock)).expect("the person joins");
    Commands::new(Arc::new(actors), clock, Arc::new(Threads), [7; 16])
}

/// The gate of the first part.
fn gate(commands: &Commands) -> Filling<Arc<dyn ByPath>> {
    filling(&commands.process, Connection::LOCAL, (0, Arc::default(), Arc::new(Counts::default())))
}

fn table(commands: &Commands) -> Table {
    let mut table = Table::default();
    table.add("", &[], &gate(commands).api().expect("the commands have a model"));
    table
}

#[test]
fn only_the_commands_that_make_and_fill_tracks_pass() {
    let commands = commands();
    let gate = gate(&commands);
    let table = table(&commands);
    assert!(COMMANDS.iter().all(|path| unasked::UNASKED.contains(path) && table.find(path).is_some()));
    let methods = table.iter().filter(|command| command.kind == CommandKind::Method);
    let others: Vec<&str> = methods.map(|command| command.path.as_str()).filter(|path| !COMMANDS.contains(path)).collect();
    for named in ["session.open", "view.show", "capture.record", "scripts.run"] {
        assert!(others.contains(&named), "{named}");
    }
    for path in others {
        let ids = table.find(path).expect("a command").ids;
        let answer = block_on(gate.request(&CallContext::local(), &ids, PathOp::Call(Vec::new())));
        let error = answer.err().map(|error| error.to_string()).unwrap_or_default();
        assert!(error.contains("is refused"), "`{path}`: {error}");
    }
}

#[test]
fn a_call_past_the_limits_is_refused() {
    let commands = commands();
    let gate = gate(&commands);
    let api = gate.api().expect("the commands have a model");
    let table = table(&commands);
    let ids = table.find("capture.append_levels").expect("a command").ids;
    assert_eq!(gate.allow(&api, &ids, &PathOp::Call(vec![0; 8])), Ok(Allowed::Fills));
    gate.counts.bytes.store(BYTES_MAX, Ordering::Release);
    let refused = gate.allow(&api, &ids, &PathOp::Call(vec![0])).expect_err("past the size");
    assert!(refused.contains(&BYTES_MAX.to_string()), "{refused}");
    const { assert!(TRACKS_MAX >= 7, "the demo has 7 tracks") };
}
