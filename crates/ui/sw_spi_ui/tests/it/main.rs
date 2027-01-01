//! The SPI panel, headless through `egui_kittest`, over the real command API behind its gate and the fake probe in memory: the
//! person sends bytes, watches the bus and sets it up by typing and clicking.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG under `tests/snapshots/`.

use egui::{Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::future::pending;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use sw_actors::{Actors, Settings as Grants};
use sw_api::sw_api_types::SessionTime;
use sw_capture::Tick;
use sw_commands::{Commands, Limits};
use sw_fake_logic::{FakeProbe, FakeSpi};
use sw_paths::Folders;
use sw_session_host::{Clock, SystemClock, Threads};
use sw_spi_ui::SpiPanel;
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_si::{Nanos, Second};
use ww_spi::SpiFrameOwned;

/// The role of the probe.
const ROLE: &str = "la0";
/// Most frames a test waits for a condition: far more than a request through the session's threads takes.
const STEPS_MAX: usize = 10_000;

/// A clock whose session time stands still from five seconds on, so that a picture shows the same times each run. A test moves it
/// by hand: what comes within a moment of the last news waits for that moment to pass.
#[derive(Clone)]
struct Still(Arc<AtomicI64>);

impl Still {
    fn new() -> Self {
        Self(Arc::new(AtomicI64::new(5_000_000_000)))
    }

    /// A second passes.
    fn pass(&self) {
        self.0.fetch_add(1_000_000_000, Ordering::SeqCst);
    }
}

impl Clock for Still {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(self.0.load(Ordering::SeqCst)))
    }

    fn wall_zero(&self) -> Tick {
        SystemClock::new().wall_zero()
    }

    fn sleep_until(&self, _at: SessionTime) -> BoxFuture<'static, ()> {
        Box::pin(pending())
    }
}

/// The panel of `spi[0]` of the probe, reached.
struct Bench {
    probe: Arc<FakeProbe>,
    h: Harness<'static, SpiPanel>,
    _root: tempfile::TempDir,
}

impl Bench {
    fn new() -> Self {
        Self::of(SystemClock::new())
    }

    /// [Self::new], its session on `clock`.
    fn of(clock: impl Clock + 'static) -> Self {
        let mut bench = Self::opened(clock, "spi[0]");
        bench.until_says("The bus does not tell how it is set up");
        bench
    }

    /// The panel of `bus`, as it opens.
    fn opened(clock: impl Clock + 'static, bus: &str) -> Self {
        let clock = Arc::new(clock);
        let actors = Actors::new("ada", Grants::default(), clock.now()).expect("the person joins");
        let root = tempfile::tempdir().expect("a scratch folder");
        let folders = Folders::under(root.path().to_owned());
        let commands = Commands::on_files(Arc::new(actors), clock, Arc::new(Threads), folders, [1; 16], Limits::default())
            .expect("an untitled project");
        let probe = Arc::new(FakeProbe::new());
        commands.mount(ROLE, probe.clone()).expect("a role");
        let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let api = commands.caller().promises(runtime);
        let panel = SpiPanel::new(api, commands, ROLE.to_owned(), bus.to_owned());
        let frame = |panel: &mut SpiPanel, ui: &mut egui::Ui| {
            panel.logic(ui.ctx());
            panel.ui(ui);
        };
        let h = sw_ui_testkit::settled(vec2(900.0, 500.0), manual, frame, panel);
        Self { probe, h, _root: root }
    }

