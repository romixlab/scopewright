//! A sound card connected on the Devices page (DEV-19) opens its audio input panel (DEV-20), the dedicated view of
//! its API's root trait, and the panel's Record and Stop put a take on the timeline. The card is eventfull's fake
//! UMC202HD, listed as any backend lists one.

use crate::settled::TestSession;
use crate::ui::{Settled, app_on};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_audio_in::{FakeEndpoint, FakeInput};
use futures_lite::future::block_on;
use scopewright::pages::Page;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{RunKind, Session as _, Tapes as _};
use sw_devices::{FakeHub, SoundPort};
use wire_weaver::CallContext;

/// Most frames a step of the test waits for: each frame ends once the session's work it started ended, so a request
/// answers within a few frames, and the panel's reads on its timers within a few hundred.
const STEPS_MAX: usize = 5_000;

/// Frames a button stays where it is before a click: a scroll starts a frame after it is asked.
const STILL_FRAMES: u32 = 3;

/// A session whose sound port lists the fake UMC202HD and no other device; its library is in `root`.
fn session(root: &tempfile::TempDir) -> TestSession {
    let session = TestSession::new("roman", [1; 16]);
    session.commands().use_folders(sw_paths::Folders::under(root.path().to_owned()));
    let port = SoundPort::new(Arc::new(FakeHub::new()), Arc::new(FakeInput::new(FakeEndpoint::umc202hd())));
    session.commands().use_hub(Arc::new(port));
    session
}

/// Steps frames until `done` holds, at most [`STEPS_MAX`].
fn until(h: &mut Harness<'static, Settled>, what: &str, mut done: impl FnMut(&Harness<'static, Settled>) -> bool) {
    for _ in 0..STEPS_MAX {
        if done(h) {
            return;
        }
        h.step();
    }
    panic!("{what}: not within {STEPS_MAX} frames");
}

/// Whether the button named `label` is shown and on.
fn on(h: &Harness<'static, Settled>, label: &str) -> bool {
    h.query_by_role_and_label(Role::Button, label)
        .is_some_and(|button| !button.accesskit_node().is_disabled())
}

/// Where the button named `label` is drawn.
fn place(h: &Harness<'static, Settled>, label: &str) -> Option<egui::Rect> {
    h.query_by_role_and_label(Role::Button, label).map(|button| button.rect())
}

/// Clicks the button named `label` once it is on, scrolled into the window first: the panel is taller than the
/// window, and the scroll glides, so the click waits until the button is in the window and stays where it is.
fn click(h: &mut Harness<'static, Settled>, label: &str) {
    until(h, &format!("{label} is on"), |h| on(h, label));
    h.get_by_role_and_label(Role::Button, label).scroll_to_me();
    let (mut was, mut still) = (None, 0_u32);
    until(h, &format!("{label} in place"), |h| {
        let now = place(h, label).filter(|rect| h.ctx.content_rect().contains_rect(*rect));
        still = if now.is_some() && now == was { still + 1 } else { 0 };
        was = now;
        still >= STILL_FRAMES
    });
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(6);
}

/// The role the Devices page gave the card, as its role field shows it.
fn role_of_the_card(h: &Harness<'static, Settled>) -> String {
    let field = h.get_by_label_contains("Role of ");
    field.accesskit_node().value().expect("the role field holds the role").clone()
}

/// Whether the take's run joined a tape and a track of the timeline shows it.
fn take_on_a_track(session: &TestSession) -> bool {
    let tapes = block_on(session.served().session().tapes().list(&CallContext::local())).expect("the tapes");
    let take = tapes.iter().flat_map(|tape| tape.runs.iter()).find(|run| run.kind == RunKind::File);
    take.is_some_and(|take| crate::onto::layers(session).iter().any(|(_track, runs)| runs.contains(&take.run)))
}

#[test]
fn a_connected_sound_card_opens_its_panel_which_records_a_take_onto_the_timeline() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = session(&root);
    let mut h = app_on(session.clone());
    h.state_mut().app_mut().show_page(Page::Devices);
    until(&mut h, "the card listed", |h| h.query_by_label("Sound cards (1)").is_some());
    h.get_by_label("UMC202HD 192k");
    let role = role_of_the_card(&h);
    assert!(on(&h, "Audio input"), "the card's row offers its panel");
    assert!(on(&h, "Open API"), "the generic view stays a click away");

    click(&mut h, "Connect");
    until(&mut h, "the panel drawn", |h| sw_audio_in_ui::was_drawn(&h.ctx, &role));

    h.get_by_label("Format").click();
    h.run_steps(6);
    let format = FakeEndpoint::umc202hd().formats.get(3).map(sw_audio_in::words::format).expect("a fourth format");
    click(&mut h, &format);
    assert!(!take_on_a_track(&session), "no take before Record");
    click(&mut h, "Record");
    click(&mut h, "Stop");
    until(&mut h, "the take's run on a track", |_| take_on_a_track(&session));
}
