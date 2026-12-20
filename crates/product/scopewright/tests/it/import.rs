//! A large sound file opened in the app (FILE-2): the bottom bar asks whether the session spills first, the read shows
//! among the bar's jobs, and its Cancel drops it.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use scopewright::session::Session;
use scopewright::{Layered, Sources};
use std::sync::{Arc, Mutex, PoisonError};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{KeptOwned, Project as _, Session as _};
use sw_commands::{Limits, Tasks, Threads};
use vc_settings::Files;
use wire_weaver::call::BoxFuture;

use crate::open::{drop_at, over_lanes, sound, starts, until};
use crate::ui::Settled;
use crate::ui::app_started;

/// The name of a file's read among the session's tasks.
const READ_TASK: &str = "sw-sound-read";

/// Background work on threads, except a file's read: that waits until the test runs it, so a cancel lands first.
#[derive(Default)]
struct Held(Mutex<Vec<BoxFuture<'static, ()>>>);

impl Tasks for Held {
    fn spawn(&self, name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        if name != READ_TASK {
            return Threads.spawn(name, work);
        }
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push(work);
        Ok(())
    }
    fn blocking(&self, _name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        // run at once: the test decides the order
        work();
        Ok(())
    }
}

impl Held {
    /// Runs the reads held, to their end.
    fn run(&self) {
        let held = std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner));
        assert!(!held.is_empty(), "a read was held");
        for work in held {
            block_on(work);
        }
    }
}

/// The app over a session on files under `root`, whose reads `held` holds, asking about a file of 1 KiB or more.
fn app(root: &std::path::Path, held: &Arc<Held>) -> (Session, Harness<'static, Settled>) {
    let tasks: Arc<dyn Tasks> = held.clone();
    let session = Session::on_files_running("roman", [1; 16], (root.to_owned(), Limits::default()), tasks).expect("an untitled project");
    let sets = vec![("session.import_spill_bytes".to_owned(), "1024".to_owned())];
    let sources = Sources::new(&sw_settings::tool("0.0.0"), Files::default(), |_| None, sets);
    let layered = Layered::load(sw_settings::tool("0.0.0"), sources);
    let h = app_started(session.clone(), layered);
    (session, h)
}

/// A dropped file past `session.import_spill_bytes` asks on the bar; Spill first reads it as a job shown among the
/// bar's jobs, and the job's Cancel drops the file: nothing joins a tape.
#[test]
fn a_large_file_asks_first_and_its_read_cancels_from_the_bar() {
    let dir = tempfile::tempdir().expect("a folder");
    let held = Arc::new(Held::default());
    let (session, mut h) = app(dir.path(), &held);
    let pos = over_lanes(&h);
    drop_at(&mut h, pos, sound(dir.path(), "large.wav"));
    until(&mut h, "the bar asks", |h| h.query_by_label(sw_session_ui::SPILL_FIRST).is_some());
    h.get_by_label_contains("Open large.wav, 3.8 KiB?");
    assert!(starts(&session).is_empty(), "nothing is read before the answer");

    h.get_by_label(sw_session_ui::SPILL_FIRST).click();
    until(&mut h, "the read shows among the jobs", |h| h.query_by_label("Reading large.wav").is_some());
    assert!(h.query_by_label(sw_session_ui::SPILL_FIRST).is_none(), "the question left the bar");
    h.get_by_label("Reading large.wav").click();
    h.run_steps(2);
    h.get_by_label("Cancel").click();
    // The cancel is sent on the frame after the click and answered in the process; the read runs only after it.
    h.run_steps(4);
    held.run();
    until(&mut h, "the cancel is told", |h| {
        h.query_by_label_contains("large.wav was not opened: its read was cancelled").is_some()
    });
    assert!(starts(&session).is_empty(), "the cancelled read joined no tape");
    assert!(h.query_by_label("Reading large.wav").is_none(), "the job left the bar");
}

/// Don't open leaves a file unopened; Keep in RAM reads it into the session without a spill.
#[test]
fn keep_in_ram_reads_a_large_file_and_dont_open_leaves_one() {
    let dir = tempfile::tempdir().expect("a folder");
    let held = Arc::new(Held::default());
    let (session, mut h) = app(dir.path(), &held);
    let pos = over_lanes(&h);
    drop_at(&mut h, pos, sound(dir.path(), "left.wav"));
    until(&mut h, "the bar asks", |h| h.query_by_label(sw_session_ui::DONT_OPEN).is_some());
    h.get_by_label(sw_session_ui::DONT_OPEN).click();
    until(&mut h, "the question leaves", |h| h.query_by_label(sw_session_ui::DONT_OPEN).is_none());
    assert!(starts(&session).is_empty(), "nothing was read");

    drop_at(&mut h, pos, sound(dir.path(), "kept.wav"));
    until(&mut h, "the bar asks", |h| h.query_by_label(sw_session_ui::KEEP_IN_RAM).is_some());
    h.get_by_label(sw_session_ui::KEEP_IN_RAM).click();
    until(&mut h, "the read shows among the jobs", |h| h.query_by_label("Reading kept.wav").is_some());
    held.run();
    until(&mut h, "the file opens", |h| h.query_by_label_contains("Opened kept.wav").is_some());
    assert_eq!(starts(&session).len(), 1, "one run");
    let storage = block_on(session.served().session().project().storage(&wire_weaver::CallContext::local()));
    assert_eq!(storage.expect("the session").kept, KeptOwned::Memory, "nothing spilled");
}
