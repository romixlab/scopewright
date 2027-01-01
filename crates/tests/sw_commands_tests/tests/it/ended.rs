//! What began in a project that closed (AI-27): a call that waits ends with it, a stream too, and neither goes on in the
//! project that takes its place in the same session.

use crate::agents::seated;
use crate::export_modules::approved;
use crate::project::at;
use crate::record::{of_pw0, record, sources};
use crate::scripts::{Lines, agent, person};
use crate::session::name;
use crate::wait_item::{next_of, recording};
use crate::{AGENT, Bench, TokioTasks};
use core::pin::pin;
use futures_lite::StreamExt as _;
use futures_lite::future::{block_on, poll_once};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use sw_actors::{Connection, Joining, Tile};
use sw_api::Scopewright as _;
use sw_api_types::{ActorKind, Face, MarkerKind, SessionId};
use sw_capture_api::{Capture as _, CaptureError, RecordOntoOwned, RecordSpecOwned};
use sw_fake_device::FakePortwright;
use sw_script_api::{ScriptRunEventOwned, ScriptRunOn, ScriptRunSpec, Scripts as _};
use sw_session_api::{History as _, Project as _, Session as _};
use sw_session_host::Tasks;
use sw_settings::ScriptsSettings;
use sw_view_api::View as _;
use tokio::sync::Notify;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, CallError, Error, ItemStream};
use wire_weaver::slot::MountBackend;
use wire_weaver::ww_api::mount::MountPresenceOwned;
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;
use ww_self::ApiBundleOwned;
use ww_si::Index;
use ww_si::Millis;

/// The context of an agent on another PC, which joins `bench`.
pub(crate) fn far(bench: &Bench) -> CallContext {
    const FAR: Connection = Connection(3);
    let joining = Joining {
        name: "claude@bench",
        kind: ActorKind::Agent,
        face: Face::Remote,
        client: None,
    };
    let now = bench.commands.clock().now();
    bench
        .commands
        .actors()
        .join_named(FAR, (&joining, Tile::far(5, "build")), now)
        .expect("an agent of another PC");
    CallContext::local().with_connection(ConnectionId(FAR.0))
}

/// The person closes the only project; its session goes on with an untitled one.
async fn closes(bench: &Bench) {
    bench.served.session().project().discard_and_close(&Bench::person()).await.expect("closed");
}

/// What comes of `call`, which waits as the only project closes; `goes_on` ends what it waits for then.
async fn overtaken<T>(bench: &Bench, call: impl Future<Output = T>, goes_on: impl FnOnce()) -> T {
    let mut call = pin!(call);
    assert!(poll_once(call.as_mut()).await.is_none(), "it waits");
    closes(bench).await;
    goes_on();
    call.await
}

/// Asserts that `answer` says that the project closed.
#[track_caller]
fn assert_closed<T: std::fmt::Debug, E: std::fmt::Display>(answer: Result<T, E>) {
    let why = answer.expect_err("its project closed").to_string();
    assert!(why.contains("closed"), "{why}");
}

/// The person puts a marker into the project that took the place of the one that closed.
async fn marks(bench: &Bench) {
    let (at, text) = (crate::edits::time(1), crate::edits::text("new"));
    bench.served.view().mark(&Bench::person(), at, text, MarkerKind::Note).await.expect("put");
}

async fn is_unsaved(bench: &Bench) -> bool {
    bench.served.session().current(&Bench::person()).await.expect("the session").unsaved
}

/// A shell that tells a project's arrangement once it is let go.
#[derive(Default)]
struct Waiting(Arc<Notify>);

impl sw_commands::Arranger for Waiting {
    fn arrangement(&self) -> BoxFuture<'static, Option<serde_json::Value>> {
        let go = Arc::clone(&self.0);
        Box::pin(async move {
            go.notified().await;
            None
        })
    }

    fn arrange(&self, _arrangement: serde_json::Value) {}

    fn project_arrangement(&self, _id: SessionId) -> BoxFuture<'static, Option<serde_json::Value>> {
        self.arrangement()
    }

    fn arrange_project(&self, _id: SessionId, _arrangement: serde_json::Value) {}
}

