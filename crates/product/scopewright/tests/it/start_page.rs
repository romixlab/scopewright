//! The start page as a script (SCR-13): designed from the start page's menu, changed, tried and used in the real app with the
//! real worker; the shipped and the plain page chosen again; a page that fails leaves the ways to start working.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::path::Path;
use sw_script_ui::{TRY, USE};
use sw_session_ui::NEW_PROJECT;
use sw_timeline_ui::{DEMO_TITLE, EMPTY_TITLE, OWN_TITLE};
use vc_settings::Files;

use crate::keep::until;
use crate::scripts_run::worker_beside;
use crate::settled::TestSession;
use crate::ui::{Settled, app_started};

const MENU: &str = "Start page";
const DESIGN: &str = "Design my start page";
const OWN: &str = "My start page";
const SHIPPED: &str = "Shipped start page";
const PLAIN: &str = "Plain start page";
/// What a page that is a script has over it.
const ANEW: &str = "Play from the start";
/// The label of the script tile's editor.
const TEXT: &str = "Script text";
/// The file of the own text in the app's folder.
const TEXT_FILE: &str = "start-page.rhai";
/// A page that plays until it is ended.
const PLAYS: &str =
    "capture.create_tracks(#{ tracks: [#{ name: \"My clock\", kind: \"Points\", unit: \"V\" }] });\nloop { sleep(q(\"50 ms\")); }\n";

/// The app at home in `folder`: its settings and its start page are kept there, and no variable or flag of this PC has a part.
fn at_home(folder: &Path, session: &TestSession) -> Harness<'static, Settled> {
    worker_beside();
    let tool = || sw_settings::tool("0.0.0");
    let files = Files { user: Some(folder.join("scopewright.toml")), ..Files::default() };
    let sources = scopewright::Sources::new(&tool(), files, |_| None, Vec::new());
    let h = app_started(session.clone(), scopewright::Layered::load(tool(), sources));
    h.state().app_mut().keep_start_page(&h.ctx, folder.to_owned());
    h
}

fn session() -> TestSession {
    TestSession::new("roman", [1; 16])
}

/// Has this PC play the shipped page as a script, or not.
fn shipped_by_script(folder: &Path, script_tour: bool) {
    std::fs::write(folder.join("scopewright.toml"), format!("[start]\nscript_tour = {script_tour}\n")).expect("the settings");
}

/// Writes `text` as the page this PC keeps, chosen.
fn kept(folder: &Path, text: &str) {
    std::fs::write(folder.join("scopewright.toml"), "[start]\npage = \"own\"\n").expect("the settings");
    std::fs::write(folder.join(TEXT_FILE), text).expect("the text");
}

/// Picks `entry` of the start page's menu.
fn pick(h: &mut Harness<'static, Settled>, entry: &str) {
    until(h, "the menu of the start page", |h| h.query_by_label(MENU).is_some());
    // in the frame where one page takes the place of another the menu stands elsewhere
    h.run_steps(2);
    h.get_by_label(MENU).click();
    until(h, entry, |h| h.query_by_label(entry).is_some());
    // the first frame of a menu only measures it: from the second on it is in its place
    h.run_steps(2);
    h.get_by_label(entry).click();
    h.run_steps(2);
}

#[test]
fn a_start_page_is_designed_tried_and_used_and_the_others_chosen_again() {
    let folder = tempfile::tempdir().expect("a folder");
    let session = session();
    let mut h = at_home(folder.path(), &session);
    until(&mut h, "the shipped page", |h| h.query_by_label(DEMO_TITLE).is_some());

    pick(&mut h, DESIGN);
    until(&mut h, "the script's tile as a start page", |h| h.query_by_label(USE).is_some());
    assert_eq!(
        session.commands().start_tried().map(|tried| tried.number),
        Some(1),
        "the text to begin from plays at once"
    );
    assert_eq!(
        session.commands().start_tried().map(|tried| tried.text.to_string()).as_deref(),
        Some(sw_script_ui::START_PAGE.text),
        "a copy of the shipped page"
    );
    until(&mut h, "a track of the page", |h| h.query_all_by_label("Lane settings").count() > 0);
    h.run_steps(4);
    h.get_by_label("playhead empty");

    h.get_by_label(TEXT).focus();
    h.run_steps(2);
    h.get_by_label(TEXT).type_text("\n// mine\n");
    h.run_steps(2);
    until(&mut h, "the check of the changed text", |h| !h.get_by_label(TRY).accesskit_node().is_disabled());
    h.get_by_label(TRY).click();
    until(&mut h, "the changed text plays", |_| {
        session.commands().start_tried().is_some_and(|tried| tried.text.contains("// mine"))
    });
    until(&mut h, "the last click is done", |h| !h.get_by_label(USE).accesskit_node().is_disabled());
    h.get_by_label(USE).click();
    until(&mut h, "the text is kept", |_| folder.path().join(TEXT_FILE).exists());
    let text = std::fs::read_to_string(folder.path().join(TEXT_FILE)).expect("the text");
    assert!(text.contains("// mine"), "{text}");
    let settings = || std::fs::read_to_string(folder.path().join("scopewright.toml")).expect("the settings");
    until(&mut h, "the page is chosen", |_| settings().contains("own"));

    drop(h);
    let mut h = at_home(folder.path(), &TestSession::new("roman", [2; 16]));
    until(&mut h, "the own page after a restart", |h| h.query_by_label(OWN_TITLE).is_some());
    h.get_by_label(EMPTY_TITLE);
    pick(&mut h, PLAIN);
    until(&mut h, "the plain page", |h| {
        h.query_by_label(OWN_TITLE).is_none() && h.query_by_label(EMPTY_TITLE).is_some()
    });
    pick(&mut h, SHIPPED);
    until(&mut h, "the shipped page again", |h| h.query_by_label(DEMO_TITLE).is_some());
    pick(&mut h, OWN);
    until(&mut h, "the own page again: its text was kept", |h| h.query_by_label(OWN_TITLE).is_some());
}

