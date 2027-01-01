//! "Export…" in a lane's menu (FILE-15 to FILE-17): the window starts with what the track is, says why it cannot give
//! the rest, shows the file as it will be, takes a span or runs from a list, and writes what it showed.

use crate::demo::SNAPSHOTS;
use crate::export::{SIZE, browse_to, chosen, closed, is_off, pick, ready, until, written};
use crate::session::TestSession;
use crate::sound::{RATE, opened_in, person_at_held, read};
use crate::spectrogram::{choose, choose_far, open_menu};
use crate::spectrum::{sound, tone};
use crate::{State, harness_stepped, settle};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::path::Path;
use sw_api::Scopewright as _;
use sw_api::sw_analyses_api::{Analyses as _, AnalysesByKind};
use sw_api::sw_session_api::{FileOpened, FilePathOwned, OntoStart, Session as _, Spill, Tapes as _};
use sw_api_types::{SessionTime, TrackId, TrackRef};
use sw_capture::{EventsTrack, Tick, TrackHints};
use sw_sound_testkit::Clip;
use sw_timeline_ui::TimelinePanel;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_gpio::IoPinEvent::{FallingEdge, RisingEdge};
use ww_si::Nanos;
use ww_version::{FullVersion, Version, WireVersion};

/// Room for every lane of the demo project.
const TALL: [f32; 2] = [1_400.0, 2_600.0];
/// The start of a row of the list of runs.
const RUN: &str = "Run ";
/// Bytes of a WAV file before its samples, at most.
const WAV_HEAD_MAX: usize = 400;

/// The timeline over `commands`, drawn.
fn timeline(commands: &TestSession, size: [f32; 2]) -> Harness<'static, State> {
    let mut h = harness_stepped(commands.clone(), TimelinePanel::default(), (size, 1.0 / 60.0));
    settle(&mut h);
    h
}

/// A session on the files of `dir`.
fn session(dir: &Path) -> TestSession {
    let (actors, clock) = person_at_held();
    TestSession::on_files(actors, clock, sw_paths::Folders::under(dir.to_owned()))
}

/// The timeline of a tone opened from `dir`, with its session and the sound's track.
fn tone_shown(dir: &Path) -> (Harness<'static, State>, TestSession, TrackId) {
    let commands = session(dir);
    let track = opened_in(&commands, dir, RATE, &tone());
    (timeline(&commands, SIZE), commands, track)
}

/// The timeline of the demo project, its results computed, with its session.
fn demo_shown(dir: &Path) -> (Harness<'static, State>, TestSession) {
    let commands = session(dir);
    commands.set_snapshots(&SNAPSHOTS);
    let demo = commands.clone().served();
    let demo = futures_lite::future::block_on(demo.session().demo(&CallContext::local(), None)).expect("the demo opens");
    assert_eq!(commands.focused(), demo, "it is in front");
    (timeline(&commands, TALL), commands)
}

/// The track labelled `label` of the project in front.
fn labelled(commands: &TestSession, label: &str) -> TrackId {
    let captures = commands.captures();
    let store = captures.store();
    let label_of = |track: TrackId| {
        let run = sw_jobs::runs_over(store, track).into_iter().next()?;
        let described = store.described(run).ok()?;
        let id = sw_capture::eventfull_store::describe::track_def_id;
        described.tracks.values().find(|def| id(def) == track).map(|def| def.label.clone())
    };
    let mut tracks = store.all_layers().into_keys();
    tracks
        .find(|track| label_of(*track).as_deref() == Some(label))
        .unwrap_or_else(|| panic!("no track {label}"))
}

/// Opens the sound `file` onto the lane of `track`, from `second` of the session.
fn onto(commands: &TestSession, file: &Path, track: TrackRef, second: i64) {
    let served = commands.clone().served();
    let path = FilePathOwned(MaxLen::new(file.to_str().expect("text").to_owned()).expect("a short path"));
    let start = OntoStart::At(SessionTime::new(Nanos::new(second * 1_000_000_000)));
    let (session, cx) = (served.session(), CallContext::local());
    let tapes = session.tapes();
    let placed = tapes.open_file_onto(&cx, path, track, start, Spill::Ask);
    let FileOpened::Sound(opened) = futures_lite::future::block_on(placed).expect("placed") else {
        panic!("a sound, read at once")
    };
    read(commands, opened.job);
}

