//! A sound file dragged over a sound lane (FILE-4): the lane shows its zones, and a drop places the file where the
//! zone under the pointer says: on that track at the drop's time, right after its end, at the time the file says it
//! was made, or on a track of its own. The bottom bar then moves the drop's files to another place. File, Import asks
//! in a dialog where a file goes, and the view glides to it once read (FILE-5).

use egui::Pos2;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use futures_lite::future::block_on;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{RunId, SessionTime, TrackId};
use sw_api::sw_session_api::{FilePathOwned, FileTimeSource, Session as _, Tapes as _};
use sw_session_host::Clock;
use sw_sound_testkit::Clip;
use sw_timeline_ui::Zone;
use wire_weaver::CallContext;
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

use scopewright::session::Session;

use crate::open::{Dropped, over_lanes, sound, until};
use crate::settled::TestSession;
use crate::ui::Settled;
use crate::ui::app_on;

/// How many frames a read of a file's time may take.
const FRAMES_MAX: usize = 60;
/// How far apart the rows the search for a lane hovers are, in points: less than a lane is tall.
const ROW_STEP: f32 = 8.0;

/// A session clock that stands at 2026-12-17 09:00 UTC: a file's time reads the same in every run.
pub(crate) struct MorningClock;

impl Clock for MorningClock {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(0))
    }

    fn wall_zero(&self) -> sw_commands::Tick {
        // 2026-12-17T09:00:00Z, in nanoseconds since the Unix epoch.
        sw_commands::Tick(1_797_498_000_000_000_000)
    }

    fn sleep_until(&self, _at: SessionTime) -> BoxFuture<'static, ()> {
        Box::pin(futures_lite::future::pending())
    }
}

/// The runs each track shows, oldest first, by track.
pub(crate) fn layers(session: &Session) -> Vec<(TrackId, Vec<RunId>)> {
    let snap = session.commands().captures().store().snapshot().expect("a snapshot");
    snap.layers
        .iter()
        .map(|(track, layers)| (*track, layers.iter().map(|layer| layer.run).collect()))
        .collect()
}

/// Where each run starts and ends, as the tapes list them.
pub(crate) fn spans(session: &Session) -> Vec<(RunId, SessionTime, Option<SessionTime>)> {
    let tapes = block_on(session.served().session().tapes().list(&CallContext::local())).expect("the tapes");
    tapes.iter().flat_map(|tape| tape.runs.iter().map(|run| (run.run, run.start, run.end))).collect()
}

/// The span of run `run`.
pub(crate) fn span_of(session: &Session, run: RunId) -> (SessionTime, Option<SessionTime>) {
    let found = spans(session).into_iter().find(|(listed, ..)| *listed == run).expect("listed");
    (found.1, found.2)
}

/// The run of the one track that is not `first`.
fn other(session: &Session, first: RunId) -> RunId {
    let found = layers(session);
    let runs = found.first().map(|(_, runs)| runs.as_slice()).unwrap_or_default();
    runs.iter().copied().find(|run| *run != first).expect("a second run")
}

/// Drags `path` over the window with the pointer at `pos`, and steps the frame that draws it.
fn hover_with(h: &mut Harness<'static, Settled>, pos: Pos2, path: &Path) {
    let file = egui::HoveredFile { path: Some(path.to_path_buf()), mime: String::new() };
    h.input_mut().hovered_files = vec![file];
    h.hover_at(pos);
    h.step();
}

/// Drops `path` at `pos` after it was dragged there, and steps the frame that takes it.
fn drop_after_hover(h: &mut Harness<'static, Settled>, pos: Pos2, path: PathBuf) {
    hover_with(h, pos, &path);
    h.input_mut().hovered_files.clear();
    h.input_mut().dropped_files.push(Arc::new(Dropped(path)));
    h.step();
}

/// Opens "first.wav" by a drop on the empty timeline; its track, its run, and a point inside the lane area.
pub(crate) fn first(h: &mut Harness<'static, Settled>, session: &Session, dir: &Path) -> (TrackId, RunId, Pos2) {
    let pos = over_lanes(h);
    crate::open::drop_at(h, pos, sound(dir, "first.wav"));
    until(h, "the first file is read", |h| h.query_by_label_contains("Opened first.wav").is_some());
    let found = layers(session);
    let [(track, runs)] = found.as_slice() else {
        panic!("one track: {found:?}")
    };
    let [run] = runs.as_slice() else { panic!("one run: {runs:?}") };
    (*track, *run, pos)
}