    fn bus(&self) -> &FakeSpi {
        &self.probe.buses()[0]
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

    fn says(&self, text: &str) -> bool {
        self.h.query_all_by_label_contains(text).next().is_some()
    }

    fn until_says(&mut self, text: &str) {
        self.until(text, |bench| bench.says(text));
    }

    /// Whether the control `label` can be used.
    fn is_on(&self, label: &str) -> bool {
        !self.h.get_by_label(label).accesskit_node().is_disabled()
    }

    /// Clicks the control `label` once it can be used.
    fn click(&mut self, label: &str) {
        self.until(label, |bench| bench.is_on(label));
        self.h.get_by_label(label).click();
        self.h.run_steps(4);
    }

    /// Types `text` in place of the bytes to send.
    fn type_bytes(&mut self, text: &str) {
        self.h.get_by_label("Bytes to send").focus();
        self.h.run_steps(2);
        self.h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        self.h.run_steps(2);
        self.h.get_by_label("Bytes to send").type_text(text);
        self.h.run_steps(2);
    }

    /// Sends `text`, which is `bytes`, and waits until the bus has it and the panel its answer.
    fn send(&mut self, text: &str, bytes: &[u8]) {
        self.type_bytes(text);
        self.click("Send");
        self.until("the bytes are on the bus", |bench| bench.bus().sent().last().is_some_and(|sent| sent == bytes));
        self.until_says("came back");
    }

    /// The monitor of the bus sees `out` and `back` at `at`.
    fn see(&self, at: Second, end: Second, (out, back): (&[u8], &[u8])) {
        let frame = SpiFrameOwned {
            end,
            truncated: false,
            mosi: MaxLen::new(out.to_vec()).expect("short"),
            miso: MaxLen::new(back.to_vec()).expect("short"),
        };
        self.bus().see(at, &frame);
    }
}

#[test]
fn opening_the_panel_changes_nothing_on_the_device() {
    let mut bench = Bench::new();
    bench.until_says("No transfer yet");
    bench.h.run_steps(60);
    assert_eq!(bench.bus().changes_asked(), 0, "the bus is left as it is");
    assert!(bench.bus().sent().is_empty(), "nothing is sent");
    assert!(bench.is_on("Watch"), "the bus has a monitor");
    assert!(!bench.is_on("Stop"), "nothing is watched");
}

#[test]
fn typed_bytes_are_sent_and_the_answer_stands_beside_them() {
    let mut bench = Bench::new();
    bench.bus().answer(&[0xFF, 0xEF, 0x40]);
    assert!(!bench.is_on("Send"), "nothing is typed");
    bench.type_bytes("9F0");
    assert!(!bench.is_on("Send"), "half a byte is missing");
    bench.send("9F 00 00", &[0x9F, 0, 0]);
    bench.until_says("sent 9F 00 00, came back FF EF 40");
    assert_eq!(bench.bus().sent().len(), 1, "sent once");
    assert_eq!(bench.bus().changes_asked(), 0, "a transfer changes no configuration");
}

#[test]
fn a_transfer_sent_from_here_stands_in_the_list() {
    let mut bench = Bench::new();
    bench.bus().answer(&[0xFF, 0xEF]);
    bench.send("9F 00", &[0x9F, 0]);
    bench.until("it is listed", |bench| bench.h.state().listed() == 1);
    bench.until("both sides show", |bench| {
        bench.h.query_by_label("9F 00").is_some() && bench.h.query_by_label("FF EF").is_some()
    });
    assert!(bench.h.query_by_label("sent").is_some(), "it says where it comes from");
}

#[test]
fn a_watched_bus_shows_what_others_send_until_it_is_stopped() {
    let mut bench = Bench::new();
    bench.click("Watch");
    bench.until_says("Watching");
    assert!(!bench.is_on("Watch"), "it is watched already");
    assert!(!bench.is_on("Set up the bus"), "a watched bus is not set up");
    bench.see(Second::milli(10_u16), Second::milli(11_u16), (&[0x03, 0x10], &[0xFF, 0xAB]));
    bench.until("both sides show", |bench| {
        bench.h.query_by_label("03 10").is_some() && bench.h.query_by_label("FF AB").is_some()
    });
    assert!(bench.h.query_by_label("watched").is_some(), "it says where it comes from");
    bench.click("Stop");
    bench.until("the watch ended", |bench| bench.h.query_by_label("Watching").is_none());
    assert_eq!(bench.h.state().listed(), 1, "what was recorded stays");
    assert!(bench.is_on("Watch"));
    assert_eq!(bench.bus().changes_asked(), 0, "a watch changes no configuration");
}

#[test]
fn only_its_own_button_changes_the_configuration() {
    let mut bench = Bench::new();
    bench.click("Mode 3");
    bench.click("LSB first");
    bench.click("CS by hand");
    bench.h.run_steps(60);
    assert_eq!(bench.bus().changes_asked(), 0, "choosing changes nothing");
    bench.click("Set up the bus");
    // the fake counts the attempt and refuses it
    bench.until_says("Not set up:");
    assert_eq!(bench.bus().changes_asked(), 1);
    assert!(bench.says("The bus does not tell how it is set up"), "a refused change is not shown as set");
}

#[test]
fn a_path_without_a_bus_says_so_and_offers_nothing() {
    let mut bench = Bench::opened(SystemClock::new(), "logic");
    bench.until_says("la0 logic cannot be reached");
    bench.type_bytes("9F");
    for control in ["Send", "Watch", "Set up the bus"] {
        assert!(!bench.is_on(control), "{control} needs a bus");
    }
}

#[test]
fn the_panel_in_a_picture() {
    let clock = Still::new();
    let mut bench = Bench::of(clock.clone());
    bench.bus().answer(&[0xFF, 0xEF, 0x40, 0x18]);
    bench.send("9F 00 00 00", &[0x9F, 0, 0, 0]);
    bench.until("it is listed", |bench| bench.h.state().listed() == 1);
    clock.pass();
    bench.send("05 00", &[0x05, 0]);
    bench.until("both are listed", |bench| bench.h.state().listed() == 2);
    bench.until_says("sent 05 00");
    bench.h.key_press(Key::Escape);
    bench.h.remove_cursor();
    bench.h.run_steps(30);
    bench.h.snapshot_options("panel", &sw_ui_testkit::snapshot_options());
}
