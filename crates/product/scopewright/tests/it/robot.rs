//! A robot or a mesh taken into the project in the app (FILE-32): picked or dropped, looked at, named, opened in a view, bound to
//! a track by clicks, and taken back.

use core::num::{NonZeroU16, NonZeroU32};
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{CursorId, SessionTime};
use sw_api::sw_poses_api::Poses as _;
use sw_api::sw_view_api::View as _;
use sw_capture::{SeriesTrack, Tick, TrackHints};
use sw_session_ui::PickKind;
use wire_weaver::CallContext;
use ww_si::Nanos;
use ww_tape::{Element, Magnitude};

use crate::keep::{texts, until};
use crate::open::{Answers, Dropped};
use crate::settled::TestSession;
use crate::ui::{Settled, app_on};

type App = Harness<'static, Settled>;

/// Two parts, one joint, a mesh that is there and one that is not.
const TURNER: &str = r#"<robot name="turner">
  <link name="foot"><visual><geometry><mesh filename="parts/plate.stl"/></geometry></visual></link>
  <link name="top">
    <visual><geometry><box size="0.2 0.1 0.1"/></geometry></visual>
    <visual><geometry><mesh filename="parts/lost.stl"/></geometry></visual>
  </link>
  <joint name="turn" type="continuous"><parent link="foot"/><child link="top"/><axis xyz="0 0 1"/></joint>
</robot>
"#;
/// One triangle.
const PLATE: &str = "solid plate
facet normal 0 0 1
outer loop
vertex 0 0 0
vertex 40 0 0
vertex 0 20 0
endloop
endfacet
endsolid plate
";

/// The folder of the robot on the PC; its file.
fn turner(dir: &Path) -> PathBuf {
    std::fs::create_dir(dir.join("parts")).expect("made");
    std::fs::write(dir.join("parts/plate.stl"), PLATE).expect("written");
    let file = dir.join("turner.urdf");
    std::fs::write(&file, TURNER).expect("written");
    file
}

/// What is in `dir`, with the bytes of each file.
fn all_in(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(dir).expect("a folder") {
        let path = entry.expect("read").path();
        if path.is_dir() {
            all.extend(all_in(&path));
        } else {
            all.push((path.clone(), std::fs::read(&path).expect("read")));
        }
    }
    all.sort();
    all
}

fn says(h: &App, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

/// Clicks `label` once it is there and can be used.
fn click(h: &mut App, label: &str) {
    until(h, label, |h| h.query_by_label(label).is_some_and(|control| !control.accesskit_node().is_disabled()));
    h.get_by_label(label).click();
    h.run_steps(4);
}

/// The names of the pose sets of the project.
fn sets(session: &TestSession) -> Vec<String> {
    let list = block_on(session.served().poses().list(&CallContext::local())).expect("listed");
    list.sets.iter().map(|set| set.name.to_string()).collect()
}

/// A device that turns: 0, 10, 20 degrees and so on, one a second from 0 on; the playhead at 2 s.
pub(crate) fn turning(session: &TestSession) {
    let captures = session.commands().captures();
    let clock = captures.file_clock(1);
    let mut capture = captures.begin_file(1, clock, None).expect("a run");
    let shape = SeriesTrack {
        label: "angle",
        dimensions: &[("bus", "angle"), ("device", "base")],
        channels: NonZeroU16::MIN,
        element: Element::F64,
        rate: NonZeroU32::MIN,
        scale: Magnitude::ONE,
    };
    let (_, mut writer) = capture.add_series(&shape, Tick(0), TrackHints::default()).expect("a track");
    writer.push_samples(&[0.0, 10.0, 20.0, 30.0]).expect("written");
    // a run closes once no writer is out
    drop(writer);
    let run = capture.id();
    capture.close().expect("closed");
    captures.show(run).expect("the run shown");
    captures.place_file(clock, Tick(0)).expect("placed");
    at_two_seconds(session);
}

/// Puts the playhead to 2 s. The timeline of the app has none as it opens, so a test of it calls this again then.
fn at_two_seconds(session: &TestSession) {
    let at = Some(SessionTime::new(Nanos::new(2_000_000_000)));
    block_on(session.served().view().set_cursor(&CallContext::local(), CursorId::Playhead, at)).expect("the person moves it");
}

#[test]
fn a_picked_robot_is_looked_at_taken_in_bound_and_taken_back() {
    let dir = tempfile::tempdir().expect("a folder");
    let file = turner(dir.path());
    let before = all_in(dir.path());
    let session = TestSession::new("roman", [1; 16]);
    turning(&session);
    let mut h = app_on(session.clone());
    let picker = Arc::new(Answers::new(file));
    h.state_mut().app_mut().use_picker(picker.clone());
    h.run_steps(2);
    h.get_by_label("File").click();
    h.run_steps(4);
    h.get_by_label("Import").click();
    h.run_steps(4);
    click(&mut h, "Robot or mesh…");
    until(&mut h, "what is in it", |h| says(h, "Left out: "));
    assert_eq!(picker.asked(), [PickKind::Model]);
    let told = texts(&h);
    assert!(told.contains("Parts\n2") && told.contains("Joints\n1") && told.contains("Triangles\n1"), "{told}");
    assert!(sets(&session).is_empty(), "nothing is taken in before the person says so");

    let button = h.query_all_by_role_and_label(egui::accesskit::Role::Button, "Import").last();
    button.expect("the button of the window").click();
    until(&mut h, "it is in the project", |_| sets(&session) == ["turner"]);
    at_two_seconds(&session);
    click(&mut h, "turn");
    click(&mut h, "base/angle");
    until(&mut h, "it is bound", |h| says(h, "the track says no unit"));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    until(&mut h, "it is taken back", |h| says(h, "no track moves it"));
    assert_eq!(all_in(dir.path()), before, "the folder it came from is as it was");
}

#[test]
fn a_dropped_mesh_asks_its_unit_and_its_up_axis() {
    let dir = tempfile::tempdir().expect("a folder");
    let file = dir.path().join("plate.stl");
    std::fs::write(&file, PLATE).expect("written");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    h.input_mut().dropped_files.push(Arc::new(Dropped(file)));
    h.step();
    until(&mut h, "how large it is", |h| says(h, "40.0 × 20.0 × 0.0 mm"));
    click(&mut h, "cm");
    until(&mut h, "its size by the unit", |h| says(h, "400.0 × 200.0 × 0.0 mm"));
    click(&mut h, "Y up");
    click(&mut h, "Cancel");
    until(&mut h, "the window is gone", |h| !says(h, "Import plate.stl"));
    assert!(sets(&session).is_empty(), "nothing is taken in");
}
