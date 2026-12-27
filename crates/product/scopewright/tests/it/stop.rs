//! The system stops the app while it records (PLAT-8), as a logout does: a process of its own that runs the app is sent
//! SIGTERM and SIGHUP, and what it had recorded is on a tape of a project closed properly.

use eframe::App as _;
use egui::ViewportCommand;
use futures_lite::future::block_on;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{RoleOwned, SourceRefOwned};
use sw_api::sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_api::sw_session_api::{Project as _, ProjectPathOwned, Session as _, Tapes as _};
use sw_capture::eventfull_store::{Store, describe};
use sw_capture::{Captures, RunId};
use sw_commands::Limits;
use sw_fake_device::FakePortwright;
use wire_weaver::CallContext;
use wire_weaver::prelude::MaxLen;
use ww_si::Second;

use scopewright::session::Session;

use crate::keep::window_commands;
use crate::quitting::closed;
use crate::settled::TestSession;
use crate::tabs::at;
use crate::ui::app_on;

/// The variable that gives the process its folder.
const FOLDER: &str = "SW_STOP_FOLDER";
/// The variable that has the process save its project as `saved.wwt` before it records.
const SAVED: &str = "SW_STOP_SAVED";
/// What the process says before the number of chunks it has recorded.
const RECORDED: &str = "recorded chunks: ";
/// How many chunks the process records before it says so.
const CHUNKS: usize = 20;
/// The longest the process runs: it ends itself when no signal comes.
const RUN_MAX: Duration = Duration::from_secs(60);

/// The process, killed when the test ends before it.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        // it has ended already where the test passed
        let _killed = self.0.kill();
        let _status = self.0.wait();
    }
}

/// How many items the runs being written in `captures` hold.
fn live_items(captures: &Captures) -> usize {
    let store = captures.store();
    let snapshot = store.snapshot().expect("the store is readable");
    let tracks = snapshot.runs.values().flat_map(|run| run.tracks.values());
    tracks.map(|track| track.items(None, store.cache()).expect("the track reads").items.len()).sum()
}

/// Records the UART receiver of `device` into the window's session, and leaves it recording.
pub(crate) fn recording(session: &Session, device: &Arc<FakePortwright>) {
    session.commands().mount("pw0", device.clone()).expect("pw0 is a role");
    let source = SourceRefOwned {
        role: RoleOwned(MaxLen::new("pw0".to_owned()).expect("short")),
        path: MaxLen::new("uart[0].rx".to_owned()).expect("short"),
    };
    let spec = RecordSpecOwned {
        sources: Some(MaxLen::new(vec![source]).expect("one source")),
        onto: RecordOntoOwned::Gathering,
    };
    block_on(session.served().capture().record(&CallContext::local(), spec)).expect("the receiver records");
}

#[test]
#[ignore = "the process the tests below start and stop"]
fn the_app_records_until_it_is_stopped() {
    let root = PathBuf::from(std::env::var_os(FOLDER).expect("the folder the test gives"));
    let session = TestSession::on_files("roman", [1; 16], root.clone(), Limits::default()).expect("an untitled project");
    if std::env::var_os(SAVED).is_some() {
        let saved = at(&root.join("saved.wwt"));
        block_on(session.served().session().project().save_as(&CallContext::local(), saved)).expect("saved");
    }
    let mut h = app_on(session.clone());
    let ctx = h.ctx.clone();
    h.state().app().follow_stops(&ctx).expect("the signals are taken");
    let device = Arc::new(FakePortwright::new());
    recording(&session, &device);

    let started = Instant::now();
    let mut said = false;
    for sent in 1_u32.. {
        assert!(started.elapsed() < RUN_MAX, "a signal stops the app within {RUN_MAX:?}");
        device.uarts()[0].receive(Second::micro(sent * 1_000), b"ab");
        h.step();
        if window_commands(&h).contains(&ViewportCommand::Close) {
            break;
        }
        let recorded = live_items(&session.commands().captures());
        if !said && recorded >= CHUNKS {
            said = true;
            writeln!(std::io::stdout(), "\n{RECORDED}{recorded}").expect("the test reads");
        }
        std::thread::yield_now();
    }
    h.state_mut().on_exit();
}

