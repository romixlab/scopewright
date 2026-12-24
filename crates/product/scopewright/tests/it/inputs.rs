//! The toasts of a sound input's take in the main window (DEV-20): raised with no panel open, and the way from one to
//! the panel.

use crate::keep::until;
use crate::settled::TestSession;
use crate::ui::{Settled, app_on};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_audio_in::{Container, FakeEndpoint, FakeInput, FakeStep, Format, UMC202HD_ID};
use futures_lite::future::block_on;
use scopewright::pages::Page;
use std::sync::Arc;
use sw_api::sw_api_types::{DeviceKeyOwned, RoleOwned};
use sw_api::sw_devices_api::SOUND_KEY_PREFIX;
use sw_audio_in::Act;
use sw_devices::{FakeHub, SoundPort};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The role the fake card is bound to.
const ROLE: &str = "audio0";

/// What the fake card takes.
const AT_96K: Format = Format::int(96_000, 2, Container::bounded(32), 24).with_mask(0x3);

/// A session whose fake card loses 960 frames early in each recording, under [ROLE]; its library is in `root`.
fn session(root: &tempfile::TempDir) -> TestSession {
    let session = TestSession::new("roman", [1; 16]);
    session.commands().use_folders(sw_paths::Folders::under(root.path().to_owned()));
    let card = FakeEndpoint::umc202hd().with_step(3, FakeStep::Skip(960));
    let port = SoundPort::new(Arc::new(FakeHub::new()), Arc::new(FakeInput::new(card)));
    session.commands().use_hub(Arc::new(port));
    let api = session.commands().caller();
    let (cx, role) = (CallContext::local(), RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short")));
    let key = DeviceKeyOwned(MaxLen::new(format!("{SOUND_KEY_PREFIX}{UMC202HD_ID}")).expect("short"));
    block_on(api.hub().bind(&cx, role.clone(), key)).expect("the card is found");
    block_on(api.hub().connect(&cx, role)).expect("bound");
    session
}

/// Asks `act` of the card as an agent does.
fn act(session: &TestSession, act: Act) {
    block_on(sw_audio_in::act::act(session.commands().caller(), ROLE.to_owned(), act)).expect("the card takes it");
}

/// Records until the window tells of the gap, then clicks its link and waits for the panel.
fn shown_from_a_toast(h: &mut Harness<'static, Settled>, session: &TestSession) {
    act(session, Act::Record);
    until(h, "the gap's toast", |h| h.query_by_label_contains("audio0: 960 frames lost").is_some());
    h.run_steps(2);
    h.get_by_label("Show in audio0").click();
    until(h, "the panel in front", |h| sw_audio_in_ui::was_drawn(&h.ctx, ROLE));
    h.run_steps(8);
    assert!(h.query_by_label_contains("audio0: 960 frames lost").is_none(), "followed, so closed");
    act(session, Act::Stop);
}

/// The panels of [ROLE] open on `page`.
fn panels(h: &Harness<'_, Settled>, page: Page) -> usize {
    let app = h.state().app();
    let widgets = app.shell().page_widgets(page.key());
    widgets.filter(|widget| sw_audio_in_ui::is_input_of(*widget, ROLE)).count()
}

#[test]
fn a_toast_leads_to_the_input_s_panel_opened_once() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = session(&root);
    act(&session, Act::Format(Some(AT_96K)));
    let mut h = app_on(session.clone());
    // the first read of the takes tells nothing: the recording starts after it
    h.run_steps(20);

    shown_from_a_toast(&mut h, &session);
    let page = h.state().app().page();
    assert_eq!(panels(&h, page), 1, "opened on the page shown");

    h.state_mut().app_mut().show_page(Page::Library);
    until(&mut h, "the panel hidden", |h| !sw_audio_in_ui::was_drawn(&h.ctx, ROLE));
    shown_from_a_toast(&mut h, &session);
    assert_eq!(h.state().app().page(), page, "back to the page that holds it");
    assert_eq!(panels(&h, page), 1, "no second one");
}
