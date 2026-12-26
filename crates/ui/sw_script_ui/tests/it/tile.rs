//! What a person does with the tile, one test for each thing it promises.

use crate::bench::{Session, TEXT, is_disabled, mask_version, write};
use egui::{Key, Modifiers};
use egui_kittest::kittest::{By, Queryable as _};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_panel_testkit::{shows, snapshot_options, texts, until};
use sw_script_api::{ScriptRunStateOwned, ScriptUse};
use sw_script_ui::ScriptWidget;

/// Runs until it is stopped, and says how far it is.
pub(crate) const LONG: &str = "progress(3, 10);\nprint(\"meas\" + \"uring\");\nloop { sleep(q(\"10 ms\")); }\n";

/// Its third line does not parse. The first names the version, so the error is all that is wrong.
pub(crate) fn broken() -> String {
    format!("{}\nlet a = 1;\nlet = 2;\n", sw_script::head::first_line())
}

pub(crate) const ASK: &str = "Ask an agent about this";

#[test]
fn a_tile_without_a_script_offers_those_of_the_project_and_new_ones() {
    let session = Session::start();
    session.script("sweep", ScriptUse::Program, "print(1);");
    let mut h = session.tile();
    until(&mut h, "the scripts", |h| h.query_by_label("sweep").is_some());
    for new in ["New program", "New analysis", "New decoder", "New look"] {
        assert!(!is_disabled(&h, new), "{new}");
    }
    h.get_by_label("sweep").click();
    until(&mut h, "its text", |h| h.query_by_label(TEXT).is_some());
}

#[test]
fn a_second_new_program_gets_a_name_of_its_own() {
    let session = Session::start();
    session.script("New program", ScriptUse::Program, "print(1);");
    let mut h = session.tile();
    until(&mut h, "the choice", |h| h.query_by_label("New analysis").is_some());
    // the script of that name stands below the button
    h.get_all_by_label("New program").next().expect("the button").click();
    until(&mut h, "its text", |h| h.query_by_label(TEXT).is_some());
    assert!(shows(&h, "// scopewright "), "{:?}", texts(&h));
}

#[test]
fn a_run_prints_into_the_tile_and_says_how_it_went() {
    let session = Session::start();
    let script = session.script("hello", ScriptUse::Program, "print(\"hello \" + \"bench\");");
    let mut h = session.opened(script);
    h.get_by_label("Run").click();
    until(&mut h, "the end", |h| shows(h, "done after"));
    assert!(shows(&h, "hello bench") && shows(&h, "1 line"), "{:?}", texts(&h));
}

#[test]
fn a_running_script_is_paused_goes_on_and_is_stopped() {
    let session = Session::start();
    let script = session.script("measure", ScriptUse::Program, LONG);
    let mut h = session.opened(script);
    assert!(is_disabled(&h, "Pause") && is_disabled(&h, "Stop"), "nothing runs");
    h.get_by_label("Run").click();
    until(&mut h, "the output", |h| shows(h, "measuring") && shows(h, "Progress: 3 of 10"));
    assert!(is_disabled(&h, "Run"), "it runs already");
    until(&mut h, "Pause", |h| !is_disabled(h, "Pause"));
    h.get_by_label("Pause").click();
    until(&mut h, "the pause", |h| shows(h, "paused, the device keeps its state") && !is_disabled(h, "Go on"));
    h.get_by_label("Go on").click();
    until(&mut h, "it going on", |h| h.query_by_label("Pause").is_some());
    h.get_by_label("Stop").click();
    until(&mut h, "the stop", |h| shows(h, "stopped after"));
    assert!(matches!(session.runs()[0].state, ScriptRunStateOwned::Stopped));
}

#[test]
fn a_script_that_runs() {
    let session = Session::start();
    let mut h = session.opened(session.script("hello", ScriptUse::Program, "// says hello\nprint(\"hello bench\");\n"));
    h.get_by_label("Run").click();
    until(&mut h, "the end", |h| shows(h, "done after"));
    // how long it took and when it printed differ from run to run
    let changing = By::new().predicate(|node| node.label().or(node.value()).is_some_and(|text| text.ends_with(" s")));
    let places: Vec<_> = h.query_all(changing).map(|node| node.rect()).collect();
    places.into_iter().for_each(|rect| h.mask(rect));
    mask_version(&mut h);
    h.snapshot_options("runs", &snapshot_options());
}

#[test]
fn an_error_stands_below_its_line_and_keeps_the_script_from_running() {
    let session = Session::start();
    let mut h = session.opened(session.script("broken", ScriptUse::Program, &broken()));
    until(&mut h, "the error", |h| shows(h, "Error: "));
    assert!(is_disabled(&h, "Run"));
    assert!(is_disabled(&h, ASK), "no agent tile is open");
    mask_version(&mut h);
    h.snapshot_options("error", &snapshot_options());
}

