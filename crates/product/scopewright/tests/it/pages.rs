//! The four pages (PLAT-2): each shows from its icon on the left panel's rail, the View menu's keys and the command palette,
//! with its panel or its empty state; the timeline offers the ways to start while nothing is recorded.

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use futures_lite::future::block_on;
use scopewright::pages::Page;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::Session as _;
use wire_weaver::CallContext;

use crate::open::until;
use crate::settled::TestSession;
use crate::ui::Settled;
use crate::ui::{app, app_on, held_app};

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

fn shown(h: &Harness<'_, Settled>, page: Page) -> bool {
    match page {
        // Both always hold their panel; the session of these tests has no device list and no track.
        Page::Timeline => h.query_by_label(sw_timeline_ui::EMPTY_TITLE).is_some(),
        Page::Devices => h.query_by_label_contains(NO_DEVICES).is_some(),
        _ => h.query_by_label(empty_title(page)).is_some(),
    }
}

/// Only `page` of the four is drawn.
fn assert_alone(h: &Harness<'_, Settled>, page: Page) {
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

/// The timeline with nothing recorded draws its ruler and lane area, and offers the ways to start inside the lanes:
/// connect, open a project, import a file and try the demo, every one on. It stays on its page: a close opens it again.
#[test]
fn the_empty_timeline_offers_the_ways_to_start() {
    let mut h = held_app();
    h.get_by_label(sw_timeline_ui::EMPTY_TITLE);
    assert!(h.query_by_label("Open the timeline").is_none(), "the page shows the timeline straight away");
    for label in ["Connect a device", "Open a project", "Import a file", "Try the demo"] {
        assert!(!h.get_by_label(label).accesskit_node().is_disabled(), "{label} is on");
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

/// A fresh layout picks the Sources tool on the left panel's rail; a click on it opens the Sources tree with the
/// record controls, empty without a device.
#[test]
fn a_fresh_layout_opens_the_sources_tool() {
    let mut h = app();
    h.run_steps(4);
    assert!(h.query_by_label(sw_session_ui::SOURCES_EMPTY).is_none(), "the panel on its rail");
    crate::ui::rail_button(&h, sw_session_ui::SOURCES_TITLE).click();
    h.run_steps(4);
    h.get_by_label(sw_session_ui::SOURCES_EMPTY);
    h.get_by_label(sw_session_ui::RECORD);
    assert!(on(&h, sw_session_ui::SOURCES_TITLE), "Sources is pressed");
    assert_alone(&h, Page::Timeline);
}

/// A fresh layout starts with the left panel collapsed to its rail and the right panel hidden; a saved layout keeps
/// its own.
#[test]
fn a_fresh_layout_starts_on_the_rail_without_the_right_panel() {
    use ve_theme::panel::Shown;
    let shown = |h: &Harness<'_, Settled>| {
        let shell = h.state().shell().chrome();
        (shell.left_panel_state().shown, shell.right_panel_state().shown)
    };
    let mut h = crate::ui::app_saved(None);
    h.run_steps(4);
    assert_eq!(shown(&h), (Shown::Rail, Shown::Hidden));

    crate::ui::open_inspector(&mut h);
    let changed = shown(&h);
    assert_ne!(changed, (Shown::Rail, Shown::Hidden), "the toggle moves the right panel on");
    let mut storage = crate::ui::MemStorage::default();
    eframe::App::save(h.state_mut(), &mut storage);
    let storage: &'static crate::ui::MemStorage = Box::leak(Box::new(storage));
    let mut h = crate::ui::app_saved(Some(storage));
    h.run_steps(4);
    assert_eq!(shown(&h), changed, "a saved layout keeps its own");
}

/// Whether the rail's icon `label` is drawn on: a page lit, a tool pressed.
fn on(h: &Harness<'_, Settled>, label: &str) -> bool {
    crate::ui::rail_button(h, label).accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
}

/// The tools stand at the rail's foot below the pages: a page leaves the open tool open, a tool leaves the page
/// shown, one tool is open at a time, and a second press closes it.
#[test]
fn a_page_leaves_the_tool_and_a_tool_the_page() {
    let mut h = app();
    crate::ui::rail_button(&h, sw_actors_ui::AGENTS_TITLE).click();
    h.run_steps(4);
    h.get_by_label("Stop every agent");
    assert!(h.query_by_label(sw_session_ui::SOURCES_EMPTY).is_none(), "one tool open at a time");
    crate::ui::rail_button(&h, Page::Devices.title()).click();
    h.run_steps(4);
    assert_alone(&h, Page::Devices);
    h.get_by_label("Stop every agent");
    assert!(on(&h, Page::Devices.title()) && on(&h, sw_actors_ui::AGENTS_TITLE));
    assert!(!on(&h, Page::Timeline.title()) && !on(&h, sw_session_ui::SOURCES_TITLE));
    let top = |label: &str| crate::ui::rail_button(&h, label).rect().top();
    assert!(top(Page::Captures.title()) < top(sw_session_ui::SOURCES_TITLE), "the pages above the tools");
    crate::ui::rail_button(&h, sw_actors_ui::AGENTS_TITLE).click();
    h.run_steps(4);
    assert!(h.query_by_label("Stop every agent").is_none(), "a second press closes the tool");
    assert_alone(&h, Page::Devices);
}

/// A layout saved with the Agents tool open opens it again, and one saved with every tool closed keeps them
/// closed.
#[test]
fn a_saved_layout_keeps_its_open_tool() {
    let mut h = crate::ui::app_saved(None);
    crate::ui::rail_button(&h, sw_actors_ui::AGENTS_TITLE).click();
    h.run_steps(4);
    let mut storage = crate::ui::MemStorage::default();
    eframe::App::save(h.state_mut(), &mut storage);
    let storage: &'static crate::ui::MemStorage = Box::leak(Box::new(storage));
    let mut h = crate::ui::app_saved(Some(storage));
    h.run_steps(8);
    h.get_by_label("Stop every agent");
    assert!(on(&h, sw_actors_ui::AGENTS_TITLE), "Agents is pressed");

    crate::ui::rail_button(&h, sw_actors_ui::AGENTS_TITLE).click();
    h.run_steps(4);
    let mut storage = crate::ui::MemStorage::default();
    eframe::App::save(h.state_mut(), &mut storage);
    let storage: &'static crate::ui::MemStorage = Box::leak(Box::new(storage));
    let mut h = crate::ui::app_saved(Some(storage));
    h.run_steps(8);
    assert!(h.query_by_label(sw_session_ui::SOURCES_EMPTY).is_none(), "no tool opens by itself");
    assert!(!on(&h, sw_session_ui::SOURCES_TITLE) && !on(&h, sw_actors_ui::AGENTS_TITLE));
    assert_alone(&h, Page::Timeline);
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
    let mut h = held_app();
    for page in Page::ALL {
        h.state_mut().show_page(page);
        h.run_steps(4);
        h.snapshot_options(format!("page_{}", page.key()), &sw_ui_testkit::snapshot_options());
    }
    h.state_mut().show_page(Page::Timeline);
    crate::ui::rail_button(&h, sw_session_ui::SOURCES_TITLE).click();
    h.run_steps(8);
    h.snapshot_options("sources_tool", &sw_ui_testkit::snapshot_options());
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

/// Try the demo opens the demo as a new untitled project (PLAT-60): its session takes the empty one's place, the
/// timeline shows its tapes, and the view glides to the span its scenes cover.
#[test]
fn try_the_demo_opens_the_demo_project() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    h.get_by_label("Try the demo").click();
    let names = || {
        let listed = block_on(session.served().session().list(&CallContext::local()));
        listed.expect("readable").iter().map(|info| info.name.as_str().to_owned()).collect::<Vec<_>>()
    };
    until(&mut h, "the demo session", |_| names() == ["Demo"]);
    until(&mut h, "its tapes on the timeline", |h| h.query_by_label(sw_timeline_ui::EMPTY_TITLE).is_none());
    let spans = crate::onto::spans(&session);
    let start = spans.iter().map(|(_, start, _)| start.raw()).min().expect("the scenes' runs");
    let end = spans.iter().filter_map(|(.., end)| end.map(|end| end.raw())).max().expect("closed runs");
    let room = (end - start) / 5;
    // The XY view of the PWM outputs opens in front: the timeline glides once its tab shows.
    let rail = crate::ui::rail_button(&h, Page::Timeline.title()).rect();
    let tab = h.query_all_by_label(Page::Timeline.title()).find(|n| n.rect() != rail).expect("the timeline's tab");
    tab.click();
    until(&mut h, "the view over the scenes", |h| {
        sw_timeline_ui::shown_span(&h.ctx)
            .is_some_and(|(from, to)| from.raw() <= start && end <= to.raw() && (to.raw() - from.raw()) - (end - start) <= room)
    });
}
