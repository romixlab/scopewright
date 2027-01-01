//! The four pages (PLAT-2, DATA-1): each shows from its icon on the left panel's rail, the View menu's keys and the command palette,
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

/// The title of `page`'s empty state: shown only while that page is; the pages that hold a panel have none.
fn empty_title(page: Page) -> &'static str {
    match page {
        Page::Timeline => unreachable!("the Timeline page always holds the timeline"),
        Page::Devices => unreachable!("the Devices page always holds the device list"),
        Page::Data => sw_data_ui::EMPTY_TITLE,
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
    assert_eq!(h.state().app().page(), page);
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
    assert!(h.state().app().shell().chrome().palette_open(), "Ctrl K opens the palette");
    h.event(egui::Event::Text("@ capt".to_owned()));
    h.run_steps(4);
    h.key_press(Key::Enter);
    h.run_steps(4);
    assert!(!h.state().app().shell().chrome().palette_open(), "a pick closes it");
    assert_alone(&h, Page::Captures);
}

/// The timeline with nothing recorded draws its ruler and lane area, and offers the ways to start inside the lanes:
/// connect, open a project, import a file and try the demo, every one on. It stays on its page: a close opens it again.
#[test]
fn the_empty_timeline_offers_the_ways_to_start() {
    let mut h = held_app();
    h.get_by_label(sw_timeline_ui::EMPTY_TITLE);
    assert!(h.query_by_label("Open the timeline").is_none(), "the page shows the timeline straight away");
    for label in [
        "Connect a device",
        "Open a project",
        "Import a file",
        "Try the demo",
        "Try the robot demo",
    ] {
        assert!(!h.get_by_label(label).accesskit_node().is_disabled(), "{label} is on");
    }
    crate::picture::picture(&mut h, "timeline_empty");
    h.get_by_label("Close").click();
    h.run_steps(4);
    assert_alone(&h, Page::Timeline);
}

/// The Captures page says what will appear there and names the feature that brings it.
#[test]
fn the_captures_page_says_what_will_appear() {
    let mut h = app();
    h.state_mut().app_mut().show_page(Page::Captures);
    h.run_steps(4);
    h.get_by_label_contains("PLAT-11");
}

/// The rail reads Timeline, Data, Devices, Captures; the Data page took the place of the empty Library page, so a layout
/// saved on that one opens Data.
#[test]
fn the_data_page_stands_after_the_timeline_and_keeps_the_key_of_the_library() {
    assert_eq!(Page::ALL.map(Page::title), ["Timeline", "Data", "Devices", "Captures"]);
    assert_eq!(Page::of("library"), Some(Page::Data));
}

/// The Data page always holds its list: closed, it opens again.
#[test]
fn the_data_page_opens_its_list_again() {
    let mut h = app();
    crate::ui::rail_button(&h, Page::Data.title()).click();
    h.run_steps(4);
    h.get_by_label("Close").click();
    h.run_steps(4);
    assert_alone(&h, Page::Data);
}

/// New and the group's "+" on the Data page open a script tile beside the list; the script made there is listed and opens
/// again from its line.
#[test]
fn a_script_is_made_and_opened_from_the_data_page() {
    let mut h = app();
    h.state_mut().app_mut().show_page(Page::Data);
    h.run_steps(4);
    h.get_by_label("Add a script").click();
    until(&mut h, "the script tile", |h| h.query_by_label("New program").is_some());
    h.get_by_label("Scripts, 0");
    h.get_by_label("New program").click();
    until(&mut h, "the script in the list", |h| h.query_by_label("Scripts, 1").is_some());
    crate::ui::open_inspector(&mut h);
    let line = h.get_by_label_contains(", program");
    line.click();
    until(&mut h, "Open to turn on for the script picked", |h| {
        h.query_by_label("Open").is_some_and(|open| !open.accesskit_node().is_disabled())
    });
}

/// A file dropped on the Data page goes to the project's data, which says why it does not open; the timeline stays empty.
#[test]
fn a_file_dropped_on_the_data_page_goes_to_the_projects_data() {
    let mut h = held_app();
    h.state_mut().app_mut().show_page(Page::Data);
    h.run_steps(4);
    let pos = h.get_by_label(sw_data_ui::EMPTY_TITLE).rect().center();
    crate::open::drop_at(&mut h, pos, "/nowhere/setup photo.jpg".into());
    until(&mut h, "the answer shows", |h| {
        h.query_by_label_contains("setup photo.jpg was not opened").is_some()
    });
    assert_alone(&h, Page::Data);
}

/// A fresh layout keeps the Record panel closed; the bottom bar's record button opens it, its header above the word of an
/// empty list without a device.
#[test]
fn a_fresh_layout_opens_the_record_panel_from_the_bar() {
    let mut h = app();
    h.run_steps(4);
    assert!(h.query_by_label(sw_record_ui::NO_INPUT).is_none(), "the panel on its rail");
    crate::ui::record_button(&h).click();
    h.run_steps(4);
    h.get_by_label(sw_record_ui::NO_INPUT);
    assert_alone(&h, Page::Timeline);
}

