//! Files opened in the app (FILE-3): dropped on the Timeline page, empty or with tracks, opened or imported through a
//! test's file picker from the Timeline page's own buttons and from File, Open on Ctrl+O.

use egui::{Key, Modifiers, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use futures_lite::future::block_on;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use sw_api::Scopewright as _;
use sw_session_ui::{PickKind, Picker};
use sw_sound_testkit::Clip;
use wire_weaver::CallContext;
use wire_weaver::call::BoxFuture;

use scopewright::App;
use scopewright::session::Session;

use crate::ui::app_on;

/// How many frames an open may take.
const FRAMES_MAX: usize = 60;
/// How far the time under a drop may be from the start of the run, in nanoseconds: the window follows the clock.
const DRIFT_NS_MAX: i64 = 1_000_000_000;

/// A file dropped on the window, as the windowing gives it.
#[derive(Debug)]
pub(crate) struct Dropped(pub(crate) PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// A picker that answers its paths at once, and records the kind each question asked for.
pub(crate) struct Answers(Vec<PathBuf>, Mutex<Vec<PickKind>>);

impl Answers {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self::several(vec![path])
    }

    /// A picker that answers all of `paths`, as a dialog where several files were selected.
    pub(crate) fn several(paths: Vec<PathBuf>) -> Self {
        Self(paths, Mutex::new(Vec::new()))
    }

    /// The kinds asked for, oldest first.
    fn asked(&self) -> Vec<PickKind> {
        self.1.lock().expect("not poisoned").clone()
    }
}

impl Picker for Answers {
    fn pick(&self, kind: PickKind) -> BoxFuture<'static, Vec<PathBuf>> {
        self.1.lock().expect("not poisoned").push(kind);
        let paths = self.0.clone();
        Box::pin(async move { paths })
    }
}

/// A short sound file `name` in `dir`.
pub(crate) fn sound(dir: &Path, name: &str) -> PathBuf {
    let file = dir.join(name);
    let samples: Vec<i64> = (0..1920).map(|k| k * 8).collect();
    Clip { rate: 192_000, bytes: 2 }.wav(&file, &samples).expect("written");
    file
}

/// The starts of the runs the session's tapes hold, in nanoseconds of session time.
pub(crate) fn starts(session: &Session) -> Vec<i64> {
    let tapes = block_on(sw_api::sw_session_api::Session::tapes(&session.served().session(), &CallContext::local())).expect("the tapes");
    tapes.iter().flat_map(|tape| tape.runs.iter().map(|run| run.start.raw())).collect()
}

/// Steps frames until `shown` holds, at most [FRAMES_MAX].
pub(crate) fn until(h: &mut Harness<'static, App>, what: &str, shown: impl Fn(&Harness<'static, App>) -> bool) {
    for _ in 0..FRAMES_MAX {
        if shown(h) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.step();
    }
    panic!("{what} within {FRAMES_MAX} frames");
}

/// Drops `path` with the pointer at `pos`, and steps the frames that take it.
pub(crate) fn drop_at(h: &mut Harness<'static, App>, pos: Pos2, path: PathBuf) {
    h.hover_at(pos);
    h.step();
    h.input_mut().dropped_files.push(Arc::new(Dropped(path)));
    h.step();
}

/// A point over the lane area of the empty timeline: the middle of its hints.
pub(crate) fn over_lanes(h: &Harness<'static, App>) -> Pos2 {
    h.get_by_label(sw_timeline_ui::EMPTY_TITLE).rect().center() + egui::vec2(40.0, 0.0)
}

