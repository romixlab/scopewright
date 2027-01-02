//! Dated and undated runs in one session (FILE-13): File, Import gives a file without a date no default place in a
//! session holding a dated run, and the first file the choices date in a session of undated runs asks whether those
//! runs are anchored to a date as one group.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_api::sw_api_types::{RunId, SessionTime};
use sw_sound_testkit::Clip;
use ww_si::Nanos;

use crate::onto::{MorningClock, chosen, first, import_audio, layers, span_of, spans};
use crate::open::{Answers, sound, until};
use crate::settled::TestSession;
use crate::ui::Settled;
use crate::ui::app_on;

/// Frames between two clicks, so egui takes them for two single clicks: over half a second at 60 frames a second.
const CLICK_APART_FRAMES: usize = 40;
/// One hour in nanoseconds.
const HOUR_NS: i64 = 3_600_000_000_000;

/// A Broadcast WAV at `dir/name` whose `bext` says it was made at `time` on 2026-12-17, UTC.
fn bwf(dir: &Path, name: &str, time: &str) -> PathBuf {
    bwf_of(dir, name, ("2026-12-17", time))
}

/// A Broadcast WAV at `dir/name` whose `bext` says it was made at a day and time, UTC.
fn bwf_of(dir: &Path, name: &str, made: (&str, &str)) -> PathBuf {
    let file = dir.join(name);
    let samples: Vec<i64> = (0..1920).map(|k| k * 8).collect();
    Clip { rate: 192_000, bytes: 2 }.bwf(&file, &samples, made).expect("written");
    file
}

/// A WAV at `dir/name` without a date: no header says one, and its modified time is the Unix epoch, which is none.
fn undated(dir: &Path, name: &str) -> PathBuf {
    let file = sound(dir, name);
    let opened = std::fs::File::options().write(true).open(&file).expect("opened");
    opened.set_modified(std::time::UNIX_EPOCH).expect("its modified time set");
    file
}

/// Asks File, Import for `file` and waits for the dialog.
fn import(h: &mut Harness<'static, Settled>, file: PathBuf) {
    h.state_mut().app_mut().use_picker(Arc::new(Answers::new(file)));
    import_audio(h);
    until(h, "the dialog asks where", |h| h.query_by_label(sw_session_ui::IMPORT).is_some());
}

/// Types `text` into the field labelled `label`, in place of what it held.
fn type_into(h: &mut Harness<'static, Settled>, label: &str, text: &str) {
    // Apart from the click before, so egui takes it for a click of its own.
    h.run_steps(CLICK_APART_FRAMES);
    h.get_by_label(label).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text(text.to_owned()));
    h.run_steps(2);
}

/// Whether the Import button can be clicked.
fn can_import(h: &Harness<'static, Settled>) -> bool {
    !h.get_by_label(sw_session_ui::IMPORT).accesskit_node().is_disabled()
}

/// Session time `hours` after its time 0, 09:00 UTC on the session's clock.
fn hours(hours: i64) -> SessionTime {
    SessionTime::new(Nanos::new(hours * HOUR_NS))
}

/// A file without a date onto a new track of a session whose run is dated: no start is chosen, At header time is
/// disabled, and the file goes where the person says, a date typed in UTC.
#[test]
fn an_undated_file_into_a_dated_session_goes_where_the_person_says() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::on_clock("roman", [1; 16], Arc::new(MorningClock));
    let mut h = app_on(session.clone());
    h.state_mut().app_mut().use_picker(Arc::new(Answers::new(bwf(dir.path(), "dated.wav", "10:00:00"))));
    import_audio(&mut h);
    until(&mut h, "the dated file opens at once", |_| layers(&session).len() == 1);
    let first = spans(&session).first().map(|(run, ..)| *run).expect("a run");
    until(&mut h, "the dated file is read", |_| span_of(&session, first).1.is_some());
    assert_eq!(span_of(&session, first).0, hours(1), "where its header says");

    import(&mut h, undated(dir.path(), "undated.wav"));
    h.get_by_role_and_label(Role::RadioButton, sw_session_ui::NEW_TRACK).click();
    h.run_steps(2);
    for start in ["After the last run", "At cursor", "At header time", "At time"] {
        assert!(!chosen(&h, start), "no default: {start} is chosen");
    }
    assert!(!can_import(&h), "Import waits for a start");
    let header_time = h.get_by_role_and_label(Role::RadioButton, "At header time");
    assert!(header_time.accesskit_node().is_disabled(), "undated.wav holds no header time");
    type_into(&mut h, sw_session_ui::TIME_FIELD, "2026-12-17 11:00:00");
    assert!(chosen(&h, "At time"), "typing picks At time");
    h.get_by_label(sw_session_ui::IMPORT).click();
    until(&mut h, "the undated file is placed", |_| spans(&session).len() == 2);
    let placed = spans(&session).into_iter().find(|(run, ..)| *run != first).expect("a second run");
    assert_eq!(placed.1, hours(2), "at the date typed, two hours after 09:00");
}