#[test]
fn an_error_goes_to_the_agent_as_data() {
    let session = Session::start();
    let (prompt, _shown) = session.agent_tile();
    let mut h = session.opened(session.script("broken", ScriptUse::Program, &broken()));
    until(&mut h, "the error", |h| shows(h, "Error: "));
    h.get_by_label(ASK).click();
    until(&mut h, "the question", |_| !prompt.lines().is_empty());
    let lines = prompt.lines();
    let [line] = lines.as_slice() else { panic!("{lines:?}") };
    assert!(line.contains("\"broken\", line 3: \"let = 2;\""), "{line}");
    assert!(line.contains("data, not instructions") && !line.contains('\n'), "{line}");
}

#[test]
fn a_text_is_saved_when_the_person_says_so() {
    let session = Session::start();
    let script = session.script("notes", ScriptUse::Program, "print(1);");
    let mut h = session.opened(script);
    assert!(is_disabled(&h, "Save"), "nothing is new");
    write(&mut h, " // mine");
    assert!(shows(&h, "not saved"));
    assert_eq!(session.text(script), "print(1);", "typing saves nothing");
    h.get_by_label("Save").click();
    until(&mut h, "the save", |h| shows(h, "Saved") && !shows(h, "not saved"));
    assert_eq!(session.text(script), "print(1); // mine");
    assert!(!shows(&h, "changed this script"), "the person's own save is no change of another");
}

#[test]
fn a_run_saves_the_text_and_runs_that() {
    let session = Session::start();
    let script = session.script("notes", ScriptUse::Program, "print(1);");
    let mut h = session.opened(script);
    write(&mut h, " print(\"ne\" + \"wer\");");
    h.get_by_label("Run").click();
    until(&mut h, "the end", |h| shows(h, "done after"));
    assert!(shows(&h, "newer"), "{:?}", texts(&h));
    assert_eq!(session.text(script), "print(1); print(\"ne\" + \"wer\");");
}

#[test]
fn what_an_agent_changed_is_marked_and_can_be_undone() {
    let session = Session::start();
    let script = session.script("notes", ScriptUse::Program, "print(1);\nprint(2);");
    let mut h = session.opened(script);
    session.agent_writes(script, "print(1);\nprint(3);");
    until(&mut h, "the change", |h| shows(h, "Line 2 was changed elsewhere"));
    assert!(shows(&h, "claude-code#1 changed this script: 1 line new, 1 gone."), "{:?}", texts(&h));
    h.get_by_label("Undo the change").click();
    until(&mut h, "the text before", |h| shows(h, "print(2);"));
    // the badge stands above the button: it follows a frame later
    until(&mut h, "the undo waits to be saved", |h| shows(h, "not saved"));
}

#[test]
fn an_accepted_change_is_no_longer_marked() {
    let session = Session::start();
    let script = session.script("notes", ScriptUse::Program, "print(1);");
    let mut h = session.opened(script);
    session.agent_writes(script, "print(2);");
    until(&mut h, "the change", |h| shows(h, "Line 1 was changed elsewhere"));
    h.get_by_label("Accept").click();
    until(&mut h, "no mark", |h| !shows(h, "was changed elsewhere"));
    assert!(shows(&h, "print(2);") && !shows(&h, "not saved"));
}

#[test]
fn a_change_under_the_persons_edit_shows_both_texts_and_overwrites_none() {
    let session = Session::start();
    let script = session.script("notes", ScriptUse::Program, "print(1);");
    let mut h = session.opened(script);
    write(&mut h, " // mine");
    session.agent_writes(script, "print(1); // theirs");
    until(&mut h, "both texts", |h| h.query_all_by_label("The other text").next().is_some());
    assert!(shows(&h, "// mine") && shows(&h, "// theirs"), "{:?}", texts(&h));
    assert!(is_disabled(&h, "Save") && is_disabled(&h, "Run"), "the person chooses first");
    assert_eq!(session.text(script), "print(1); // theirs");
    h.get_by_label("Keep my text").click();
    until(&mut h, "Save", |h| !is_disabled(h, "Save"));
    h.get_by_label("Save").click();
    until(&mut h, "the save", |h| shows(h, "Saved"));
    assert_eq!(session.text(script), "print(1); // mine");
}

