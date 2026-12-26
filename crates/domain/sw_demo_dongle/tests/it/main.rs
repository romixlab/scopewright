//! The demo's dongle, read and driven by path as any device is.

use futures_lite::StreamExt as _;
use futures_lite::future::block_on;
use portwright_api::{GuardTrip, MeterReading, MeterTotals, PdRecordOwned, PdSource, PdState, VbusMode, VbusState};
use portwright_api::{InputEvent, PdSourceError, PowerError};
use std::sync::Arc;
use sw_demo_dongle::mock::MockState;
use sw_demo_dongle::{Backlog, DemoPortwright, Mount, PRODUCT};
use sw_devices::{DemoDevice, DemoMaker};
use sw_tree::Path;
use wire_weaver::CallContext;
use wire_weaver::by_path::{PathAnswer, PathOp, decode, encode};
use wire_weaver::call::ItemStream;
use wire_weaver::prelude::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};
use wire_weaver::stream::Positioned;
use ww_dfu::{BootTarget, NodeInfoOwned};
use ww_gpio::IoPinEvent;
use ww_log::DefmtFramesOwned;
use ww_si::{Ampere, Millis, Second, Volt, Watt};

/// The demo's dongle at its start.
struct Demo(Arc<dyn DemoDevice>);

impl Demo {
    fn start() -> Self {
        Self(block_on(DemoPortwright.start()).expect("the demo's dongle starts"))
    }

    /// `ms` pass in steps of `step`.
    fn pass(&self, ms: u32, step: u32) {
        for _ in 0..ms / step {
            block_on(self.0.advance(Millis::new(step))).expect("the dongle runs");
        }
    }

    fn ask(&self, path: &str, op: PathOp) -> PathAnswer {
        let api = self.0.api();
        let wire = Path::parse(path, &api.api().expect("a model")).expect("a path of the API").wire();
        block_on(api.request(&CallContext::local(), &wire, op)).expect(path)
    }

    fn read<T: DeserializeShrinkWrapOwned>(&self, path: &str) -> T {
        decode(&self.ask(path, PathOp::Read).into_bytes().expect("bytes")).expect(path)
    }

    fn call<T: DeserializeShrinkWrapOwned>(&self, path: &str, args: &impl SerializeShrinkWrapOwned) -> T {
        let args = encode(args).expect("arguments");
        decode(&self.ask(path, PathOp::Call(args)).into_bytes().expect("bytes")).expect(path)
    }

    /// Writes `value`; what the property answers.
    fn write<E: DeserializeShrinkWrapOwned>(&self, path: &str, value: &impl SerializeShrinkWrapOwned) -> Result<(), E> {
        let answer = self.ask(path, PathOp::Write(encode(value).expect("a value")));
        match answer {
            PathAnswer::Bytes(bytes) if bytes.is_empty() => Ok(()),
            answer => decode(&answer.into_bytes().expect("bytes")).expect(path),
        }
    }

    fn open(&self, path: &str, args: Vec<u8>) -> ItemStream<Positioned<Vec<u8>>> {
        self.ask(path, PathOp::Open(args)).into_positioned().expect("a stream with positions")
    }

    fn current(&self) -> f64 {
        self.read::<MeterReading>("meter.reading").current.to_f64()
    }
}

/// The items `stream` holds now, each with the device's time.
fn sent<T: DeserializeShrinkWrapOwned>(stream: &mut ItemStream<Positioned<Vec<u8>>>) -> Vec<(Option<Second>, T)> {
    let mut items = Vec::new();
    // what was fed is there at once; nothing more comes while the clock stands
    while let Some(Some(item)) = block_on(futures_lite::future::poll_once(stream.next())) {
        if let Positioned::Item { t, value, .. } = item.expect("an item, not an error") {
            items.push((t, decode(&value).expect("an item of the stream's type")));
        }
    }
    items
}

#[test]
fn it_says_it_is_a_demo() {
    let demo = Demo::start();
    let found = demo.0.found();
    assert_eq!((found.product.as_str(), found.serial.as_str()), (PRODUCT, "DEMO"));
    assert_eq!(demo.read::<String>("device.label.name"), "Demo, no hardware");
    assert!(found.location.is_some_and(|location| location.contains("no hardware")));
}

#[test]
fn it_takes_no_firmware_and_does_not_say_it_did() {
    let demo = Demo::start();
    let node: NodeInfoOwned = demo.call("device.dfu.node.node", &());
    assert!(!node.offers.boot_control, "no updater to restart into");
    let into = demo.call::<Result<(), ww_dfu::Error>>("device.boot.reboot", &BootTarget::Updater);
    assert_eq!(into, Err(ww_dfu::Error::Unsupported));
    assert_eq!(demo.call::<Result<(), ww_dfu::Error>>("device.boot.reboot", &BootTarget::App), Ok(()));
}

