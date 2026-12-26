//! The app runs scripts with the language it gives its commands itself (SCR-1): each in a process of its own, which
//! ends alone when a script takes all it can.

use futures_lite::future::block_on;
use std::path::Path;
use sw_api::Scopewright as _;
use sw_script_api::{
    CheckReportOwned, NewScriptOwned, ScriptRunId, ScriptRunOn, ScriptRunOwned, ScriptRunSpec, ScriptRunStateOwned, ScriptUse, Scripts as _,
};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Index;

use crate::keep::until;
use crate::settled::TestSession;
use crate::ui::app_on;

/// Makes a text of 250 GB in one call.
const TAKES_ALL: &str = r#"
let text = "a"; while text.len() < 500_000 { text += text; }
let by = "b"; while by.len() < 500_000 { by += by; }
text.replace("a", by);
"#;
/// Nests a list thousands deep.
const NESTS: &str = "let a = []; for i in 0..5_000 { a = [a]; }";

/// Puts the worker beside this test's program, where the app looks for it. Several tests may do so at once.
pub(crate) fn worker_beside() {
    let built = Path::new(env!("CARGO_BIN_EXE_scopewright")).with_file_name(sw_decode::WORKER_FILE);
    let beside = std::env::current_exe().expect("this program").with_file_name(sw_decode::WORKER_FILE);
    let copy = beside.with_extension(format!("{}-{:?}.new", std::process::id(), std::thread::current().id()));
    std::fs::copy(&built, &copy).unwrap_or_else(|error| panic!("{}, built with sw_worker: {error}", built.display()));
    std::fs::rename(copy, beside).expect("in its place");
}

/// Makes the script `name` of `text` and starts it.
pub(crate) fn start(session: &TestSession, name: &str, text: &str) -> ScriptRunId {
    let (cx, served) = (CallContext::local(), session.served());
    let run = block_on(async {
        let script = NewScriptOwned {
            name: MaxLen::new(name.to_owned()).expect("a name"),
            used_as: ScriptUse::Program,
            text: MaxLen::new(text.to_owned()).expect("a text"),
        };
        let script = served.scripts().create(&cx, script).await?;
        let CheckReportOwned { revision, list, .. } = served.scripts().check(&cx, script).await?;
        served
            .scripts()
            .run(&cx, ScriptRunSpec { script, revision, on: ScriptRunOn::Session, seen: Some(list) })
            .await
    });
    run.expect("it starts")
}

pub(crate) fn status(session: &TestSession, run: ScriptRunId) -> ScriptRunOwned {
    block_on(session.served().scripts().status(&CallContext::local(), run)).expect("the run is listed")
}

#[test]
fn the_app_runs_scripts_and_outlives_one_that_takes_all() {
    worker_beside();
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let mut ends = |name: &str, text: &str| {
        let run = start(&session, name, text);
        until(&mut h, "the end of the script", |_| status(&session, run).ended.is_some());
        (run, status(&session, run).state)
    };
    let (_, taken) = ends("takes all", TAKES_ALL);
    assert!(
        matches!(&taken, ScriptRunStateOwned::Failed { .. }) && format!("{taken:?}").contains("memory"),
        "it says why: {taken:?}"
    );
    ends("nests", NESTS);

    let (run, state) = ends("adds", "print(40 + 2);");
    assert_eq!(state, ScriptRunStateOwned::Done);
    let page = block_on(session.served().scripts().output(&CallContext::local(), run, Index::new(0), 100)).expect("kept");
    // a system that leaves something open to a script says so in the first line
    assert_eq!(page.lines.last().map(|line| line.text.to_string()).as_deref(), Some("42"), "{page:?}");
}
