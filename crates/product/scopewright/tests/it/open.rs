//! Files opened in the app (FILE-3): dropped on the Timeline page, empty or with tracks, opened or imported through a
//! test's file picker from the Timeline page's own buttons and from File, Open on Ctrl+O.

use egui::{Key, Modifiers, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use futures_lite::future::block_on;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{Session as _, Tapes as _};
use sw_session_ui::{Ask, PickKind, Picker};
use sw_sound_testkit::{Clip, ogg};
use wire_weaver::CallContext;
use wire_weaver::call::BoxFuture;

use scopewright::session::Session;

use crate::settled::TestSession;
use crate::ui::Settled;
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

/// A picker that answers its paths at once, and records what each question asked for and the folder its dialog
/// opened in.
pub(crate) struct Answers(Vec<PathBuf>, Mutex<Vec<(Ask, Option<PathBuf>)>>, Mutex<Vec<PathBuf>>);

impl Answers {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self::several(vec![path])
    }

    /// A picker that answers all of `paths`, as a dialog where several files were selected.
    pub(crate) fn several(paths: Vec<PathBuf>) -> Self {
        Self(paths, Mutex::new(Vec::new()), Mutex::new(Vec::new()))
    }

    /// The kinds asked for, oldest first.
    pub(crate) fn asked(&self) -> Vec<PickKind> {
        self.1.lock().expect("not poisoned").iter().map(|(ask, _)| ask.kind).collect()
    }

    /// What the last question asked for: its title and its filters.
    pub(crate) fn last(&self) -> Ask {
        self.1.lock().expect("not poisoned").last().expect("one was asked").0.clone()
    }

    /// The names the save dialogs suggested, oldest first.
    pub(crate) fn suggested(&self) -> Vec<PathBuf> {
        self.2.lock().expect("not poisoned").clone()
    }

    /// The folders the dialogs opened in, oldest first.
    fn folders(&self) -> Vec<Option<PathBuf>> {
        self.1.lock().expect("not poisoned").iter().map(|(_, from)| from.clone()).collect()
    }
}

impl Picker for Answers {
    fn pick(&self, ask: Ask, from: Option<PathBuf>) -> BoxFuture<'static, Result<Vec<PathBuf>, String>> {
        self.1.lock().expect("not poisoned").push((ask, from));
        let paths = self.0.clone();
        Box::pin(async move { Ok(paths) })
    }

    fn save(&self, suggested: PathBuf) -> BoxFuture<'static, Result<Option<PathBuf>, String>> {
        self.2.lock().expect("not poisoned").push(suggested);
        let first = self.0.first().cloned();
        Box::pin(async move { Ok(first) })
    }
}

/// A save dialog the person answers by taking the name and folder it suggests.
pub(crate) struct TakesSuggested;

impl Picker for TakesSuggested {
    fn pick(&self, _ask: Ask, _from: Option<PathBuf>) -> BoxFuture<'static, Result<Vec<PathBuf>, String>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn save(&self, suggested: PathBuf) -> BoxFuture<'static, Result<Option<PathBuf>, String>> {
        Box::pin(async move { Ok(Some(suggested)) })
    }
}

/// A dialog that does not open.
struct Stuck;

impl Picker for Stuck {
    fn pick(&self, _ask: Ask, _from: Option<PathBuf>) -> BoxFuture<'static, Result<Vec<PathBuf>, String>> {
        Box::pin(async { Err("The file dialog did not open".to_owned()) })
    }

    fn save(&self, _suggested: PathBuf) -> BoxFuture<'static, Result<Option<PathBuf>, String>> {
        Box::pin(async { Err("The file dialog did not open".to_owned()) })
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
    let tapes = block_on(session.served().session().tapes().list(&CallContext::local())).expect("the tapes");
    tapes.iter().flat_map(|tape| tape.runs.iter().map(|run| run.start.raw())).collect()
}

/// Steps frames until `shown` holds, at most [FRAMES_MAX].
pub(crate) fn until(h: &mut Harness<'static, Settled>, what: &str, shown: impl Fn(&Harness<'static, Settled>) -> bool) {
    until_or_tell(h, what, shown, String::new);
}

/// As [until], and a wait that fails tells `more` too.
pub(crate) fn until_or_tell(
    h: &mut Harness<'static, Settled>,
    what: &str,
    shown: impl Fn(&Harness<'static, Settled>) -> bool,
    more: impl FnOnce() -> String,
) {
    for _ in 0..FRAMES_MAX {
        if shown(h) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.step();
    }
    panic!("{what} within {FRAMES_MAX} frames; the window shows:\n{}\n{}", crate::keep::texts(h), more());
}

/// Drops `path` with the pointer at `pos`, and steps the frames that take it.
pub(crate) fn drop_at(h: &mut Harness<'static, Settled>, pos: Pos2, path: PathBuf) {
    h.hover_at(pos);
    h.step();
    h.input_mut().dropped_files.push(Arc::new(Dropped(path)));
    h.step();
}

/// A point over the lane area of the empty timeline: the middle of its hints.
pub(crate) fn over_lanes(h: &Harness<'static, Settled>) -> Pos2 {
    h.get_by_label(sw_timeline_ui::EMPTY_TITLE).rect().center() + egui::vec2(40.0, 0.0)
}

/// The empty Timeline page still draws the real timeline, and a file dropped on its lane area opens there at the time
/// under the pointer; a second file dropped on the timeline with a track opens at its own pointer.
#[test]
fn a_dropped_sound_opens_at_the_time_under_the_pointer() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::new("roman", [1; 16]);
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

/// An Opus file dropped on the timeline opens as a WAV does; one cut short opens with its good part, and the notice says so.
#[test]
fn a_dropped_opus_file_opens_and_a_cut_one_says_what_is_missing() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let pos = over_lanes(&h);
    let whole = dir.path().join("note.opus");
    std::fs::write(&whole, ogg::LONG_OPUS).expect("written");
    drop_at(&mut h, pos, whole);
    until(&mut h, "the file opens", |h| h.query_by_label_contains("Opened note.opus").is_some());
    let cut = dir.path().join("cut.opus");
    let last = *ogg::pages(ogg::LONG_OPUS).last().expect("pages");
    std::fs::write(&cut, ogg::LONG_OPUS.get(..last).expect("within the file")).expect("written");
    drop_at(&mut h, pos, cut);
    until(&mut h, "the good part opens", |h| {
        h.query_by_label_contains("Opened cut.opus, but its end may be missing").is_some()
    });
    assert_eq!(starts(&session).len(), 2);
}

