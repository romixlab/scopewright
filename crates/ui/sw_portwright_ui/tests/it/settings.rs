//! The Settings panel: it shows what the dongle keeps and asks it to keep what the person picks.

use egui::accesskit::Role;
use egui::{Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use portwright_api::{Ampere, ButtonAction, MeterDeadband, VbusMode, Volt};
use sw_mock_portwright::mock::Supply;
use sw_panel_testkit::{Bench, Opened, shows, snapshot_options, until};
use ww_si::{Millis, Second, Watt};

/// The width of the panel in the tests, in points.
const WIDTH: f32 = 420.0;

fn open(bench: &Bench) -> Harness<'static, Opened> {
    let mut h = bench.open("portwright-settings", "device.settings", vec2(WIDTH, 700.0));
    until(&mut h, "the settings", |h| shows(h, "Plug VBUS at power-on: off"));
    h
}

/// Moves the bar `name` one step up with the keyboard.
fn step_up(h: &mut Harness<'_, Opened>, name: &str) {
    h.get_by_role_and_label(Role::Slider, name).focus();
    h.run_steps(2);
    h.key_press(Key::ArrowRight);
}

/// Types `text` in place of the UART's speed and format.
fn type_uart(h: &mut Harness<'_, Opened>, text: &str) {
    h.get_by_label("Plug UART").focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run_steps(2);
    h.get_by_label("Plug UART").type_text(text);
    h.run_steps(2);
    h.key_press(Key::Enter);
}

#[test]
fn it_shows_what_the_dongle_keeps() {
    let bench = Bench::start();
    let mut h = open(&bench);
    for kept in [
        "VIO at power-on: off",
        "A press of the button: nothing",
        "Plug UART: 115\u{2009}200 8N1",
        "Meter at power-on: 10.0 ms ± 20 mV ± 10 mA",
        "Cut current: 5.00 A",
        "Back-flow margin: 1.00 V",
        "from the next start on",
    ] {
        assert!(shows(&h, kept), "{kept}");
    }
    h.snapshot_options("settings", &snapshot_options());
}

#[test]
fn plug_vbus_is_kept_for_the_next_start_with_its_limits() {
    let bench = Bench::start();
    let mut h = open(&bench);
    h.get_by_label("auto").click();
    until(&mut h, "the mode", |h| shows(h, "Plug VBUS at power-on: auto") && shows(h, "≤ 5.50 V, 2.00 A"));
    until(&mut h, "the answer", |h| shows(h, "From the next start on, plug VBUS is on at once."));
    let limits = VbusMode::Auto {
        max_voltage: Volt::milli(5_500_u32),
        max_current: Ampere::milli(2_000_u32),
        max_power: Watt::milli(11_000_u32),
        trip_delay: Millis::new(0),
    };
    assert_eq!(bench.mock.with(|state| state.settings.plug_vbus_at_boot.clone()), limits);
}

#[test]
fn a_limit_between_two_tenths_of_a_volt_is_not_rounded() {
    let bench = Bench::start();
    let kept = VbusMode::ForceOn { max_voltage: Volt::milli(5_250_u32) };
    bench.mock.with(move |state| state.settings.plug_vbus_at_boot = kept);
    let mut h = bench.open("portwright-settings", "device.settings", vec2(420.0, 700.0));
    until(&mut h, "the limit", |h| shows(h, "≤ 5.25 V"));
}

#[test]
fn vio_goes_from_off_to_its_lowest_level() {
    let bench = Bench::start();
    let mut h = open(&bench);
    step_up(&mut h, "VIO at power-on");
    until(&mut h, "the level", |h| shows(h, "VIO at power-on: 1.20 V"));
    until(&mut h, "the answer", |h| shows(h, "From the next start on, VIO is 1.20 V."));
    assert_eq!(bench.mock.with(|state| state.settings.vio_at_boot), Volt::milli(1_200_u32));
}

#[test]
fn a_refused_level_goes_back_and_says_why() {
    let bench = Bench::start();
    bench.mock.with(|state| state.vio_supply = Supply::Fixed);
    let mut h = open(&bench);
    step_up(&mut h, "VIO at power-on");
    until(&mut h, "the refusal", |h| shows(h, "VIO is fixed at 3.3 V on this board"));
    assert!(shows(&h, "VIO at power-on: off"));
}

#[test]
fn the_button_does_what_is_picked() {
    let bench = Bench::start();
    let mut h = open(&bench);
    h.get_by_label("cycle").click();
    until(&mut h, "the action", |h| shows(h, "A press of the button: cycle"));
    assert_eq!(bench.mock.with(|state| state.settings.button_action), ButtonAction::CycleVbus);
}

#[test]
fn a_fault_leaves_the_setting_as_the_dongle_has_it() {
    let bench = Bench::start();
    bench.mock.with(|state| state.settings_fault = Some(0x2a));
    let mut h = open(&bench);
    h.get_by_label("cycle").click();
    until(&mut h, "the fault", |h| {
        assert!(!shows(h, "Send it"), "a setting is sent at once");
        shows(h, "Hardware fault 0x2a")
    });
    assert!(shows(&h, "A press of the button: nothing"));
}

#[test]
fn the_uart_takes_a_typed_speed_and_format() {
    let bench = Bench::start();
    let mut h = open(&bench);
    type_uart(&mut h, "9600 7E1");
    until(&mut h, "the speed", |h| shows(h, "Plug UART: 9\u{2009}600 7E1"));
    assert!(bench.mock.with(|state| state.settings.uart_plug.prevent_back_feed), "the guard stays");
}

