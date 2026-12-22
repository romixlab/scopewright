//! A spilled untitled session left by an earlier quit or crash is offered back on the bottom bar (PLAT-20): a click
//! opens the bar's own content, Open brings it back with what it held.

use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{SessionTime, TargetOwned};
use sw_api::sw_session_api::{Project as _, Session as _, Threads as _};
use wire_weaver::CallContext;
use wire_weaver::ww_api::prelude::MaxLen;
use ww_si::Nanos;

use scopewright::session::Session;

use crate::keep::until;
use crate::settled::TestSession;
use crate::ui::Settled;
use crate::ui::app_on;

/// Puts a comment anchored at 10 ns on `session`, so its project holds a user item: not removed as empty once
/// spilled.
pub(crate) fn commented(session: &Session) {
    let cx = CallContext::local();
    let at = TargetOwned::Time(SessionTime::new(Nanos::new(10)));
    let targets = MaxLen::new(vec![at]).expect("one");
    let text = MaxLen::new("do not lose me".to_owned()).expect("short");
    let tags = MaxLen::new(Vec::new()).expect("none");
    block_on(session.served().session().threads().comment(&cx, targets, text, tags)).expect("put");
}

/// How many user items `session`'s project holds.
fn item_count(session: &Session) -> usize {
    let cx = CallContext::local();
    block_on(session.served().session().threads().user_items(&cx, None, 50))
        .expect("readable")
        .items
        .len()
}

#[test]
fn a_spilled_session_is_opened_back_from_the_bottom_bar() {
    let root = tempfile::tempdir().expect("a scratch folder");
    {
        let crashed =
            TestSession::on_files("roman", [3; 16], root.path().to_owned(), sw_commands::Limits::default()).expect("an untitled project");
        commented(&crashed);
        block_on(crashed.served().session().project().spill(&CallContext::local())).expect("spilled");
        // Dropped alone, its file may be held a moment longer, and it opens read-only.
        crashed.commands().quit();
    }

    let session =
        TestSession::on_files("roman", [4; 16], root.path().to_owned(), sw_commands::Limits::default()).expect("an untitled project");
    let mut h: egui_kittest::Harness<'static, Settled> = app_on(session.clone());
    until(&mut h, "the bar offers the spilled session back", |h| {
        h.query_by_label_contains("untitled session").is_some()
    });

    h.get_by_label_contains("untitled session").click();
    until(&mut h, "the popover's Open button shows", |h| h.query_by_label("Open").is_some());
    // The popover's first frame is a sizing pass: its content is there but disabled, so a click waits one more.
    h.step();
    h.get_by_label("Open").click();
    until(&mut h, "the bar item is removed once opened", |h| {
        h.query_by_label_contains("untitled session").is_none()
    });
    assert_eq!(item_count(&session), 1, "the comment comes back with the reopened project");
}
