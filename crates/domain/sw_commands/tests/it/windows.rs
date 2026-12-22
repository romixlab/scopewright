//! The app's OS windows (PLAT-8): each is a connection of the person, bound to the session it shows.

use crate::Bench;
use crate::bursts::clicks;
use crate::session::name;
use sw_api::Scopewright as _;
use sw_commands::SESSION;
use sw_session_api::{Project as _, Session as _};

#[tokio::test(start_paused = true)]
async fn a_window_shows_its_own_session_beside_the_main_one() {
    let bench = Bench::new();
    let session = bench.served.session();
    session
        .project()
        .rename(&Bench::person(), name("bench A"))
        .await
        .expect("a name keeps it beside a new one");
    session.tab(&Bench::person(), SESSION).await.expect("the main window's tab keeps session 1 open");
    let b = session.new(&Bench::person(), name("bench B")).await.expect("room for one more");
    session.tab(&Bench::person(), b).await.expect("B's tab keeps it open");
    session.attach(&Bench::person(), SESSION).await.expect("an open session");
    let connections = bench.commands.actors().connections().len();

    let window = bench.commands.window().expect("a window opens");
    let caller = window.commands().caller();
    assert_eq!(caller.connection(), window.connection());
    assert_eq!(window.commands().focused(), SESSION, "a new window shows the focused session");
    let shown = bench.commands.stores();
    caller.session().attach(&caller.cx(), b).await.expect("an open session");
    assert_eq!((bench.commands.focused(), window.commands().focused()), (SESSION, b), "each shows its own");
    assert_ne!(bench.commands.stores(), shown, "the window's tapes moved");
    let current = session.current(&Bench::person()).await.expect("readable");
    assert_eq!(current.id, SESSION, "the main window's calls act on its own session");

    drop(window);
    let list = session.list(&Bench::person()).await.expect("readable");
    assert_eq!(list.len(), 2, "a closed window closes no project");
    assert_eq!(bench.commands.actors().connections().len(), connections, "the window's connection left");
}

#[tokio::test(start_paused = true)]
async fn a_window_takes_the_session_of_a_closed_project_from_the_focus() {
    let bench = Bench::new();
    let session = bench.served.session();
    session
        .project()
        .rename(&Bench::person(), name("bench A"))
        .await
        .expect("a name keeps it beside a new one");
    session.tab(&Bench::person(), SESSION).await.expect("the main window's tab keeps session 1 open");
    let b = session.new(&Bench::person(), name("bench B")).await.expect("room for one more");
    let window = bench.commands.window().expect("a window opens");
    let caller = window.commands().caller();
    caller.session().attach(&caller.cx(), b).await.expect("an open session");
    session.attach(&Bench::person(), SESSION).await.expect("an open session");

    let before = bench.commands.stores();
    caller.session().project().close(&caller.cx()).await.expect("nothing to save");
    assert_eq!(window.commands().focused(), SESSION, "the window moved to the focused session");
    assert_ne!(bench.commands.stores(), before, "its tapes moved");
}

#[tokio::test(start_paused = true)]
async fn a_view_finds_the_project_of_its_run_whichever_is_in_front() {
    let bench = Bench::new();
    let session = bench.served.session();
    session.tab(&Bench::person(), SESSION).await.expect("the main window's tab keeps session 1 open");
    let run = clicks(&bench).await.run;
    let b = session.new(&Bench::person(), name("bench B")).await.expect("room for one more");
    assert_eq!(bench.commands.focused(), b, "another project is in front");

    for own in [None, Some(SESSION), Some(b)] {
        let found = bench.commands.holding(run, own).map(|holding| holding.session);
        assert_eq!(found, Some(SESSION), "only session 1 has the run, asked with {own:?}");
    }
}