/// A point on the sound lane while `path` is dragged, in the column of `near`: rows are hovered from the top until
/// the lane shows its zones.
fn lane_point(h: &mut Harness<'static, Settled>, near: Pos2, path: &Path) -> Pos2 {
    let mut y = 0.0;
    while y < h.ctx.content_rect().height() {
        let pos = egui::pos2(near.x, y);
        hover_with(h, pos, path);
        if h.query_by_label(Zone::At.label()).is_some() {
            return pos;
        }
        y += ROW_STEP;
    }
    panic!("no sound lane shows its zones in the column x = {}", near.x)
}

/// The middle of the zone `zone`, while a file is dragged over the lane.
fn zone_point(h: &Harness<'static, Settled>, zone: Zone) -> Pos2 {
    h.get_by_label(zone.label()).rect().center()
}

/// The lane shows its four zones while a file is dragged over it, and none once it leaves; a drop on its body
/// places the file on the same track at the time under the pointer. The bar's choice then moves it after the first
/// file's end.
#[test]
fn a_drop_on_a_lane_joins_its_track_at_the_drop_and_the_bar_moves_it_to_the_end() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let (track, first_run, near) = first(&mut h, &session, dir.path());
    let second = sound(dir.path(), "second.wav");
    let lane = lane_point(&mut h, near, &second);
    for zone in [Zone::Append, Zone::FileTime, Zone::NewTrack] {
        assert!(h.query_by_label(zone.label()).is_some(), "the lane shows {zone:?}");
    }
    // Near the body's start: the zones at its end take the rest.
    let body = h.get_by_label(Zone::At.label()).rect();
    let pos = egui::pos2(body.left() + 40.0, lane.y);
    drop_after_hover(&mut h, pos, second);
    let under = sw_timeline_ui::time_at(&h.ctx, pos).expect("the lane maps time");
    let joined = |_: &Harness<'static, Settled>| layers(&session).iter().any(|(t, runs)| *t == track && runs.len() == 2);
    until(&mut h, "the second file joins the first's track", joined);
    assert_eq!(layers(&session).len(), 1, "no track of its own");
    assert!(h.query_by_label(Zone::Append.label()).is_none(), "the zones left with the drop");
    let placed = other(&session, first_run);
    assert_eq!(span_of(&session, placed).0, under, "from the time under the pointer");

    until(&mut h, "the bar offers to move it", |h| {
        h.query_by_label("Placed At drop time").is_some_and(|choice| !choice.accesskit_node().is_disabled())
    });
    h.get_by_label("Placed At drop time").click();
    h.run_steps(2);
    h.get_by_label(Zone::Append.label()).click();
    let end = span_of(&session, first_run).1.expect("the first file ended");
    let moved = |_: &Harness<'static, Settled>| {
        let found = layers(&session);
        let runs = found.iter().find(|(t, _)| *t == track).map(|(_, runs)| runs.clone()).unwrap_or_default();
        runs.len() == 2 && runs.last().is_some_and(|run| *run != placed && span_of(&session, *run).0 == end)
    };
    until(&mut h, "the bar moves it after the first file's end", moved);
}

/// A drop on Append places the file right after the track's end.
#[test]
fn a_drop_on_append_places_the_file_after_the_tracks_end() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let (track, first_run, near) = first(&mut h, &session, dir.path());
    let second = sound(dir.path(), "second.wav");
    lane_point(&mut h, near, &second);
    let append = zone_point(&h, Zone::Append);
    drop_after_hover(&mut h, append, second);
    let joined = |_: &Harness<'static, Settled>| layers(&session).iter().any(|(t, runs)| *t == track && runs.len() == 2);
    until(&mut h, "the second file joins the first's track", joined);
    let placed = other(&session, first_run);
    let end = span_of(&session, first_run).1.expect("the first file ended");
    assert_eq!(span_of(&session, placed).0, end, "right after the first file");
}

