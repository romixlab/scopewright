//! Projects in a browser page (PLAT-6): a save is a download or goes to the file the page may write, the bytes of a
//! picked file open as the session, and what the page cannot open is said.

use crate::Bench;
use crate::memory::limits;
use crate::project::path;
use crate::record::{of_pw0, record, recorded};
use crate::scripts;
use crate::session::{cycle, name, refused};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use sw_api::Scopewright as _;
use sw_api_types::{SessionId, TapeRun};
use sw_capture_api::Capture as _;
use sw_commands::{PageFile, PageFiles, ScriptDraft};
use sw_session_api::{FileOpened, FilePathOwned, Project as _, Session as _, SessionError, Spill, Tapes as _};
use wire_weaver::call::{BoxFuture, CallError};
use ww_api::prelude::MaxLen;
use ww_uart::Second;

/// A page whose files are the ones it gave back: a download is there to pick again.
#[derive(Default)]
struct Page(Mutex<HashMap<String, Arc<[u8]>>>, Mutex<Writable>);

/// The files the page may write, and what it wrote to them.
#[derive(Default)]
struct Writable {
    /// The file the person chose last.
    chosen: Option<String>,
    /// The file of each session.
    kept: HashMap<SessionId, String>,
    /// Each write: the file and how many bytes.
    written: Vec<(String, usize)>,
    /// Whether each question for the permission could reach the person.
    asked: Vec<bool>,
    /// Why the browser gives no permission.
    refuses: Option<&'static str>,
    /// Why a write fails.
    fails: Option<&'static str>,
    /// Holds each write until told.
    held: Option<Arc<tokio::sync::Notify>>,
}

impl Writable {
    fn name(&self, file: PageFile<'_>) -> Option<String> {
        match file {
            PageFile::Chosen(name) => self.chosen.clone().filter(|chosen| chosen == name),
            PageFile::Kept(session) => self.kept.get(&session).cloned(),
        }
    }
}

impl Page {
    fn put(&self, name: &str, bytes: &[u8]) {
        self.0.lock().expect("no test panicked with it").insert(name.to_owned(), bytes.into());
    }

    fn names(&self) -> Vec<String> {
        self.0.lock().expect("no test panicked with it").keys().cloned().collect()
    }

    fn writable(&self) -> MutexGuard<'_, Writable> {
        self.1.lock().expect("no test panicked with it")
    }

    /// The person chooses the file `name` in the browser's dialog.
    fn choose(&self, name: &str) {
        self.writable().chosen = Some(name.to_owned());
    }

    /// The names of the files written, one for each write.
    fn written(&self) -> Vec<String> {
        self.writable().written.iter().map(|(name, _)| name.clone()).collect()
    }
}

impl PageFiles for Page {
    fn take(&self, name: &str) -> Option<Arc<[u8]>> {
        self.0.lock().expect("no test panicked with it").remove(name)
    }

    fn give(&self, name: &str, bytes: Vec<u8>) -> Result<(), String> {
        self.put(name, &bytes);
        Ok(())
    }

    fn writes(&self, file: PageFile<'_>) -> bool {
        self.writable().name(file).is_some()
    }