/// The Open button asks the picker for a project (the dialog filters to `.wwt`, see `open::native`'s own test); it
/// still opens whatever path the picker answers, by the path's own extension. A file that opens nothing is said in a
/// notice.
#[test]
fn the_open_button_asks_for_a_project_and_opens_what_it_answers() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let picker = Arc::new(Answers::new(sound(dir.path(), "picked.flac.wav")));
    h.state_mut().app_mut().use_picker(picker.clone());
    h.run_steps(2);
    let button = h.get_by_label("Open a project");
    assert!(!button.accesskit_node().is_disabled(), "the button opens a project now");
    button.click();
    until(&mut h, "the file opens", |h| h.query_by_label_contains("Opened picked.flac.wav").is_some());
    assert_eq!(picker.asked(), [PickKind::Project], "the Open dialog asked for a project");
    assert_eq!(starts(&session).len(), 1);
    let other = Arc::new(Answers::new(dir.path().join("notes.txt")));
    h.state_mut().app_mut().use_picker(other);
    h.key_press_modifiers(Modifiers::COMMAND, Key::O);
    until(&mut h, "the refusal", |h| h.query_by_label_contains("notes.txt was not opened").is_some());
    assert_eq!(starts(&session).len(), 1, "nothing was added");
}

/// Ctrl+O is File, Open: it asks the picker, and the sound it answers opens.
#[test]
fn ctrl_o_opens_a_file() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let picker = Arc::new(Answers::new(sound(dir.path(), "keys.wav")));
    h.state_mut().app_mut().use_picker(picker.clone());
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::O);
    until(&mut h, "the file opens", |h| h.query_by_label_contains("Opened keys.wav").is_some());
    assert_eq!(picker.asked(), [PickKind::Project]);
}

/// Each way to ask for a file says so when its dialog does not open.
#[test]
fn a_dialog_that_does_not_open_is_told() {
    for button in ["Open a project", "Import a file"] {
        let mut h = app_on(TestSession::new("roman", [1; 16]));
        h.state_mut().app_mut().use_picker(Arc::new(Stuck));
        h.run_steps(2);
        h.get_by_label(button).click();
        until(&mut h, button, |h| h.query_by_label_contains("The file dialog did not open").is_some());
    }
}

/// The Timeline page's Import a file button asks the picker for a file of any kind; a sound opens as a track.
#[test]
fn import_a_file_asks_for_any_and_imports_a_wav() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let picker = Arc::new(Answers::new(sound(dir.path(), "track.wav")));
    h.state_mut().app_mut().use_picker(picker.clone());
    h.run_steps(2);
    let button = h.get_by_label("Import a file");
    assert!(!button.accesskit_node().is_disabled(), "the button imports a file now");
    button.click();
    until(&mut h, "the file opens", |h| h.query_by_label_contains("Opened track.wav").is_some());
    assert_eq!(picker.asked(), [PickKind::Any], "the dialog asked for a file of any kind");
    assert_eq!(starts(&session).len(), 1);
}

/// Import and Open each open their dialog in the folder their own kind was last picked from, kept over a restart
/// (FILE-8).
#[test]
fn a_dialog_opens_in_the_folder_of_its_kinds_last_pick() {
    let dir = tempfile::tempdir().expect("a folder");
    let sounds = dir.path().join("sounds");
    std::fs::create_dir(&sounds).expect("made");
    let mut h = crate::ui::app_saved(None);
    let picker = Arc::new(Answers::new(sound(&sounds, "a.wav")));
    h.state_mut().app_mut().use_picker(picker.clone());
    h.run_steps(2);
    h.get_by_label("Import a file").click();
    until(&mut h, "the file opens", |h| h.query_by_label_contains("Opened a.wav").is_some());
    crate::onto::import_audio(&mut h);
    until(&mut h, "the second dialog asks", |_| picker.asked().len() == 2);
    assert_eq!(picker.folders(), [None, Some(sounds.clone())], "the second opens where the first picked");

    let mut storage = crate::ui::MemStorage::default();
    eframe::App::save(h.state_mut(), &mut storage);
    let storage: &'static crate::ui::MemStorage = Box::leak(Box::new(storage));
    let mut h = crate::ui::app_saved(Some(storage));
    let picker = Arc::new(Answers::new(sound(&sounds, "b.wav")));
    h.state_mut().app_mut().use_picker(picker.clone());
    h.run_steps(2);
    h.get_by_label("Import a file").click();
    until(&mut h, "the dialog asks", |_| picker.asked().len() == 1);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::O);
    until(&mut h, "Open asks", |_| picker.asked().len() == 2);
    assert_eq!(picker.asked(), [PickKind::Any, PickKind::Project]);
    assert_eq!(picker.folders(), [Some(sounds), None], "after a restart; a project's dialog keeps its own folder");
}
