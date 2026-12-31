//! The CAN panel, headless through `egui_kittest`, over the real command API behind its gate and the fake adapter in a hub
//! in memory: the frames of the bus show in the table, and the person sends some, once or on a timer, saves them and names
//! the signals of the bus by typing and clicking.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG under `tests/snapshots/`.

mod recorded;
mod table;

use egui::{Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::{block_on, ready};
use std::path::PathBuf;
use std::sync::Arc;
use sw_actors::{Actors, Settings as Grants};
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, RoleOwned, SourceRefOwned};
use sw_api::sw_data_api::{Data as _, NewPartOwned, PartContentOwned, PartWanted};
use sw_api::sw_session_api::{CAN_TIMERS_MAX, Can as _, CanTimerOwned, Session as _};
use sw_can::bench::{BusFile, SavedFrame};
use sw_can_ui::{CanPanel, Picked, Picker, Sections, Shown};
use sw_commands::{Commands, Limits};
use sw_devices::FakeHub;
use sw_fake_can_bus::FakeCanBus;
use sw_session_host::{Clock as _, SystemClock, Threads};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_can_bus::{CanId, ErrorState, FrameOwned, ProtocolError, Status};
use ww_si::{Bytes, Count, Millis, Second};

/// The role the fake hub names the first device by.
const ROLE: &str = "canable0";
/// Most frames a test waits for a condition: far more than a request through the session's threads takes.
const STEPS_MAX: usize = 10_000;
/// The made name of the person in every test and picture.
const PERSON: &str = "ada";
/// An hour in milliseconds: a timer that sends once while a test runs.
const HOUR: &str = "3600000";
/// A DBC file with a mistake in its line 5.
const DBC: &str = r#"VERSION ""
BU_: Ecu Dash
BO_ 256 Engine: 8 Ecu
 SG_ Speed : 0|16@1+ (0.25,0) [0|16000] "rpm" Dash
 SG_ Broken : 0|x@1+ (1,0) [0|0] "" Dash
 SG_ Coolant : 16|8@1+ (1,-40) [-40|215] "degC" Dash
"#;

/// The panel of `can[0]` of the adapter, connected.
struct Bench {
    device: Arc<FakeCanBus>,
    commands: Commands,
    runtime: Runtime,
    h: Harness<'static, CanPanel>,
    root: tempfile::TempDir,
}

/// What the person picks in every dialog for a file.
struct Hand(PathBuf);

impl Picker for Hand {
    fn pick(&self) -> Picked {
        Box::pin(ready(Ok(Some(self.0.clone()))))
    }
}

impl Bench {
    fn new() -> Self {
        Self::of(FakeCanBus::new())
    }

    /// The bench of the adapter `device`.
    fn of(device: FakeCanBus) -> Self {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new(PERSON, Grants::default(), clock.now()).expect("the person joins");
        let root = tempfile::tempdir().expect("a scratch folder");
        let folders = sw_paths::Folders::under(root.path().to_owned());
        let commands = Commands::on_files(Arc::new(actors), clock, Arc::new(Threads), folders, [1; 16], Limits::default())
            .expect("an untitled project");
        let (hub, device) = (FakeHub::new(), Arc::new(device));
        hub.plug("canable", "0A1B", device.clone());
        commands.use_hub(Arc::new(hub));
        block_on(commands.caller().hub().connect(&CallContext::local(), role())).expect("found");
        let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let panel = panel(&commands, &runtime);
        let frame = |panel: &mut CanPanel, ui: &mut egui::Ui| {
            panel.logic(ui.ctx());
            panel.ui(ui);
        };
        let mut h = sw_ui_testkit::settled(vec2(900.0, 900.0), manual, frame, panel);
        h.run_steps(6);
        let mut bench = Self { device, commands, runtime, h, root };
        bench.until_says("Active");
        bench
    }