    fn allow(&self, _file: PageFile<'_>, ask: bool) -> BoxFuture<'static, Result<(), String>> {
        let mut writable = self.writable();
        writable.asked.push(ask);
        let answer = writable.refuses.map_or(Ok(()), |why| Err(why.to_owned()));
        Box::pin(async move { answer })
    }

    fn write(&self, file: PageFile<'_>, bytes: Vec<u8>) -> BoxFuture<'static, Result<(), String>> {
        let mut writable = self.writable();
        let answer = writable.fails.map_or(Ok(()), |why| Err(why.to_owned()));
        if answer.is_ok() {
            let name = writable.name(file).expect("a file the page may write");
            writable.written.push((name, bytes.len()));
        }
        let held = writable.held.clone();
        Box::pin(async move {
            if let Some(held) = held {
                held.notified().await;
            }
            answer
        })
    }

    fn holder(&self, name: &str) -> Option<SessionId> {
        let writable = self.writable();
        writable.kept.iter().find(|(_, kept)| *kept == name).map(|(session, _)| *session)
    }

    fn keep(&self, session: SessionId, name: &str) {
        let mut writable = self.writable();
        let chosen = writable.chosen.take().filter(|chosen| chosen == name).expect("the file chosen last");
        writable.kept.insert(session, chosen);
    }

    fn forget(&self, session: SessionId) {
        self.writable().kept.remove(&session);
    }
}

/// A bench in the page `page`, which holds at most 64 MiB.
fn bench_in(page: &Arc<Page>) -> Bench {
    let bench = Bench::in_memory_within(limits(64 << 20));
    bench.commands.use_page_files(Arc::clone(page) as Arc<dyn PageFiles>);
    bench
}

#[tokio::test(start_paused = true)]
async fn a_download_opens_again_with_its_tapes_and_its_name() {
    let page = Arc::new(Page::default());
    let bench = bench_in(&page);
    let (session, cx) = (bench.served.session(), Bench::person());
    cycle(&bench).await;
    let tapes = session.tapes().list(&cx).await.expect("readable").into_inner();
    assert!(session.current(&cx).await.expect("a session").unsaved);

    let suggested = session.project().suggest_path(&cx).await.expect("a name");
    assert!(suggested.0.starts_with("pw0-") && suggested.0.ends_with(".wwt"), "{suggested:?}");
    session.project().save_as(&cx, path("bench one")).await.expect("given to the person");
    assert_eq!(page.names(), ["bench one.wwt"]);
    let current = session.current(&cx).await.expect("a session");
    assert_eq!((current.name.as_str(), current.unsaved, current.path), ("bench one", false, None));
    assert_eq!(*session.project().suggest_path(&cx).await.expect("a name").0, *"bench one.wwt");

    let again = bench_in(&page);
    let session = again.served.session();
    let opened = session.open(&cx, path("bench one.wwt")).await.expect("a project");
    let current = session.current(&cx).await.expect("the one opened");
    assert_eq!((current.id, current.name.as_str(), current.unsaved), (opened, "bench one", false));
    let read = session.tapes().list(&cx).await.expect("readable").into_inner();
    let of = |tapes: &[sw_session_api::TapeInfoOwned]| tapes.iter().map(|tape| (tape.tape, tape.runs.len())).collect::<Vec<_>>();
    assert_eq!(of(&read), of(&tapes));
    assert_eq!(session.list(&cx).await.expect("readable").len(), 1, "it took the empty session's place");
    assert!(page.names().is_empty(), "the page lets go of the bytes");

    // the project opened is written on, and saved again
    cycle(&again).await;
    assert!(session.current(&cx).await.expect("a session").unsaved);
    session.project().save(&cx).await.expect("another download");
    assert_eq!(page.names(), ["bench one.wwt"]);
}

#[tokio::test(start_paused = true)]
async fn a_recording_goes_on_past_a_download_that_holds_it_so_far() {
    let page = Arc::new(Page::default());
    let bench = bench_in(&page);
    let (session, cx) = (bench.served.session(), Bench::person());
    let run = record(&bench, of_pw0(&["uart[0].rx"])).await.expect("recording");
    bench.device.uarts()[0].receive(Second::micro(10), b"before");
    recorded(&bench, run, 1).await;
    session.project().save_as(&cx, path("live.wwt")).await.expect("given to the person");
    bench.device.uarts()[0].receive(Second::micro(20), b"after");
    recorded(&bench, run, 2).await;
    bench.served.capture().stop(&cx, None).await.expect("stopped");

    let again = bench_in(&page);
    again.served.session().open(&cx, path("live.wwt")).await.expect("a project");
    assert_eq!(items_kept(&again, run), 1, "up to the save");
}

/// How many items the tracks of the run `at` hold in a project opened again, where no run is written.
fn items_kept(bench: &Bench, at: TapeRun) -> usize {
    let captures = bench.commands.captures();
    let run = captures.store().read_run(at.run).expect("the run is in the project");
    let tracks = run.events.tracks().map(|(track, _)| track);
    let items = tracks.map(|track| run.chain_of(track).items(track, None).expect("the track reads").items.len());
    items.sum()
}

#[tokio::test(start_paused = true)]
async fn a_download_holds_what_was_typed_into_a_script() {
    let page = Arc::new(Page::default());
    let bench = scripts::with_scripts(bench_in(&page));
    let (session, cx) = (bench.served.session(), Bench::person());
    let script = scripts::person(&bench).program("read a").await;
    let base = scripts::person(&bench).get(script).await;
    let draft = Arc::new(ScriptDraft { base, text: "read b".to_owned() });
    bench.commands.keep_script_draft(bench.commands.focused(), script, draft);
    session.project().save_as(&cx, path("bench")).await.expect("given to the person");
    assert!(!session.current(&cx).await.expect("a session").unsaved, "nothing is left to save");

    let again = scripts::with_scripts(bench_in(&page));
    again.served.session().open(&cx, path("bench.wwt")).await.expect("a project");
    assert_eq!(scripts::person(&again).get(script).await.text.as_str(), "read b");
}

#[tokio::test(start_paused = true)]
async fn what_a_page_cannot_open_is_said() {
    let page = Arc::new(Page::default());
    let bench = bench_in(&page);
    let (session, cx) = (bench.served.session(), Bench::person());
    assert_eq!(refused(session.open(&cx, path("never.wwt")).await), Some(SessionError::NotFound));
    page.put("notes.wwt", b"not a project");
    assert_eq!(refused(session.open(&cx, path("notes.wwt")).await), Some(SessionError::NotAProject));
    assert_eq!(session.list(&cx).await.expect("readable").len(), 1, "no session is left of it");
    page.put("take.wav", b"RIFF");
    assert_eq!(refused(open_file(&bench, "take.wav").await), Some(SessionError::NotOpenable));
}

#[tokio::test(start_paused = true)]
async fn a_file_picked_in_the_menu_opens_whatever_the_case_of_its_extension() {
    let page = Arc::new(Page::default());
    let bench = bench_in(&page);
    let cx = Bench::person();
    cycle(&bench).await;
    bench.served.session().project().rename(&cx, name("kept")).await.expect("named");
    bench.served.session().project().save(&cx).await.expect("given to the person");
    let bytes = page.take("kept.wwt").expect("the name given");
    page.put("KEPT.WWT", &bytes);
    let opened = open_file(&bench, "KEPT.WWT").await.expect("a project");
    assert!(matches!(opened, FileOpened::Project(SessionId(id)) if id > 1), "{opened:?}");
}

#[tokio::test(start_paused = true)]
async fn a_file_larger_than_the_memory_says_both_sizes() {
    let page = Arc::new(Page::default());
    let bench = bench_in(&page);
    let (session, cx) = (bench.served.session(), Bench::person());
    let most = session.project().storage(&cx).await.expect("readable").memory_max;
    page.put("big.wwt", &vec![0; (64 << 20) + 1]);
    let refusal = refused(session.open(&cx, path("big.wwt")).await);
    assert!(
        matches!(refusal, Some(SessionError::NoRoom { bytes, memory_max }) if bytes.get() == (64 << 20) + 1 && memory_max == most),
        "{refusal:?}"
    );
}

/// `session.tapes.open_file` of the file picked as `name`.
async fn open_file(bench: &Bench, name: &str) -> Result<FileOpened, CallError<SessionError>> {
    let file = FilePathOwned(MaxLen::new(name.to_owned()).expect("short"));
    bench.served.session().tapes().open_file(&Bench::person(), file, None, Spill::Ask).await
}

/// What the person sees of the current session: its name, whether it is unsaved, and the file it is written to.
async fn shown(bench: &Bench) -> (String, bool, Option<String>) {
    let current = bench.served.session().current(&Bench::person()).await.expect("a session");
    (
        current.name.as_str().to_owned(),
        current.unsaved,
        current.path.map(|path| path.0.as_str().to_owned()),
    )
}

/// Why `call` is unavailable or in the wrong state, in words.
fn why<T: std::fmt::Debug>(call: Result<T, CallError<SessionError>>) -> String {
    format!("{:?}", call.expect_err("refused"))
}

/// A bench with a tape, saved to the file `bench.wwt` the person chose.
async fn saved_to_a_file(page: &Arc<Page>) -> Bench {
    let bench = bench_in(page);
    cycle(&bench).await;
    page.choose("bench.wwt");
    bench
        .served
        .session()
        .project()
        .save_as(&Bench::person(), path("bench.wwt"))
        .await
        .expect("written");
    bench
}

#[tokio::test(start_paused = true)]
async fn a_save_writes_the_file_chosen_again() {
    let page = Arc::new(Page::default());
    let bench = saved_to_a_file(&page).await;
    assert_eq!(shown(&bench).await, ("bench".to_owned(), false, Some("bench.wwt".to_owned())));
    cycle(&bench).await;
    assert!(shown(&bench).await.1);
    bench.served.session().project().save(&Bench::person()).await.expect("written again");
    assert_eq!(page.written(), ["bench.wwt", "bench.wwt"]);
    assert_eq!(shown(&bench).await, ("bench".to_owned(), false, Some("bench.wwt".to_owned())));
    assert!(page.names().is_empty(), "nothing is downloaded");
}

#[tokio::test(start_paused = true)]
async fn an_opened_file_is_written_back() {
    let page = Arc::new(Page::default());
    let bench = bench_in(&page);
    let (session, cx) = (bench.served.session(), Bench::person());
    cycle(&bench).await;
    session.project().save_as(&cx, path("mine.wwt")).await.expect("given to the person");
    page.choose("mine.wwt");
    let again = bench_in(&page);
    again.served.session().open(&cx, path("mine.wwt")).await.expect("a project");
    assert_eq!(shown(&again).await, ("mine".to_owned(), false, Some("mine.wwt".to_owned())));
    cycle(&again).await;
    again.served.session().project().save(&cx).await.expect("written back");
    assert_eq!(page.written(), ["mine.wwt"]);
    assert!(page.names().is_empty(), "nothing is downloaded");
}

#[tokio::test(start_paused = true)]
async fn a_file_open_already_opens_in_the_session_that_has_it() {
    let page = Arc::new(Page::default());
    let bench = saved_to_a_file(&page).await;
    let (session, cx) = (bench.served.session(), Bench::person());
    let first = session.current(&cx).await.expect("a session").id;
    session.new(&cx, name("other")).await.expect("a second session");
    cycle(&bench).await;
    page.choose("bench.wwt");
    page.put("bench.wwt", b"not read");
    assert_eq!(session.open(&cx, path("bench.wwt")).await.expect("found"), first);
    assert_eq!(session.current(&cx).await.expect("a session").id, first);
    assert_eq!(session.list(&cx).await.expect("readable").len(), 2);
    assert!(page.names().is_empty(), "the page lets go of the bytes");
}

#[tokio::test(start_paused = true)]
async fn a_save_never_goes_over_the_file_of_another_session() {
    let page = Arc::new(Page::default());
    let bench = saved_to_a_file(&page).await;
    let (session, cx) = (bench.served.session(), Bench::person());
    session.new(&cx, name("other")).await.expect("a second session");
    cycle(&bench).await;
    page.choose("bench.wwt");
    let told = why(session.project().save_as(&cx, path("bench.wwt")).await);
    assert!(told.contains("another session has this file open"), "{told}");
    assert_eq!(page.written(), ["bench.wwt"], "only its own session's save");
    assert!(shown(&bench).await.1);
}

#[tokio::test(start_paused = true)]
async fn a_write_refused_or_failed_leaves_the_project_unsaved() {
    let page = Arc::new(Page::default());
    let bench = saved_to_a_file(&page).await;
    let (session, cx) = (bench.served.session(), Bench::person());
    page.writable().fails = Some("the disk is full");
    session.project().save(&cx).await.expect_err("not written");
    assert!(!shown(&bench).await.1, "the file has all of it already");
    cycle(&bench).await;
    let told = why(session.project().save(&cx).await);
    assert!(told.contains("the disk is full"), "{told}");
    assert!(shown(&bench).await.1);
    assert!(session.project().close(&cx).await.is_err(), "what is unsaved is not closed");

    page.writable().refuses = Some("not allowed");
    let told = why(session.project().save(&cx).await);
    assert!(told.contains("not allowed"), "{told}");
    assert!(shown(&bench).await.1);

    (page.writable().fails, page.writable().refuses) = (None, None);
    session.project().save(&cx).await.expect("written");
    assert!(!shown(&bench).await.1);
}

#[tokio::test(start_paused = true)]
async fn an_agent_has_the_browser_ask_nothing() {
    let page = Arc::new(Page::default());
    let bench = saved_to_a_file(&page).await;
    let (session, agent) = (bench.served.session(), Bench::agent());
    cycle(&bench).await;
    page.choose("copy.wwt");
    let project = session.project();
    let (saved, ()) = tokio::join!(project.save_as(&agent, path("copy.wwt")), bench.approve_next());
    saved.expect("downloaded");
    assert_eq!(page.names(), ["copy.wwt"], "a download, whatever the person chose");
    assert_eq!(
        shown(&bench).await,
        ("bench".to_owned(), true, Some("bench.wwt".to_owned())),
        "the file lacks it still"
    );
    let (saved, ()) = tokio::join!(project.save(&agent), bench.approve_next());
    saved.expect("written");
    assert_eq!(page.written(), ["bench.wwt", "bench.wwt"]);
    assert_eq!(page.writable().asked, [true, false], "only the person's save may ask");
    assert!(!shown(&bench).await.1);
}

#[tokio::test(start_paused = true)]
async fn a_closed_project_leaves_its_file_alone() {
    let page = Arc::new(Page::default());
    let bench = saved_to_a_file(&page).await;
    let (session, cx) = (bench.served.session(), Bench::person());
    let told = why(session.project().rename(&cx, name("other")).await);
    assert!(told.contains("use Save as"), "{told}");
    session.project().close(&cx).await.expect("closed");
    assert!(page.writable().kept.is_empty());
    assert_eq!(shown(&bench).await.2, None);
    cycle(&bench).await;
    session.project().save(&cx).await.expect("downloaded");
    assert_eq!((page.written().len(), page.names().len()), (1, 1), "the next project does not go over the file");
}

#[tokio::test(start_paused = true)]
async fn one_save_runs_at_a_time_and_holds_the_close() {
    let page = Arc::new(Page::default());
    let bench = saved_to_a_file(&page).await;
    let cx = Bench::person();
    cycle(&bench).await;
    let held = Arc::new(tokio::sync::Notify::new());
    page.writable().held = Some(Arc::clone(&held));
    let session = bench.served.session();
    let project = session.project();
    let (first, ()) = tokio::join!(project.save(&cx), async {
        let told = why(session.project().save(&cx).await);
        assert!(told.contains("a save runs"), "{told}");
        assert!(shown(&bench).await.1, "unsaved until it is written");
        session.project().discard_and_close(&cx).await.expect_err("its save runs");
        held.notify_one();
    });
    first.expect("written");
    assert!(!shown(&bench).await.1);
}