/// A drop on New track opens the file on a track of its own, as a drop off the lanes does.
#[test]
fn a_drop_on_new_track_opens_a_track_of_its_own() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let (track, _, near) = first(&mut h, &session, dir.path());
    let second = sound(dir.path(), "second.wav");
    lane_point(&mut h, near, &second);
    let new = zone_point(&h, Zone::NewTrack);
    drop_after_hover(&mut h, new, second);
    until(&mut h, "the second file opens", |_| layers(&session).len() == 2);
    let found = layers(&session);
    let first_track = found.iter().find(|(t, _)| *t == track).expect("the first track");
    assert_eq!(first_track.1.len(), 1, "the first track keeps one file: {found:?}");
}

/// A WAV whose LIST INFO says when it was made, dropped on At file time, starts at that time.
#[test]
fn a_dated_wav_dropped_on_file_time_starts_at_its_date() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::on_clock("roman", [1; 16], Arc::new(MorningClock));
    let mut h = app_on(session.clone());
    let (track, _, near) = first(&mut h, &session, dir.path());
    let dated = dir.path().join("dated.wav");
    let samples: Vec<i64> = (0..1920).map(|k| k * 8).collect();
    Clip { rate: 192_000, bytes: 2 }
        .wav_created(&dated, &samples, "2026-12-17T09:30:00")
        .expect("written");
    let path = MaxLen::new(dated.to_str().expect("a text path").to_owned()).expect("short");
    let said = block_on(session.served().session().tapes().file_time(&CallContext::local(), FilePathOwned(path)))
        .expect("a time")
        .expect("a date");
    assert_eq!(said.source, FileTimeSource::ListInfo);
    let lane = lane_point(&mut h, near, &dated);
    let read =
        |h: &Harness<'static, Settled>| h.get_by_label(Zone::FileTime.label()).accesskit_node().value().map(|value| String::from(&*value));
    for _ in 0..FRAMES_MAX {
        if read(&h).is_some_and(|value| value != "reading…") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        hover_with(&mut h, lane, &dated);
    }
    let shown = read(&h).expect("the zone says the file's time");
    assert_eq!(shown, "00:30:00.000", "half an hour after the session's zero, from the header: no doubt");
    crate::picture::picture(&mut h, "onto_zones");
    let zone = zone_point(&h, Zone::FileTime);
    drop_after_hover(&mut h, zone, dated);
    let joined = |_: &Harness<'static, Settled>| layers(&session).iter().any(|(t, runs)| *t == track && runs.len() == 2);
    until(&mut h, "the dated file joins the first's track", joined);
    let found = layers(&session);
    let runs = found.iter().find(|(t, _)| *t == track).map(|(_, runs)| runs.as_slice()).unwrap_or_default();
    let placed = runs.iter().copied().find(|run| span_of(&session, *run).0 == said.at);
    assert!(placed.is_some(), "a run starts at the file's date: {:?} vs {:?}", spans(&session), said.at);
}

/// Runs File, Import, Audio… from the command palette.
pub(crate) fn import_audio(h: &mut Harness<'static, Settled>) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    h.run_steps(4);
    h.event(egui::Event::Text("Audio".to_owned()));
    h.run_steps(4);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
}

/// Whether radio button `label` is the one chosen.
pub(crate) fn chosen(h: &Harness<'static, Settled>, label: &str) -> bool {
    let radio = h.get_by_role_and_label(Role::RadioButton, label);
    radio.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
}

/// Whether the timeline is fitted to `run`: it shows all of it, with at most a fifth of its length beside it.
fn fits(h: &Harness<'static, Settled>, session: &Session, run: RunId) -> bool {
    let (start, end) = span_of(session, run);
    let end = end.expect("the run ended");
    let room = (end.raw() - start.raw()) / 5;
    sw_timeline_ui::shown_span(&h.ctx)
        .is_some_and(|(from, to)| from <= start && end <= to && (to.raw() - from.raw()) - (end.raw() - start.raw()) <= room)
}