    /// Runs frames until `done`; `what` names the wait in the panic.
    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        for _ in 0..STEPS_MAX {
            if done(self) {
                return;
            }
            self.h.step();
        }
        panic!("not within {STEPS_MAX} frames: {what}");
    }

    fn has(&self, label: &str) -> bool {
        self.h.query_by_label(label).is_some()
    }

    /// Whether the control `label` is there and can be used.
    fn is_on(&self, label: &str) -> bool {
        self.h.query_by_label(label).is_some_and(|control| !control.accesskit_node().is_disabled())
    }

    /// Runs frames until the control `label` can be used, then clicks it.
    fn click_once_on(&mut self, label: &str) {
        self.until(label, |bench| bench.is_on(label));
        self.click(label);
    }

    /// Opens or closes the fold whose header begins with `header`.
    fn toggle(&mut self, header: &str) {
        self.h.get_by_label_contains(header).scroll_to_me();
        self.h.run_steps(4);
        self.h.get_by_label_contains(header).click();
        self.h.run_steps(30);
    }

    /// Types `text` in place of what `field` holds.
    fn retype(&mut self, field: &str, text: &str) {
        self.h.get_by_label(field).focus();
        self.h.run_steps(2);
        self.h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        self.h.run_steps(2);
        self.h.get_by_label(field).type_text(text);
        self.h.run_steps(2);
    }

    /// The timers of the session, asked past the panel.
    fn sending(&self) -> Vec<CanTimerOwned> {
        let api = self.commands.caller();
        let listed = block_on(async { api.session().can().sending(&CallContext::local()).await });
        listed.expect("listed").into_inner()
    }

    /// Starts `frame` on a timer of an hour, past the panel.
    fn start(&self, frame: FrameOwned) {
        let api = self.commands.caller();
        let bus = SourceRefOwned {
            role: role(),
            path: MaxLen::new("can[0]".to_owned()).expect("short"),
        };
        let every = Millis::new(3_600_000);
        block_on(async { api.session().can().send_every(&CallContext::local(), bus, frame, every).await }).expect("it starts");
    }

    /// Types the frame 0x123 with the bytes 01 a0, and an hour between two of them.
    fn type_frame(&mut self) {
        self.type_in("Identifier", "123");
        self.type_in("Data", "01 a0");
        self.retype("Time between sends", HOUR);
    }

    /// The bus's file as it lies in the project; an empty one before it was written.
    fn file(&self) -> BusFile {
        let api = self.commands.caller();
        let at = DataRefOwned { place: DataPlaceOwned::Project, path: file_path() };
        let part = PartWanted::BytesFrom(Bytes::new(0));
        let Ok(part) = block_on(async { api.data().read_file(&CallContext::local(), at, part).await }) else {
            return BusFile::default();
        };
        let bytes = match part.content {
            PartContentOwned::Bytes(bytes) => bytes.into_inner(),
            PartContentOwned::Text(text) => text.into_inner().into_bytes(),
            other => panic!("a form nobody knows: {other:?}"),
        };
        BusFile::parse(&String::from_utf8(bytes).expect("a text")).expect("a file of a bus")
    }

    /// Writes `file` as the bus's file, as another window or an agent does.
    fn put(&self, file: &BusFile) {
        let text = file.text().expect("it writes").into_bytes();
        let part = NewPartOwned {
            path: file_path(),
            at: Bytes::new(0),
            whole: Some(Bytes::new(text.len() as u64)),
            content: PartContentOwned::Bytes(MaxLen::new(text).expect("short")),
            is_last: true,
            replace: true,
        };
        let api = self.commands.caller();
        block_on(async { api.data().put_file(&CallContext::local(), part).await }).expect("it is put");
    }

    /// The names and identifiers of the frames in the bus's file.
    fn saved(&self) -> Vec<(String, String)> {
        self.file().frames.into_iter().map(|frame| (frame.name, frame.id)).collect()
    }

    /// Runs frames until a label holds `text`.
    fn until_says(&mut self, text: &str) {
        for _ in 0..STEPS_MAX {
            if self.h.query_all_by_label_contains(text).next().is_some() {
                return;
            }
            self.h.step();
        }
        panic!("nothing says {text:?} within {STEPS_MAX} frames");
    }

    /// Compares the window with the picture `name`: no field blinks and nothing is under the pointer.
    fn picture(&mut self, name: &str) {
        self.h.key_press(Key::Escape);
        self.h.remove_cursor();
        self.h.run_steps(30);
        self.h.snapshot_options(name, &sw_ui_testkit::snapshot_options());
    }

    fn type_in(&mut self, field: &str, text: &str) {
        self.h.get_by_label(field).focus();
        self.h.run_steps(2);
        self.h.get_by_label(field).type_text(text);
        self.h.run_steps(2);
    }

    fn click(&mut self, label: &str) {
        self.h.get_by_label(label).scroll_to_me();
        self.h.run_steps(4);
        self.h.get_by_label(label).click();
        self.h.run_steps(6);
    }
}

/// The panel of `can[0]` over `commands`.
fn panel(commands: &Commands, runtime: &Runtime) -> CanPanel {
    let api = commands.caller().promises(runtime.clone());
    CanPanel::new(api, ROLE.to_owned(), "can[0]".to_owned(), Shown::default())
}

/// What the line of a timer says that the panel started.
fn here() -> String {
    format!("by {PERSON}, here")
}

fn role() -> RoleOwned {
    RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short"))
}

