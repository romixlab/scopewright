//! Each project keeps its own tiles beside others (PLAT-8): a desk per project in the window's shell, shown while the
//! project is in front, and kept over a switch, a close and reopen, a move to another window and a restart.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use serde_json::{Value, json};
use std::path::Path;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_layouts_api::Layouts as _;
use sw_api::sw_session_api::{Project as _, Session as _};
use sw_timeline_ui::TimelinePanel;
use ve_app::Shell;
use wire_weaver::CallContext;
use wire_weaver::prelude::MaxLen;

use scopewright::pages::Page;

use crate::keep::{until, while_drawn};
use crate::project_layout::{on_files, quit, saved_with_a_table, tables};
use crate::settled::TestSession;
use crate::tabs::{at, current, focused};
use crate::ui::{MemStorage, Settled, app_on, app_resumed};

/// How a person split a desk's Timeline page: the direction, and each tile's share.
type Split = (&'static str, [f64; 3]);

/// The bench's tiles: beside each other, the first the widest.
const ROW: Split = ("Horizontal", [3.0, 1.0, 2.0]);
/// The notes' tiles: one above the other, the last the highest.
const COLUMN: Split = ("Vertical", [1.0, 1.0, 4.0]);

/// The desk of session `id` on the Timeline page of `shell`.
fn desk(shell: &Shell, id: SessionId) -> Value {
    let mut desks = shell.arrangement_of(&id.to_string(), |_, _| true).expect("readable");
    desks["desks"][""][Page::Timeline.key()].take()
}

/// What `desk` shows, whatever its tiles are numbered: a widget by its type, a container by its kind with what is in it, each with
/// its share. Tabs around one tile are left out.
fn shape(desk: &Value) -> Value {
    shape_of(desk, &desk["tree"]["root"])
}

/// The [shape] of the tile `id` of `desk`.
fn shape_of(desk: &Value, id: &Value) -> Value {
    let tile = &desk["tree"]["tiles"]["tiles"][id.to_string()];
    if let Some(slot) = tile.get("Pane") {
        let slots = desk["widgets"]["slots"].as_array().expect("the widgets");
        let held = slots.iter().find(|held| held["id"] == *slot).expect("the tile's widget");
        return held["widget"]["type"].clone();
    }
    let (kind, inner) = tile["Container"].as_object().and_then(|c| c.iter().next()).expect("a container");
    let children = inner["children"].as_array().expect("children");
    if let ("Tabs", [only]) = (kind.as_str(), children.as_slice()) {
        return shape_of(desk, only);
    }
    let parts = children.iter().map(|child| {
        let share = inner["shares"]["shares"].get(child.to_string());
        json!([share.and_then(Value::as_f64).unwrap_or(1.0), shape_of(desk, child)])
    });
    json!({ "kind": kind, "dir": inner["dir"], "parts": parts.collect::<Vec<_>>() })
}

/// The [shape] of session `id`'s desk in the main window.
pub(crate) fn shown(h: &Harness<'static, Settled>, id: SessionId) -> Value {
    shape(&desk(h.state().app().shell(), id))
}

/// Whether a window shows a table that read its track, by its title.
fn shows_table(h: &Harness<'static, Settled>) -> bool {
    h.query_all_by_label_contains("Table of").next().is_some()
}

/// Splits the three tiles of session `id`'s desk in the main window as `split`, as a person drags them.
fn drag(h: &mut Harness<'static, Settled>, id: SessionId, split: Split) {
    let mut all = h.state().app().shell().arrangement().expect("readable");
    let tree = &mut all["desks"][id.to_string()][Page::Timeline.key()]["tree"];
    let root = tree["root"].to_string();
    let tiles = &mut tree["tiles"];
    let tab = tiles["next_tile_id"].as_u64().expect("an id");
    tiles["next_tile_id"] = (tab + 1).into();
    let tabs = &mut tiles["tiles"][root.as_str()]["Container"]["Tabs"];
    let children = tabs["children"].take();
    let ids = children.as_array().expect("the tiles");
    assert_eq!(
        ids.len(),
        split.1.len(),
        "each tile has its share: {}",
        h.state().app().shell().arrangement().expect("readable")["desks"][id.to_string()]
    );
    let shares: serde_json::Map<String, Value> = ids.iter().map(Value::to_string).zip(split.1.map(Value::from)).collect();
    *tabs = json!({ "children": [tab], "active": tab });
    tiles["tiles"][tab.to_string()] =
        json!({ "Container": { "Linear": { "children": children, "dir": split.0, "shares": { "shares": shares } } } });
    h.state_mut().app_mut().shell_mut().arrange(all).expect("arranged");
    h.run_steps(2);
}

/// Opens a second timeline on the desk in front.
fn second_timeline(h: &mut Harness<'static, Settled>) {
    h.state_mut().app_mut().shell_mut().open_widget(Box::new(TimelinePanel::default()));
}

/// Opens the project at `file`, and waits until its tab `name` is in front.
fn opened(h: &mut Harness<'static, Settled>, session: &TestSession, file: &Path, name: &str) -> SessionId {
    let id = block_on(session.served().session().open(&CallContext::local(), at(file))).expect("opened");
    until(h, "the project in front", |h| focused(h, name) && h.state().app().shell().owner() == id.to_string());
    id
}

/// Brings session `id`, named `name`, to the front.
fn switched(h: &mut Harness<'static, Settled>, session: &TestSession, id: SessionId, name: &str) {
    block_on(session.served().session().attach(&CallContext::local(), id)).expect("open");
    until(h, "the project in front", |h| focused(h, name) && h.state().app().shell().owner() == id.to_string());
    h.run_steps(2);
}

/// Saves the project in front.
fn saved(h: &mut Harness<'static, Settled>, session: &TestSession) {
    while_drawn(h, session.served().session().project().save(&CallContext::local())).expect("saved");
}

/// Two projects side by side in the main window, saved under `root`: `tables`, two timelines and a table in a [ROW],
/// and `notes`, two timelines and the devices in a [COLUMN], in front.
fn two_desks(root: &Path) -> (TestSession, Harness<'static, Settled>, [SessionId; 2]) {
    let file = root.join("tables.wwt");
    saved_with_a_table(root, &file);
    let session = on_files(root);
    let mut h = app_on(session.clone());
    let bench = opened(&mut h, &session, &file, "tables");
    until(&mut h, "its table", |h| tables(h) == [bench.to_string()]);
    second_timeline(&mut h);
    drag(&mut h, bench, ROW);
    saved(&mut h, &session);

    let cx = CallContext::local();
    let name = MaxLen::new("notes".to_owned()).expect("short");
    let notes = block_on(session.served().session().new(&cx, name)).expect("a new session");
    until(&mut h, "the notes in front", |h| h.state().app().shell().owner() == notes.to_string());
    h.run_steps(2);
    second_timeline(&mut h);
    h.state_mut().app_mut().shell_mut().open_widget(Box::new(sw_devices_ui::DevicesWidget::default()));
    drag(&mut h, notes, COLUMN);
    while_drawn(&mut h, session.served().session().project().save_as(&cx, at(&root.join("notes.wwt")))).expect("saved");
    until(&mut h, "the notes' tab", |h| focused(h, "notes"));
    (session, h, [bench, notes])
}

/// Asserts what [`two_desks`] set up: the two shapes differ in tiles, direction and shares.
fn assert_apart(row: &Value, column: &Value) {
    assert_eq!(row["dir"], ROW.0, "{row}");
    assert_eq!(column["dir"], COLUMN.0, "{column}");
    let shares =
        |shape: &Value| -> Vec<f64> { shape["parts"].as_array().expect("tiles").iter().filter_map(|part| part[0].as_f64()).collect() };
    assert_eq!(shares(row), ROW.1, "{row}");
    assert_eq!(shares(column), COLUMN.1, "{column}");
}

#[test]
fn a_switch_leaves_each_project_its_own_splits() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [bench, notes]) = two_desks(root.path());
    let (row, column) = (shown(&h, bench), shown(&h, notes));
    assert_apart(&row, &column);
    assert!(!shows_table(&h), "the notes show no tile of the bench");

    switched(&mut h, &session, bench, "tables");
    until(&mut h, "the bench's table", shows_table);
    switched(&mut h, &session, notes, "notes");
    until(&mut h, "no table again", |h| !shows_table(h));
    assert_eq!((shown(&h, bench), shown(&h, notes)), (row, column));
}

