//! How the farm looks, dark and light, and what of it is saved.

use super::rack::{Rack, View, WINDOW, click, has, on, pick, wait};
use egui::Theme;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable as _;
use portwright_api::{Ampere, GuardTrip, VbusState, Volt};
use sw_mock_portwright::mock::MockState;
use sw_panel_testkit::{shows, snapshot_options, until};
use ve_widget::Widget as _;
use ww_si::Millis;

/// When the pictures are taken, before the last wait: later than the waits before it can last, and a lane's length more.
const MOMENT: Millis<u32> = Millis::new(60_000);

/// Everything a tile can say, side by side.
fn rack() -> Rack {
    let mut rack = Rack::empty();
    for current in [69, 57, 1_390, 448] {
        rack.add(on(Ampere::milli(current)));
    }
    rack.add(MockState::default());
    rack.add(MockState {
        plug_vbus: VbusState::Tripped(GuardTrip::OverCurrent),
        ..on(Ampere::milli(0))
    });
    rack.add(on(Ampere::milli(90)));
    rack
}

fn snapshot(theme: Theme, name: &str, is_small: bool) {
    let rack = rack();
    let lines = [
        (0, "[ 12.418] sensor 24.6 C"),
        (2, "I (4182) wifi: connected"),
        (3, "battery 81 %"),
        (5, "FAULT: watchdog"),
    ];
    for (index, line) in lines {
        rack.say(index, line);
    }
    let mut h = rack.open_as(WINDOW, theme);
    rack.until(&mut h, "every dongle", |h| shows(h, "6 live") && shows(h, "1 tripped"));
    rack.until(&mut h, "every console", |h| lines.iter().all(|(_, line)| shows(h, line)));
    // at one moment of the session in each run, long after the start left the lanes; the lower voltage, seen in the sum,
    // says that all of it came
    let now = u32::try_from(rack.commands.now().raw() / 1_000_000).expect("the session just began");
    rack.walk(&mut h, MOMENT.checked_sub(Millis::new(now)).expect("the waits end before"));
    for mock in &rack.mocks {
        mock.with(|state| state.reading.vbus_in = Volt::milli(4_900));
    }
    // each dongle measures it within this second, and then the clocks stand: the lanes show the same stretch in each run
    rack.walk(&mut h, Millis::new(1_000));
    until(&mut h, "the lower voltage", |h| shows(h, "10.065"));
    rack.unplug(6);
    until(&mut h, "the loss", |h| shows(h, "1 gone"));
    rack.walk(&mut h, Millis::new(1_000));
    wait(&mut h, Millis::new(8_000));
    if is_small {
        click(&mut h, "small");
        h.step();
    }
    for name in ["pw0", "pw2"] {
        pick(&mut h, name);
    }
    until(&mut h, "the button", |h| has(h, "Cycle 2"));
    click(&mut h, "Cycle 2");
    h.remove_cursor();
    h.run_steps(3);
    h.snapshot_options(name, &snapshot_options());
}

#[test]
fn the_farm_in_the_dark() {
    snapshot(Theme::Dark, "farm-dark", false);
}

#[test]
fn small_tiles() {
    snapshot(Theme::Dark, "farm-small", true);
}

#[test]
fn the_farm_in_the_light() {
    snapshot(Theme::Light, "farm-light", false);
}

#[test]
fn small_tiles_and_the_filter_are_saved() {
    let rack = Rack::of(2);
    let mut h = rack.live();
    let height = |h: &View<'_>| h.get_by_role_and_label(Role::CheckBox, "pw0").rect().height();
    let large = height(&h);
    click(&mut h, "small");
    click(&mut h, "drawing");
    h.run_steps(2);
    assert!(height(&h) < large / 2.0);
    let saved = serde_json::to_string(&h.state().widget).expect("it is saved");
    assert!(saved.contains("Drawing") && saved.contains("\"is_small\":true"), "{saved}");
    let loaded: sw_portwright_ui::farm::FarmWidget = serde_json::from_str(&saved).expect("it is read");
    assert_eq!(serde_json::to_string(&loaded).expect("it is saved again"), saved);
    assert_eq!(loaded.base_title(), "Farm");
}
