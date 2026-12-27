//! The mock as a device: its values, refusals and updates by path, and what a test feeds in its place.

use futures_lite::future::block_on;
use portwright_api::{InputEvent, PowerError, VbusState};
use sw_mock_portwright::MockPortwright;
use sw_tree::Path;
use wire_weaver::CallContext;
use wire_weaver::by_path::{PathAnswer, PathOp, decode, encode};
use wire_weaver::call::{Error, ErrorKind, ItemStream};
use wire_weaver::observe::{ObserveMode, ObserveProperty, Observed};
use wire_weaver::stream::Positioned;
use ww_si::{Count, Micros, Second};
use ww_version::VersionOwned;

/// The ids of the item named `path`.
fn wire(mock: &MockPortwright, path: &str) -> Vec<u32> {
    Path::parse(path, &mock.api().api().expect("a model")).expect("a path of the API").wire()
}

/// Does `op` at the item named `path`.
fn ask(mock: &MockPortwright, path: &str, op: PathOp) -> Result<PathAnswer, Error> {
    block_on(mock.api().request(&CallContext::local(), &wire(mock, path), op))
}

#[test]
fn a_property_reads_what_the_mock_holds() {
    let mock = MockPortwright::start();
    mock.with(|state| state.label = "bench 3".to_owned());
    let name = ask(&mock, "device.label.name", PathOp::Read).and_then(PathAnswer::into_bytes).expect("the label");
    assert_eq!(decode::<String>(&name).expect("a text"), "bench 3");
}

#[test]
fn a_refusal_comes_typed() {
    let mock = MockPortwright::start();
    // As at boot: plug VBUS is forced off, so there is nothing to cycle.
    let args = encode(&(Second::milli(500_u32), false, None::<Second>)).expect("the arguments");
    let answer = ask(&mock, "plug.vbus_cycle", PathOp::Call(args))
        .and_then(PathAnswer::into_bytes)
        .expect("an answer");
    let refused = decode::<Result<VbusState, PowerError>>(&answer).expect("the method's result");
    assert_eq!(refused, Err(PowerError::ForceOff));
}

#[test]
fn a_change_of_the_mock_reaches_an_observer() {
    let mock = MockPortwright::start();
    let plug = wire(&mock, "plug");
    let index = *wire(&mock, "plug.vbus").last().expect("an index");
    let mode = ObserveMode::OnChange { min: Micros::new(1_000) };
    let op = PathOp::Observe(vec![ObserveProperty { index, mode }]);
    let answer = block_on(mock.api().request(&CallContext::local(), &plug, op)).expect("an answer");
    let mut updates = answer.into_observation().expect("an observation").updates;
    let mut state = || match mock.next(&mut updates) {
        Observed::Value { value, .. } => decode::<VbusState>(&value).expect("the switch's state"),
        other => panic!("a value, not {other:?}"),
    };
    assert_eq!(state(), VbusState::Off);
    mock.with(|state| state.plug_vbus = VbusState::On);
    assert_eq!(state(), VbusState::On);
}

/// Opens the counted stream at `path` and takes its session.
fn opened(mock: &MockPortwright, path: &str, args: Vec<u8>) -> ItemStream<Positioned<Vec<u8>>> {
    let answer = ask(mock, path, PathOp::Open(args)).expect("the stream opens");
    let mut items = answer.into_positioned().expect("a counted stream");
    assert!(matches!(mock.next(&mut items), Positioned::Session(_)));
    items
}

#[test]
fn a_press_of_the_button_is_an_event() {
    let mock = MockPortwright::start();
    let mut events = opened(&mock, "inputs.events", Vec::new());
    mock.with(|state| state.click_button(100));
    let Positioned::Item { t: Some(_), value, .. } = mock.next(&mut events) else {
        panic!("the press comes first, with its time");
    };
    assert_eq!(decode::<InputEvent>(&value).expect("an event"), InputEvent::Pressed);
}

#[test]
fn a_fed_stream_stands_in_for_one_the_mock_lacks() {
    let mock = MockPortwright::start();
    mock.feed("gpio[0].pin[0].event", Some(Second::milli(1_500_u32)), &true);
    mock.lose("gpio[0].pin[0].event", Count::new(2));
    let mut edges = opened(&mock, "gpio[0].pin[0].event", Vec::new());
    assert!(matches!(mock.next(&mut edges), Positioned::Item { pos: 0, t: Some(_), .. }));
    assert!(matches!(mock.next(&mut edges), Positioned::Gap { at: 1, units: 2, .. }));
}

/// The README's list. A mock that serves one of these leaves the list, and its tests feed it no more.
#[test]
fn the_mock_does_not_serve_these() {
    let mock = MockPortwright::start();
    for path in ["device.log.frames", "clock.time_map"] {
        let refused = ask(&mock, path, PathOp::Open(Vec::new())).map(|_| ()).map_err(|e| e.kind());
        assert_eq!(refused, Err(ErrorKind::Unimplemented), "{path}");
    }
    for path in [
        "clock.info",
        "clock.sync_status",
        "clock.sync_config",
        "clock.sources",
        "uart[1].tx_pending",
    ] {
        let refused = ask(&mock, path, PathOp::Call(Vec::new())).map(|_| ()).map_err(|e| e.kind());
        assert_eq!(refused, Err(ErrorKind::Unimplemented), "{path}");
    }
}

/// As the firmware answers for `plug.cc`: its level is observed as ever, and it alone has no value.
#[test]
fn an_unserved_property_leaves_the_rest_of_its_level() {
    let mock = MockPortwright::start_unserved("plug.cc");
    let read = ask(&mock, "plug.cc", PathOp::Read).map(|_| ()).map_err(|e| e.kind());
    assert_eq!(read, Err(ErrorKind::Unimplemented));
    let indexes = ["plug.vbus", "plug.cc"].map(|path| *wire(&mock, path).last().expect("an index"));
    let mode = ObserveMode::OnChange { min: Micros::new(1_000) };
    let asked = PathOp::Observe(indexes.map(|index| ObserveProperty { index, mode }).into());
    let answer = ask(&mock, "plug", asked).expect("an answer");
    let mut observation = answer.into_observation().expect("an observation");
    assert_eq!(observation.granted.len(), 2);
    let first = [mock.next(&mut observation.updates), mock.next(&mut observation.updates)];
    assert!(
        first.iter().any(|update| matches!(update, Observed::Value { index, .. } if *index == indexes[0])),
        "{first:?}"
    );
    assert!(first.iter().any(|update| matches!(update, Observed::Missed { updates: 1 })), "{first:?}");
}

/// The dongle of firmware 0.38.1 serves its API at the ids of today, and an observation of its plug gives values.
#[test]
fn an_older_api_is_served_at_the_same_ids() {
    let (older, newest) = (MockPortwright::start_older(VersionOwned::new(0, 12, 3)), MockPortwright::start());
    for path in ["plug", "plug.vbus", "plug.vbus_mode", "device.label", "meter.reading"] {
        assert_eq!(wire(&older, path), wire(&newest, path), "{path}");
    }
    let index = *wire(&older, "plug.vbus").last().expect("an index");
    let mode = ObserveMode::OnChange { min: Micros::new(1_000) };
    let answer = ask(&older, "plug", PathOp::Observe(vec![ObserveProperty { index, mode }])).expect("an answer");
    let mut updates = answer.into_observation().expect("an observation").updates;
    assert!(matches!(older.next(&mut updates), Observed::Value { .. }));
}
