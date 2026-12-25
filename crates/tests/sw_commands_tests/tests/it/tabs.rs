//! The window's tabs (PLAT-8): a tab keeps its session open while it holds nothing, and ends with it.

use crate::Bench;
use crate::project::at;
use crate::session::name;
use sw_api::Scopewright as _;
use sw_api_types::SessionId;
use sw_commands::SESSION;
use sw_session_api::{Project as _, Session as _};

/// The ids of the open sessions.
async fn open(bench: &Bench) -> Vec<SessionId> {
    let list = bench.served.session().list(&Bench::person()).await.expect("readable");
    list.iter().map(|info| info.id).collect()
}

#[tokio::test(start_paused = true)]
async fn a_tab_keeps_an_empty_session_open_until_it_closes() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    session.project().rename(&cx, name("bench A")).await.expect("a name keeps it beside a new one");
    session.tab(&cx, SESSION).await.expect("a tab on session 1");
    let b = session.new(&cx, name("bench B")).await.expect("room for one more");
    session.tab(&cx, b).await.expect("a tab on B");
    session.tab(&cx, b).await.expect("a second call does nothing");
    session.attach(&cx, SESSION).await.expect("an open session");
    assert_eq!(open(&bench).await, [SESSION, b], "B holds nothing, yet its tab keeps it");
    let connections = bench.commands.actors().connections().len();

    session.attach(&cx, b).await.expect("an open session");
    session.project().close(&cx).await.expect("nothing to save");
    assert_eq!(open(&bench).await, [SESSION]);
    assert_eq!(bench.commands.actors().connections().len(), connections - 1, "B's tab left with it");
    assert!(session.tab(&cx, b).await.is_err(), "no such session");
}

#[tokio::test(start_paused = true)]
async fn a_project_takes_the_place_of_the_empty_tab_it_was_opened_from() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let cx = Bench::person();
    let file = bench.root.path().join("kept.wwt");
    session.project().save_as(&cx, at(&file)).await.expect("an empty project saves");
    let b = session.new(&cx, name("bench B")).await.expect("room for one more");
    session.tab(&cx, SESSION).await.expect("a tab");
    session.tab(&cx, b).await.expect("a tab");
    session.attach(&cx, SESSION).await.expect("an open session");
    session.project().close(&cx).await.expect("nothing to save");
    assert_eq!(open(&bench).await, [b]);

    let opened = session.open(&cx, at(&file)).await.expect("opened");
    assert_eq!(open(&bench).await, [opened], "the empty untitled tab made way, its tab with it");
}

#[tokio::test(start_paused = true)]
async fn a_panel_that_asks_its_own_questions_keeps_no_empty_session_open() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let cx = Bench::person();
    let file = bench.root.path().join("kept.wwt");
    session.project().save_as(&cx, at(&file)).await.expect("an empty project saves");
    session.project().close(&cx).await.expect("nothing to save");
    let [left] = open(&bench).await[..] else {
        panic!("one session goes on")
    };
    session.tab(&cx, left).await.expect("a tab");
    let asking = bench.commands.asking().expect("the person's");

    let opened = session.open(&cx, at(&file)).await.expect("opened");
    assert_eq!(open(&bench).await, [opened], "the empty untitled tab made way");
    let caller = asking.caller();
    let on = caller.session().current(&caller.cx()).await.expect("readable");
    assert_eq!(on.id, opened, "the panel goes on in the project in front");
}