#[test]
fn a_phone_charges_over_usb_pd() {
    let demo = Demo::start();
    demo.pass(5_000, 50);
    assert!(matches!(demo.read("plug.pd.state"), PdState::Contract { .. }));
    let first = demo.current();
    assert!((1.0..3.0).contains(&first), "{first} A");
    demo.pass(500, 50);
    assert!((demo.current() - first).abs() > 0.001, "the current moves");
}

#[test]
fn the_phone_is_put_back_now_and_then() {
    let demo = Demo::start();
    let mut log = demo.open("pd_log", Vec::new());
    demo.pass(5_000, 50);
    let at_start = sent::<PdRecordOwned>(&mut log).len();
    demo.pass(45_000, 50);
    assert!(at_start > 0 && !sent::<PdRecordOwned>(&mut log).is_empty(), "each contract is in the log");
    assert!(matches!(demo.read("plug.pd.state"), PdState::Contract { .. }));
}

#[test]
fn an_offer_taken_back_stays_back() {
    let demo = Demo::start();
    demo.pass(1_000, 50);
    demo.write::<PdSourceError>("plug.pd.source", &PdSource::Off).expect("the offer ends");
    demo.pass(50_000, 100);
    assert!(matches!(demo.read("plug.pd.source"), PdSource::Off));
    assert_eq!(demo.read::<VbusState>("plug.vbus"), VbusState::Off);
}

#[test]
fn the_button_the_pin_and_the_log_live() {
    let demo = Demo::start();
    let mut button = demo.open("inputs.events", Vec::new());
    let mut edges = demo.open("gpio[1].pin[3].event", Vec::new());
    let mut log = demo.open("device.log.frames", Vec::new());
    demo.pass(10_000, 50);
    let button = sent::<InputEvent>(&mut button);
    assert!(matches!(button[..], [(_, InputEvent::Pressed), (_, InputEvent::Released { .. }), ..]), "{button:?}");
    let edges = sent::<IoPinEvent>(&mut edges);
    let first: Vec<IoPinEvent> = edges.into_iter().map(|(_, edge)| edge).take(2).collect();
    assert_eq!(first, [IoPinEvent::RisingEdge, IoPinEvent::FallingEdge]);
    assert!(sent::<DefmtFramesOwned>(&mut log).len() > 2);
}

#[test]
fn the_same_start_gives_the_same_run() {
    let run = |step| {
        let demo = Demo::start();
        let mut edges = demo.open("gpio[1].pin[3].event", Vec::new());
        demo.pass(50_000, step);
        let totals: MeterTotals = demo.read("meter.totals");
        (demo.read::<MeterReading>("meter.reading"), totals, sent::<IoPinEvent>(&mut edges))
    };
    assert_eq!(run(50), run(1_000));
}

#[test]
fn power_is_switched_limited_and_cycled() {
    let demo = Demo::start();
    demo.pass(1_000, 50);
    let on = VbusMode::ForceOn { max_voltage: Volt::milli(5_500) };
    let held = demo.write::<PowerError>("plug.vbus_mode", &on);
    assert!(held.is_err(), "the PD source holds VBUS, as on a real dongle");
    demo.write::<PdSourceError>("plug.pd.source", &PdSource::Off).expect("the offer ends");
    demo.write::<PowerError>("plug.vbus_mode", &on).expect("VBUS goes on");
    demo.pass(5_000, 50);
    assert!(demo.current() > 1.0);

    let cycled: Result<VbusState, PowerError> = demo.call("plug.vbus_cycle", &(Second::milli(500_u32), false, None::<Second>));
    assert_eq!(cycled, Ok(VbusState::On));

    let limited = VbusMode::Auto {
        max_voltage: Volt::milli(5_500),
        max_current: Ampere::milli(500),
        max_power: Watt::milli(10_000),
        trip_delay: Millis::new(0),
    };
    demo.write::<PowerError>("plug.vbus_mode", &limited).expect("the limits hold");
    demo.pass(5_000, 50);
    assert_eq!(demo.read::<VbusState>("plug.vbus"), VbusState::Tripped(GuardTrip::OverCurrent));
}

#[test]
fn the_totals_start_anew() {
    let demo = Demo::start();
    demo.pass(5_000, 50);
    let before: MeterTotals = demo.read("meter.totals");
    let _reset: Vec<u8> = demo.ask("meter.reset_totals", PathOp::Call(Vec::new())).into_bytes().expect("an answer");
    let after: MeterTotals = demo.read("meter.totals");
    assert!(after.charge.to_f64() < before.charge.to_f64());
}

#[test]
fn a_path_the_mock_does_not_serve_is_refused_with_its_cause() {
    let mount = block_on(Mount::start(MockState::default(), Millis::new(0), Backlog::Live)).expect("the mock starts");
    let refused = mount.path("plug.vbsu").expect_err("no such item").to_string();
    assert_eq!(refused, "the mock serves no plug.vbsu: the API has no item `vbsu` there");
}
