//! What is always allowed on this PC, on the Agents page of the Settings window (AI-42).

use crate::keep::until;
use crate::settled::TestSession;
use crate::ui::app_on;
use egui_kittest::kittest::Queryable as _;
use sw_actors::{Call, Connection, Device, Joining, Rights, Ruling, Tile};
use sw_api::sw_api_types::ww_si::{Bytes, Nanos};
use sw_api::sw_api_types::{ActorKind, AnswerOwned, Effects, Face, WallTime};

/// 26 Dec 2026, 06:00 UTC.
const WALL_ZERO: i64 = 1_798_264_800_000_000_000;

/// An agent `name` from `tile` calls with `effects` on `device`, and the person allows that for always.
fn always(session: &TestSession, (connection, name): (u32, &str), tile: Tile, (device, effects): (Device<'_>, Effects)) {
    let actors = session.commands().actors();
    let joining = Joining { name, kind: ActorKind::Agent, face: Face::Mcp, client: None };
    let now = sw_api::sw_api_types::SessionTime::new(Nanos::new(0));
    actors.join_named(Connection(connection), (&joining, tile), now).expect("it joins");
    let call = Call {
        connection: Connection(connection),
        device,
        path: "session.exports.start",
        args: &("", Bytes::new(0)),
        project: None,
        once: false,
        effects,
        rights: Rights::Policy,
        instructions: &[],
        reads: None,
        says: "",
    };
    let Ruling::Held { approval, .. } = actors.rule(&call, now) else {
        panic!("it asks")
    };
    actors.answer(Connection::LOCAL, approval, AnswerOwned::Always, now).expect("it is kept");
}

#[test]
fn the_agents_page_lists_what_is_always_allowed_and_takes_it_back() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let session = TestSession::new("roman", [1; 16]);
    session.commands().actors().keep_in(folder.path(), WallTime::new(Nanos::new(WALL_ZERO)));
    let board = Device::Role { name: "pw0", key: Some("usb:c0de:cafe:A1") };
    let far = Tile::far(2, "ann@build-1").running("Codex");
    always(&session, (70, "Claude"), Tile::here(1).running("Claude"), (Device::App, Effects::OUTBOUND));
    always(&session, (71, "Codex@build-1 2"), far, (board, Effects::ACTUATE));

    let mut h = app_on(session);
    h.set_size(egui::vec2(1100.0, 1400.0));
    h.state_mut().app_mut().show_page(scopewright::pages::Page::Captures);
    h.state_mut().app_mut().open_settings("mcp");
    until(&mut h, "the list is read", |h| h.query_by_label("Claude on this PC").is_some());
    let last = h.query_all_by_label("Take back").last().expect("a button each");
    last.scroll_to_me();
    h.run_steps(8);
    h.get_by_label("Codex on ann@build-1");
    h.get_by_label("on pw0");
    assert_eq!(h.query_all_by_label("allowed 26 Dec 2026, 06:00 UTC").count(), 2);
    h.snapshot_options("always_allowed", &sw_ui_testkit::snapshot_options());
    h.query_all_by_label("Take back").next().expect("a button each").click();
    until(&mut h, "it is taken back", |h| h.query_by_label("Claude on this PC").is_none());
    h.get_by_label("Codex on ann@build-1");
    let text = std::fs::read_to_string(folder.path().join("grants.json")).expect("the file");
    assert!(!text.contains("Claude"), "{text}");
}
