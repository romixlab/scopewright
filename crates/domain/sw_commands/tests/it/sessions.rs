//! The sessions of the process (PLAT-8): a call acts on its connection's session, a stream is recorded by one session
//! at a time, and a change of the process reaches every session's feed.

use crate::changes::Follower;
use crate::edits::{text, time};
use crate::record::{of_pw0, record, sources};
use crate::session::{cycle, name, refused};
use crate::{AGENT, Bench};
use core::num::NonZeroUsize;
use futures_lite::{StreamExt, future};
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api_types::{ActorId, AnswerOwned, LimitError, MarkerKind, SessionId};
use sw_capture_api::{Capture as _, CaptureError};
use sw_commands::{SESSION, UNTITLED};
use sw_session_api::{
    Change, ChangeKind, History as _, Inputs as _, PROJECT_COLOURS_MAX, Project as _, SESSIONS_MAX, Session as _, SessionError, Tapes as _,
    Threads as _, UserItemKindOwned, WhenBack,
};
use sw_settings::SessionSettings;
use sw_view_api::View as _;
use wire_weaver::call::{CallError, ItemStream};
use wire_weaver::stream::Positioned;
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;
use ww_si::Index;

/// The person's second tab.
fn tab() -> CallContext {
    CallContext::local().with_connection(ConnectionId(5))
}

/// The id of the session `cx` acts on.
async fn on(bench: &Bench, cx: &CallContext) -> SessionId {
    bench.served.session().current(cx).await.expect("readable").id
}

/// The names of the markers of the session `cx` acts on, and who put them.
async fn markers(bench: &Bench, cx: &CallContext) -> Vec<(String, ActorId)> {
    let page = bench.served.session().threads().user_items(cx, None, 50).await.expect("readable");
    let marker = |item: &sw_session_api::UserItemInfoOwned| match &item.what {
        UserItemKindOwned::Marker { name, .. } => Some((name.as_str().to_owned(), item.actor)),
        _ => None,
    };
    page.items.iter().filter_map(marker).collect()
}

/// The person marks session 1, so it holds something, and opens session B. B's id.
async fn second(bench: &Bench) -> SessionId {
    let person = Bench::person();
    bench.served.view().mark(&person, time(10), text("in A"), MarkerKind::Note).await.expect("put");
    bench.served.session().new(&person, name("bench B")).await.expect("room for one more")
}

#[tokio::test(start_paused = true)]
async fn the_process_holds_two_sessions_and_each_tab_its_own() {
    let bench = Bench::new();
    let session = bench.served.session();
    let person = Bench::person();
    bench
        .commands
        .actors()
        .also_on(sw_actors::Connection::LOCAL, sw_actors::Connection(5))
        .expect("a tab");
    let b = second(&bench).await;
    assert_ne!(b, SESSION);
    let list = session.list(&person).await.expect("readable");
    let named: Vec<_> = list.iter().map(|info| (info.id, info.name.as_str(), info.unsaved)).collect();
    assert_eq!(named, [(SESSION, UNTITLED, true), (b, "bench B", false)]);
    assert_eq!((on(&bench, &person).await, bench.commands.focused()), (b, b), "the person went to the new one");
    assert_eq!(on(&bench, &Bench::agent()).await, SESSION, "the agent stays where it connected");
    assert_eq!(on(&bench, &tab()).await, SESSION, "the tab was bound when it opened");

    session.attach(&tab(), b).await.expect("an open session");
    session.attach(&person, SESSION).await.expect("an open session");
    assert_eq!(bench.commands.focused(), SESSION);
    assert_eq!(on(&bench, &tab()).await, b, "a tab keeps its session");
    assert!(matches!(session.attach(&person, SessionId(9)).await, Err(CallError::Common(_))), "no such session");
}

