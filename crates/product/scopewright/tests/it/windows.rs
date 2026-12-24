//! A project in an OS window of its own (PLAT-8): a tab moves to a window with its pages and panels, and back; a
//! layout keeps which project is in a window and opens it there again, and the main window's tiles (PLAT-9). Under the
//! harness the window is drawn inside the main one.

use egui::accesskit::Role;
use egui::{Event, Modifiers, PointerButton};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_layouts_api::Layouts as _;
use sw_api::sw_session_api::Session as _;
use wire_weaver::CallContext;
use wire_weaver::prelude::MaxLen;

use scopewright::session::Session;

use crate::keep::{until, while_drawn};
use crate::settled::TestSession;
use crate::tabs::{SOUND_LANE, at, focused, two_projects};
use crate::ui::Settled;
use crate::ui::app_on;

/// How many of the bench's sound lanes the windows show.
fn sound_lanes(h: &Harness<'static, Settled>) -> usize {
    h.query_all_by_label(SOUND_LANE).count()
}

/// The menu entry `label` as a button: whether it is off; `None` when no menu shows it.
fn entry_off(h: &Harness<'static, Settled>, label: &str) -> Option<bool> {
    let button = h.query_all_by_label(label).find(|n| n.accesskit_node().role() == Role::Button);
    button.map(|n| n.accesskit_node().is_disabled())
}

/// Opens the menu of each tab named `tab` with a secondary click until one holds the entry `label`; whether one did.
fn tab_menu(h: &mut Harness<'static, Settled>, tab: &str, label: &str) -> bool {
    let count = h.query_all_by_label(tab).count();
    for index in 0..count {
        let Some(at) = h.query_all_by_label(tab).nth(index).map(|n| n.rect().center()) else {
            break;
        };
        h.hover_at(at);
        h.step();
        for pressed in [true, false] {
            h.event(Event::PointerButton {
                pos: at,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            h.step();
        }
        h.run_steps(2);
        if entry_off(h, label).is_some() {
            return true;
        }
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
    }
    false
}

/// Picks the entry `label` in the menu of a tab named `tab`.
fn pick(h: &mut Harness<'static, Settled>, tab: &str, label: &str) {
    assert!(tab_menu(h, tab, label), "a tab {tab} with {label} in its menu");
    let button = h.query_all_by_label(label).find(|n| n.accesskit_node().role() == Role::Button);
    button.expect("the entry").click();
    h.run_steps(2);
}

/// Saves the layout as `name` while `h` draws the app, which answers the save's ask for its arrangement.
fn save_layout(h: &mut Harness<'static, Settled>, session: &Session, name: &str) {
    let name = MaxLen::new(name.to_owned()).expect("short");
    while_drawn(h, session.served().layouts().save(&CallContext::local(), name)).expect("a new name");
}

/// Loads the layout `name`.
fn load_layout(session: &Session, name: &str) {
    let name = MaxLen::new(name.to_owned()).expect("short");
    block_on(session.served().layouts().load(&CallContext::local(), name)).expect("saved");
}

/// The app over the two projects of [two_projects] under `root`, the bench open and moved to a window of its own.
pub(crate) fn bench_in_its_window(root: &std::path::Path) -> (TestSession, Harness<'static, Settled>, sw_api::sw_api_types::SessionId) {
    let session = two_projects(root);
    let bench = block_on(session.served().session().open(&CallContext::local(), at(&root.join("bench.wwt")))).expect("opened");
    let mut h = app_on(session.clone());
    until(&mut h, "the bench's tab, focused", |h| focused(h, "bench"));
    pick(&mut h, "bench", sw_session_ui::OWN_WINDOW.1);
    until(&mut h, "the bench in a window of its own", |h| h.state().app().windowed() == [bench]);
    // The window keeps its project in a layout once it read the project's path: its lane shows then.
    until(&mut h, "the bench's lane in its own window", |h| sound_lanes(h) == 1);
    (session, h, bench)
}

#[test]
fn a_tab_moves_to_its_own_window_and_back_and_its_panels_follow() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (_session, mut h, _bench) = bench_in_its_window(root.path());
    until(&mut h, "the main window on the empty project", |h| focused(h, "empty"));
    until(&mut h, "the bench's lane in its own window", |h| sound_lanes(h) == 1);
    assert!(
        h.query_by_label(sw_timeline_ui::EMPTY_TITLE).is_some(),
        "the main window's timeline shows the empty project"
    );

    pick(&mut h, "bench", sw_session_ui::BACK.1);
    until(&mut h, "the bench's tab, focused again", |h| focused(h, "bench"));
    assert!(h.state().app().windowed().is_empty(), "the window closed");
    until(&mut h, "the bench's lane, in the main window alone", |h| sound_lanes(h) == 1);
    assert!(
        h.query_by_label(sw_timeline_ui::EMPTY_TITLE).is_none(),
        "the main window's timeline follows to the bench"
    );
}

#[test]
fn the_main_window_keeps_its_last_tab() {
    let mut h = crate::ui::app();
    until(&mut h, "the untitled project's tab", |h| focused(h, sw_commands::UNTITLED));
    assert!(tab_menu(&mut h, sw_commands::UNTITLED, sw_session_ui::OWN_WINDOW.1), "the tab has the entry");
    assert_eq!(entry_off(&h, sw_session_ui::OWN_WINDOW.1), Some(true), "off on the main window's last tab");
    assert!(h.query_by_label(sw_session_ui::KEEPS_ONE).is_some(), "and says why");
}

#[test]
fn a_saved_layout_opens_the_project_in_its_window_again() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, bench) = bench_in_its_window(root.path());
    save_layout(&mut h, &session, "split");
    h.state_mut().app_mut().move_back(bench);
    until(&mut h, "the bench back in the main window", |h| h.state().app().windowed().is_empty());

    load_layout(&session, "split");
    until(&mut h, "the bench in its window again", |h| h.state().app().windowed() == [bench]);
    until(&mut h, "the main window on the empty project", |h| focused(h, "empty"));
    until(&mut h, "the bench's lane in its own window", |h| sound_lanes(h) == 1);
}

