//! Projects in a browser page (PLAT-6): a save is a download, the bytes of a picked file open as the session, and what
//! the page cannot open is said.

use crate::Bench;
use crate::memory::limits;
use crate::project::path;
use crate::record::{of_pw0, record, recorded};
use crate::scripts;
use crate::session::{cycle, name, refused};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use sw_api::Scopewright as _;
use sw_api_types::{SessionId, TapeRun};
use sw_capture_api::Capture as _;
use sw_commands::{PageFiles, ScriptDraft};
use sw_session_api::{FileOpened, FilePathOwned, Project as _, Session as _, SessionError, Spill, Tapes as _};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_uart::Second;

/// A page whose files are the ones it gave back: a download is there to pick again.
#[derive(Default)]
struct Page(Mutex<HashMap<String, Arc<[u8]>>>);

impl Page {
    fn put(&self, name: &str, bytes: &[u8]) {
        self.0.lock().expect("no test panicked with it").insert(name.to_owned(), bytes.into());
    }

    fn names(&self) -> Vec<String> {
        self.0.lock().expect("no test panicked with it").keys().cloned().collect()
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
