//! The example data of the Data page (DATA-1): a click has a script of the app make its tables.

use crate::data_outside::press;
use crate::open::{until, until_or_tell};
use crate::scripts_run::worker_beside;
use crate::settled::TestSession;
use crate::ui::{app_started, layered};
use egui_kittest::kittest::Queryable as _;
use futures_lite::StreamExt as _;
use futures_lite::future::block_on;
use scopewright::pages::Page;
use sw_script_api::{ScriptRunId, Scripts as _};
use ww_si::Index;

/// How the first run of a script went and what it said, for a test that failed.
fn first_run(session: &TestSession) -> String {
    let caller = session.commands().caller();
    let (cx, run) = (caller.cx(), ScriptRunId(1));
    let status = block_on(caller.scripts().status(&cx, run));
    let output = block_on(caller.scripts().output(&cx, run, Index::new(0), 100));
    format!("its script: {status:?}\n{output:?}")
}

/// Whether the first run of a script is over; waits for the end of one that goes on, however long its process takes.
fn ran(session: &TestSession) -> bool {
    let caller = session.commands().caller();
    block_on(async {
        let Ok(((), mut events)) = caller.scripts().follow(&caller.cx(), ScriptRunId(1)).await.expect("it is asked") else {
            return false;
        };
        while events.next().await.is_some() {}
        true
    })
}

#[test]
fn a_click_puts_the_example_tables_into_an_empty_project() {
    worker_beside();
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_started(session.clone(), layered(&[]));
    h.state_mut().app_mut().show_page(Page::Data);
    press(&mut h, "Put in example data");
    until(&mut h, "its run", |_| ran(&session));
    until_or_tell(&mut h, "both tables", |h| h.query_by_label("Tables, 2").is_some(), || first_run(&session));
    h.get_by_label("Scripts, 1");
}
