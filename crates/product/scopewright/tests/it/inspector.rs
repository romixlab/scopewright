//! The details of an entry picked on the Data page show in the window's Inspector (DATA-1, PLAT-2).

use crate::open::until;
use crate::settled::TestSession;
use crate::tabs::open;
use crate::ui::{Settled, app_on, open_inspector};
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use scopewright::pages::Page;
use std::cell::RefCell;
use std::rc::Rc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::DataPathOwned;
use sw_api::sw_data_api::{Data as _, NewPartOwned, PartContentOwned};
use sw_session_ui::NEW_PROJECT;
use ve_theme::panel::Shown;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

type Window = Harness<'static, Settled>;

/// What the Inspector says while nothing is picked.
const EMPTY: &str = "Nothing selected";
const RENAME: &str = "Rename or move";
/// A heading of the details.
const ORIGIN: &str = "Where it came from";
/// What a screen reader calls the details that have the keyboard.
const DETAILS: &str = "Details of the entry picked";

fn path(name: &str) -> DataPathOwned {
    DataPathOwned(MaxLen::new(format!("files/{name}")).expect("short"))
}

/// The app at the Data page of a project with the notes a.md and b.md, its Inspector closed.
fn notes() -> (TestSession, Window) {
    let session = TestSession::new("roman", [1; 16]);
    for name in ["a.md", "b.md"] {
        let part = NewPartOwned {
            path: path(name),
            at: Bytes::new(0),
            content: PartContentOwned::Text(MaxLen::new("# Bench\n".to_owned()).expect("short")),
            is_last: true,
            replace: false,
            whole: None,
        };
        block_on(session.served().data().put_file(&CallContext::local(), part)).expect("room for a note");
    }
    let mut h = app_on(session.clone());
    h.state_mut().app_mut().show_page(Page::Data);
    until(&mut h, "both are listed", |h| h.query_by_label_contains("b.md, ").is_some());
    (session, h)
}

fn shown(h: &Window) -> Shown {
    h.state().app().shell().chrome().right_panel_state().shown
}

fn count(h: &Window, label: &str) -> usize {
    h.query_all_by_label(label).count()
}

/// Whether the details name the entry `name`: a line of the list says more than its name.
fn tells_of(h: &Window, name: &str) -> bool {
    h.query_by_label(name).is_some()
}

fn pick(h: &mut Window, name: &str) {
    h.get_by_label_contains(&format!("{name}, ")).click();
    h.run_steps(6);
}

/// Chooses `label` in the menu of the line of `name`; the Inspector is closed, so no other control has that name.
fn choose(h: &mut Window, name: &str, label: &str) {
    h.get_by_label_contains(&format!("{name}, ")).click_secondary();
    h.run_steps(6);
    h.get_by_label(label).click();
    h.run_steps(8);
}

fn press(h: &mut Window, key: egui::Key) {
    h.key_press(key);
    h.run_steps(4);
}

#[test]
fn an_entry_picked_shows_in_the_inspector_and_nowhere_else() {
    let (_session, mut h) = notes();
    assert_eq!(count(&h, ORIGIN), 0, "the page has no place of its own for it");
    open_inspector(&mut h);
    h.get_by_label(EMPTY);
    pick(&mut h, "a.md");
    until(&mut h, "the Inspector tells of it", |h| tells_of(h, "a.md"));
    assert!(h.query_by_label(EMPTY).is_none());
    assert_eq!((count(&h, ORIGIN), count(&h, RENAME)), (1, 1), "drawn once");
    let line = h.get_by_label_contains("a.md, ").rect();
    assert!(h.get_by_label(ORIGIN).rect().left() > line.right(), "beside the page");
    pick(&mut h, "b.md");
    until(&mut h, "it follows the pick", |h| tells_of(h, "b.md") && !tells_of(h, "a.md"));
}

#[test]
fn an_entry_is_renamed_in_the_inspector() {
    let (_session, mut h) = notes();
    open_inspector(&mut h);
    pick(&mut h, "a.md");
    h.get_by_label(RENAME).click();
    h.run_steps(6);
    // a form keeps its text while another entry is picked
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text("first.md".to_owned()));
    h.run_steps(4);
    pick(&mut h, "b.md");
    h.get_by_label("Save").click();
    until(&mut h, "the list has the new name", |h| h.query_by_label_contains("first.md, ").is_some());
    until(&mut h, "the Inspector tells of it", |h| tells_of(h, "first.md"));
    assert!(h.query_by_label_contains("a.md, ").is_none());
}