#[tokio::test(start_paused = true)]
async fn a_save_does_not_write_the_next_project() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let (first, other) = (kept.path().join("first.wwt"), kept.path().join("other.wwt"));
    let bench = Bench::on_files();
    let (session, cx) = (bench.served.session(), Bench::person());
    let project = session.project();
    project.save_as(&cx, at(&first)).await.expect("saved");
    let shell = Waiting::default();
    let go = Arc::clone(&shell.0);
    bench.commands.use_arranger(Arc::new(shell));
    let saved = overtaken(&bench, project.save_as(&cx, at(&other)), || go.notify_one()).await;
    assert_closed(saved);
    assert!(!other.exists(), "the untitled project is not written there");

    session.open(&cx, at(&first)).await.expect("opened again");
    let renamed = overtaken(&bench, project.rename(&cx, name("other")), || go.notify_one()).await;
    assert_closed(renamed);
    assert!(first.exists() && !other.exists(), "the project that closed keeps its file");
}

#[tokio::test]
async fn a_second_close_leaves_the_next_project_alone() {
    let bench = Bench::new();
    let language = Arc::new(Lines { is_held: AtomicBool::new(true), ..Lines::default() });
    bench.commands.use_scripts(language.clone(), ScriptsSettings::default());
    let script = person(&bench).program("read a").await;
    person(&bench).run(script, true).await.expect("it starts");
    let (session, cx) = (bench.served.session(), Bench::person());
    let project = session.project();
    let (mut one, mut two) = (pin!(project.discard_and_close(&cx)), pin!(project.discard_and_close(&cx)));
    assert!(poll_once(one.as_mut()).await.is_none(), "it waits for the script");
    assert!(poll_once(two.as_mut()).await.is_none(), "so does this one");
    language.is_held.store(false, Ordering::Release);
    one.await.expect("closed");
    marks(&bench).await;
    two.await.expect("what it was to close is closed");
    assert!(is_unsaved(&bench).await, "the marker of the next project stays");
}

#[tokio::test]
async fn a_script_checked_in_one_project_does_not_run_in_the_next() {
    let bench = Bench::new();
    let language = Arc::new(Lines::default());
    bench.commands.use_scripts(language.clone(), ScriptsSettings::default());
    let script = agent(&bench).program("read a").await;
    let revision = agent(&bench).get(script).await.info.revision;
    let (served, cx) = (Arc::clone(&bench.served), Bench::person());
    let close = move || block_on(served.session().project().discard_and_close(&cx)).expect("closed");
    *language.at_check.lock().expect("no test panicked") = Some(Box::new(close));
    let served = Arc::clone(&bench.served);
    let run = async move {
        let spec = ScriptRunSpec { script, revision, on: ScriptRunOn::Session, seen: None };
        served.scripts().run(&Bench::agent(), spec).await
    };
    assert_closed(approved(&bench, run).await);
    assert!(bench.commands.running_scripts(None).is_empty());
}

/// A Portwright whose streams open once it is let go.
struct Slow {
    inner: FakePortwright,
    is_held: AtomicBool,
    go: Notify,
}

impl Slow {
    /// One whose streams open at once until it holds them.
    fn new() -> Self {
        Self {
            inner: FakePortwright::new(),
            is_held: AtomicBool::new(false),
            go: Notify::new(),
        }
    }

    /// Streams open from now on, those asked for already too.
    fn let_go(&self) {
        self.is_held.store(false, Ordering::Release);
        self.go.notify_waiters();
    }
}

/// A recording of the stream of `pw1` at `path`.
fn of_pw1(path: &str) -> RecordSpecOwned {
    RecordSpecOwned {
        sources: Some(sources("pw1", &[path])),
        onto: RecordOntoOwned::Gathering,
    }
}

