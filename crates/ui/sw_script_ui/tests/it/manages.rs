//! The scripts of the project from an open tile: another one, a new one, a new name, a removal, and the agent to ask.

use crate::bench::{Session, TEXT, is_disabled, write};
use crate::tile::{ASK, LONG, broken};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use sw_agent::TileId;
use sw_panel_testkit::{Opened, shows, texts, until};
use sw_script_api::ScriptUse;

/// The button of the script's name.
const MENU: &str = "Another script";

/// Opens the menu of `label` and waits until its entry `entry` takes a click.
fn open_menu(h: &mut Harness<'_, Opened>, label: &str, entry: &str) {
    h.get_by_label(label).click();
    // the first frame of a menu only measures it, with all in it disabled
    until(h, entry, |h| h.query_by_label(entry).is_some() && !is_disabled(h, entry));
}

#[test]
fn an_open_tile_goes_to_another_script_and_back_with_the_typed_text() {
    let session = Session::start();
    let script = session.script("notes", ScriptUse::Program, "print(1);");
    session.script("sweep", ScriptUse::Program, "print(2);");
    let mut h = session.opened(script);
    write(&mut h, " // mine");
    open_menu(&mut h, MENU, "sweep");
    assert!(is_disabled(&h, "notes"), "it is shown already");
    h.get_by_label("sweep").click();
    until(&mut h, "the other script", |h| shows(h, "print(2);"));
    assert!(!shows(&h, "// mine"), "{:?}", texts(&h));
    open_menu(&mut h, MENU, "notes");
    h.get_by_label("notes").click();
    until(&mut h, "the first one", |h| shows(h, "print(1); // mine"));
}

#[test]
fn an_open_tile_makes_a_new_script() {
    let session = Session::start();
    let mut h = session.opened(session.script("notes", ScriptUse::Program, "print(1);"));
    open_menu(&mut h, MENU, "New analysis");
    h.get_by_label("New analysis").click();
    until(&mut h, "its text", |h| h.query_by_label(TEXT).is_some() && !shows(h, "print(1);"));
    assert_eq!(session.names().len(), 2, "{:?}", session.names());
}

#[test]
fn two_clicks_on_new_make_one_script() {
    let session = Session::start();
    let mut h = session.tile();
    until(&mut h, "the choice", |h| {
        h.query_by_label("New program").is_some() && !is_disabled(h, "New program")
    });
    h.get_by_label("New program").click();
    h.step();
    if let Some(new) = h.query_by_label("New program") {
        new.click();
    }
    until(&mut h, "its text", |h| h.query_by_label(TEXT).is_some());
    h.run_steps(4);
    assert_eq!(session.names(), ["New program"]);
}

#[test]
fn a_script_gets_another_name_and_none_that_is_taken() {
    let session = Session::start();
    session.script("sweep", ScriptUse::Program, "print(2);");
    let mut h = session.opened(session.script("notes", ScriptUse::Program, "print(1);"));
    h.get_by_label("Rename").click();
    until(&mut h, "the field", |h| h.query_by_label("Script name").is_some());
    h.get_by_label("Script name").focus();
    h.run_steps(2);
    h.get_by_label("Script name").type_text(" 2");
    h.run_steps(2);
    h.get_by_label("Keep this name").click();
    until(&mut h, "the new name", |h| shows(h, "Renamed"));
    assert_eq!(session.names(), ["notes 2", "sweep"]);
}

#[test]
fn a_script_is_removed_once_it_ended_and_undo_brings_it_back() {
    let session = Session::start();
    let script = session.script("measure", ScriptUse::Program, LONG);
    let mut h = session.opened(script);
    let run = session.run(script);
    until(&mut h, "the run", |h| shows(h, "measuring") && is_disabled(h, "Remove"));
    session.stop(run);
    until(&mut h, "the end", |h| !is_disabled(h, "Remove"));
    h.get_by_label("Remove").click();
    until(&mut h, "the choice", |h| h.query_by_label("New program").is_some());
    assert!(session.names().is_empty() && !shows(&h, "not in this project any more"), "{:?}", texts(&h));
    session.undo();
    until(&mut h, "the script", |h| h.query_by_label("measure").is_some());
}

#[test]
fn the_person_chooses_which_agent_is_asked() {
    let session = Session::start();
    let (first, _first) = session.agent_tile();
    let (second, _second) = session.agent_in(TileId(8), "Reviewer");
    let mut h = session.opened(session.script("broken", ScriptUse::Program, &broken()));
    until(&mut h, "the error", |h| shows(h, "Error: "));
    open_menu(&mut h, ASK, "Reviewer");
    h.get_by_label("Reviewer").click();
    until(&mut h, "the question", |_| !second.lines().is_empty());
    assert!(first.lines().is_empty(), "the other one is left alone");
}