#[test]
fn a_project_closed_and_reopened_beside_another_has_its_splits_and_both_timelines() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [bench, notes]) = two_desks(root.path());
    let (row, column) = (shown(&h, bench), shown(&h, notes));
    switched(&mut h, &session, bench, "tables");
    block_on(session.served().session().project().close(&CallContext::local())).expect("saved, nothing to ask");
    until(&mut h, "the notes in front", |h| h.state().app().shell().owner() == notes.to_string());
    until(&mut h, "the bench's desk gone", |h| h.state().app().shell().owners().eq([notes.to_string()]));
    assert_eq!(shown(&h, notes), column, "the notes keep theirs");

    let again = opened(&mut h, &session, &root.path().join("tables.wwt"), "tables");
    until(&mut h, "the bench as it was", |h| shown(h, again) == row);
    assert_eq!(shown(&h, notes), column, "the notes keep theirs");
}

#[test]
fn a_restart_keeps_the_tiles_of_both_projects() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [bench, notes]) = two_desks(root.path());
    let (row, column) = (shown(&h, bench), shown(&h, notes));
    quit_kept(&mut h);
    quit(h, session);

    let session = on_files(root.path());
    let mut h = app_on(session.clone());
    let bench = opened(&mut h, &session, &root.path().join("tables.wwt"), "tables");
    let notes = opened(&mut h, &session, &root.path().join("notes.wwt"), "notes");
    until(&mut h, "both as they were", |h| shown(h, bench) == row && shown(h, notes) == column);
}

