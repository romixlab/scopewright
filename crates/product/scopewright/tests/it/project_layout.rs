//! A project keeps its tiles (PLAT-8): a save takes the arrangement of the window that shows it, and an open lays
//! the tiles out again. A tile names its project in a band on its head while tiles of more than one project are open.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use std::collections::BTreeSet;
use std::path::Path;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{TrackRef, WidgetSourceOwned};
use sw_api::sw_layouts_api::Layouts as _;
use sw_api::sw_session_api::{Project as _, Session as _};
use sw_commands::Limits;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

use scopewright::session::Session;

use crate::analysis::bursts;
use crate::keep::{until, while_drawn};
use crate::settled::TestSession;
use crate::tabs::{at, current, focused};
use crate::ui::{Settled, app_on};

/// What a table shows in its title once it reads its track.
const READ_TABLE: &str = "Table of";

/// What a table is called whatever it shows.
const TABLE: &str = "Event table";

/// What the head of each lane of a timeline holds.
const LANE: &str = "info on ";

/// Opens a table of `track` in the window's layout, as an agent's `layouts.open_widget` does.
pub(crate) fn open_table(session: &Session, track: TrackRef) {
    let kind = MaxLen::new(sw_timeline_ui::EVENT_TABLE.to_owned()).expect("short");
    let source = Some(WidgetSourceOwned::Track(track));
    block_on(session.served().layouts().open_widget(&CallContext::local(), kind, source)).expect("a known kind");
}

/// A session on files under `root`, its untitled project at first. Its runs are its own, not those of
/// [saved_with_a_table]'s project, as with two starts of the app.
pub(crate) fn on_files(root: &Path) -> TestSession {
    seeded(root, [2; 16])
}

/// As [on_files], its runs made from `seed`.
fn seeded(root: &Path, seed: [u8; 16]) -> TestSession {
    TestSession::on_files("roman", seed, root.to_owned(), Limits::default()).expect("an untitled project")
}

/// Quits the app `h` over `session` as its exit does, so its project files open to write at once. A session only
/// dropped may be held a moment longer by a thread of its own, and the next open would be read-only.
pub(crate) fn quit(mut h: Harness<'static, Settled>, session: TestSession) {
    eframe::App::on_exit(h.state_mut());
    drop((h, session));
}

/// The keys of the tiles' owners in the main window.
fn owners(h: &Harness<'static, Settled>) -> BTreeSet<String> {
    h.state().shell().widgets().filter_map(|widget| widget.owner()).map(|owner| owner.key).collect()
}

/// A project at `file` saved with a table of its bursts open in the main window.
pub(crate) fn saved_with_a_table(root: &Path, file: &Path) {
    let session = seeded(root, [1; 16]);
    let output = bursts(&session, root);
    let mut h = app_on(session.clone());
    open_table(&session, output);
    until(&mut h, "the table reads its track", |h| h.query_by_label_contains(READ_TABLE).is_some());
    while_drawn(&mut h, session.served().session().project().save_as(&CallContext::local(), at(file))).expect("saved");
    quit(h, session);
}

#[test]
fn a_saved_project_opens_again_with_its_tiles() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("tables.wwt");
    saved_with_a_table(root.path(), &file);

    let again = on_files(root.path());
    let mut h = app_on(again.clone());
    until(&mut h, "the untitled project", |h| focused(h, sw_commands::UNTITLED));
    assert!(h.query_by_label_contains(READ_TABLE).is_none(), "a start shows no table");
    block_on(again.served().session().open(&CallContext::local(), at(&file))).expect("opened");
    until(&mut h, "the table back, reading its track", |h| h.query_by_label_contains(READ_TABLE).is_some());
}

/// The state of each XY view in `saved`, an arrangement.
fn xy_states(saved: &mut serde_json::Value) -> Vec<&mut serde_json::Value> {
    if saved.get("type").is_some_and(|kind| kind == "XyWidget") {
        return vec![saved];
    }
    match saved {
        serde_json::Value::Object(fields) => fields.iter_mut().flat_map(|(_, value)| xy_states(value)).collect(),
        serde_json::Value::Array(items) => items.iter_mut().flat_map(xy_states).collect(),
        _ => Vec::new(),
    }
}

#[test]
fn an_xy_view_saved_with_a_pair_no_longer_read_says_why_and_is_removed_by_its_button() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let kind = MaxLen::new(sw_timeline_ui::XY_VIEW.to_owned()).expect("short");
    block_on(session.served().layouts().open_widget(&CallContext::local(), kind, None)).expect("a known kind");
    until(&mut h, "the view is open", |h| h.query_by_label("Remove").is_some());

    // the pair as it was saved before TL-307: one run for both sides
    let mut saved = h.state().shell().arrangement().expect("readable");
    let mut states = xy_states(&mut saved);
    assert_eq!(states.len(), 1, "the view is in the arrangement");
    let record = [7; 16];
    states[0]["bound"] = serde_json::json!({"record": record, "nonce": 3, "x": [9, 0], "y": [9, 1]});
    h.state_mut().shell_mut().arrange(saved).expect("the rest of the arrangement opens");
    h.run_steps(2);
    assert!(timelines(&h) > 0, "the timeline is back");
    assert!(h.query_by_label_contains("saved by an earlier version").is_some(), "the view says why");

    h.get_by_label("Remove").click();
    until(&mut h, "the view is gone", |h| h.query_by_label("Remove").is_none());
    assert!(!h.state().shell().widgets().any(|widget| widget.base_title() == "XY view"));
    let kept = || block_on(session.served().layouts().widgets(&CallContext::local())).expect("listed");
    until(&mut h, "the layout forgot it", |_| kept().is_empty());
}

