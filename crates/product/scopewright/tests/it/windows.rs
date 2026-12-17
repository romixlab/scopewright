//! A project in an OS window of its own (PLAT-8): a tab moves to a window with its pages and panels, and back; a
//! layout keeps which project is in a window and opens it there again. Under the harness the window is drawn
//! inside the main one.

use egui::accesskit::Role;
use egui::{Event, Modifiers, PointerButton};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::Session as _;
use wire_weaver::CallContext;

use scopewright::App;
use scopewright::session::Session;

use crate::keep::until;
use crate::tabs::{SOUND_LANE, at, focused, two_projects};
use crate::ui::app_on;

/// How many of the bench's sound lanes the windows show.
fn sound_lanes(h: &Harness<'static, App>) -> usize {
    h.query_all_by_label(SOUND_LANE).count()
}

/// The menu entry `label` as a button: whether it is off; `None` when no menu shows it.
fn entry_off(h: &Harness<'static, App>, label: &str) -> Option<bool> {
    let button = h.query_all_by_label(label).find(|n| n.accesskit_node().role() == Role::Button);
    button.map(|n| n.accesskit_node().is_disabled())
}

/// Opens the menu of each tab named `tab` with a secondary click until one holds the entry `label`; whether one did.
fn tab_menu(h: &mut Harness<'static, App>, tab: &str, label: &str) -> bool {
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
fn pick(h: &mut Harness<'static, App>, tab: &str, label: &str) {
    assert!(tab_menu(h, tab, label), "a tab {tab} with {label} in its menu");
    let button = h.query_all_by_label(label).find(|n| n.accesskit_node().role() == Role::Button);
    button.expect("the entry").click();
    h.run_steps(2);
}

/// The app over the two projects of [two_projects] under `root`, the bench open and moved to a window of its own.
fn bench_in_its_window(root: &std::path::Path) -> (Session, Harness<'static, App>, sw_api::sw_api_types::SessionId) {
    let session = two_projects(root);
    let bench = block_on(session.served().session().open(&CallContext::local(), at(&root.join("bench.wwt")))).expect("opened");
    let mut h = app_on(session.clone());
    until(&mut h, "the bench's tab, focused", |h| focused(h, "bench"));
    pick(&mut h, "bench", sw_session_ui::OWN_WINDOW.1);
    until(&mut h, "the bench in a window of its own", |h| h.state().windowed() == [bench]);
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
    assert!(h.state().windowed().is_empty(), "the window closed");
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