fn file_path() -> DataPathOwned {
    DataPathOwned(MaxLen::new(BusFile::path(ROLE, "can[0]")).expect("short"))
}

fn saved(name: &str, id: &str) -> SavedFrame {
    SavedFrame {
        name: name.to_owned(),
        id: id.to_owned(),
        data: "01".to_owned(),
        every: None,
    }
}

/// A frame of the identifier `id` with one byte.
fn frame(id: u16) -> FrameOwned {
    sw_can::data_frame(CanId::standard(id).expect("11 bits"), &[1]).expect("a frame")
}

#[test]
fn frames_show_by_identifier_and_as_they_came() {
    let mut bench = Bench::new();
    let bus = &bench.device.buses()[0];
    let id = CanId::standard(0x123).expect("11 bits");
    bus.receive(Second::milli(10_u16), sw_can::data_frame(id, &[1, 2]).expect("a frame"));
    bus.lose(Count::new(4));
    bus.receive(Second::milli(20_u16), sw_can::data_frame(id, &[1, 3]).expect("a frame"));
    bus.receive(Second::milli(30_u16), sw_can::data_frame(id, &[1, 4]).expect("a frame"));
    bench.until_says("01 04");
    bench.until_says("10.0 ms");
    bench.until_says("4 lost");
    bench.h.state_mut().name_by(Some(sw_dbc::parse(b"BO_ 291 Engine: 8 Ecu\n")));
    bench.until_says("Engine");
    bench.click("As they came");
    bench.until_says("4 frames lost here");
    bench.until_says("0.020000  0x123");
}

#[test]
fn a_typed_frame_is_sent_and_a_wrong_one_cannot_be() {
    let mut bench = Bench::new();
    bench.type_in("Identifier", "900");
    assert!(bench.h.get_by_label("Send").accesskit_node().is_disabled(), "900 is no 11-bit identifier");
    bench.click("29-bit");
    bench.type_in("Data", "01 a0 ff");
    bench.click("Send");
    bench.until_says("Sent");
    let sent = bench.device.buses()[0].sent();
    let sent: Vec<_> = sent.iter().map(|sent| (sent.frame.id, sent.frame.data.as_slice())).collect();
    assert_eq!(sent, [(CanId::extended(0x900).expect("29 bits"), &[1, 0xA0, 0xFF][..])]);
    assert_eq!(bench.device.buses()[0].changes_asked(), 0, "the bus is left as it is");
}

#[test]
fn a_frame_on_a_timer_is_listed_until_it_is_stopped() {
    let mut bench = Bench::new();
    bench.type_frame();
    bench.click_once_on("Send every");
    bench.until_says("1 sent");
    bench.until_says("every 1 h");
    bench.until_says(&here());
    let bus = &bench.device.buses()[0];
    assert_eq!((bus.sent().len(), bus.changes_asked()), (1, 0), "sent at once, and the bus is left as it is");
    bench.click_once_on("Stop timer 1");
    bench.until("the timer is gone", |bench| bench.has("On a timer (0)"));
    assert!(bench.sending().is_empty());
}

#[test]
fn a_timer_that_is_refused_is_not_in_the_list() {
    let mut bench = Bench::new();
    for _ in 0..CAN_TIMERS_MAX {
        bench.start(frame(0x55));
    }
    bench.until_says("28 more on a timer");
    assert!(
        bench.h.query_all_by_label_contains(&here()).next().is_none(),
        "another part of the app started them"
    );
    bench.type_frame();
    bench.click_once_on("Send every");
    bench.until_says("Not on a timer:");
    bench.h.run_steps(120);
    bench.until_says("28 more on a timer");
    assert_eq!(bench.sending().len(), CAN_TIMERS_MAX);
    assert!(!bench.h.state_mut().close_asked(), "it started none, so nothing ends with it");
}

#[test]
fn closing_says_what_stops_and_stops_only_that() {
    let mut bench = Bench::new();
    bench.start(frame(0x55));
    assert!(!bench.h.state_mut().close_asked(), "what others send goes on without the panel");
    bench.type_frame();
    bench.click_once_on("Send every");
    bench.until_says(&here());
    assert!(bench.h.state_mut().close_asked(), "it asks first");
    bench.until_says("Closing this panel stops the frame it sends on a timer.");
    bench.click("Keep open");
    assert_eq!(bench.sending().len(), 2, "nothing stopped");
    assert!(!bench.h.state_mut().may_close(), "the person keeps it");
    assert!(bench.h.state_mut().close_asked(), "it asks again");
    bench.h.run_steps(2);
    bench.click("Stop and close");
    bench.until("the timers are stopped", |bench| bench.sending().len() == 1);
    for _ in 0..STEPS_MAX {
        if bench.h.state_mut().may_close() {
            assert_eq!(bench.sending()[0].frame, frame(0x55), "the other one goes on");
            return;
        }
        bench.h.step();
    }
    panic!("the panel never lets itself be closed");
}