impl ByPath for Slow {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.inner.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        Box::pin(async move {
            if matches!(op, PathOp::Open(..)) && self.is_held.load(Ordering::Acquire) {
                self.go.notified().await;
            }
            self.inner.request(cx, path, op).await
        })
    }
}

impl MountBackend for Slow {
    fn presence(&self) -> MountPresenceOwned {
        self.inner.presence()
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        self.inner.presence_changes()
    }
}

#[tokio::test(start_paused = true)]
async fn a_recording_does_not_start_in_the_next_project() {
    let bench = Bench::new();
    let slow = Arc::new(Slow::new());
    bench.commands.mount("pw1", slow.clone()).expect("pw1 is a role");
    record(&bench, of_pw1("console[0].received")).await.expect("it records while nothing is held");
    bench.served.capture().stop(&Bench::person(), None).await.expect("stopped");
    slow.is_held.store(true, Ordering::Release);
    // another stream: the first one can be open still, and is shared then
    let began = overtaken(&bench, record(&bench, of_pw1("console[1].received")), || slow.let_go());
    assert_closed(began.await);
    assert!(bench.served.capture().stop(&Bench::person(), None).await.is_err(), "nothing records");
}

/// A Stop that ends the run also stands for a source that still opens to join it: it begins no run of its own.
#[tokio::test(start_paused = true)]
async fn a_stop_holds_for_a_source_that_is_still_opening() {
    let bench = Bench::new();
    let slow = Arc::new(Slow::new());
    bench.commands.mount("pw1", slow.clone()).expect("pw1 is a role");
    record(&bench, of_pw1("console[0].received")).await.expect("it records while nothing is held");
    slow.is_held.store(true, Ordering::Release);
    let mut joining = pin!(record(&bench, of_pw1("console[1].received")));
    assert!(poll_once(joining.as_mut()).await.is_none(), "it waits for the device");

    let (capture, person) = (bench.served.capture(), Bench::person());
    let stopped = capture.stop(&person, None).await.expect("it records");
    assert!(stopped.ended, "nothing else records yet");
    slow.let_go();
    let joined = joining.await;
    let is_over = matches!(joined, Err(CallError::Api(CaptureError::NotRecording)));
    assert!(is_over, "the run it was to join is over: {joined:?}");
    assert!(capture.stop(&person, None).await.is_err(), "nothing records");

    record(&bench, of_pw1("console[1].received")).await.expect("asked for again, it records");
}

/// Tasks that close the project before the first work of a name, once told to.
#[derive(Default)]
struct ClosesFirst(Mutex<Option<Box<dyn FnOnce() + Send>>>);

impl Tasks for ClosesFirst {
    fn spawn(&self, name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        TokioTasks.spawn(name, work)
    }

    fn blocking(&self, name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        if name == "sw-decoder"
            && let Some(close) = self.0.lock().expect("no test panicked").take()
        {
            close();
        }
        TokioTasks.blocking(name, work)
    }
}

#[tokio::test(start_paused = true)]
async fn a_decoder_is_not_attached_in_the_next_project() {
    let tasks = Arc::new(ClosesFirst::default());
    let bench = Bench::on_files_on(tasks.clone());
    let served = Arc::clone(&bench.served);
    let close = move || block_on(served.session().project().discard_and_close(&Bench::person())).expect("closed");
    *tasks.0.lock().expect("no test panicked") = Some(Box::new(close));
    assert_closed(crate::decoders::attach(&bench, "copier", &["console[0].received"]).await);
}

