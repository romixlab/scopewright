//! The panel on a track of a log read from a file, without a device (CAN-5, CAN-6): the frames by identifier and as they came,
//! the signals of a DBC file, and why nothing can be sent.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{RoleOwned, RunId, SourceRefOwned, WidgetSourceOwned};
use sw_api::sw_session_api::{FileOpened, FilePathOwned, JobStateOwned, Jobs as _, Session as _, Spill, Tapes as _};
use sw_can_ui::{CAN_BUS, RecordedBus, bring_into, buses_of};
use sw_panel_testkit::{Bench, Opened, shows, until};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// Most looks at the job that reads the file.
const LOOKS_MAX: usize = 2_000;
/// Two buses of candump.
const LOG: &str = "\
(1797513900.000000) can0 100#A00F
(1797513900.010000) can0 100#A10F
(1797513900.020000) can0 7FF#00
(1797513900.030000) body 200#01
";
/// The messages of the bus can0; one of them is not in the log, and it stands first.
const DBC: &str = r#"BO_ 80 Absent: 8 Ecu
 SG_ Nothing : 0|8@1+ (1,0) [0|0] "" Dash
BO_ 256 Engine: 8 Ecu
 SG_ Speed : 0|16@1+ (0.25,0) [0|16000] "rpm" Dash
"#;

type Shown = Harness<'static, Opened>;

/// Opens the log `text` in the session of `bench`; its run.
fn read(bench: &Bench, text: &str) -> RunId {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("drive.log");
    std::fs::write(&file, text).expect("written");
    let (served, cx) = (bench.commands.clone().served(), CallContext::local());
    let session = served.session();
    let path = FilePathOwned(MaxLen::new(file.to_str().expect("text").to_owned()).expect("short"));
    let FileOpened::Items(opened) = block_on(session.tapes().open_file(&cx, path, None, Spill::Ask)).expect("opened") else {
        panic!("a file of items")
    };
    for _ in 0..LOOKS_MAX {
        let job = block_on(session.jobs().one(&cx, opened.job)).expect("the job");
        if job.state != JobStateOwned::Running {
            assert_eq!(job.state, JobStateOwned::Done);
            return opened.run;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("the log is not read within {LOOKS_MAX} looks")
}

/// A session with the log, and its bus `name`.
fn logged(name: &str) -> (Bench, RecordedBus) {
    let bench = Bench::start();
    // no worker lies beside a test
    bench.commands.use_importer(sw_data::import::Importer::in_place());
    let run = read(&bench, LOG);
    let buses = buses_of(&bench.commands.captures(), run).expect("the run is read");
    assert_eq!(buses.len(), 2, "a track for each bus: {buses:?}");
    let bus = buses.into_iter().find(|bus| bus.name == name).expect("the bus is in the log");
    (bench, bus)
}

/// The panel that a layout opens on the track of `bus`.
fn open(bench: &Bench, bus: &RecordedBus) -> Shown {
    let kind = sw_panels::widget_kind(CAN_BUS).expect("the kind is linked");
    bench.show((kind.spawn)(Some(&WidgetSourceOwned::Track(bus.track))), vec2(900.0, 900.0))
}

fn is_off(h: &Shown, label: &str) -> bool {
    h.query_by_label(label).is_some_and(|control| control.accesskit_node().is_disabled())
}

#[test]
fn a_log_shows_its_frames_and_says_why_it_sends_none() {
    let (bench, bus) = logged("can0");
    let mut h = open(&bench, &bus);
    until(&mut h, "the frames of the bus", |h| shows(h, "0x100") && shows(h, "0x7FF") && shows(h, "10.0 ms"));
    assert!(!shows(&h, "0x200"), "the other bus has a track of its own");
    assert!(shows(&h, "drive.log can0"), "the panel says what it shows");
    assert!(shows(&h, "The state of the bus is not recorded"));
    assert!(is_off(&h, "Send") && is_off(&h, "Clear"), "nothing is sent, and the track stays whole");

    h.get_by_label_contains("On a timer (0)").click();
    until(&mut h, "why no timer runs", |h| shows(h, "this panel has no bus to send on"));

    h.get_by_label("As they came").click();
    until(&mut h, "the frames as they came", |h| shows(h, "0.020000  0x7FF"));
}

#[test]
fn a_log_opened_by_its_file_and_bus_shows_its_frames() {
    let (bench, _bus) = logged("can0");
    let kind = sw_panels::widget_kind(CAN_BUS).expect("the kind is linked");
    // as `layouts.open_widget` takes the source that the lists of sources name
    let named = WidgetSourceOwned::Device(SourceRefOwned {
        role: RoleOwned(MaxLen::new("drive.log".to_owned()).expect("short")),
        path: MaxLen::new("can0".to_owned()).expect("short"),
    });
    let mut h = bench.show((kind.spawn)(Some(&named)), vec2(900.0, 900.0));
    until(&mut h, "the frames of the bus", |h| shows(h, "0x100") && shows(h, "0x7FF"));
    assert!(!shows(&h, "0x200"), "the other bus has a track of its own");
    assert!(!shows(&h, "No device is connected"), "no device is asked for");
    assert!(shows(&h, "drive.log can0") && is_off(&h, "Send"));
}

#[test]
fn a_dbc_file_that_waits_for_the_track_names_its_signals_those_with_frames_first() {
    let (bench, bus) = logged("can0");
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("engine.dbc");
    std::fs::write(&file, DBC).expect("written");
    let mut h = open(&bench, &bus);
    bring_into(&h.ctx, bus.track, file);
    until(&mut h, "the file names the signals", |h| shows(h, "Engine.Speed"));
    until(&mut h, "how many frames each has", |h| shows(h, "2 frames") && shows(h, "no frame"));
    assert!(shows(&h, "1 of 2 messages have frames"));
    let top = |label: &str| h.get_by_label(label).rect().top();
    assert!(top("Engine.Speed") < top("Absent.Nothing"), "the message that occurs comes first");
}
