//! What scripts, agents and other callers tell the person (SCR-13): a toast that names who speaks.

use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::Session as _;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

use crate::keep::until;
use crate::settled::TestSession;
use crate::ui::app_on;

#[test]
fn a_notice_shows_as_a_toast_that_names_who_speaks() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let text = MaxLen::new("3V3 dipped".to_owned()).expect("short");
    block_on(session.served().session().notify(&CallContext::local(), text)).expect("said");
    let close = "Close the notice: roman";
    until(&mut h, "the toast shows", |h| {
        h.query_by_label(close).is_some() && h.query_by_label("3V3 dipped").is_some()
    });
    h.get_by_label(close).click();
    until(&mut h, "the person closed it", |h| h.query_by_label(close).is_none());
}