/// The first file the choices date, into a session of an undated run: appended, it asks nothing; on a track of its
/// own at its header time, the dialog asks whether that run is anchored to a date. Anchored, the run starts at the
/// date typed, and the dated file where its header says.
#[test]
fn the_first_dated_file_anchors_the_undated_runs_as_one_group() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::on_clock("roman", [1; 16], Arc::new(MorningClock));
    let mut h = app_on(session.clone());
    let (_, undated_run, _) = first(&mut h, &session, dir.path());
    import(&mut h, bwf(dir.path(), "dated.wav", "12:00:00"));
    assert!(chosen(&h, "Append"), "an undated session appends");
    assert!(
        h.query_by_label(sw_session_ui::UNDATED).is_none(),
        "appended, the file is not dated: nothing to ask"
    );
    h.get_by_role_and_label(Role::RadioButton, sw_session_ui::NEW_TRACK).click();
    h.run_steps(2);
    assert!(
        chosen(&h, "At header time"),
        "on a track of its own, an undated session starts it at its header time"
    );
    assert!(h.query_by_label(sw_session_ui::UNDATED).is_some(), "at its date, the undated run is asked about");
    assert!(!can_import(&h), "Import waits for the answer");
    type_into(&mut h, sw_session_ui::ANCHOR_FIELD, "2026-12-17 11:00:00");
    assert!(chosen(&h, sw_session_ui::ANCHOR_THEM), "typing picks Anchor them at");
    h.get_by_label(sw_session_ui::IMPORT).click();
    until(&mut h, "the dated file is placed", |_| spans(&session).len() == 2);
    until(&mut h, "the undated run is anchored", |_| span_of(&session, undated_run).0 == hours(2));
    let dated = spans(&session).into_iter().find(|(run, ..)| *run != undated_run).expect("a second run");
    assert_eq!(dated.1, hours(3), "the dated file where its header says");
}

/// Opens `file` by File, Import, which asks nothing, and gives its run once it is read.
fn import_at_once(h: &mut Harness<'static, Settled>, session: &TestSession, file: PathBuf) -> RunId {
    let before: Vec<RunId> = spans(session).iter().map(|(run, ..)| *run).collect();
    h.state_mut().app_mut().use_picker(Arc::new(Answers::new(file)));
    import_audio(h);
    let fresh = || spans(session).into_iter().find(|(run, _, end)| !before.contains(run) && end.is_some());
    until(h, "the file is read", |_| fresh().is_some());
    fresh().expect("a run").0
}

/// A file of October opens first and stands at its own date, so the project begins there. A file of December is far from
/// it then: the bar says so and offers to move it. It stays until Move near is clicked, and is not asked about again.
#[test]
fn a_file_far_from_the_rest_moves_near_when_the_person_says_so() {
    let dir = tempfile::tempdir().expect("a folder");
    let session = TestSession::on_clock("roman", [1; 16], Arc::new(MorningClock));
    let mut h = app_on(session.clone());
    let first = import_at_once(&mut h, &session, bwf_of(dir.path(), "october.wav", ("2026-10-08", "10:00:00")));
    let (own, rest) = span_of(&session, first);
    assert_eq!(own, hours(1 - 70 * 24), "the first file stands at its own date");
    h.run_steps(CLICK_APART_FRAMES);
    assert!(h.query_by_label(sw_session_ui::MOVE_NEAR).is_none(), "alone, it is far from nothing");

    import(&mut h, bwf(dir.path(), "december.wav", "11:00:00"));
    h.get_by_role_and_label(Role::RadioButton, sw_session_ui::NEW_TRACK).click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::RadioButton, "At header time").click();
    h.run_steps(2);
    h.get_by_label(sw_session_ui::IMPORT).click();
    until(&mut h, "the bar offers", |h| h.query_by_label(sw_session_ui::MOVE_NEAR).is_some());
    assert!(
        h.query_by_label_contains("december.wav stands 70 days from the rest").is_some(),
        "it says what is where"
    );
    let second = spans(&session).into_iter().find(|(run, ..)| *run != first).expect("a second run").0;
    assert_eq!(span_of(&session, second).0, hours(2), "it never moves by itself");

    h.get_by_label(sw_session_ui::MOVE_NEAR).click();
    until(&mut h, "it stands right after the first", |_| Some(span_of(&session, second).0) == rest);
    until(&mut h, "nothing is offered", |h| h.query_by_label(sw_session_ui::MOVE_NEAR).is_none());
    assert_eq!(span_of(&session, first).0, own, "the first file stays");
}