#[test]
fn a_panel_that_goes_unasked_stops_its_timers_too() {
    let mut bench = Bench::new();
    bench.start(frame(0x55));
    bench.type_frame();
    bench.click_once_on("Send every");
    bench.until_says(&here());
    let other = panel(&bench.commands, &bench.runtime);
    drop(std::mem::replace(bench.h.state_mut(), other));
    bench.until("its timer is stopped", |bench| bench.sending().len() == 1);
    assert_eq!(bench.sending()[0].frame, frame(0x55), "the other one goes on");
}

#[test]
fn a_frame_is_saved_named_sent_removed_and_put_back() {
    let mut bench = Bench::new();
    bench.type_frame();
    bench.click_once_on("Save this frame");
    bench.until("the frame is in the file", |bench| bench.saved().len() == 1);
    let kept = bench.file().frames.remove(0);
    assert_eq!((kept.id.as_str(), kept.data.as_str(), kept.every), ("0x123", "01 A0", Some(Millis::new(3_600_000))));
    bench.toggle("Saved frames (1)");
    bench.type_in("Name of saved 1", "wake up");
    bench.h.key_press(Key::Enter);
    bench.until("the name is in the file", |bench| bench.saved().first().is_some_and(|(name, _)| name == "wake up"));
    bench.click_once_on("Send saved 1");
    bench.until("the frame is on the bus", |bench| bench.device.buses()[0].sent().len() == 1);
    assert_eq!(bench.device.buses()[0].sent()[0].frame.data.as_slice(), [1, 0xA0]);
    bench.click_once_on("Remove saved 1");
    bench.until("the frame is out of the file", |bench| bench.saved().is_empty());
    bench.click_once_on("Undo remove");
    bench.until("the frame is back", |bench| bench.saved() == [("wake up".to_owned(), "0x123".to_owned())]);
    assert_eq!(bench.device.buses()[0].changes_asked(), 0, "the bus is left as it is");
}

#[test]
fn a_change_of_the_file_by_another_writer_shows_and_is_kept() {
    let mut bench = Bench::new();
    bench.put(&BusFile {
        dbc: Some("files/can/gone.dbc".to_owned()),
        frames: vec![saved("reset", "0x7FF"), saved("wake", "0x18FF0001")],
        ..BusFile::default()
    });
    bench.until_says("Saved frames (2)");
    bench.toggle("Saved frames (2)");
    bench.until_says("Saved 2: 0x18FF0001");
    bench.put(&BusFile {
        dbc: Some("files/can/gone.dbc".to_owned()),
        frames: vec![saved("new", "0x001"), saved("reset", "0x7FF"), saved("wake", "0x18FF0001")],
        ..BusFile::default()
    });
    bench.until_says("Saved 3: 0x18FF0001");
    bench.click_once_on("Remove saved 3");
    bench.until("the frame is out of the file", |bench| bench.saved().len() == 2);
    let left = bench.saved();
    let left: Vec<_> = left.iter().map(|(_, id)| id.as_str()).collect();
    assert_eq!(left, ["0x001", "0x7FF"], "the frame of the other writer stays");
    assert_eq!(bench.file().dbc.as_deref(), Some("files/can/gone.dbc"));
}

#[test]
fn a_dbc_file_brought_in_names_the_signals_and_tells_its_mistakes() {
    let mut bench = Bench::new();
    let on_disk = bench.root.path().join("engine.dbc");
    std::fs::write(&on_disk, DBC).expect("written");
    sw_can_ui::use_picker(&bench.h.ctx, Arc::new(Hand(on_disk.clone())));
    bench.device.buses()[0].receive(Second::milli(10_u16), frame(256));
    bench.until_says("0x100");
    bench.toggle("Signals of a DBC file");
    bench.click_once_on("Bring in a file\u{2026}");
    bench.until_says("line 5: ");
    bench.until("the file names the signals", |bench| bench.has("Engine.Coolant"));
    assert_eq!(bench.file().dbc.as_deref(), Some("files/can/engine.dbc"));
    bench.click_once_on("Engine.Speed");
    bench.until("the tick is in the file", |bench| bench.file().lanes == ["Engine.Speed"]);
    // this program links no decoder of DBC files, so the session refuses, and the panel has to say so
    bench.click_once_on("Show on the timeline");
    bench.until_says("Not on the timeline:");

    std::fs::write(&on_disk, DBC.replace("Coolant", "Oil")).expect("written");
    bench.click_once_on("Bring in a file\u{2026}");
    bench.until_says("says something else");
    assert!(bench.has("Engine.Coolant"), "nothing is replaced before the person says so");
    bench.click("Replace it");
    bench.until("the new file names the signals", |bench| bench.has("Engine.Oil") && !bench.has("Engine.Coolant"));
}