/// What the app keeps at its exit.
pub(crate) fn quit_kept(h: &mut Harness<'static, Settled>) -> &'static MemStorage {
    let mut storage = MemStorage::default();
    eframe::App::save(h.state_mut(), &mut storage);
    Box::leak(Box::new(storage))
}

#[test]
fn a_start_goes_on_with_the_tiles_in_front_at_the_exit() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = on_files(root.path());
    let mut h = app_resumed(session.clone(), None);
    let left = current(&session);
    h.state_mut().app_mut().shell_mut().open_widget(Box::new(sw_devices_ui::DevicesWidget::default()));
    block_on(session.served().session().set_colour(&CallContext::local(), left, ww_si::Index::new(3))).expect("in the palette");
    let name = MaxLen::new("notes".to_owned()).expect("short");
    let front = block_on(session.served().session().new(&CallContext::local(), name)).expect("a new session");
    until(&mut h, "the notes in front", |h| h.state().app().shell().owner() == front.to_string());
    h.run_steps(2);
    second_timeline(&mut h);
    h.run_steps(2);
    assert_ne!(left, front, "the first of the next start has the number of the one left behind");
    let kept = shown(&h, front);
    let storage = quit_kept(&mut h);
    quit(h, session);

    let session = on_files(root.path());
    let h = app_resumed(session.clone(), Some(storage));
    let first = current(&session);
    assert_eq!(first, left, "sessions are numbered anew");
    assert_eq!(shown(&h, first), kept, "the tiles in front, not those of the session with the same number");
    assert!(h.state().app().shell().owners().eq([first.to_string()]), "no desk of the last run is left over");
}

#[test]
fn a_project_moves_to_its_own_window_and_back_with_its_splits() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [bench, notes]) = two_desks(root.path());
    let (row, column) = (shown(&h, bench), shown(&h, notes));
    h.state_mut().app_mut().move_out(bench, None);
    until(&mut h, "the bench in its window", |h| h.state().app().windowed() == [bench]);
    until(&mut h, "its table there", shows_table);
    assert!(h.state().app().shell().owners().eq([notes.to_string()]), "the main window holds nothing of it");
    assert_eq!(shown(&h, notes), column);

    h.state_mut().app_mut().move_back(bench);
    until(&mut h, "the bench in the main window", |h| {
        focused(h, "tables") && h.state().app().shell().owner() == bench.to_string()
    });
    assert_eq!((shown(&h, bench), shown(&h, notes)), (row, column));
    drop(session);
}

