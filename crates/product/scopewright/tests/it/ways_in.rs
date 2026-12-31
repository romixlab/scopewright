//! The ways into the Record panel (REC-20): the start page, the bar's button, the command palette, a track's menu, a
//! sound card's Record on the Devices page and the toast of a take. Each opens the panel at the right input and starts
//! nothing.
//!
//! The narrow panel marks no input, so a test folds both devices first: the way in unfolds the one it leads to.

use crate::keep::until;
use crate::settled::TestSession;
use crate::ui::{Settled, app_on, record_button};
use egui::accesskit::{Role, Toggled};
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_audio_in::{FakeEndpoint, FakeInput, FakeStep, UMC202HD_ID};
use futures_lite::future::block_on;
use scopewright::pages::Page;
use std::sync::Arc;
use sw_api::sw_api_types::{DeviceKeyOwned, RoleOwned, SourceRefOwned};
use sw_api::sw_capture_api::{RecordOntoOwned, RecordSpecOwned};
use sw_api::sw_devices_api::SOUND_KEY_PREFIX;
use sw_api::sw_session_api::InputState;
use sw_audio_in::Act;
use sw_devices::{FakeHub, SoundPort};
use sw_fake_device::FakePortwright;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The role of the fake sound card.
const CARD: &str = "audio0";
/// What the panel calls the card, which nobody named.
const CARD_SHOWN: &str = "UMC202HD 192k";
/// The role of the fake Portwright, which the panel calls it by too.
const DONGLE: &str = "pw0";
/// The stream of the dongle a track is recorded from.
const CURRENT: &str = "plug.current";
/// The button in the header of the left panel that hides the Record panel.
const HIDE: &str = "Hide Record";

type App = Harness<'static, Settled>;

/// A session with a fake Portwright under [DONGLE], connected, and a fake sound card under [CARD], not connected; the
/// card loses 960 frames early in each recording. Its library is in `root`.
fn session(root: &tempfile::TempDir) -> TestSession {
    let session = TestSession::new("roman", [1; 16]);
    session.commands().use_folders(sw_paths::Folders::under(root.path().to_owned()));
    let hub = FakeHub::new();
    let dongle = hub.plug("portwright", "0A1B", Arc::new(FakePortwright::new()));
    let card = FakeEndpoint::umc202hd().with_step(3, FakeStep::Skip(960));
    session.commands().use_hub(Arc::new(SoundPort::new(Arc::new(hub), Arc::new(FakeInput::new(card)))));
    bind(&session, DONGLE, dongle);
    bind(&session, CARD, format!("{SOUND_KEY_PREFIX}{UMC202HD_ID}"));
    connect(&session, DONGLE);
    session
}

fn role(name: &str) -> RoleOwned {
    RoleOwned(MaxLen::new(name.to_owned()).expect("a short role"))
}

/// Gives the device of `key` the role `name`.
fn bind(session: &TestSession, name: &str, key: String) {
    let key = DeviceKeyOwned(MaxLen::new(key).expect("a short key"));
    let api = session.commands().caller();
    block_on(api.hub().bind(&CallContext::local(), role(name), key)).expect("the device is found");
}

fn connect(session: &TestSession, name: &str) {
    let api = session.commands().caller();
    block_on(api.hub().connect(&CallContext::local(), role(name))).expect("the device is bound");
}

/// The heading of the device `name` in the Record panel: whether it is unfolded; `None` where the panel shows none.
fn unfolded(h: &App, name: &str) -> Option<bool> {
    heading(h, name).map(|heading| heading.accesskit_node().toggled() == Some(Toggled::True))
}

fn heading<'h>(h: &'h App, name: &'h str) -> Option<egui_kittest::Node<'h>> {
    let left_half = h.ctx.content_rect().center().x;
    h.query_all_by_label(name)
        .find(|node| node.accesskit_node().toggled().is_some() && node.rect().left() < left_half)
}