#[test]
fn a_saved_layout_opens_a_closed_project_in_a_window_after_a_restart() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, _bench) = bench_in_its_window(root.path());
    save_layout(&mut h, &session, "split");
    crate::project_layout::quit(h, session);

    let limits = sw_commands::Limits::default();
    let again = TestSession::on_files("roman", [1; 16], root.path().to_owned(), limits).expect("an untitled project");
    let mut h = app_on(again.clone());
    assert!(h.state().app().windowed().is_empty(), "a start opens no window by itself");
    load_layout(&again, "split");
    until(&mut h, "the bench opened in a window", |h| h.state().app().windowed().len() == 1);
    until(&mut h, "the bench's lane in its own window", |h| sound_lanes(h) == 1);
    let tabs = block_on(again.served().session().list(&CallContext::local())).expect("readable");
    assert_eq!(tabs.len(), 2, "the untitled project and the bench, no empty session left over");
}

#[test]
fn a_layout_lays_out_the_main_window_s_tiles_again() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session =
        TestSession::on_files("roman", [1; 16], root.path().to_owned(), sw_commands::Limits::default()).expect("an untitled project");
    let output = crate::analysis::bursts(&session, root.path());
    let mut h = app_on(session.clone());
    save_layout(&mut h, &session, "bare");
    crate::project_layout::open_table(&session, output);
    until(&mut h, "the table reads its track", |h| h.query_by_label_contains("Table of").is_some());

    load_layout(&session, "bare");
    until(&mut h, "the tiles as saved, with no table", |h| h.query_by_label_contains("Table of").is_none());
}

/// The tiles that show the devices, on all desks.
fn device_lists(h: &Harness<'static, Settled>) -> usize {
    h.state().app().shell().widgets().filter(|widget| sw_devices_ui::is_devices(*widget)).count()
}

/// Closing the OS window of a popped-out tile closes the tile, as its menu does (vhrd_egui FRM-25).
#[test]
fn closing_a_popped_out_tile_s_window_closes_the_tile() {
    let mut h = crate::ui::app();
    let devices = Box::new(sw_devices_ui::DevicesWidget::default());
    h.state_mut().app_mut().shell_mut().open_widget_beside(devices, ve_app::Side::Left, 0.3);
    h.run_steps(2);
    let before = h.state().app().shell().widgets().count();
    assert_eq!(device_lists(&h), 1);

    // the OS windows are real ones, as eframe draws them, and told to close in every pass
    h.ctx.set_embed_viewports(false);
    egui::Context::set_immediate_viewport_renderer(|ctx, mut window| {
        let mut info = egui::ViewportInfo::default();
        info.events.push(egui::ViewportEvent::Close);
        let mut input = egui::RawInput { viewport_id: window.ids.this, ..Default::default() };
        input.viewports.insert(window.ids.this, info);
        ctx.run_ui(input, |ui| (window.viewport_ui_cb)(ui)).drop_without_applying_deltas();
    });
    let menus = h.query_all_by_label("\u{2630}");
    let menu = menus.min_by(|a, b| a.rect().left().total_cmp(&b.rect().left()));
    menu.expect("the menu of the tile on the left").click();
    h.run_steps(2);
    h.get_by_label("Own OS window").click();
    until(&mut h, "the tile closed with its window", |h| device_lists(h) == 0);
    h.run_steps(2);
    assert_eq!(h.state().app().shell().widgets().count(), before - 1, "it alone went");
}
