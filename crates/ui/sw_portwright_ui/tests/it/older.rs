//! The panels on a dongle with the API of firmware 0.38.1, `portwright_api` 0.12.3 on wire `w4.3`: they connect and work.

use egui::vec2;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use portwright_api::{VbusMode, VbusState};
use sw_mock_portwright::MockPortwright;
use sw_panel_testkit::{Bench, shows, until};
use wire_weaver::by_path::ByPath as _;
use ww_si::{Millis, Volt};
use ww_version::VersionOwned;

/// A session with a dongle of firmware 0.38.1.
fn bench() -> Bench {
    Bench::on(MockPortwright::start_older(VersionOwned::new(0, 12, 3)))
}

#[test]
fn its_api_has_none_of_the_later_items() {
    let api = bench().mock.api().api().expect("it declares its API");
    assert!(sw_tree::Path::parse("plug.vbus_mode", &api).is_ok());
    assert!(sw_tree::Path::parse("plug.vbus_off_after", &api).is_err());
}

#[test]
fn the_power_panel_switches_its_plug() {
    let bench = bench();
    let mut h = bench.open("portwright-power", "plug", vec2(420.0, 640.0));
    until(&mut h, "the plug to be off", |h| shows(h, "Plug VBUS: off") && shows(h, "Voltage limit: 5.5 V"));
    h.get_by_label("Plug VBUS").click();
    until(&mut h, "the answer", |h| shows(h, "Plug VBUS is switched on"));
    bench.mock.advance(Millis::new(100));
    until(&mut h, "the plug to be on", |h| shows(h, "Plug VBUS: on"));
    let is_on = |state: &sw_mock_portwright::mock::MockState| (state.plug_vbus, matches!(state.plug_vbus_mode, VbusMode::ForceOn { .. }));
    assert_eq!(bench.mock.look(is_on), (VbusState::On, true));
}

#[test]
fn its_plug_has_no_time_to_go_off_and_says_why() {
    let bench = bench();
    bench.mock.with(|state| {
        state.plug_vbus = VbusState::On;
        state.plug_vbus_mode = VbusMode::ForceOn { max_voltage: Volt::milli(5_500) };
    });
    bench.mock.advance(Millis::new(100));
    let mut h = bench.open("portwright-power", "plug", vec2(420.0, 640.0));
    until(&mut h, "the plug to be on", |h| shows(h, "Plug VBUS: on"));
    assert!(
        !shows(&h, "Auto-off: in ") && !shows(&h, "Auto-off: never"),
        "it does not say what it does not know"
    );
    for name in ["Renew", "Set time"] {
        assert!(h.get_by_label(name).accesskit_node().is_disabled(), "{name}");
    }
    h.get_by_label("Set time").hover();
    until(&mut h, "the reason", |h| shows(h, "Needs a newer firmware of the dongle"));
}

#[test]
fn the_other_panels_read_it() {
    let bench = bench();
    for (kind, path, read) in [
        ("portwright-info", "device", "board: Portwright B153 rev B, assumed"),
        ("portwright-inputs", "inputs", "At a press: nothing"),
        ("portwright-meter", "meter", "Averaging window: 10.0 ms"),
        ("portwright-pd", "plug.pd", "Offered current: 0.50 A"),
        ("portwright-settings", "device.settings", "Plug VBUS at power-on: off"),
    ] {
        let mut h = bench.open(kind, path, vec2(520.0, 900.0));
        until(&mut h, kind, |h| shows(h, read));
    }
}