/// A lane of a pin's edges in the session of `commands`: low for a second, then high.
fn pin(commands: &TestSession) -> TrackId {
    let captures = commands.captures();
    let mut capture = captures.begin(1).expect("a run");
    let track = EventsTrack {
        label: "NIRQ",
        dimensions: &[("pin", "NIRQ")],
        item_crate: FullVersion::new("ww_gpio", Version::new(0, 3, 0)),
        item_path: "IoPinEvent",
        item_wire: WireVersion::new(1, 0),
        spans: false,
    };
    let (id, mut writer) = capture.add_events(&track, TrackHints::default()).expect("a track");
    for (at, edge) in [(0, FallingEdge), (1_000_000_000, RisingEdge)] {
        writer
            .push(Tick(at), Tick(at), 0, &edge.to_ww_bytes_owned().expect("an edge encodes"))
            .expect("written");
    }
    drop(writer);
    let run = capture.id();
    capture.close().expect("closed");
    captures.show(run).expect("shown");
    id
}

/// Opens the export of the lane of `track` and waits until it knows what the track is.
fn open(h: &mut Harness<'static, State>, track: TrackId) {
    open_menu(h, track);
    choose_far(h, "Export…");
    until(h, "the formats", |h| h.query_by_label("Format").is_some());
    h.run_steps(3);
}

/// How many rows of the list of runs there are.
fn runs(h: &Harness<'static, State>) -> usize {
    h.query_all(
        egui_kittest::kittest::By::new()
            .predicate(|node| node.role() == Role::Button && node.label().is_some_and(|label| label.starts_with(RUN))),
    )
    .count()
}

/// The row of run `number`.
fn run(number: usize) -> String {
    format!("{RUN}{number}, ")
}

#[test]
fn a_sound_starts_as_a_wav_and_shows_its_waveform() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _commands, track) = tone_shown(dir.path());
    open(&mut h, track);
    assert!(chosen(&h, "Samples") && chosen(&h, "WAV"), "a sound is samples, and a WAV");
    for kind in ["Items", "Frames", "Levels", "Spectrogram"] {
        assert!(is_off(&h, kind), "a sound has no {kind}");
    }
    for kind in ["Picture", "Spectrum"] {
        assert!(!is_off(&h, kind), "a sound gives {kind}");
    }
    let wave = |h: &Harness<'static, State>| h.query_all_by_label_contains("Waveform of ").next().is_some();
    until(&mut h, "the sound itself", wave);
    h.run_steps(3);
    h.snapshot_options("export_sound", &sw_ui_testkit::snapshot_options());
    let file = written(&mut h, &dir.path().join("tone.wav"));
    assert!(file.starts_with(b"RIFF") && file.windows(4).any(|bytes| bytes == b"data"), "a WAV");
    assert!(file.len() >= tone().len() * 2, "every sample of 16 bits: {} bytes", file.len());
}

/// SigMF (FILE-25): what the file will hold is told, both files are named in one question, and both are written.
#[test]
fn samples_go_out_as_sigmf_with_one_question_for_two_files() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _commands, track) = tone_shown(dir.path());
    open(&mut h, track);
    pick(&mut h, "Raw IQ with SigMF");
    until(&mut h, "the type of the samples", |h| h.query_by_label("ri16_le").is_some());
    let (data, meta) = (dir.path().join("tone.sigmf-data"), dir.path().join("tone.sigmf-meta"));
    browse_to(&mut h, &data);
    until(&mut h, "an export that can start", |h| ready(h, "Export"));
    choose(&mut h, "Export");
    until(&mut h, "the question", |h| ready(h, "Write 2 files"));
    // the window takes the size of the question over the next frames: a click goes where the button stands then
    h.run_steps(3);
    assert!(!data.exists() && !meta.exists(), "nothing is written before the answer");
    choose(&mut h, "Write 2 files");
    until(&mut h, "both files", |_| data.exists() && meta.exists());
    closed(&mut h);
    let samples: Vec<u8> = tone().iter().flat_map(|sample| i16::try_from(*sample).expect("16 bits").to_le_bytes()).collect();
    assert!(std::fs::read(&data).expect("the samples") == samples, "every sample");
    assert!(std::fs::read_to_string(&meta).expect("the description").contains("ri16_le"));
}

#[test]
fn the_format_last_chosen_for_a_sort_of_track_comes_first_the_next_time() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _commands, track) = tone_shown(dir.path());
    open(&mut h, track);
    pick(&mut h, "JSON");
    until(&mut h, "JSON as it will stand in the file", |h| h.query_by_label("The start of the file").is_some());
    assert!(h.query_all_by_label_contains("{").next().is_some(), "JSON is shown as JSON");
    choose(&mut h, "Close");
    closed(&mut h);
    open(&mut h, track);
    assert!(chosen(&h, "JSON"), "as the person left it");
    pick(&mut h, "Spectrum");
    assert!(chosen(&h, "CSV"), "another sort of data has a format of its own");
    pick(&mut h, "Samples");
    assert!(chosen(&h, "JSON"));
}

