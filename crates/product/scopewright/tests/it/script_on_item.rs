//! A script that waits for an item (SCR-15): put from a lane's menu without writing one, agreed to, and its sign on the head.

use egui::accesskit::Role;
use egui::{PointerButton, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{RoleOwned, SourceRefOwned};
use sw_api::sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_fake_device::FakePortwright;
use sw_script_api::{EntryPasses, EntryRuns};
use sw_script_track_ui::{ON_ITEM, RUN_THEM, WAIT_FOR_IT};
use wire_weaver::CallContext;
use wire_weaver::prelude::MaxLen;

use crate::keep::until;
use crate::script_track::{asks, click, entries, press};
use crate::scripts_run::worker_beside;
use crate::settled::TestSession;
use crate::ui::{Settled, app_on};

/// The head of the lane of the console, to a screen reader. The lane of the comments has one too.
const HEAD: &str = "info on console[0].received";

fn record(session: &TestSession) {
    let source = SourceRefOwned {
        role: RoleOwned(MaxLen::new("pw0".to_owned()).expect("short")),
        path: MaxLen::new("console[0].received".to_owned()).expect("short"),
    };
    let spec = RecordSpecOwned {
        sources: Some(MaxLen::new(vec![source]).expect("one source")),
        onto: RecordOntoOwned::Gathering,
    };
    block_on(session.served().capture().record(&CallContext::local(), spec)).expect("the console records");
}

fn stop(session: &TestSession) {
    block_on(session.served().capture().stop(&CallContext::local(), None)).expect("it records");
}

fn signs(h: &mut Harness<'static, Settled>, word: &str) {
    let label = format!("Waits for an item: {word}");
    until(h, &label, |h| h.query_by_label(&label).is_some());
}

#[test]
fn a_mark_waits_for_an_item_without_a_script_written() {
    let session = TestSession::new("roman", [1; 16]);
    let device = Arc::new(FakePortwright::new());
    session.commands().mount("pw0", device.clone()).expect("pw0 is a role");
    record(&session);
    device.consoles()[0].receive("boot");
    worker_beside();
    let mut h = app_on(session.clone());
    until(&mut h, "the lane of the console", |h| h.query_by_label(HEAD).is_some());
    stop(&session);

    let y = h.get_by_label(HEAD).rect().center().y;
    press(&mut h, pos2(700.0, y), PointerButton::Secondary);
    click(&mut h, ON_ITEM);
    until(&mut h, "the names of the fields", |h| h.query_by_label_contains("Fields to filter by").is_some());
    let is_off = |h: &Harness<'static, Settled>, label: &str| h.get_by_label(label).accesskit_node().is_disabled();
    assert!(is_off(&h, WAIT_FOR_IT), "there is no condition");
    assert!(is_off(&h, "Start a recording"), "an item comes from one that goes on");
    let field = h.get_by_role_and_label(Role::TextInput, "Condition");
    field.focus();
    field.type_text("number >= 1");
    until(&mut h, "the condition is one", |h| !is_off(h, WAIT_FOR_IT));
    click(&mut h, WAIT_FOR_IT);
    until(&mut h, "the entry is on the timeline", |_| entries(&session).entries.len() == 1);
    let when = entries(&session).entries[0].when;
    assert_eq!((when.runs, when.passes), (EntryRuns::OnItem, EntryPasses::Once));

    asks(&mut h);
    signs(&mut h, "your yes?");
    click(&mut h, RUN_THEM);
    signs(&mut h, "next time");
    record(&session);
    signs(&mut h, "armed");
    device.consoles()[0].receive("brown-out");
    signs(&mut h, "fired 1\u{d7}");
    stop(&session);
    signs(&mut h, "next time");
}