fn is_open(h: &App) -> bool {
    h.query_by_label(HIDE).is_some()
}

fn records(h: &App) -> bool {
    h.state().app().session().commands().records()
}

/// Folds both devices in the Record panel, then closes it. The dongle is above the card and its inputs fill the list,
/// so it goes first.
fn fold_both(h: &mut App) {
    record_button(h).click();
    for name in [DONGLE, CARD_SHOWN] {
        until(h, "the device is listed", |h| heading(h, name).is_some());
        if unfolded(h, name) == Some(true) {
            heading(h, name).expect("listed").click();
        }
        until(h, "the device is folded", |h| unfolded(h, name) == Some(false));
    }
    record_button(h).click();
    until(h, "the panel is closed", |h| !is_open(h));
}

/// Waits until nothing reads the card any more: its next recording opens a stream of its own, which loses frames early.
fn card_rests(h: &mut App, session: &TestSession) {
    let api = session.commands().caller();
    until(h, "the card rests", |_| {
        let inputs = block_on(api.session().inputs().list(&CallContext::local())).expect("listed").into_inner();
        inputs.iter().any(|input| input.source.role == role(CARD) && input.state == InputState::Closed)
    });
}

/// Waits until the panel shows the inputs of `to` unfolded; `other` stays folded, and nothing records.
fn opened_at(h: &mut App, to: &str, other: &str) {
    until(h, "the panel opens at the input", |h| is_open(h) && unfolded(h, to) == Some(true));
    assert_eq!(unfolded(h, other), Some(false), "{other} was not asked for");
    assert!(!records(h), "the way in starts nothing");
}

/// Clicks the one button named `label` once it is on.
fn click(h: &mut App, label: &str) {
    until(h, label, |h| {
        let button = h.query_by_role_and_label(Role::Button, label);
        button.is_some_and(|button| !button.accesskit_node().is_disabled())
    });
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(4);
}

/// Records [CURRENT] of the dongle for a moment, so the timeline has its track.
fn record_current(h: &mut App, session: &TestSession) {
    let source = SourceRefOwned {
        role: role(DONGLE),
        path: MaxLen::new(CURRENT.to_owned()).expect("a short path"),
    };
    let sources = Some(MaxLen::new(vec![source]).expect("one source"));
    let (api, cx) = (session.commands().caller(), CallContext::local());
    block_on(api.capture().record(&cx, RecordSpecOwned { sources, onto: RecordOntoOwned::Gathering })).expect("it records");
    until(h, "the track's lane", |h| h.query_by_label("Lane plug.current").is_some());
    block_on(api.capture().stop(&cx, None)).expect("it stops");
    until(h, "the recording ended", |h| !records(h));
    // the bar's record button moves as its label changes
    h.run_steps(4);
}

/// Opens the menu of the lane that offers `entry`, from the gear in its head.
pub(crate) fn open_lane_menu(h: &mut App, entry: &str) {
    let gears = h.query_all_by_label("Lane settings").count();
    for at in 0..gears {
        let Some(gear) = h.query_all_by_label("Lane settings").nth(at) else {
            break;
        };
        gear.click();
        h.run_steps(4);
        if h.query_by_label(entry).is_some() {
            return;
        }
        h.key_press(Key::Escape);
        h.run_steps(4);
    }
    panic!("no lane of {gears} offers {entry}; the window shows:\n{}", crate::keep::texts(h));
}

#[test]
fn the_start_page_offers_to_record_an_input_first() {
    let mut h = app_on(TestSession::new("roman", [1; 16]));
    h.state_mut().app_mut().show_page(Page::Timeline);
    h.run_steps(4);
    let top = |label: &str| h.get_by_role_and_label(Role::Button, label).rect().top();
    assert!(top("Record an input") < top("Connect a device"), "the first way to start");

    click(&mut h, "Record an input");
    until(&mut h, "the panel opens", is_open);
    assert_eq!(h.state().app().page(), Page::Timeline, "the page stays");
    assert!(!records(&h));
}

