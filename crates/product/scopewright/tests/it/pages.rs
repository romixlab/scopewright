//! The four pages (PLAT-2): each shows from the navigation list, the View menu's keys and the command palette,
//! with its empty state; the Session page's three ways to start are there and disabled with their reasons.

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use scopewright::App;
use scopewright::pages::Page;

use crate::ui::app;

/// What the Devices panel says without a hub.
const NO_HUB: &str = "The WireWeaver hub is not running";

/// The title of `page`'s empty state: shown only while that page is.
fn empty_title(page: Page) -> &'static str {
    match page {
        Page::Session => "No device and no capture",
        Page::Devices => "The device list is closed",
        Page::Library => "The library is empty",
        Page::Captures => "No captures yet",
    }
}

fn shown(h: &Harness<'_, App>, page: Page) -> bool {
    match page {
        // It starts with its panel open; the session of these tests has no hub.
        Page::Devices => h.query_by_label_contains(NO_HUB).is_some(),
        _ => h.query_by_label(empty_title(page)).is_some(),
    }
}

/// Only `page` of the four is drawn.
fn assert_alone(h: &Harness<'_, App>, page: Page) {
    assert_eq!(h.state().page(), page);
    for other in Page::ALL {
        assert_eq!(shown(h, other), other == page, "{page:?} shown: {other:?} drawn");
    }
}

#[test]
fn session_is_the_default_page() {
    let h = app();
    assert_alone(&h, Page::Session);
}

#[test]
fn each_page_shows_from_the_list() {
    let mut h = app();
    for page in Page::ALL {
        h.get_by_label(page.title()).click();
        h.run_steps(4);
        assert_alone(&h, page);
    }
}

#[test]
fn each_page_shows_from_its_key() {
    let mut h = app();
    let keys = [Key::Num1, Key::Num2, Key::Num3, Key::Num4];
    for (page, key) in Page::ALL.into_iter().zip(keys).rev() {
        h.key_press_modifiers(Modifiers::COMMAND, key);
        h.run_steps(4);
        assert_alone(&h, page);
    }
}

/// The pages are the command palette's `@` group: Ctrl K opens it, `@ capt` leaves Captures, Enter shows it.
#[test]
fn a_pick_in_the_palette_shows_that_page() {
    let mut h = app();
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run_steps(4);
    assert!(h.state().shell().chrome().palette_open(), "Ctrl K opens the palette");
    h.event(egui::Event::Text("@ capt".to_owned()));
    h.run_steps(4);
    h.key_press(Key::Enter);
    h.run_steps(4);
    assert!(!h.state().shell().chrome().palette_open(), "a pick closes it");
    assert_alone(&h, Page::Captures);
}

/// No device and no capture: connect, open and the demo are offered, the two not built yet off with the reason.
#[test]
fn session_offers_three_ways_to_start() {
    let h = app();
    assert!(!h.get_by_label("Connect a device").accesskit_node().is_disabled());
    let actions = [
        ("Open a capture or import a file", "Comes with captures (PLAT-11) and import (FILE-1)"),
        ("Try the demo", "Comes with the demo session (PLAT-10)"),
    ];
    for (label, reason) in actions {
        let button = h.get_by_label(label);
        assert!(button.accesskit_node().is_disabled(), "{label} is off");
        assert!(h.query_by_label_contains(reason).is_some(), "{label} says why under it");
    }
}

/// The other pages say what will appear there and name the feature that brings it.
#[test]
fn the_other_pages_say_what_will_appear() {
    let mut h = app();
    for (page, feature) in [(Page::Library, "PLAT-12"), (Page::Captures, "PLAT-11")] {
        h.state_mut().show_page(page);
        h.run_steps(4);
        assert!(h.query_by_label_contains(feature).is_some(), "{page:?} names {feature}");
    }
}

/// The left panel's second tab is the Sources tree, empty without a session.
#[test]
fn the_sources_tab_shows_the_empty_tree() {
    let mut h = app();
    assert!(h.query_by_label("No sources yet").is_none(), "the pages tab is first");
    h.get_by_label(sw_session_ui::SOURCES_TITLE).click();
    h.run_steps(4);
    h.get_by_label("No sources yet");
    assert_alone(&h, Page::Session);
}

/// The open-widget menu offers the app's panels, the timeline among the session's, and none of vhrd_egui's own.
#[test]
fn the_open_widget_menu_offers_the_app_s_panels() {
    let h = app();
    let mut open: Vec<(&str, &str)> = h
        .state()
        .shell()
        .chrome()
        .options()
        .actions
        .iter()
        .filter(|a| a.id().starts_with("view.open_widget."))
        .map(|a| (a.menu_group(), a.title()))
        .collect();
    open.sort();
    assert!(open.contains(&("View/Open widget/session", "Timeline")), "{open:?}");
    assert!(open.iter().any(|(_, title)| *title == sw_actors_ui::AGENTS_TITLE), "{open:?}");
    assert!(open.iter().any(|(_, title)| *title == sw_devices_ui::DEVICES_TITLE), "{open:?}");
    assert_eq!(open.len(), 3, "{open:?}");
}

#[test]
fn page_snapshots() {
    let mut h = app();
    for page in Page::ALL {
        h.state_mut().show_page(page);
        h.run_steps(4);
        h.snapshot_options(format!("page_{}", page.key()), &sw_ui_testkit::snapshot_options());
    }
    h.get_by_label(sw_session_ui::SOURCES_TITLE).click();
    h.run_steps(4);
    h.snapshot_options("sources_tab", &sw_ui_testkit::snapshot_options());
}
