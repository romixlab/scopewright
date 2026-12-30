//! One tile: what it says of its dongle, and its own controls, which act at once.

use super::rack::{Rack, View, WINDOW, Window, click, has, is_off, key, on, pick, point, serial, top, word};
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use portwright_api::{Ampere, GuardTrip, PdSource, VbusState};
use std::sync::Arc;
use sw_devices::FakeHub;
use sw_fake_device::FakePortwright;
use sw_panel_testkit::{shows, texts};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::slot::MountBackend;
use ww_api::mount::MountPresenceOwned;
use ww_self::ApiBundleOwned;

/// What the control `label` says of why it is off.
fn why(h: &View<'_>, label: &str) -> String {
    let node = h.get_by_label(label);
    node.accesskit_node().description().unwrap_or_default()
}

/// Waits until the session has opened a widget of `kind`.
pub(super) fn opens(rack: &Rack, h: &mut Window, kind: &str) {
    let api = rack.commands.caller();
    let opened = || futures_lite::future::block_on(api.layouts().widgets(&CallContext::local())).expect("read");
    rack.until(h, "the panel", |_| opened().iter().any(|widget| widget.kind.as_str() == kind));
}

/// A dongle of a firmware from before the introspection.
pub(super) struct TooOld;

impl ByPath for TooOld {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        None
    }

    fn request<'a>(&'a self, _cx: &'a CallContext, _path: &'a [u32], _op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        Box::pin(core::future::ready(Err(Error::unimplemented("an old firmware"))))
    }
}

impl MountBackend for TooOld {
    fn presence(&self) -> MountPresenceOwned {
        FakePortwright::new().presence()
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        FakePortwright::new().presence_changes()
    }
}

#[test]
fn a_dongles_own_switch_and_cycle_act_at_once_on_it_alone() {
    let rack = Rack::of(2);
    let mut h = rack.live();
    rack.until(&mut h, "the switches", |h| !is_off(h, "Cycle pw0") && !is_off(h, "Cycle pw1"));
    click(&mut h, "Cycle pw1");
    rack.until(&mut h, "the cycle", |_| rack.cycles(1) == 1);
    rack.until(&mut h, "its switch", |h| !is_off(h, "VBUS of pw0"));
    click(&mut h, "VBUS of pw0");
    rack.until(&mut h, "the switch", |_| !rack.is_on(0));
    assert!(!shows(&h, "dongles?") && !shows(&h, "dongle?"), "neither asks");
    assert!(rack.is_on(1));
    assert_eq!(rack.cycles(0), 0);
}

#[test]
fn a_refused_request_shows_on_its_tile() {
    let rack = Rack::of(1);
    rack.mocks[0].answer("plug.vbus_cycle", &Err::<VbusState, _>(portwright_api::PowerError::CycleRunning));
    let mut h = rack.live();
    rack.until(&mut h, "the cycle", |h| !is_off(h, "Cycle pw0"));
    click(&mut h, "Cycle pw0");
    rack.until(&mut h, "the refusal", |h| shows(h, "refused"));
}