#[test]
fn a_text_that_is_no_speed_never_reaches_the_dongle() {
    let bench = Bench::start();
    let before = bench.mock.with(|state| state.settings.uart_plug.clone());
    let mut h = open(&bench);
    type_uart(&mut h, "fast");
    until(&mut h, "the reason", |h| shows(h, "Write the speed and the format as 115200 8N1"));
    assert_eq!(bench.mock.with(|state| state.settings.uart_plug.clone()), before);
}

#[test]
fn a_typed_speed_keeps_a_guard_that_was_switched_elsewhere() {
    let bench = Bench::start();
    let mut h = open(&bench);
    bench.mock.with(|state| state.settings.uart_plug.prevent_back_feed = false);
    type_uart(&mut h, "9600");
    until(&mut h, "the speed", |h| shows(h, "Plug UART: 9\u{2009}600 8N1"));
    assert!(!bench.mock.with(|state| state.settings.uart_plug.prevent_back_feed), "only the speed was asked for");
}

#[test]
fn a_setting_changed_elsewhere_shows_and_leaves_a_typed_text_alone() {
    let bench = Bench::start();
    let mut h = open(&bench);
    h.get_by_label("Plug UART").focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run_steps(2);
    h.get_by_label("Plug UART").type_text("9600 7E1");
    h.run_steps(2);
    bench.mock.with(|state| {
        state.settings.button_action = ButtonAction::ToggleData;
        state.settings.uart_plug.prevent_back_feed = false;
    });
    until(&mut h, "the other action", |h| shows(h, "A press of the button: data"));
    until(&mut h, "the guard to be off", |h| shows(h, "Back-feed guard: no guard"));
    h.key_press(Key::Enter);
    until(&mut h, "the typed speed", |h| shows(h, "Plug UART: 9\u{2009}600 7E1"));
}

#[test]
fn auto_says_which_limits_it_takes() {
    let bench = Bench::start();
    let mut h = open(&bench);
    h.get_by_label("auto").hover();
    until(&mut h, "the tooltip", |h| shows(h, "up to 2 A and the voltage limit kept here"));
}

#[test]
fn the_guard_is_switched_and_the_speed_stays() {
    let bench = Bench::start();
    let mut h = open(&bench);
    h.get_by_label("Back-feed guard").click();
    until(&mut h, "the guard to be off", |h| shows(h, "Back-feed guard: no guard"));
    assert!(shows(&h, "Plug UART: 115\u{2009}200 8N1"));
    assert!(!bench.mock.with(|state| state.settings.uart_plug.prevent_back_feed));
}

#[test]
fn every_button_lies_inside_the_panel() {
    let bench = Bench::start();
    let h = open(&bench);
    for name in ["Defaults", "Copy Meter"] {
        let right = h.get_by_label(name).rect().right();
        assert!(right <= WIDTH, "{name} ends at {right}");
    }
}

#[test]
fn it_keeps_what_the_meter_is_set_to() {
    let bench = Bench::start();
    let deadband = MeterDeadband { voltage: Volt::milli(50_u32), current: Ampere::milli(5_u32) };
    let live = deadband.clone();
    bench.mock.with(move |state| {
        state.meter_window = Second::milli(20_u32);
        state.meter_deadband = live;
    });
    let mut h = open(&bench);
    h.get_by_label("Copy Meter").click();
    until(&mut h, "the values", |h| shows(h, "Meter at power-on: 20.0 ms ± 50 mV ± 5 mA"));
    assert_eq!(bench.mock.with(|state| state.settings.meter_window), Second::milli(20_u32));
    assert_eq!(bench.mock.with(|state| state.settings.meter_deadband.clone()), deadband);
}

#[test]
fn the_limits_of_plug_vbus_are_set() {
    let bench = Bench::start();
    let mut h = open(&bench);
    step_up(&mut h, "Cut current");
    until(&mut h, "the cut current", |h| shows(h, "The hardware cuts plug VBUS above 5.05 A."));
    step_up(&mut h, "Back-flow margin");
    until(&mut h, "the margin", |h| shows(h, "Plug VBUS may be 1.08 V above the computer's."));
    assert_eq!(bench.mock.with(|state| state.settings.plug_vbus_cut_current), Ampere::milli(5_050_u32));
    assert_eq!(bench.mock.with(|state| state.settings.plug_vbus_reverse_margin), Volt::milli(1_080_u32));
}

#[test]
fn defaults_puts_back_every_setting_and_the_name() {
    let bench = Bench::start();
    bench.mock.with(|state| {
        state.settings.button_action = ButtonAction::ToggleData;
        state.label = "left bench".to_owned();
    });
    let mut h = open(&bench);
    until(&mut h, "the action", |h| shows(h, "A press of the button: data"));
    h.get_by_label("Defaults").click();
    until(&mut h, "the question", |h| shows(h, "Send it"));
    assert_eq!(bench.mock.with(|state| state.label.clone()), "left bench", "nothing is sent before the yes");
    h.get_by_label("Send it").click();
    until(&mut h, "the first action", |h| shows(h, "A press of the button: nothing"));
    assert_eq!(bench.mock.with(|state| state.label.clone()), "");
}

#[test]
fn it_keeps_the_last_values_of_a_dongle_that_left() {
    let bench = Bench::start();
    let mut h = open(&bench);
    bench.unplug();
    until(&mut h, "the dongle to be gone", |h| shows(h, "Not connected."));
    assert!(shows(&h, "Plug UART: 115\u{2009}200 8N1"));
    assert!(h.get_by_label("Defaults").accesskit_node().is_disabled());
}