/// File, Import of a sound file into a session with a sound track asks in a dialog where it goes before it reads it
/// (FILE-5): Import keeps the offer, after that track's end; nothing is read before the answer. Once read, the view
/// glides to the file. The dialog's look: snapshot `import_dialog`.
#[test]
fn an_import_asks_where_and_appends_to_the_sound_track() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let (track, first_run, _) = first(&mut h, &session, dir.path());
    h.state_mut()
        .app_mut()
        .use_picker(Arc::new(crate::open::Answers::new(sound(dir.path(), "second.wav"))));
    import_audio(&mut h);
    until(&mut h, "the dialog asks where", |h| h.query_by_label(sw_session_ui::IMPORT).is_some());
    assert!(chosen(&h, "first.wav"), "the offer is the sound track");
    assert!(chosen(&h, "Append"), "after its end");
    assert_eq!(spans(&session).len(), 1, "nothing is read before the answer");
    crate::picture::picture(&mut h, "import_dialog");
    h.get_by_label(sw_session_ui::IMPORT).click();
    let joined = |_: &Harness<'static, Settled>| layers(&session).iter().any(|(t, runs)| *t == track && runs.len() == 2);
    until(&mut h, "the second file joins the first's track", joined);
    until(&mut h, "the question is answered", |h| h.query_by_label(sw_session_ui::IMPORT).is_none());
    let placed = other(&session, first_run);
    let end = span_of(&session, first_run).1.expect("the first file ended");
    assert_eq!(span_of(&session, placed).0, end, "right after the first file");
    assert!(!fits(&h, &session, placed), "the view is not on the second file yet");
    until(&mut h, "the view glides to the second file", |h| fits(h, &session, placed));
}

/// File, Import of a 24-bit file onto a 16-bit track says before it reads that the track becomes 32-bit and its
/// earlier run is written anew (FILE-10); Import does so, and the track shows both runs. The dialog's look: snapshot
/// `import_dialog_widens`.
#[test]
fn an_import_that_widens_the_track_says_so_first() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let (track, first_run, _) = first(&mut h, &session, dir.path());
    let wide = dir.path().join("wide.wav");
    let samples: Vec<i64> = (0..1920).map(|k| k << 8).collect();
    Clip { rate: 192_000, bytes: 3 }.wav(&wide, &samples).expect("written");
    h.state_mut().app_mut().use_picker(Arc::new(crate::open::Answers::new(wide)));
    import_audio(&mut h);
    until(&mut h, "the dialog asks where", |h| h.query_by_label(sw_session_ui::IMPORT).is_some());
    assert!(chosen(&h, "first.wav"), "the offer is the sound track");
    // 1920 samples of 2 bytes, written anew as 4.
    let said = "the track becomes 32-bit; its earlier run is rewritten (+7.5 KiB)";
    assert!(h.query_by_label(said).is_some(), "the widening is said before the import");
    assert_eq!(spans(&session).len(), 1, "nothing is read before the answer");
    crate::picture::picture(&mut h, "import_dialog_widens");
    h.get_by_label(sw_session_ui::IMPORT).click();
    let joined = |_: &Harness<'static, Settled>| layers(&session).iter().any(|(t, runs)| *t == track && runs.len() == 2);
    until(&mut h, "the wide file joins the first's track", joined);
    let found = layers(&session);
    let runs = found.iter().find(|(t, _)| *t == track).map(|(_, runs)| runs.clone()).unwrap_or_default();
    assert!(!runs.contains(&first_run), "the first file written anew: {runs:?}");
}

/// Escape closes the import's dialog without reading the file, and the view stays where it was.
#[test]
fn escape_closes_the_import_dialog_and_reads_nothing() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    first(&mut h, &session, dir.path());
    let before = sw_timeline_ui::shown_span(&h.ctx);
    h.state_mut()
        .app_mut()
        .use_picker(Arc::new(crate::open::Answers::new(sound(dir.path(), "second.wav"))));
    import_audio(&mut h);
    until(&mut h, "the dialog asks where", |h| h.query_by_label(sw_session_ui::IMPORT).is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(h.query_by_label(sw_session_ui::IMPORT).is_none(), "the dialog is closed");
    assert_eq!(spans(&session).len(), 1, "the file is not read");
    assert_eq!(sw_timeline_ui::shown_span(&h.ctx), before, "the view stays");
}