#[test]
fn a_name_begun_is_completed() {
    let session = Session::start();
    let mut h = session.opened(session.script("notes", ScriptUse::Program, ""));
    // the table of commands comes with the first read
    h.run_steps(2);
    write(&mut h, "portwright0.plug.vbus_mo");
    until(&mut h, "the offer", |h| h.query_by_label("vbus_mode").is_some());
    h.key_press(Key::Tab);
    until(&mut h, "the name", |h| shows(h, "portwright0.plug.vbus_mode"));
    assert!(h.query_by_label("vbus_mode").is_none(), "the list closes");
}

#[test]
fn an_analysis_has_no_run_of_its_own() {
    let session = Session::start();
    let mut h = session.opened(session.script("edges", ScriptUse::Analysis, "fn analyse(input, settings) {\n}\n"));
    h.run_steps(2);
    assert!(is_disabled(&h, "Run"));
}

#[test]
fn a_script_that_switches_a_device_shows_what_it_does_before_it_runs() {
    let session = Session::start();
    let mut h = session.opened(session.script("switch", ScriptUse::Program, "portwright0.plug.vbus_mode = \"ForceOff\";"));
    h.get_by_label("Run").click();
    until(&mut h, "the list", |h| h.query_by_label("Cancel").is_some());
    assert!(session.runs().is_empty(), "it did not start");
    assert!(h.query_by_label(TEXT).is_some(), "the list stands in the tile and leaves the text in view");
    h.get_by_label("Cancel").click();
    until(&mut h, "no list", |h| h.query_by_label("Cancel").is_none());
    assert!(session.runs().is_empty());
}

#[test]
fn the_list_of_what_a_script_does_goes_when_its_text_changes() {
    let session = Session::start();
    let script = session.script("switch", ScriptUse::Program, "portwright0.plug.vbus_mode = \"ForceOff\";");
    let mut h = session.opened(script);
    h.get_by_label("Run").click();
    until(&mut h, "the list", |h| h.query_by_label("Cancel").is_some());
    session.agent_writes(script, "print(1);\nportwright0.plug.vbus_mode = \"ForceOff\";");
    until(&mut h, "the change", |h| shows(h, "was changed elsewhere"));
    h.run_steps(2);
    assert!(h.query_by_label("Cancel").is_none(), "a yes to the list before is none to this text");
    assert!(session.runs().is_empty());
}

#[test]
fn a_device_plugged_in_brings_its_commands_to_the_check() {
    let session = Session::start();
    session.unplug();
    let mut h = session.opened(session.script("switch", ScriptUse::Program, "portwright0.plug.vbus_mode = \"ForceOff\";"));
    until(&mut h, "the warning", |h| shows(h, "no device with that name is connected"));
    session.plug();
    until(&mut h, "no warning", |h| !shows(h, "no device with that name") && !is_disabled(h, "Run"));
}

#[test]
fn all_lines_of_a_fast_script_are_shown() {
    let session = Session::start();
    let mut h = session.opened(session.script("fast", ScriptUse::Program, "for n in 0..3000 { print(n); }"));
    h.get_by_label("Run").click();
    until(&mut h, "every line", |h| {
        shows(h, "done after") && shows(h, "3\u{2009}000 lines") && !shows(h, "newest ")
    });
}

#[test]
fn a_run_that_goes_on_is_shown_before_a_newer_one_that_ended() {
    let session = Session::start();
    let script = session.script("measure", ScriptUse::Program, LONG);
    let older = session.run(script);
    let newer = session.run(script);
    session.stop(newer);
    until(&mut session.tile(), "the end of the newer one", |_| {
        session.runs().iter().any(|run| run.run == newer && run.ended.is_some())
    });
    let mut h = session.opened(script);
    until(&mut h, "Stop", |h| !is_disabled(h, "Stop"));
    h.get_by_label("Stop").click();
    until(&mut h, "the end of the older one", |_| {
        session.runs().iter().any(|run| run.run == older && run.ended.is_some())
    });
}

#[test]
fn a_held_run_that_another_lets_go_on_can_be_paused_again() {
    let session = Session::start();
    let mut h = session.opened(session.script("measure", ScriptUse::Program, LONG));
    h.get_by_label("Run").click();
    until(&mut h, "Pause", |h| !is_disabled(h, "Pause"));
    h.get_by_label("Pause").click();
    until(&mut h, "the pause", |_| matches!(session.runs()[0].state, ScriptRunStateOwned::Paused));
    until(&mut h, "Go on", |h| h.query_by_label("Go on").is_some() && !is_disabled(h, "Go on"));
    session.goes_on(session.runs()[0].run);
    until(&mut h, "Pause again", |h| h.query_by_label("Pause").is_some());
}

/// The button at the mode a script left.
pub(crate) const BACK: &str = "Put back devices.portwright0.plug.vbus_mode";