#[test]
fn a_refused_command_shows_its_reason_and_cannot_be_used() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut h = at_home(folder.path(), &session());
    pick(&mut h, DESIGN);
    until(&mut h, "the script's tile as a start page", |h| h.query_by_label(USE).is_some());
    h.get_by_label(TEXT).focus();
    h.run_steps(2);
    h.get_by_label(TEXT).type_text("\nscripts.list();\n");
    until(&mut h, "the refusal", |h| h.query_by_label("1 thing is refused").is_some());
    assert!(h.get_by_label(USE).accesskit_node().is_disabled(), "a page the check refuses is not used");
    assert!(h.get_by_label(TRY).accesskit_node().is_disabled());
}

#[test]
fn a_page_that_fails_leaves_the_ways_to_start_working() {
    let folder = tempfile::tempdir().expect("a folder");
    kept(folder.path(), "let a = 1;\nthrow \"no good\";\n");
    let mut h = at_home(folder.path(), &session());
    until(&mut h, "the line that names the fault", |h| {
        h.query_by_label_contains("Your start page stopped at line 2").is_some()
    });
    h.get_by_label(EMPTY_TITLE);
    h.get_by_label("Edit page");
    h.get_by_label("Use the shipped one").click();
    until(&mut h, "the shipped page", |h| h.query_by_label(DEMO_TITLE).is_some());
}

#[test]
fn a_new_project_ends_the_own_page_with_its_process_and_its_session() {
    let folder = tempfile::tempdir().expect("a folder");
    kept(folder.path(), PLAYS);
    let session = session();
    let mut h = at_home(folder.path(), &session);
    until(&mut h, "the own page's track", |h| h.query_by_label("My clock").is_some());
    h.get_by_label(NEW_PROJECT).click();
    until(&mut h, "the plain page", |h| {
        h.query_by_label(OWN_TITLE).is_none() && h.query_by_label(EMPTY_TITLE).is_some()
    });
    assert!(h.query_by_label("My clock").is_none(), "nothing of the page is left");
}

#[test]
fn the_setting_plays_the_shipped_page_as_a_script() {
    let folder = tempfile::tempdir().expect("a folder");
    shipped_by_script(folder.path(), true);
    let mut h = at_home(folder.path(), &session());
    until(&mut h, "the script's first lane", |h| {
        h.query_by_label(ANEW).is_some() && h.query_by_label("GPIO port").is_some()
    });
    h.get_by_label(DEMO_TITLE);
    assert!(h.query_by_label(OWN_TITLE).is_none(), "it is not the person's");
    pick(&mut h, PLAIN);
    until(&mut h, "the plain page", |h| h.query_by_label(EMPTY_TITLE).is_some());
    assert!(h.query_by_label(ANEW).is_none(), "the script ended");
}

#[test]
fn without_the_setting_the_shipped_page_is_the_loop() {
    let folder = tempfile::tempdir().expect("a folder");
    shipped_by_script(folder.path(), false);
    let mut h = at_home(folder.path(), &session());
    until(&mut h, "the loop's first lane", |h| h.query_by_label("GPIO port").is_some());
    h.get_by_label(DEMO_TITLE);
    assert!(h.query_by_label(ANEW).is_none(), "no script plays");
}