#[tokio::test(start_paused = true)]
async fn a_wait_and_the_streams_of_an_agent_end_with_their_project() {
    let bench = Bench::new();
    let (_, [console, _]) = recording(&bench).await;
    let (served, cx) = (&bench.served, Bench::agent());
    let (session, capture, view) = (served.session(), served.capture(), served.view());
    let ((), mut changes) = session.history().changes(&cx, None).await.expect("served").expect("from now on");
    let ((), mut presence) = view.presence(&cx).await.expect("served").expect("followed");
    let one = MaxLen::new(vec![console]).expect("one");
    let ((), mut live) = capture.live(&cx, one, Millis::new(10)).await.expect("served").expect("followed");
    assert_closed(overtaken(&bench, capture.wait_item(&cx, next_of(&[console])), || {}).await);

    // what happens in the next project is not told to them
    marks(&bench).await;
    let ended = async {
        while changes.next().await.is_some() {}
        while presence.next().await.is_some() {}
        while live.next().await.is_some() {}
    };
    tokio::time::timeout(std::time::Duration::from_secs(5), ended).await.expect("each ends");
}

#[tokio::test(start_paused = true)]
async fn an_agent_whose_program_ended_reaches_no_project() {
    let bench = Bench::new();
    let shown = seated(&bench, Arc::default());
    let session = bench.served.session();
    session.current(&Bench::agent()).await.expect("its default");
    bench.commands.agents().end(crate::agents::TILE);
    drop(shown);
    // another caller arrives, on which the programs are looked through
    let joining = Joining {
        name: "codex",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    let now = bench.commands.clock().now();
    bench.commands.actors().join(Connection(9), &joining, now).expect("it joins");
    let refused = session.current(&Bench::agent()).await;
    assert!(refused.is_err(), "not the project in front: {refused:?}");
    let default = bench.commands.call_project(ConnectionId(AGENT.0), None).expect("none is named");
    assert_eq!(default, None);
}

#[tokio::test(start_paused = true)]
async fn an_agent_on_another_pc_is_told_whole_paths_and_a_free_one_as_it_saves() {
    let bench = Bench::on_files();
    let far = far(&bench);
    let session = bench.served.session();
    record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");

    let suggested = session.project().suggest_path(&far).await.expect("a path");
    let persons = session.project().suggest_path(&Bench::person()).await.expect("a path");
    let projects = bench.root.path().join("projects");
    assert!(Path::new(&*suggested.0).is_relative(), "as an agent saves: {suggested:?}");
    assert_eq!(projects.join(&*suggested.0), Path::new(&*persons.0), "the same file");

    session.project().save_as(&Bench::person(), persons.clone()).await.expect("saved");
    let told = session.current(&far).await.expect("its project").path;
    assert_eq!(told, Some(persons), "where the project lies is told whole");
}

#[tokio::test]
async fn an_agent_on_another_pc_reads_where_the_file_of_an_output_is() {
    const PRINTED: u32 = 10_500;
    let bench = Bench::on_files();
    let far = far(&bench);
    bench.commands.use_scripts(Arc::new(Lines::default()), ScriptsSettings::default());
    let by = crate::scripts::As(&bench, far);
    let script = by.program(&format!("print {PRINTED}")).await;
    let run = by.run(script, true).await.expect("it starts");
    by.ended(run).await;
    let scripts = bench.served.scripts();
    let last = async |cx: &CallContext| {
        let page = scripts.output(cx, run, Index::new(PRINTED), 1).await.expect("the run is kept");
        page.lines[0].text.to_string()
    };
    let place = |line: &str| std::path::PathBuf::from(line.strip_prefix("the whole output is in ").expect("its file"));
    let whole = place(&last(&Bench::person()).await);
    assert!(whole.is_file(), "the person reads where: {whole:?}");
    assert_eq!(place(&last(&far).await), whole);

    let ((), mut events) = scripts.follow(&far, run).await.expect("served").expect("the run is kept");
    let mut followed = None;
    while let Some(event) = events.next().await {
        if let ScriptRunEventOwned::Printed(line) = event.expect("an event") {
            followed = Some(line.text.to_string());
        }
    }
    assert_eq!(place(&followed.expect("a line")), whole);
}