/// The import's question offers a new track and a typed time: the file opens on a track of its own from that time.
#[test]
fn an_import_onto_a_new_track_at_a_typed_time() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let (track, ..) = first(&mut h, &session, dir.path());
    h.state_mut()
        .app_mut()
        .use_picker(Arc::new(crate::open::Answers::new(sound(dir.path(), "second.wav"))));
    import_audio(&mut h);
    until(&mut h, "the dialog asks where", |h| h.query_by_label(sw_session_ui::IMPORT).is_some());
    h.get_by_role_and_label(Role::RadioButton, sw_session_ui::NEW_TRACK).click();
    h.run_steps(2);
    assert!(chosen(&h, "At header time"), "a new track starts at the header's time");
    h.get_by_role_and_label(Role::RadioButton, "At time").click();
    h.run_steps(2);
    h.get_by_label(sw_session_ui::TIME_FIELD).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text("0:00:07.5".to_owned()));
    h.run_steps(2);
    h.get_by_label(sw_session_ui::IMPORT).click();
    until(&mut h, "the second file opens on a track of its own", |_| layers(&session).len() == 2);
    let found = layers(&session);
    let (_, runs) = found.iter().find(|(t, _)| *t != track).expect("a second track");
    let [run] = runs.as_slice() else { panic!("one run: {runs:?}") };
    assert_eq!(span_of(&session, *run).0, SessionTime::new(Nanos::new(7_500_000_000)), "from the time typed in");
}

/// Several files picked at once are all imported: into a session without a sound track at once, each on a track of
/// its own; into one with a sound track by one answer for all of them.
#[test]
fn an_import_of_several_files_imports_all_of_them() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let both = vec![sound(dir.path(), "first.wav"), sound(dir.path(), "second.wav")];
    h.state_mut().app_mut().use_picker(Arc::new(crate::open::Answers::several(both)));
    import_audio(&mut h);
    until(&mut h, "both files open", |_| layers(&session).len() == 2);

    let more = vec![sound(dir.path(), "third.wav"), sound(dir.path(), "fourth.wav")];
    h.state_mut().app_mut().use_picker(Arc::new(crate::open::Answers::several(more)));
    import_audio(&mut h);
    until(&mut h, "the dialog asks where", |h| h.query_by_label(sw_session_ui::IMPORT).is_some());
    assert!(h.query_by_label_contains("Import 2 files").is_some(), "one answer for both");
    h.get_by_label(sw_session_ui::IMPORT).click();
    let onto = |_: &Harness<'static, Settled>| layers(&session).iter().filter(|(_, runs)| runs.len() == 3).count() == 1;
    until(&mut h, "both files go onto the first sound track", onto);
    assert_eq!(layers(&session).len(), 2, "no new track");
}

/// Each file asks on its own once the person says so: the first goes onto the track, the second is not imported.
#[test]
fn an_import_asks_about_each_file_when_told() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let (track, ..) = first(&mut h, &session, dir.path());
    let more = vec![sound(dir.path(), "second.wav"), sound(dir.path(), "third.wav")];
    h.state_mut().app_mut().use_picker(Arc::new(crate::open::Answers::several(more)));
    import_audio(&mut h);
    until(&mut h, "the dialog asks where", |h| h.query_by_label(sw_session_ui::EACH_FILE).is_some());
    h.get_by_label(sw_session_ui::EACH_FILE).click();
    h.run_steps(2);
    assert!(h.query_by_label_contains("Import second.wav").is_some(), "the first file first");
    h.get_by_label(sw_session_ui::IMPORT).click();
    h.run_steps(2);
    assert!(h.query_by_label_contains("Import third.wav").is_some(), "then the second");
    h.get_by_label(sw_session_ui::DONT_IMPORT).click();
    let joined = |_: &Harness<'static, Settled>| layers(&session).iter().any(|(t, runs)| *t == track && runs.len() == 2);
    until(&mut h, "the second file joins the first's track", joined);
    h.run_steps(4);
    assert!(h.query_by_label(sw_session_ui::IMPORT).is_none(), "every file is answered");
    assert_eq!(spans(&session).len(), 2, "the third file is not read");
}
