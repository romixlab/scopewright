//! The four pages (PLAT-2): each shows from its icon on the left panel's rail, the View menu's keys and the command palette,
//! with its panel or its empty state; the timeline offers the ways to start while nothing is recorded.

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use scopewright::App;
use scopewright::pages::Page;

use crate::ui::app;

/// What the Devices panel says in a session without the device list.
const NO_DEVICES: &str = "This session reaches no devices";

/// The title of `page`'s empty state: shown only while that page is; the Timeline and Devices pages have none.
fn empty_title(page: Page) -> &'static str {
    match page {
        Page::Timeline => unreachable!("the Timeline page always holds the timeline"),
        Page::Devices => unreachable!("the Devices page always holds the device list"),
        Page::Library => "The library is empty",
        Page::Captures => "No captures yet",
    }
}

fn shown(h: &Harness<'_, App>, page: Page) -> bool {
    match page {
        // Both always hold their panel; the session of these tests has no device list and no track.
        Page::Timeline => h.query_by_label(sw_timeline_ui::EMPTY_TITLE).is_some(),
        Page::Devices => h.query_by_label_contains(NO_DEVICES).is_some(),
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
fn timeline_is_the_default_page() {
    let h = app();
    assert_alone(&h, Page::Timeline);
}

#[test]
fn each_page_shows_from_the_rail() {
    let mut h = app();
    for page in Page::ALL {
        crate::ui::rail_button(&h, page.title()).click();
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

/// The timeline with nothing recorded offers the ways to start: connect, open and the demo, the two not built yet off
/// with the reason. It stays on its page: a close opens it again.
#[test]
fn the_empty_timeline_offers_the_ways_to_start() {
    let mut h = app();
    h.get_by_label(sw_timeline_ui::EMPTY_TITLE);
    assert!(h.query_by_label("Open the timeline").is_none(), "the page shows the timeline straight away");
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
    h.snapshot_options("timeline_empty", &sw_ui_testkit::snapshot_options());
    h.get_by_label("Close").click();
    h.run_steps(4);
    assert_alone(&h, Page::Timeline);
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

/// The left panel's first tab is the Sources tree with the record controls, empty without a device.
#[test]
fn the_sources_tab_shows_the_empty_tree() {
    let mut h = app();
    h.run_steps(4);
    h.get_by_label(sw_session_ui::SOURCES_EMPTY);
    h.get_by_label(sw_session_ui::RECORD);
    assert_alone(&h, Page::Timeline);
}

/// The pages stand on the rail above the tabs: a page's icon shows it and leaves the tab picked; the picked page
/// and the picked tab are lit each.
#[test]
fn a_page_on_the_rail_leaves_the_tab() {
    let mut h = app();
    let lit = |h: &Harness<'_, App>, label: &str| {
        crate::ui::rail_button(h, label).accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
    };
    crate::ui::rail_button(&h, sw_actors_ui::AGENTS_TITLE).click();
    h.run_steps(4);
    crate::ui::rail_button(&h, Page::Devices.title()).click();
    h.run_steps(4);
    assert_alone(&h, Page::Devices);
    assert!(lit(&h, Page::Devices.title()) && lit(&h, sw_actors_ui::AGENTS_TITLE));
    assert!(!lit(&h, Page::Timeline.title()) && !lit(&h, sw_session_ui::SOURCES_TITLE));
    let top = |label: &str| crate::ui::rail_button(&h, label).rect().top();
    assert!(top(Page::Captures.title()) < top(sw_session_ui::SOURCES_TITLE), "the pages above the tabs");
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
    h.state_mut().show_page(Page::Timeline);
    h.run_steps(8);
    h.snapshot_options("sources_tab", &sw_ui_testkit::snapshot_options());
}

/// A layout saved while the left panel showed the Pages tab, gone since the pages stand on the rail, opens on
/// Sources.
#[test]
fn a_layout_saved_on_the_pages_tab_opens_sources() {
    let mut h = crate::ui::app_saved(None);
    crate::ui::rail_button(&h, sw_actors_ui::AGENTS_TITLE).click();
    h.run_steps(4);
    let mut storage = crate::ui::MemStorage::default();
    eframe::App::save(h.state_mut(), &mut storage);
    let shell = storage.0.get_mut("ve_shell").expect("the shell's state");
    assert!(shell.contains(r#""left_tab":"agents""#), "{shell}");
    *shell = shell.replace(r#""left_tab":"agents""#, r#""left_tab":"pages""#);

    let storage: &'static crate::ui::MemStorage = Box::leak(Box::new(storage));
    let mut h = crate::ui::app_saved(Some(storage));
    h.run_steps(8);
    h.get_by_label(sw_session_ui::SOURCES_EMPTY);
    let sources = crate::ui::rail_button(&h, sw_session_ui::SOURCES_TITLE);
    assert_eq!(sources.accesskit_node().toggled(), Some(egui::accesskit::Toggled::True), "Sources is lit");
    assert_alone(&h, Page::Timeline);
}

/// A layout saved on the Session page, the Timeline page's name before, opens on the Timeline page.
#[test]
fn a_layout_saved_on_the_session_page_opens_the_timeline() {
    let mut h = crate::ui::app_saved(None);
    h.state_mut().show_page(Page::Captures);
    h.run_steps(4);
    let mut storage = crate::ui::MemStorage::default();
    eframe::App::save(h.state_mut(), &mut storage);
    let shell = storage.0.get_mut("ve_shell").expect("the shell's state");
    assert!(shell.contains(r#""captures""#), "{shell}");
    *shell = shell.replace(r#""captures""#, r#""session""#);

    let storage: &'static crate::ui::MemStorage = Box::leak(Box::new(storage));
    let mut h = crate::ui::app_saved(Some(storage));
    h.run_steps(8);
    assert_alone(&h, Page::Timeline);
    let timeline = crate::ui::rail_button(&h, Page::Timeline.title());
    assert_eq!(timeline.accesskit_node().toggled(), Some(egui::accesskit::Toggled::True), "Timeline is lit");
}