#[test]
fn a_run_is_picked_from_the_list_and_fills_the_times() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let commands = session(dir.path());
    let track = opened_in(&commands, dir.path(), RATE, &tone());
    let second = dir.path().join("short.wav");
    let samples: Vec<i64> = tone().into_iter().take(usize::try_from(RATE).expect("small") / 4).collect();
    Clip { rate: RATE, bytes: 2 }.wav(&second, &samples).expect("the clip written");
    onto(&commands, &second, sound(&commands, track), 30);
    let mut h = timeline(&commands, SIZE);
    open(&mut h, track);
    pick(&mut h, "Run");
    assert_eq!(runs(&h), 2, "each run is in the list");
    h.query_all_by_label_contains(&run(2)).next().expect("the second").click();
    h.run_steps(3);
    until(&mut h, "its span in the fields", |h| {
        h.query_all_by_value("30.000000").next().is_some() || h.query_all_by_label_contains("30.000000").next().is_some()
    });
    let file = written(&mut h, &dir.path().join("second.wav"));
    let bytes = samples.len() * 2;
    assert!((bytes..bytes + WAV_HEAD_MAX).contains(&file.len()), "the second run alone: {} bytes", file.len());
}

#[test]
fn a_spectrogram_lane_gives_its_levels() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands) = demo_shown(dir.path());
    let listed = commands.clone().served();
    let listed = futures_lite::future::block_on(listed.session().analyses().list(&CallContext::local())).expect("listed");
    let output = AnalysesByKind::of(listed.into_inner()).spectrograms.first().expect("the demo's").output;
    open(&mut h, output.track);
    assert!(chosen(&h, "Spectrogram") && chosen(&h, "CSV"), "what the lane is");
    assert!(is_off(&h, "Samples") && is_off(&h, "Frames") && !is_off(&h, "Picture"));
    let csv = String::from_utf8(written(&mut h, &dir.path().join("levels.csv"))).expect("text");
    assert!(csv.contains("FFT size") && csv.contains("dBFS"), "{csv:.900}");
    open(&mut h, output.track);
    pick(&mut h, "NumPy");
    until(&mut h, "what the arrays are", |h| h.query_by_label("The first values").is_some());
    let npz = written(&mut h, &dir.path().join("levels.npz"));
    assert!(npz.starts_with(b"PK"), "an NPZ");
}

#[test]
fn a_pin_starts_as_levels_and_shows_the_start_of_the_file() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let commands = session(dir.path());
    let track = pin(&commands);
    let mut h = timeline(&commands, SIZE);
    open(&mut h, track);
    assert!(chosen(&h, "Levels") && is_off(&h, "Frames") && is_off(&h, "Samples"), "a pin is levels");
    until(&mut h, "the start of the file", |h| h.query_by_label("The start of the file").is_some());
    let vcd = String::from_utf8(written(&mut h, &dir.path().join("pin.vcd"))).expect("text");
    assert!(vcd.contains("$timescale") && vcd.contains("$enddefinitions"), "{vcd:.300}");
}

#[test]
fn a_digital_lane_starts_as_samples_and_a_bus_as_frames() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands) = demo_shown(dir.path());
    open(&mut h, labelled(&commands, sw_demo::GPIO_LABEL));
    assert!(chosen(&h, "Samples") && chosen(&h, "CSV"), "a port sampled is no sound");
    assert!(is_off(&h, "Frames"));
    choose(&mut h, "Close");
    closed(&mut h);

    open(&mut h, labelled(&commands, sw_demo::CAN_LABEL));
    assert!(chosen(&h, "Frames") && is_off(&h, "Levels"), "a bus is frames");
    let log = String::from_utf8(written(&mut h, &dir.path().join("bus.log"))).expect("text");
    let first = log.lines().next().expect("a frame");
    assert!(first.starts_with('(') && first.contains('#'), "as candump writes it: {first}");
}

#[test]
fn a_window_closed_exports_nothing() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _commands, track) = tone_shown(dir.path());
    open(&mut h, track);
    until(&mut h, "an export that can start", |h| ready(h, "Export"));
    choose(&mut h, "Close");
    closed(&mut h);
}
