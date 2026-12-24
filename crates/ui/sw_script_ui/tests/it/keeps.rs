//! What the tile does not lose: a typed text, what a run left on, and what was wrong with the text before an edit.

use crate::bench::{Session, TEXT, is_disabled, write};
use crate::tile::{BACK, LONG, broken};
use egui_kittest::kittest::Queryable as _;
use sw_panel_testkit::{shows, texts, until};
use sw_script_api::ScriptUse;

/// Leaves the dongle's plug switched on.
const LEAVES: &str = "portwright0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q(\"5.2 V\") } };";

/// The button that lets it stay on.
const LEAVE: &str = "Leave on devices.portwright0.plug.vbus_mode";

#[test]
fn a_typed_text_outlives_its_tile() {
    let session = Session::start();
    let script = session.script("notes", ScriptUse::Program, "print(1);");
    let mut h = session.opened(script);
    write(&mut h, " // mine");
    drop(h);
    assert_eq!(session.text(script), "print(1);", "closing a tile saves nothing");
    let mut h = session.opened(script);
    until(&mut h, "the typed text", |h| shows(h, "print(1); // mine") && shows(h, "not saved"));
    h.get_by_label("Save").click();
    until(&mut h, "the save", |h| shows(h, "Saved") && !shows(h, "not saved"));
    assert_eq!(session.text(script), "print(1); // mine");
}

#[test]
fn a_typed_text_waits_beside_what_an_agent_wrote_while_no_tile_was_open() {
    let session = Session::start();
    let script = session.script("notes", ScriptUse::Program, "print(1);");
    let mut h = session.opened(script);
    write(&mut h, " // mine");
    drop(h);
    session.agent_writes(script, "print(1); // theirs");
    let mut h = session.opened(script);
    until(&mut h, "both texts", |h| h.query_all_by_label("The other text").next().is_some());
    assert!(shows(&h, "// mine") && shows(&h, "// theirs"), "{:?}", texts(&h));
}

#[test]
fn a_typed_text_is_saved_with_the_project_while_a_script_runs() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let file = folder.path().join("bench.wwt");
    let session = Session::on_files(folder.path());
    session.save_as(&file);
    let running = session.script("measure", ScriptUse::Program, LONG);
    let script = session.script("notes", ScriptUse::Program, "print(1);");
    session.save_as(&file);
    assert!(!session.is_unsaved());
    let run = session.run(running);
    let mut h = session.opened(script);
    write(&mut h, " // mine");
    assert!(session.is_unsaved(), "a typed text is unsaved work");
    session.save_as(&file);
    assert!(!session.is_unsaved());
    assert_eq!(session.text(script), "print(1); // mine");
    until(&mut h, "no edit", |h| !shows(h, "not saved"));
    assert!(shows(&h, "print(1); // mine") && !shows(&h, "changed this script"), "{:?}", texts(&h));
    session.stop(run);
}

#[test]
fn what_a_run_left_on_stays_listed_over_the_next_run_until_the_person_leaves_it_on() {
    let session = Session::start();
    let before = session.mode();
    let script = session.script("switch", ScriptUse::Program, LEAVES);
    session.run(script);
    let mut h = session.opened(script);
    until(&mut h, "the button", |h| h.query_by_label(BACK).is_some());
    session.agent_writes(script, LONG);
    let next = session.run(script);
    until(&mut h, "the next run", |h| shows(h, "measuring"));
    assert!(h.query_by_label(BACK).is_some(), "it is still on: {:?}", texts(&h));
    h.get_by_label(LEAVE).click();
    until(&mut h, "an empty list", |h| h.query_by_label(BACK).is_none());
    assert_ne!(session.mode(), before, "the device was not touched");
    session.stop(next);
    until(&mut h, "the end", |h| shows(h, "stopped after"));
    assert!(h.query_by_label(BACK).is_none(), "the person said it once");
}

#[test]
fn an_error_stays_at_its_line_while_the_person_mends_another() {
    let session = Session::start();
    let mut h = session.opened(session.script("broken", ScriptUse::Program, &broken()));
    until(&mut h, "the error", |h| shows(h, "Error: "));
    write(&mut h, "// more");
    assert!(shows(&h, "Error: ") && shows(&h, "in the text last saved"), "{:?}", texts(&h));
    assert!(!is_disabled(&h, "Run"), "a run saves and checks what is there now");
}

#[test]
fn a_stop_says_it_was_asked_for_until_the_run_ended() {
    let session = Session::start();
    let script = session.script("measure", ScriptUse::Program, LONG);
    let mut h = session.opened(script);
    h.get_by_label("Run").click();
    until(&mut h, "Stop", |h| shows(h, "measuring") && !is_disabled(h, "Stop"));
    h.get_by_label("Stop").click();
    until(&mut h, "the answer", |h| shows(h, "Told to stop"));
    until(&mut h, "the end", |h| shows(h, "stopped after"));
    assert!(h.query_by_label(TEXT).is_some());
}