#[test]
fn the_state_of_the_bus_shows_and_nothing_changes_it() {
    let mut bench = Bench::new();
    bench.until_says("errors: sending 0, receiving 0");
    bench.until_says("The device does not tell its bit rate");
    bench.device.buses()[0].set_status(Status {
        state: ErrorState::BusOff,
        tec: 255,
        rec: 12,
        last_error: Some(ProtocolError::Ack),
        last_data_error: None,
    });
    bench.until_says("Bus off");
    bench.until_says("errors: sending 255, receiving 12");
    assert_eq!(bench.device.buses()[0].changes_asked(), 0, "the panel only reads");
}

#[test]
fn the_state_of_a_device_that_tells_no_changes_is_read() {
    let mut bench = Bench::of(FakeCanBus::with_status(false));
    bench.until_says("errors: sending 0, receiving 0");
}

#[test]
fn the_whole_panel_in_a_picture() {
    let mut bench = Bench::new();
    let on_disk = bench.root.path().join("engine.dbc");
    std::fs::write(&on_disk, DBC).expect("written");
    sw_can_ui::use_picker(&bench.h.ctx, Arc::new(Hand(on_disk)));
    bench.put(&BusFile {
        frames: vec![saved("reset", "0x7FF"), saved("wake", "0x18FF0001")],
        ..BusFile::default()
    });
    bench.until_says("Saved frames (2)");
    bench.type_frame();
    bench.click_once_on("Send every");
    bench.until_says("1 sent");
    bench.toggle("Saved frames (2)");
    bench.toggle("Signals of a DBC file");
    bench.click_once_on("Bring in a file\u{2026}");
    bench.until("the file names the signals", |bench| bench.is_on("Engine.Speed"));
    bench.click_once_on("Engine.Speed");
    bench.until("the tick is in the file", |bench| bench.file().lanes == ["Engine.Speed"]);
    for (at, id) in [(10_u16, 256), (20, 0x55), (30, 256)] {
        bench.device.buses()[0].receive(Second::milli(at), frame(id));
    }
    bench.until_says("20.0 ms");
    bench.picture("panel_open");
    bench.toggle("Signals of a DBC file (1 ticked)");
    bench.toggle("Saved frames (2)");
    let frames = bench.h.get_by_label("Fold of 0x100").rect().top();
    assert!(frames < 360.0, "the frames begin in the upper part of the 900 points: {frames}");
    bench.picture("panel");
}

#[test]
fn the_sections_open_as_the_layout_keeps_them() {
    let mut bench = Bench::new();
    let is_open = |bench: &Bench, text: &str| bench.h.query_by_label_contains(text).is_some();
    let (saved, timers) = ("No frame is saved", "No frame is on a timer");
    assert!(!is_open(&bench, saved) && !is_open(&bench, timers), "closed at first");
    bench.toggle("Saved frames (0)");
    assert!(is_open(&bench, saved));
    let kept = bench.h.state().sections();
    assert_eq!(kept, Sections { saved: true, ..Sections::default() });

    // the window remembers the folds too, and the layout wins
    let other = panel(&bench.commands, &bench.runtime);
    drop(std::mem::replace(bench.h.state_mut(), other));
    bench.until("the section is closed", |bench| !is_open(bench, saved));
    let again = panel(&bench.commands, &bench.runtime).with_sections(kept);
    drop(std::mem::replace(bench.h.state_mut(), again));
    bench.until("the section is open", |bench| is_open(bench, saved));
}

#[test]
fn the_timers_are_open_while_one_runs_until_the_person_folds_them() {
    let mut bench = Bench::new();
    bench.start(frame(0x55));
    bench.until("the timer is in sight", |bench| bench.has("Stop timer 1"));
    assert_eq!(bench.h.state().sections().timers, None, "nobody chose");
    bench.toggle("On a timer (1)");
    assert!(!bench.has("Stop timer 1"), "the same click folds them");
    assert_eq!(bench.h.state().sections().timers, Some(false));
    bench.start(frame(0x56));
    bench.until("the head counts the other", |bench| bench.has("On a timer (2)"));
    assert!(!bench.has("Stop timer 1"), "they stay folded");
}