#[test]
fn trouble_has_its_word_and_holds_back_what_cannot_be_done() {
    let rack = Rack::of(4);
    rack.mocks[1].with(|state| state.plug_vbus = VbusState::Tripped(GuardTrip::OverCurrent));
    rack.mocks[2].with(|state| state.pd_source = PdSource::Source { max_current: Ampere::milli(3_000), sender_response: None });
    let mut h = rack.open(WINDOW);
    rack.until(&mut h, "the trip", |h| shows(h, "3 live") && shows(h, "1 tripped"));
    assert_eq!(word(&h, "pw1"), "over-current");
    rack.until(&mut h, "the PD source", |h| is_off(h, "VBUS of pw2"));
    assert!(why(&h, "Cycle pw2").contains("The PD source drives plug VBUS"));
    rack.unplug(3);
    rack.until(&mut h, "the loss", |h| word(h, "pw3").starts_with("gone"));
    assert!(is_off(&h, "VBUS of pw3") && is_off(&h, "Cycle pw3") && is_off(&h, "Console of pw3"));
    // what is off gives a reader of the screen no place: it stands at the right of its tile
    let tile = h.get_by_role_and_label(Role::CheckBox, "pw3").rect();
    point(&mut h, egui::pos2(tile.right() - 20.0, tile.top() + 134.0));
    let shown = texts(&h);
    assert!(
        shown.iter().any(|text| text.starts_with("Off: ")),
        "the control's own tooltip, not the tile's: {shown:?}"
    );
    click(&mut h, "trouble");
    h.step();
    assert!(h.query_by_role_and_label(Role::CheckBox, "pw0").is_none(), "a live one is not shown");
    assert!(shows(&h, "2 not shown by the filter"));
    // the last one is what the buttons reach
    h.get_all_by_label("all").next().expect("the filter").click();
    h.step();
    click(&mut h, "Forget 1 gone");
    h.step();
    assert!(h.query_by_role_and_label(Role::CheckBox, "pw3").is_none());
    rack.plug(3);
    rack.until(&mut h, "its return", |h| shows(h, "pw3: live"));
}

#[test]
fn a_dongle_too_old_or_without_the_switch_says_so() {
    let rack = Rack::of(1);
    let old = rack.hub.plug("portwright", "B001", Arc::new(TooOld));
    rack.name(&old, "old");
    let bare = rack.hub.plug("portwright", "B002", Arc::new(FakePortwright::new()));
    rack.name(&bare, "bare");
    let mut h = rack.open(WINDOW);
    rack.until(&mut h, "the old one", |h| shows(h, "old: old") && shows(h, "bare: live"));
    assert!(shows(&h, "1 too old"));
    assert!(why(&h, "Cycle old").contains("too old for this app"));
    rack.until(&mut h, "what the other lacks", |h| why(h, "Cycle bare").contains("cannot be switched"));
    assert!(is_off(&h, "VBUS of bare"));
    rack.until(&mut h, "the button, which reaches only the whole one", |h| has(h, "Cut 1"));
}

#[test]
fn a_dongle_that_is_not_connected_is_connected_from_its_tile() {
    let mut rack = Rack::empty();
    rack.mocks.push(sw_mock_portwright::MockPortwright::start_with(on(Ampere::milli(100))));
    rack.hub.plug("portwright", &serial(0), rack.mocks[0].api());
    let mut h = rack.open(WINDOW);
    rack.until(&mut h, "the dongle", |h| shows(h, "1 not connected"));
    click(&mut h, "Connect");
    rack.until(&mut h, "its values", |h| shows(h, "1 live"));
    FakeHub::hold(&rack.hub, &key(0), "portwright-cli");
    rack.until(&mut h, "the holder", |h| shows(h, "in use"));
}

#[test]
fn the_console_shows_its_last_line_and_opens() {
    let rack = Rack::of(1);
    rack.say(0, "boot ok");
    rack.say(0, "[INFO] heartbeat 118");
    let mut h = rack.live();
    rack.until(&mut h, "the line", |h| shows(h, "Console of pw0: [INFO] heartbeat 118"));
    click(&mut h, "Console of pw0");
    opens(&rack, &mut h, "uart-terminal");
}

#[test]
fn a_tile_names_its_dongle_by_more_than_its_role() {
    let rack = Rack::of(1);
    let mut h = rack.live();
    let at = top(&h, "pw0");
    point(&mut h, at);
    assert!(shows(&h, "Serial number A000."));
    assert!(shows(&h, "On this computer, usb 3-1, firmware 0.24.0."));
}

#[test]
fn a_double_click_opens_the_power_panel() {
    let rack = Rack::of(1);
    let mut h = rack.live();
    pick(&mut h, "pw0");
    pick(&mut h, "pw0");
    opens(&rack, &mut h, "portwright-power");
    assert!(!shows(&h, "1 picked"), "it stays as it was");
}