/// A fresh layout starts with the left panel collapsed to its rail and the right panel hidden; a saved layout keeps
/// its own.
#[test]
fn a_fresh_layout_starts_on_the_rail_without_the_right_panel() {
    use ve_theme::panel::Shown;
    let shown = |h: &Harness<'_, Settled>| {
        let app = h.state().app();
        let shell = app.shell().chrome();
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

/// A page leaves the open Record panel open, the tool leaves the page shown and has no icon on the rail, and a second
/// press of the record button closes it.
#[test]
fn a_page_leaves_the_tool_and_a_tool_the_page() {
    let mut h = app();
    crate::ui::record_button(&h).click();
    h.run_steps(4);
    h.get_by_label(sw_record_ui::NO_INPUT);
    crate::ui::rail_button(&h, Page::Devices.title()).click();
    h.run_steps(4);
    assert_alone(&h, Page::Devices);
    h.get_by_label(sw_record_ui::NO_INPUT);
    assert!(on(&h, Page::Devices.title()));
    assert!(!on(&h, Page::Timeline.title()));
    let icon = h.query_by_role_and_label(egui::accesskit::Role::Button, sw_record_ui::RECORD_TITLE);
    assert!(icon.is_none(), "the panel has no icon on the rail");
    crate::ui::record_button(&h).click();
    h.run_steps(4);
    assert!(h.query_by_label(sw_record_ui::NO_INPUT).is_none(), "a second press closes the tool");
    assert_alone(&h, Page::Devices);
}

/// A layout saved with the Record panel open opens it again, and one saved with every tool closed keeps them
/// closed.
#[test]
fn a_saved_layout_keeps_its_open_tool() {
    let mut h = crate::ui::app_saved(None);
    crate::ui::record_button(&h).click();
    h.run_steps(4);
    let mut storage = crate::ui::MemStorage::default();
    eframe::App::save(h.state_mut(), &mut storage);
    let storage: &'static crate::ui::MemStorage = Box::leak(Box::new(storage));
    let mut h = crate::ui::app_saved(Some(storage));
    h.run_steps(8);
    h.get_by_label(sw_record_ui::NO_INPUT);

    crate::ui::record_button(&h).click();
    h.run_steps(4);
    let mut storage = crate::ui::MemStorage::default();
    eframe::App::save(h.state_mut(), &mut storage);
    let storage: &'static crate::ui::MemStorage = Box::leak(Box::new(storage));
    let mut h = crate::ui::app_saved(Some(storage));
    h.run_steps(8);
    assert!(h.query_by_label(sw_record_ui::NO_INPUT).is_none(), "no tool opens by itself");
    assert_alone(&h, Page::Timeline);
}

/// The open-widget menu offers the app's panels, the timeline and the spectrum among the session's, and none of vhrd_egui's own.
#[test]
fn the_open_widget_menu_offers_the_app_s_panels() {
    let h = app();
    let mut open: Vec<(&str, &str)> = h
        .state()
        .app()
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
    assert!(open.contains(&("View/Open widget/session", "Spectrum")), "{open:?}");
    assert!(open.contains(&("View/Open widget/session", "Chart")), "{open:?}");
    assert!(open.iter().any(|(_, title)| *title == sw_actors_ui::AGENTS_TITLE), "{open:?}");
    assert!(open.iter().any(|(_, title)| *title == sw_devices_ui::DEVICES_TITLE), "{open:?}");
    assert!(open.contains(&("View/Open widget", sw_data_ui::DATA_TITLE)), "{open:?}");
    assert!(open.contains(&("View/Open widget", "Decoders")), "{open:?}");
    assert!(open.contains(&("View/Open widget", "Farm")), "{open:?}");
    assert!(open.contains(&("View/Open widget", "Agent")), "{open:?}");
    assert!(open.iter().any(|(_, title)| *title == "Script"), "{open:?}");
    assert!(open.contains(&("View/Open widget", "Start page")), "{open:?}");
    assert!(open.contains(&("View/Open widget", "Terminal")), "{open:?}");
    assert!(open.contains(&("View/Open widget", "Layout as text")), "{open:?}");
    assert_eq!(open.len(), 13, "{open:?}");
}

#[test]
fn page_snapshots() {
    let mut h = held_app();
    for page in Page::ALL {
        h.state_mut().app_mut().show_page(page);
        h.run_steps(4);
        crate::picture::picture(&mut h, format!("page_{}", page.key()));
    }
    h.state_mut().app_mut().show_page(Page::Timeline);
    crate::ui::record_button(&h).click();
    h.run_steps(8);
    crate::picture::picture(&mut h, "record_panel");
}

/// A layout saved on the Session page, the Timeline page's name before, opens on the Timeline page.
#[test]
fn a_layout_saved_on_the_session_page_opens_the_timeline() {
    let mut h = crate::ui::app_saved(None);
    h.state_mut().app_mut().show_page(Page::Captures);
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
/// timeline shows its tapes, and the view opens on the span its scenes cover.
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
    // The XY view of the PWM outputs opens in front of the timeline.
    let rail = crate::ui::rail_button(&h, Page::Timeline.title()).rect();
    let tab = h.query_all_by_label(Page::Timeline.title()).find(|n| n.rect() != rail).expect("the timeline's tab");
    tab.click();
    until(&mut h, "the view over the scenes", |h| {
        sw_timeline_ui::shown_span(&h.ctx)
            .is_some_and(|(from, to)| from.raw() <= start && end <= to.raw() && (to.raw() - from.raw()) - (end - start) <= room)
    });
}