#[test]
fn the_bar_s_button_opens_the_panel_on_every_page_and_closes_it() {
    let mut h = app_on(TestSession::new("roman", [1; 16]));
    for page in Page::ALL {
        h.state_mut().app_mut().show_page(page);
        h.run_steps(4);
        record_button(&h).click();
        until(&mut h, "the panel opens", is_open);
        assert_eq!(h.state().app().page(), page, "the page stays");
        assert!(!records(&h));
        record_button(&h).click();
        until(&mut h, "a second click closes it", |h| !is_open(h));
    }
}

#[test]
fn record_in_the_palette_and_its_key_open_the_panel() {
    let mut h = app_on(TestSession::new("roman", [1; 16]));
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run_steps(4);
    h.event(egui::Event::Text("Record".to_owned()));
    h.run_steps(4);
    h.key_press(Key::Enter);
    until(&mut h, "the panel opens from the palette", is_open);
    assert!(!records(&h));

    record_button(&h).click();
    until(&mut h, "the panel is closed", |h| !is_open(h));
    h.key_press_modifiers(Modifiers::COMMAND, Key::R);
    until(&mut h, "the panel opens from its key", is_open);
    assert!(!records(&h));
}

#[test]
fn record_on_a_closed_card_connects_it_and_opens_the_panel_at_its_input() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = session(&root);
    let mut h = app_on(session);
    h.state_mut().app_mut().show_page(Page::Devices);
    until(&mut h, "the card listed", |h| h.query_by_label("Sound cards (1)").is_some());
    let page = h.state().app().page();

    click(&mut h, "Record");
    until(&mut h, "the card's input shows in the panel", |h| {
        is_open(h) && unfolded(h, CARD_SHOWN) == Some(true)
    });
    assert!(!records(&h), "Record on the card starts nothing");
    assert_eq!(h.state().app().page(), page, "the page stays");
}

#[test]
fn record_on_a_connected_card_opens_the_panel_at_its_input_alone() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = session(&root);
    connect(&session, CARD);
    let mut h = app_on(session);
    fold_both(&mut h);
    h.state_mut().app_mut().show_page(Page::Devices);
    until(&mut h, "the card listed", |h| h.query_by_label("Sound cards (1)").is_some());

    click(&mut h, "Record");
    opened_at(&mut h, CARD_SHOWN, DONGLE);
}

#[test]
fn record_again_in_a_track_s_menu_opens_the_panel_at_the_track_s_input() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = session(&root);
    connect(&session, CARD);
    let mut h = app_on(session.clone());
    // tall enough for the whole lane menu
    h.set_size(egui::vec2(1100.0, 1500.0));
    h.state_mut().app_mut().show_page(Page::Timeline);
    record_current(&mut h, &session);
    fold_both(&mut h);

    open_lane_menu(&mut h, "Record again");
    h.get_by_label("Record again").click();
    opened_at(&mut h, DONGLE, CARD_SHOWN);
}

#[test]
fn the_toast_of_a_take_opens_the_panel_at_its_input() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = session(&root);
    connect(&session, CARD);
    let mut h = app_on(session.clone());
    // the first read of the takes tells nothing: the recording starts after it
    h.run_steps(20);
    fold_both(&mut h);
    card_rests(&mut h, &session);
    let act = |act: Act| block_on(sw_audio_in::act::act(session.commands().caller(), CARD.to_owned(), act)).expect("the card takes it");
    act(Act::Record);
    until(&mut h, "the gap's toast", |h| h.query_by_label_contains("UMC202HD 192k: 960 frames lost").is_some());
    act(Act::Stop);
    until(&mut h, "the take ended", |h| !records(h));
    // a toast finds its place in the frames after its first
    h.run_steps(4);

    h.get_by_label("Show in UMC202HD 192k").click();
    opened_at(&mut h, CARD_SHOWN, DONGLE);
}