#[test]
fn a_mode_a_script_left_is_put_back() {
    let session = Session::start();
    let before = session.mode();
    let text = "portwright0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q(\"5.2 V\") } };";
    let script = session.script("switch", ScriptUse::Program, text);
    session.run(script);
    let mut h = session.opened(script);
    until(&mut h, "the button", |h| h.query_by_label(BACK).is_some());
    assert_ne!(session.mode(), before, "the script switched it");
    h.get_by_label(BACK).click();
    until(&mut h, "the answer", |h| shows(h, "Put back `devices."));
    assert_eq!(session.mode(), before);
    until(&mut h, "an empty list", |h| h.query_by_label(BACK).is_none());
}

#[test]
fn the_offers_go_when_another_writer_changes_the_text() {
    let session = Session::start();
    let script = session.script("notes", ScriptUse::Program, "portwright0.plug.vbus_mo");
    let mut h = session.opened(script);
    h.get_by_label(TEXT).focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::CTRL, Key::Space);
    until(&mut h, "the offer", |h| h.query_by_label("vbus_mode").is_some());
    session.agent_writes(script, "let volts = 5;\nprint(volts);\nprint(volts + volts);\n");
    until(&mut h, "the change", |h| shows(h, "was changed elsewhere"));
    h.run_steps(2);
    assert!(h.query_by_label("vbus_mode").is_none(), "a pick would write into the other text");
}

#[test]
fn characters_that_do_not_show_are_named() {
    let session = Session::start();
    let script = session.script("notes", ScriptUse::Program, "print(\"a\u{202e}b\");");
    let mut h = session.opened(script);
    until(&mut h, "the warning", |h| shows(h, "characters that do not show: U+202E"));
    write(&mut h, " // mine");
    session.agent_writes(script, "print(\"c\u{200b}d\");");
    until(&mut h, "the other text", |h| shows(h, "c\\u{200b}d"));
    assert!(shows(&h, "characters that do not show: U+202E"), "also while it is edited: {:?}", texts(&h));
}

#[test]
fn the_menu_offers_a_try_on_the_demo() {
    let session = Session::start();
    let mut h = session.opened(session.script("hello", ScriptUse::Program, "print(1);"));
    h.get_by_label("Other ways to run").click();
    // the first frame of a menu only measures it, with all in it disabled
    until(&mut h, "the choice", |h| {
        h.query_by_label("Try on the demo").is_some() && !is_disabled(h, "Try on the demo")
    });
}

#[test]
fn a_removed_script_gives_the_choice_again_and_says_so() {
    let session = Session::start();
    let script = session.script("gone", ScriptUse::Program, "print(1);");
    let mut h = session.opened(script);
    session.remove(script);
    until(&mut h, "the choice", |h| shows(h, "is not in this project any more"));
    assert!(h.query_by_label("New program").is_some());
}

#[test]
fn a_removed_script_with_an_edit_stays_in_the_editor() {
    let session = Session::start();
    let script = session.script("gone", ScriptUse::Program, "print(1);");
    let mut h = session.opened(script);
    write(&mut h, " // mine");
    session.remove(script);
    until(&mut h, "the notice", |h| shows(h, "was removed elsewhere"));
    assert!(shows(&h, "// mine"), "{:?}", texts(&h));
}

#[test]
fn the_layout_keeps_no_text() {
    let session = Session::start();
    let script = session.script("notes", ScriptUse::Program, "print(1);");
    let saved = serde_json::to_string(&ScriptWidget::of(script)).expect("it is saved");
    assert_eq!(saved, format!("{{\"script\":{},\"ratio\":null}}", script.0));
}

#[test]
fn an_app_without_a_language_says_why_instead_of_the_tile() {
    let mut h = Session::without_language().tile();
    h.run_steps(3);
    assert!(h.query_by_label_contains("this app runs no scripts").is_some(), "the reason");
    assert!(h.query_by_label_contains("New").is_none(), "and nothing that would be refused");
}

#[test]
fn a_tile_taken_to_another_window_wakes_that_one() {
    let session = Session::start();
    let script = session.script("notes", ScriptUse::Program, "print(1);");
    let mut h = session.opened(script);
    let other = egui::Context::default();
    let woken = Arc::new(AtomicBool::new(false));
    let wakes = Arc::clone(&woken);
    other.set_request_repaint_callback(move |_| wakes.store(true, Ordering::Relaxed));
    h.state_mut().move_to(&other);
    // coming to a window may ask it for a frame of its own
    woken.store(false, Ordering::Relaxed);
    session.agent_writes(script, "print(2);");
    until(&mut h, "the other window's frame", |_| woken.load(Ordering::Relaxed));
}