/// The empty Timeline page still draws the real timeline, and a file dropped on its lane area opens there at the time
/// under the pointer; a second file dropped on the timeline with a track opens at its own pointer.
#[test]
fn a_dropped_sound_opens_at_the_time_under_the_pointer() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = Session::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    h.get_by_label(sw_timeline_ui::EMPTY_TITLE);
    let pos = over_lanes(&h);
    let under = sw_timeline_ui::time_at(&h.ctx, pos).expect("the lane area maps time").raw();
    drop_at(&mut h, pos, sound(dir.path(), "first.wav"));
    until(&mut h, "the file opens", |h| h.query_by_label_contains("Opened first.wav").is_some());
    let first = starts(&session);
    assert!(
        matches!(first.as_slice(), [start] if (start - under).abs() < DRIFT_NS_MAX),
        "one run under the pointer: {first:?} vs {under}"
    );
    until(&mut h, "the hints leave for the track", |h| h.query_by_label(sw_timeline_ui::EMPTY_TITLE).is_none());
    // The timeline has a track now: a drop on it opens at the time under the pointer there.
    let pos = pos - egui::vec2(100.0, 0.0);
    let under = sw_timeline_ui::time_at(&h.ctx, pos).expect("the lane area maps time").raw();
    drop_at(&mut h, pos, sound(dir.path(), "second.wav"));
    until(&mut h, "the second opens", |h| h.query_by_label_contains("Opened second.wav").is_some());
    let both = starts(&session);
    assert_eq!(both.len(), 2, "two runs: {both:?}");
    assert!(
        both.iter().any(|start| (start - under).abs() < DRIFT_NS_MAX),
        "one starts under the pointer: {both:?} vs {under}"
    );
}

/// The Open button asks the picker for a project (the dialog filters to `.wwt`, see `open::native`'s own test); it
/// still opens whatever path the picker answers, by the path's own extension. A file that opens nothing is said in a
/// notice.
#[test]
fn the_open_button_asks_for_a_project_and_opens_what_it_answers() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = Session::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let picker = Arc::new(Answers::new(sound(dir.path(), "picked.flac.wav")));
    h.state_mut().use_picker(picker.clone());
    h.run_steps(2);
    let button = h.get_by_label("Open a project");
    assert!(!button.accesskit_node().is_disabled(), "the button opens a project now");
    button.click();
    until(&mut h, "the file opens", |h| h.query_by_label_contains("Opened picked.flac.wav").is_some());
    assert_eq!(picker.asked(), [PickKind::Project], "the Open dialog asked for a project");
    assert_eq!(starts(&session).len(), 1);
    let other = Arc::new(Answers::new(dir.path().join("notes.txt")));
    h.state_mut().use_picker(other);
    h.key_press_modifiers(Modifiers::COMMAND, Key::O);
    until(&mut h, "the refusal", |h| h.query_by_label_contains("notes.txt was not opened").is_some());
    assert_eq!(starts(&session).len(), 1, "nothing was added");
}

/// Ctrl+O is File, Open: it asks the picker, and the sound it answers opens.
#[test]
fn ctrl_o_opens_a_file() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = Session::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let picker = Arc::new(Answers::new(sound(dir.path(), "keys.wav")));
    h.state_mut().use_picker(picker.clone());
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::O);
    until(&mut h, "the file opens", |h| h.query_by_label_contains("Opened keys.wav").is_some());
    assert_eq!(picker.asked(), [PickKind::Project]);
}

/// The Timeline page's Import a file button is File, Import, Audio: it asks the picker for a sound file, which opens
/// as a track.
#[test]
fn import_a_file_asks_for_audio_and_imports_a_wav() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = Session::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let picker = Arc::new(Answers::new(sound(dir.path(), "track.wav")));
    h.state_mut().use_picker(picker.clone());
    h.run_steps(2);
    let button = h.get_by_label("Import a file");
    assert!(!button.accesskit_node().is_disabled(), "the button imports a file now");
    button.click();
    until(&mut h, "the file opens", |h| h.query_by_label_contains("Opened track.wav").is_some());
    assert_eq!(picker.asked(), [PickKind::Audio], "the Import, Audio dialog asked for a sound file");
    assert_eq!(starts(&session).len(), 1);
}