#[test]
fn a_loaded_layout_lays_out_the_project_in_front_alone() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [bench, notes]) = two_desks(root.path());
    let (row, column) = (shown(&h, bench), shown(&h, notes));
    let (cx, name) = (CallContext::local(), || MaxLen::new("column".to_owned()).expect("short"));
    while_drawn(&mut h, session.served().layouts().save(&cx, name())).expect("a new name");
    second_timeline(&mut h);
    h.run_steps(2);
    assert_ne!(shown(&h, notes), column, "changed since");
    block_on(session.served().layouts().load(&cx, name())).expect("saved");
    until(&mut h, "the notes as saved", |h| shown(h, notes) == column);
    assert_eq!(shown(&h, bench), row, "the bench keeps its own");
}

#[test]
fn a_demo_s_tiles_stay_off_the_project_beside_it() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, [bench, _]) = two_desks(root.path());
    switched(&mut h, &session, bench, "tables");
    let row = shown(&h, bench);
    let cx = CallContext::local();
    let demo = block_on(session.served().session().demo(&cx, None)).expect("the demo opens");
    // back on the project before the window drew the demo's view
    block_on(session.served().session().attach(&cx, bench)).expect("open");
    let xy = |h: &Harness<'static, Settled>, id: SessionId| {
        let known = h.state().app().shell().owners().any(|owner| owner == id.to_string());
        known && shown(h, id).to_string().contains("XyWidget")
    };
    until(&mut h, "the demo's view on its own tiles", |h| xy(h, demo));
    assert!(focused(&h, "tables"), "the project stays in front");
    assert_eq!(shown(&h, bench), row, "nothing of the demo among its tiles");
}

/// The project Scopewright 0.35.0 wrote with `tests/fixtures/project-0.35.wwt`: two timelines and a table in a row in the main window.
fn old_project(dir: &Path, name: &str) -> std::path::PathBuf {
    let file = dir.join(name);
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name), &file).expect("copied");
    file
}

#[test]
fn a_project_saved_by_0_35_opens_with_its_splits() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = old_project(root.path(), "project-0.35.wwt");
    let session = on_files(root.path());
    let mut h = app_on(session.clone());
    let id = opened(&mut h, &session, &file, "project-0.35");
    until(&mut h, "its table", shows_table);
    let shape = shown(&h, id);
    let types: Vec<&Value> = shape["parts"].as_array().expect("three tiles").iter().map(|part| &part[1]).collect();
    assert_eq!(types, [&json!("TimelinePanel"), &json!("EventTableWidget"), &json!("TimelinePanel")], "{shape}");
    let shares: Vec<f64> = shape["parts"].as_array().expect("tiles").iter().filter_map(|part| part[0].as_f64()).collect();
    assert_eq!((&shape["dir"], shares), (&json!(ROW.0), ROW.1.to_vec()), "{shape}");
}

#[test]
fn a_project_saved_by_0_35_in_its_own_window_opens_in_it_with_the_tiles_of_both() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = old_project(root.path(), "window-0.35.wwt");
    let session = on_files(root.path());
    block_on(
        session
            .served()
            .session()
            .project()
            .save_as(&CallContext::local(), at(&root.path().join("other.wwt"))),
    )
    .expect("saved");
    let mut h = app_on(session.clone());
    let id = block_on(session.served().session().open(&CallContext::local(), at(&file))).expect("opened");
    until(&mut h, "the project in its window", |h| h.state().app().windowed() == [id]);
    until(&mut h, "its table there", shows_table);
    h.state_mut().app_mut().move_back(id);
    until(&mut h, "it in the main window", |h| h.state().app().shell().owner() == id.to_string());
    let shape = shown(&h, id).to_string();
    assert_eq!(shape.matches("EventTable").count(), 2, "the main window's table and the window's: {shape}");
}