#[tokio::test(start_paused = true)]
async fn an_agent_attached_to_b_marks_b_only() {
    let bench = Bench::new();
    let agent = Bench::agent();
    let b = second(&bench).await;
    bench.served.session().attach(&agent, b).await.expect("an open session");
    bench.served.view().mark(&agent, time(20), text("boot"), MarkerKind::Flag).await.expect("put");
    let tape = cycle(&bench).await;

    assert_eq!(markers(&bench, &agent).await, [("boot".to_owned(), Bench::agent_id())]);
    let tapes = bench.served.session().tapes().list(&agent).await.expect("readable");
    assert_eq!(tapes.iter().map(|info| info.tape).collect::<Vec<_>>(), [tape.tape], "the person's act went to B");
    bench.served.session().attach(&Bench::person(), SESSION).await.expect("an open session");
    assert_eq!(markers(&bench, &Bench::person()).await, [("in A".to_owned(), Bench::person_id())]);
    assert!(bench.served.session().tapes().list(&Bench::person()).await.expect("readable").is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_stream_one_session_records_is_refused_to_another() {
    let bench = Bench::new();
    let in_a = record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");
    let b = second(&bench).await;
    let taken = record(&bench, of_pw0(&["console[0].received", "console[1].received"])).await;
    assert_eq!(refused(taken), Some(CaptureError::Taken { session: SESSION }));
    let in_b = record(&bench, of_pw0(&["console[1].received"])).await.expect("a stream nobody records");
    assert_ne!(in_b, in_a);

    let session = bench.served.session();
    session.attach(&Bench::person(), SESSION).await.expect("an open session");
    bench.served.capture().stop(&Bench::person(), None).await.expect("A records");
    let c = session.new(&Bench::person(), name("bench C")).await.expect("room for one more");
    assert!(c != b && c != SESSION, "a new session");
    record(&bench, of_pw0(&["console[0].received"])).await.expect("A let it go");
}

/// Ending the wait of an unplugged input ends its recording, so an agent in B asks first where A records it (REC-19).
#[tokio::test(start_paused = true)]
async fn an_agent_asks_before_it_ends_the_wait_of_another_sessions_input() {
    let bench = Bench::new();
    record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");
    let b = second(&bench).await;
    bench.served.session().attach(&Bench::agent(), b).await.expect("an open session");
    let served = bench.served.clone();
    let asking = tokio::spawn(async move {
        let source = sources("pw0", &["console[0].received"]).remove(0);
        served.session().inputs().when_back(&Bench::agent(), source, WhenBack::Wait).await
    });

    let approval = bench.pending().await.remove(0);
    assert_eq!(approval.path.as_str(), "session.inputs.when_back");
    let no = AnswerOwned::Refuse { why: MaxLen::new("it records".to_owned()).expect("short") };
    bench.served.actors().answer(&Bench::person(), approval.id, no).await.expect("answered");
    assert!(asking.await.expect("the task ends").is_err(), "refused");
}

#[tokio::test(start_paused = true)]
async fn a_change_of_the_process_reaches_every_sessions_feed() {
    let bench = Bench::new();
    let mut a = Follower::new(&bench).await;
    let b = second(&bench).await;
    let mut in_b = Follower::on(&bench, &Bench::person()).await;
    assert_eq!(on(&bench, &Bench::person()).await, b);
    a.seen();

    bench.commands.unmount("pw0");
    assert_eq!(a.seen(), [ChangeKind::Devices]);
    assert_eq!(in_b.seen(), [ChangeKind::Devices]);
    bench.commands.actors().leave(AGENT);
    assert_eq!(in_b.seen(), [ChangeKind::Actors], "the agent's leaving");
}

/// The next item of `stream` that is ready, `None` when none is.
fn ready(stream: &mut ItemStream<Positioned<Change>>) -> Option<Positioned<Change>> {
    future::block_on(future::poll_once(stream.next())).flatten().map(|item| item.expect("an item"))
}

/// The changes `stream` has ready, after the start of a session's feed it may begin with.
fn changed(stream: &mut ItemStream<Positioned<Change>>) -> Vec<ChangeKind> {
    std::iter::from_fn(|| ready(stream))
        .filter_map(|item| match item {
            Positioned::Item { value, .. } => Some(value.what),
            _ => None,
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn the_feed_of_a_connection_follows_it_to_another_session() {
    let bench = Bench::new();
    let person = Bench::person();
    let ((), mut feed) = bench
        .served
        .session()
        .history()
        .changes(&person, None)
        .await
        .expect("the stream opens")
        .expect("from now on");
    assert!(matches!(ready(&mut feed), Some(Positioned::Session(_))), "a feed starts with its session");
    changed(&mut feed);

    let b = second(&bench).await;
    let Some(Positioned::Session(started)) = ready(&mut feed) else {
        panic!("the feed starts again in B")
    };
    assert!(started.resume_from.is_none(), "a reader reads B whole");
    bench.served.view().mark(&person, time(30), text("in B"), MarkerKind::Note).await.expect("put");
    assert!(changed(&mut feed).iter().any(|what| matches!(what, ChangeKind::Entry(_))), "B's marker");

    bench.served.session().attach(&Bench::agent(), SESSION).await.expect("an open session");
    bench
        .served
        .view()
        .mark(&Bench::agent(), time(40), text("in A"), MarkerKind::Note)
        .await
        .expect("put");
    assert_eq!(changed(&mut feed), [], "A's marker is not B's change");
    assert_eq!(on(&bench, &person).await, b);
}

/// The setting `session.open_max` bounds how many sessions open at once (PLAT-8).
#[tokio::test(start_paused = true)]
async fn session_open_max_refuses_past_the_setting() {
    let bench = Bench::new();
    let open_max = NonZeroUsize::new(2).expect("not zero");
    bench.commands.use_session_settings(SessionSettings { open_max, ..SessionSettings::default() });
    let person = Bench::person();
    bench
        .served
        .view()
        .mark(&person, time(0), text("in A"), MarkerKind::Note)
        .await
        .expect("put, so A is kept");
    bench.served.session().new(&person, name("bench B")).await.expect("room for a second");
    let third = bench.served.session().new(&person, name("bench C")).await;
    assert_eq!(refused(third), Some(SessionError::Limit { limit: LimitError::TooMany { max: 2 } }));
}

/// An agent leaves the person at least one of few places (AI-27).
#[tokio::test(start_paused = true)]
async fn an_agent_leaves_the_person_a_place_of_few() {
    let bench = Bench::new();
    let open_max = NonZeroUsize::new(3).expect("not zero");
    bench.commands.use_session_settings(SessionSettings { open_max, ..SessionSettings::default() });
    let (agent, person) = (Bench::agent(), Bench::person());
    let session = bench.served.session();
    for other in ["A", "B"] {
        bench
            .served
            .view()
            .mark(&person, time(0), text(other), MarkerKind::Note)
            .await
            .expect("put, so it is kept");
        if other == "A" {
            session.new(&agent, name("bench B")).await.expect("room for a second");
            session
                .attach(&person, session.list(&person).await.expect("readable")[1].id)
                .await
                .expect("it is open");
        }
    }
    let third = session.new(&agent, name("bench C")).await;
    assert_eq!(refused(third), Some(SessionError::Limit { limit: LimitError::TooMany { max: 2 } }));
    session.new(&person, name("bench C")).await.expect("the person's place");
}

/// Three new sessions take three distinct default colours from the host's palette (PLAT-8).
#[tokio::test(start_paused = true)]
async fn three_new_sessions_take_distinct_default_colours() {
    let bench = Bench::new();
    let person = Bench::person();
    let session = bench.served.session();
    session.project().rename(&person, name("bench A")).await.expect("a name keeps it beside a new one");
    session.tab(&person, SESSION).await.expect("a tab on session 1");
    let b = session.new(&person, name("bench B")).await.expect("room for one more");
    session.project().rename(&person, name("bench B")).await.expect("a name keeps it too");
    session.tab(&person, b).await.expect("a tab on B");
    let c = session.new(&person, name("bench C")).await.expect("room for one more");
    session.tab(&person, c).await.expect("a tab on C");
    let list = session.list(&person).await.expect("readable");
    let colours: std::collections::BTreeSet<u8> = list.iter().filter_map(|info| info.colour).map(Index::get).collect();
    assert_eq!(colours.len(), 3, "three sessions, three distinct colours: {list:?}");
}

/// `session.set_colour` gives a session's project a colour from the host's palette, kept on its `SessionInfo`;
/// refused past [`PROJECT_COLOURS_MAX`] (PLAT-8).
#[tokio::test(start_paused = true)]
async fn session_set_colour_gives_the_sessions_project_a_colour() {
    let bench = Bench::new();
    let person = Bench::person();
    let session = bench.served.session();
    session.set_colour(&person, SESSION, Index::new(3)).await.expect("a colour in the host's palette");
    let list = session.list(&person).await.expect("readable");
    let info = list.iter().find(|info| info.id == SESSION).expect("the session");
    assert_eq!(info.colour, Some(Index::new(3)));
    let past_the_palette = session.set_colour(&person, SESSION, Index::new(PROJECT_COLOURS_MAX.get())).await;
    assert!(matches!(past_the_palette, Err(CallError::Common(_))), "no such colour in the host's palette");
}

/// A `session.open_max` past the contract's own bound counts as that bound instead (PLAT-8).
#[tokio::test(start_paused = true)]
async fn session_open_max_never_passes_the_contracts_bound() {
    let bench = Bench::new();
    let open_max = NonZeroUsize::new(1000).expect("not zero");
    bench.commands.use_session_settings(SessionSettings { open_max, ..SessionSettings::default() });
    let person = Bench::person();
    for n in 1..SESSIONS_MAX {
        let at = i64::try_from(n).expect("a small index");
        bench
            .served
            .view()
            .mark(&person, time(at), text("kept"), MarkerKind::Note)
            .await
            .expect("put, so this one is kept");
        bench
            .served
            .session()
            .new(&person, name(&format!("bench {n}")))
            .await
            .expect("room under the contract's bound");
    }
    let past_the_bound = bench.served.session().new(&person, name("one too many")).await;
    let max = u32::try_from(SESSIONS_MAX).expect("the bound fits u32");
    assert_eq!(refused(past_the_bound), Some(SessionError::Limit { limit: LimitError::TooMany { max } }));
}