/// The owners of the main window's tables, by project.
pub(crate) fn tables(h: &Harness<'static, Settled>) -> Vec<String> {
    let tables = h.state().shell().widgets().filter(|widget| widget.base_title() == TABLE);
    let mut owners: Vec<String> = tables.filter_map(|widget| widget.owner()).map(|owner| owner.key).collect();
    owners.sort();
    owners
}

/// How many tables the main window holds, those of a project not open among them.
pub(crate) fn tables_held(h: &Harness<'static, Settled>) -> usize {
    h.state().shell().widgets().filter(|widget| widget.base_title() == TABLE).count()
}

/// Lays all tiles of the main window side by side in one tab, as a person drags them.
fn in_one_tab(h: &mut Harness<'static, Settled>) {
    let mut all = h.state().shell().arrangement().expect("readable");
    let tree = all["desks"].as_object_mut().and_then(|desks| desks.values_mut().next()).expect("a page");
    let root = tree["tree"]["root"].to_string();
    let tiles = &mut tree["tree"]["tiles"];
    let tab = tiles["next_tile_id"].as_u64().expect("an id");
    tiles["next_tile_id"] = (tab + 1).into();
    let tabs = &mut tiles["tiles"][root.as_str()]["Container"]["Tabs"];
    let children = tabs["children"].take();
    *tabs = serde_json::json!({ "children": [tab], "active": tab });
    let row = serde_json::json!({ "children": children, "dir": "Horizontal", "shares": { "shares": {} } });
    tiles["tiles"][tab.to_string()] = serde_json::json!({ "Container": { "Linear": row } });
    h.state_mut().shell_mut().arrange(all).expect("arranged");
}

/// How many timelines the main window holds.
pub(crate) fn timelines(h: &Harness<'static, Settled>) -> usize {
    h.state().shell().widgets().filter(|widget| sw_timeline_ui::is_timeline(*widget)).count()
}

#[test]
fn a_project_opened_beside_another_adds_its_tiles_and_leaves_the_others() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("tables.wwt");
    saved_with_a_table(root.path(), &file);

    let again = on_files(root.path());
    let scratch = tempfile::tempdir().expect("a folder for the other project's clip");
    let output = bursts(&again, scratch.path());
    let mut h = app_on(again.clone());
    open_table(&again, output);
    let untitled = current(&again);
    until(&mut h, "the untitled project's table", |h| tables(h) == [untitled.to_string()]);
    let opened = block_on(again.served().session().open(&CallContext::local(), at(&file))).expect("opened");
    until(&mut h, "a table of each", |h| {
        BTreeSet::from_iter(tables(h)) == BTreeSet::from([untitled.to_string(), opened.to_string()])
    });
    assert_eq!(tables(&h).len(), 2, "one table each");
}

#[test]
fn a_tab_of_two_projects_is_kept_with_the_saved_one_s_tiles() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("tables.wwt");
    saved_with_a_table(root.path(), &file);
    let (session, mut h) = beside_another(root.path());
    let scratch = tempfile::tempdir().expect("a folder for the other project's clip");
    open_table(&session, bursts(&session, scratch.path()));
    until(&mut h, "the other project's table", |h| tables(h).len() == 1);
    block_on(session.served().session().open(&CallContext::local(), at(&file))).expect("opened");
    until(&mut h, "a table of each", |h| tables(h).len() == 2);
    in_one_tab(&mut h);
    until(&mut h, "a table of each in the tab", |h| tables(h).len() == 2);
    while_drawn(&mut h, session.served().session().project().save(&CallContext::local())).expect("saved");
    quit(h, session);

    let again = on_files(root.path());
    let mut h = app_on(again.clone());
    let opened = block_on(again.served().session().open(&CallContext::local(), at(&file))).expect("opened");
    until(&mut h, "its own table alone", |h| tables(h) == [opened.to_string()]);
    assert_eq!(tables_held(&h), 1, "the other project's stays out");
    assert_eq!(timelines(&h), 1, "its tab replaces the bare timeline the app started on");
}

#[test]
fn a_project_without_tiles_of_its_own_opens_on_the_timeline_there() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = crate::tabs::two_projects(root.path());
    let mut h = app_on(session.clone());
    until(&mut h, "the empty project's tab", |h| focused(h, "empty"));
    while_drawn(&mut h, session.served().session().project().save(&CallContext::local())).expect("saved");
    quit(h, session);

    let (session, mut h) = beside_another(root.path());
    block_on(session.served().session().open(&CallContext::local(), at(&root.path().join("empty.wwt")))).expect("opened");
    until(&mut h, "the project in front", |h| focused(h, "empty"));
    h.run_steps(4);
    assert_eq!(timelines(&h), 1, "a second timeline would show the same");
}

