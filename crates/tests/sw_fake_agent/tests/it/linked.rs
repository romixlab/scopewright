//! What the tile says of its agent's connection, and the prompt a new conversation starts with (AI-30).

use crate::tile::{command, enter, looked, press, restored, screen};
use crate::{Bench, FAKE, until};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::os::unix::fs::PermissionsExt as _;
use sw_agent::Here;
use sw_agent_ui::AgentWidget;

/// Words of the first prompt that no other line has.
const PROMPT: &str = "names the open project";

/// Makes `bench` a PC with a Claude: a script that shows its last argument and repeats what it is typed.
fn with_claude(bench: &Bench) {
    let claude = bench.folder.path().join("claude");
    let script = "#!/bin/sh\nfor word; do last=$word; done\necho \"last: $last\"\nexec cat\n";
    std::fs::write(&claude, script).expect("a scratch file");
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o700)).expect("it may be run");
    let file = bench.folder.path().join("agents.json");
    let here = Here {
        programs: [("claude".to_owned(), claude)].into(),
        ..Here::default()
    };
    here.write(&file).expect("a scratch file");
    bench.commands.agents().keep_in(file);
}

/// Waits until the script of [with_claude] showed its last argument: the screen, its lines joined.
fn last_argument(h: &mut Harness<'_, AgentWidget>) -> String {
    until("the script's line", || {
        h.step();
        let text = screen(h);
        text.contains("last: ").then(|| text.split_whitespace().collect::<Vec<_>>().join(" "))
    })
}

#[test]
fn the_tile_says_that_its_agent_connected_and_to_which_project() {
    let bench = Bench::new();
    bench.commands.agents().set_window(Some(bench.host.window().number()));
    let mut h = bench.tile();
    let folder = bench.folder.path().display();
    command(&mut h, &format!("env XDG_RUNTIME_DIR={folder} WW_RUNTIME_DIR= {FAKE} --server {FAKE} mcp"));
    until("the connection in the tile", || {
        h.step();
        h.query_by_label("connected").map(drop)
    });
    let project = bench.commands.session_info(bench.commands.focused()).expect("it is open").name;
    assert!(h.query_by_label(project.as_str()).is_some(), "the project's name");

    until("its prompt", || {
        h.step();
        screen(&h).contains("ready").then_some(())
    });
    enter(&bench, &mut h, "leave");
    until("the end of the connection", || {
        h.step();
        h.query_by_label("connection ended").map(drop)
    });
    assert!(h.query_by_label("connected").is_none());
}

#[test]
fn the_tile_says_why_no_agent_can_connect() {
    let bench = Bench::new();
    with_claude(&bench);
    let mut h = bench.tile();
    looked(&mut h);
    press(&mut h, "Claude", 0);
    last_argument(&mut h);
    assert!(h.query_by_label("not connected").is_some(), "the app takes no agents");
    assert!(h.query_by_label_contains("Turn on mcp.socket").is_some());

    bench.commands.agents().set_window(Some(bench.host.window().number()));
    h.step();
    assert!(h.query_by_label("connecting").is_some(), "it may still come");
}

#[test]
fn a_new_conversation_starts_with_the_prompt_and_a_resumed_one_does_not() {
    let bench = Bench::new();
    with_claude(&bench);
    bench.commands.agents().set_greets(true);
    let mut h = bench.tile();
    looked(&mut h);
    press(&mut h, "Claude", 0);
    let first = last_argument(&mut h);
    assert!(first.contains(PROMPT), "{first}");
    let kept = serde_json::to_string(h.state()).expect("a tile is kept");
    let tile = bench.commands.agents().seats().first().expect("it runs").tile;
    drop(h);
    bench.commands.agents().end(tile);

    let mut again = restored(&bench, &kept);
    looked(&mut again);
    press(&mut again, "Resume", 0);
    let resumed = last_argument(&mut again);
    assert!(!resumed.contains(PROMPT), "{resumed}");
    drop(again);
    bench.commands.agents().end(tile);

    bench.commands.agents().set_greets(false);
    let mut off = bench.tile();
    looked(&mut off);
    press(&mut off, "Claude", 0);
    let plain = last_argument(&mut off);
    assert!(!plain.contains(PROMPT), "turned off: {plain}");
}