#[test]
fn a_closed_inspector_opens_for_an_act_and_not_for_a_pick() {
    let (_session, mut h) = notes();
    let closed = shown(&h);
    assert_ne!(closed, Shown::Open);
    pick(&mut h, "a.md");
    assert_eq!(shown(&h), closed, "a pick leaves it closed");
    choose(&mut h, "b.md", RENAME);
    until(&mut h, "it opens for the form", |h| shown(h) == Shown::Open);
    until(&mut h, "the form of the entry", |h| h.query_by_label("files/b.md").is_some());
    h.get_by_label("Cancel").click();
    h.run_steps(4);
    assert_eq!(shown(&h), Shown::Open, "it stays as it is then");
}

#[test]
fn the_keyboard_goes_to_the_details_and_back() {
    let (_session, mut h) = notes();
    choose(&mut h, "a.md", "Show the details");
    let is_in = |h: &Window| h.query_by_label(DETAILS).is_some_and(|details| details.accesskit_node().is_focused());
    until(&mut h, "the details have the keyboard", is_in);
    assert_eq!(shown(&h), Shown::Open);
    press(&mut h, egui::Key::ArrowDown);
    until(&mut h, "the arrows move the pick from there", |h| tells_of(h, "b.md"));
    press(&mut h, egui::Key::Escape);
    assert!(!is_in(&h), "Escape leaves them");
    press(&mut h, egui::Key::ArrowUp);
    until(&mut h, "the list has the keyboard again", |h| tells_of(h, "a.md"));
    press(&mut h, egui::Key::Tab);
    assert!(is_in(&h), "Tab goes to them");
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Tab);
    h.run_steps(4);
    assert!(!is_in(&h), "and Shift+Tab back");
    press(&mut h, egui::Key::ArrowDown);
    until(&mut h, "to the list", |h| tells_of(h, "b.md"));
}

#[test]
fn the_inspector_is_empty_once_the_pick_is_gone() {
    let (session, mut h) = notes();
    open_inspector(&mut h);
    pick(&mut h, "a.md");
    until(&mut h, "the Inspector tells of it", |h| tells_of(h, "a.md"));
    let paths = MaxLen::new(vec![path("a.md")]).expect("one path");
    block_on(session.served().data().remove(&CallContext::local(), paths)).expect("it is there");
    until(&mut h, "the entry is gone", |h| h.query_by_label(EMPTY).is_some());

    pick(&mut h, "b.md");
    until(&mut h, "the Inspector tells of the next", |h| tells_of(h, "b.md"));
    h.state_mut().app_mut().show_page(Page::Devices);
    until(&mut h, "the page is left", |h| h.query_by_label(EMPTY).is_some());
    h.state_mut().app_mut().show_page(Page::Data);
    until(&mut h, "back at the page", |h| tells_of(h, "b.md"));

    h.get_by_label(NEW_PROJECT).click();
    until(&mut h, "another project is in front", |_| open(&session).len() == 2);
    until(&mut h, "it shows nothing of the first", |h| h.query_by_label(EMPTY).is_some());
    assert_eq!(count(&h, ORIGIN), 0);
}

/// The Data page in an OS window of its own has no Inspector beside it: it keeps a place for the details there.
#[test]
fn a_page_in_its_own_window_keeps_the_details_itself() {
    let (_session, mut h) = notes();
    open_inspector(&mut h);
    pick(&mut h, "a.md");
    until(&mut h, "the Inspector tells of it", |h| tells_of(h, "a.md"));

    // the OS windows are real ones, as eframe draws them; what the last pass of one showed is kept
    let texts = Rc::new(RefCell::new(Vec::new()));
    let told = Rc::clone(&texts);
    h.ctx.set_embed_viewports(false);
    egui::Context::set_immediate_viewport_renderer(move |ctx, mut window| {
        let mut input = egui::RawInput {
            viewport_id: window.ids.this,
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 600.0))),
            ..Default::default()
        };
        input.viewports.insert(window.ids.this, egui::ViewportInfo::default());
        let mut out = ctx.run_ui(input, |ui| (window.viewport_ui_cb)(ui));
        let nodes = out.platform_output.accesskit_update.take().map(|update| update.nodes).unwrap_or_default();
        let said = nodes.iter().filter_map(|(_, node)| node.label().or(node.value()).map(str::to_owned));
        *told.borrow_mut() = said.collect();
        out.drop_without_applying_deltas();
    });
    let menus = h.query_all_by_label("\u{2630}");
    let menu = menus.min_by(|a, b| a.rect().left().total_cmp(&b.rect().left()));
    menu.expect("the menu of the page's tile").click();
    h.run_steps(2);
    h.get_by_label("Own OS window").click();
    until(&mut h, "its window tells of the entry", |_| {
        let texts = texts.borrow();
        [RENAME, ORIGIN, "a.md"].into_iter().all(|part| texts.iter().any(|text| text == part))
    });
    until(&mut h, "the Inspector of the app's window has nothing", |h| h.query_by_label(EMPTY).is_some());
    assert_eq!(count(&h, ORIGIN), 0, "drawn once");
}
