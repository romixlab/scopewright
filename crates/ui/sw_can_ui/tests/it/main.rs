//! The CAN panel, headless through `egui_kittest`, over the real command API behind its gate and the fake adapter in a hub
//! in memory: the frames of the bus show in the table, and the person sends one by typing and clicking.

mod table;

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_actors::{Actors, Settings as Grants};
use sw_api::sw_api_types::RoleOwned;
use sw_can_ui::{CanPanel, Shown};
use sw_commands::Commands;
use sw_devices::FakeHub;
use sw_fake_can_bus::FakeCanBus;
use sw_session_host::{Clock as _, SystemClock, Threads};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_can_bus::CanId;
use ww_si::{Count, Second};

/// The role the fake hub names the first device by.
const ROLE: &str = "canable0";
/// Most frames a test waits for a condition: far more than a request through the session's threads takes.
const STEPS_MAX: usize = 10_000;

/// The panel of `can[0]` of the adapter, connected.
struct Bench {
    device: Arc<FakeCanBus>,
    h: Harness<'static, CanPanel>,
    _root: tempfile::TempDir,
}

impl Bench {
    fn new() -> Self {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Grants::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [1; 16]);
        let root = tempfile::tempdir().expect("a scratch folder");
        commands.use_folders(sw_paths::Folders::under(root.path().to_owned()));
        let (hub, device) = (FakeHub::new(), Arc::new(FakeCanBus::new()));
        hub.plug("canable", "0A1B", device.clone());
        commands.use_hub(Arc::new(hub));
        let role = RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short"));
        block_on(commands.caller().hub().connect(&CallContext::local(), role)).expect("found");
        let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let api = commands.caller().promises(runtime);
        let panel = CanPanel::new(api, ROLE.to_owned(), "can[0]".to_owned(), Shown::default());
        let frame = |panel: &mut CanPanel, ui: &mut egui::Ui| {
            panel.logic(ui.ctx());
            panel.ui(ui);
        };
        let mut h = sw_ui_testkit::settled(vec2(900.0, 240.0), manual, frame, panel);
        h.run_steps(6);
        Self { device, h, _root: root }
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

    fn type_in(&mut self, field: &str, text: &str) {
        self.h.get_by_label(field).focus();
        self.h.run_steps(2);
        self.h.get_by_label(field).type_text(text);
        self.h.run_steps(2);
    }

    fn click(&mut self, label: &str) {
        self.h.get_by_label(label).click();
        self.h.run_steps(6);
    }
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