/// Runs the app in a process of its own on the folder `root` until it has recorded, stops it as a logout does, and
/// waits for its end; how many chunks it said it had.
fn stopped_while_recording(root: &Path, saved: bool) -> u64 {
    let mut command = Command::new(std::env::current_exe().expect("this program has a path"));
    command.args(["--ignored", "--exact", "--nocapture", "stop::the_app_records_until_it_is_stopped"]);
    command.env(FOLDER, root).env_remove(SAVED).stdout(Stdio::piped());
    if saved {
        command.env(SAVED, "1");
    }
    let mut app = Running(command.spawn().expect("the app starts"));
    let mut lines = BufReader::new(app.0.stdout.take().expect("piped")).lines().map(|line| line.expect("text"));
    let recorded = lines.find_map(|line| line.strip_prefix(RECORDED).map(|count| count.parse().expect("a count")));
    let recorded = recorded.expect("the app records before it ends");
    // systemd sends a session's processes both, one right after the other
    for signal in ["-TERM", "-HUP"] {
        let sent = Command::new("kill").args([signal, &app.0.id().to_string()]).status().expect("kill runs");
        assert!(sent.success(), "the app still runs when {signal} is sent");
    }
    let rest: Vec<String> = lines.collect();
    let status = app.0.wait().expect("the app ends");
    assert!(status.success(), "the app closes by itself, not by the signal: {status}, {rest:?}");
    recorded
}

/// How many items the closed run `run` of `store` holds.
fn items_of(store: &Store, run: RunId) -> u64 {
    let described = store.described(run).expect("the run tells its tracks");
    let held = store.read_run(run).expect("the run reads");
    let count = |track| held.chain_of(track).event_reads(track).expect("its items read").len();
    described.tracks.values().map(|def| count(describe::track_def_id(def))).sum()
}

/// The runs on the tapes of the project at `file` and the items in them, read by another process after the app ended.
fn read_back(file: ProjectPathOwned) -> (usize, u64) {
    let elsewhere = tempfile::tempdir().expect("a scratch folder");
    let again = TestSession::on_files("roman", [2; 16], elsewhere.path().to_owned(), Limits::default()).expect("an untitled project");
    let cx = CallContext::local();
    let opened = block_on(again.served().session().open(&cx, file)).expect("opened");
    let captures = again.commands().captures_of(opened).expect("the session just opened");
    let tapes = block_on(again.served().session().tapes().list(&cx)).expect("listed");
    let runs: Vec<_> = tapes.iter().flat_map(|tape| tape.runs.iter()).collect();
    (runs.len(), runs.iter().map(|run| items_of(captures.store(), run.run)).sum())
}

#[test]
fn a_saved_project_stopped_while_it_records_keeps_the_recording_on_its_tape() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let recorded = stopped_while_recording(root.path(), true);
    let file = root.path().join("saved.wwt");
    assert!(closed(&file), "the file ends as a close leaves it");
    let (runs, items) = read_back(at(&file));
    assert_eq!(runs, 1, "the recording is on a tape");
    assert!(items >= recorded, "{recorded} chunks were recorded, {items} are in the file");
}

#[test]
fn an_untitled_project_stopped_while_it_records_is_offered_back_whole() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let recorded = stopped_while_recording(root.path(), false);
    let next = TestSession::on_files("roman", [3; 16], root.path().to_owned(), Limits::default()).expect("an untitled project");
    let offered = block_on(next.served().session().untitled(&CallContext::local())).expect("listed");
    let [left] = &offered[..] else {
        panic!("the one project left is offered back: {offered:?}")
    };
    let (runs, items) = read_back(left.path.clone());
    assert_eq!(runs, 1, "the recording is on a tape");
    assert!(items >= recorded, "{recorded} chunks were recorded, {items} are in the project");
}
