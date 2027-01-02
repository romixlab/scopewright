//! The Devices panel, headless through `egui_kittest`, over the real command API behind its gate and a hub in
//! memory: the person sees the devices, names, finds, connects and disconnects them by clicking and typing.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG under `tests/snapshots/`.
// the levels of the commands nest deeper than the default of 128
#![recursion_limit = "256"]

mod armed;
mod connect;
mod firmware;
mod guard;
mod hub;
mod list;
mod questions;
mod sound;
mod widget;

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::sync::Arc;
use sw_actors::{Actors, Settings};
use sw_api::sw_api_types::SessionTime;
use sw_commands::Commands;
use sw_device_panels::PanelApi;
use sw_devices::{FakeHub, HubPort};
use sw_devices_ui::DevicesPanel;
use sw_fake_device::FakePortwright;
use sw_session_host::{Clock, Threads};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use wire_weaver::call::BoxFuture;
use ww_si::Nanos;

/// A session clock that never moves.
struct StillClock;

impl Clock for StillClock {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(0))
    }

    fn wall_zero(&self) -> sw_commands::Tick {
        sw_commands::Tick(0)
    }

    fn sleep_until(&self, _at: SessionTime) -> BoxFuture<'static, ()> {
        Box::pin(futures_lite::future::pending())
    }
}

/// A session of the person "roman" with no hub.
fn session() -> Commands {
    let clock: Arc<dyn Clock> = Arc::new(StillClock);
    let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
    Commands::new(Arc::new(actors), clock, Arc::new(Threads), [7; 16])
}

/// A session that reaches `hub`.
fn session_on(hub: Arc<dyn HubPort>) -> Commands {
    let commands = session();
    commands.use_hub(hub);
    commands
}

/// Plugs a Portwright of `serial` into `hub`; its key.
fn plug(hub: &FakeHub, serial: &str) -> String {
    hub.plug("portwright", serial, Arc::new(FakePortwright::new()))
}

/// The panel over the gated API of `commands`, settled. Its calls run on a manual runtime, settled at the start of
/// each frame.
fn panel(commands: &Commands) -> Harness<'static, DevicesPanel> {
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let api = PanelApi::asking_all_on(commands, runtime);
    let mut h = sw_ui_testkit::settled(vec2(760.0, 520.0), manual, DevicesPanel::ui, DevicesPanel::new(api));
    h.run_steps(4);
    h
}

/// Lets the panel take the session's changes and read again: two steps, half a second on the window's clock, so a
/// panel that waited for a read every second would miss it.
fn read_again(h: &mut Harness<'_, DevicesPanel>) {
    h.run_steps(2);
}

/// Clicks the one control labelled `label` and lets its command end.
fn click(h: &mut Harness<'_, DevicesPanel>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(4);
}

/// Types `text` in place of what the field `label` holds, then presses `key`.
fn type_in(h: &mut Harness<'_, DevicesPanel>, label: &str, text: &str, key: egui::Key) {
    h.get_by_label(label).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.get_by_label(label).type_text(text);
    h.run_steps(2);
    h.key_press(key);
    h.run_steps(4);
}

/// What the field `label` holds.
fn value(h: &Harness<'_, DevicesPanel>, label: &str) -> String {
    h.get_by_label(label).accesskit_node().value().unwrap_or_default()
}

/// Whether the control labelled `label` is off.
fn disabled(h: &Harness<'_, DevicesPanel>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}