/// The app over a session on files under `root` that shows the saved project `other`, so another opens beside it.
fn beside_another(root: &Path) -> (TestSession, Harness<'static, Settled>) {
    let session = on_files(root);
    let (area, cx, other) = (session.served().session(), CallContext::local(), root.join("other.wwt"));
    if other.exists() {
        block_on(area.open(&cx, at(&other))).expect("opened");
    } else {
        block_on(area.project().save_as(&cx, at(&other))).expect("saved");
    }
    let mut h = app_on(session.clone());
    until(&mut h, "the other project's tab", |h| focused(h, "other"));
    (session, h)
}

/// A project at `file` saved while an OS window of its own shows it with a table of its bursts.
fn saved_in_its_window(root: &Path, file: &Path) {
    let cx = CallContext::local();
    saved_with_a_table(root, file);
    let split = || MaxLen::new("split".to_owned()).expect("short");
    let (session, mut h) = beside_another(root);
    let project = block_on(session.served().session().open(&cx, at(file))).expect("opened");
    until(&mut h, "the project in front", |h| focused(h, "tables"));
    let ctx = h.ctx.clone();
    h.state_mut().move_out(&ctx, project, None);
    until(&mut h, "the main window on the other project", |h| focused(h, "other"));
    // The project's table stays in the main window until closed there.
    h.state_mut().shell_mut().retain(|widget, _| widget.base_title() != TABLE);
    // The window keeps its project in a layout once it read the project's path: its lanes show then.
    until(&mut h, "the project's lanes in its window", |h| {
        h.query_all_by_label_contains(LANE).next().is_some()
    });
    while_drawn(&mut h, session.served().layouts().save(&cx, split())).expect("a new name");
    quit(h, session);

    // The window opens with the project, so the project's tiles come to it.
    let (session, mut h) = beside_another(root);
    block_on(session.served().layouts().load(&cx, split())).expect("saved");
    until(&mut h, "the table in the project's window", |h| h.query_by_label_contains(READ_TABLE).is_some());
    assert!(!table_in_main(&h), "the window's, not the main one's");
    let project = h.state().windowed()[0];
    block_on(session.served().session().attach(&cx, project)).expect("open");
    while_drawn(&mut h, session.served().session().project().save(&cx)).expect("saved");
    quit(h, session);
}

/// Whether the main window holds a table.
fn table_in_main(h: &Harness<'static, Settled>) -> bool {
    h.state().shell().widgets().any(|widget| widget.widget_text().text().contains(READ_TABLE))
}

#[test]
fn a_project_saved_in_its_own_window_opens_in_it_again() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("tables.wwt");
    saved_in_its_window(root.path(), &file);

    let (session, mut h) = beside_another(root.path());
    let project = block_on(session.served().session().open(&CallContext::local(), at(&file))).expect("opened");
    until(&mut h, "the project in its window", |h| h.state().windowed() == [project]);
    until(&mut h, "the window's table", |h| h.query_by_label_contains(READ_TABLE).is_some());
    assert!(!table_in_main(&h), "the main window gets none of the window's tiles");
    until(&mut h, "the main window on the other project", |h| focused(h, "other"));
}

#[test]
fn a_project_saved_in_its_own_window_opens_in_the_main_one_when_alone() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("tables.wwt");
    saved_in_its_window(root.path(), &file);

    let session = on_files(root.path());
    let mut h = app_on(session.clone());
    block_on(session.served().session().open(&CallContext::local(), at(&file))).expect("opened");
    until(&mut h, "the table in the main window", table_in_main);
    assert!(h.state().windowed().is_empty(), "the main window keeps its last project");
}

#[test]
fn a_table_of_another_project_carries_a_band() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let session = TestSession::new("roman", [1; 16]);
    let output = bursts(&session, dir.path());
    let mut h = app_on(session.clone());
    open_table(&session, output);
    until(&mut h, "the table reads its track", |h| h.query_by_label_contains(READ_TABLE).is_some());
    let first = current(&session);
    assert_eq!(owners(&h), BTreeSet::from([first.to_string()]), "one project: its tiles carry no band");

    h.get_by_label(sw_session_ui::NEW_PROJECT).click();
    until(&mut h, "a new project in front", |_| current(&session) != first);
    let second = current(&session);
    h.run_steps(4);
    assert_eq!(
        owners(&h),
        BTreeSet::from([first.to_string(), second.to_string()]),
        "the table's and the timeline's"
    );
    let shell = h.state().shell();
    let table = shell.widgets().filter_map(|widget| widget.owner()).find(|owner| owner.key == first.to_string());
    let table = table.expect("the table's owner");
    assert!(shell.owner_band(&h.ctx, &table).is_some(), "the table's head carries its project's band");
}
