//! The tile of an I2C bus, headless through `egui_kittest`, over the real command API behind its gate and the fake
//! Portwright in a hub in memory, with two chips on its first bus: the person turns the bus on, scans it, reads
//! registers, and sends and saves transactions by clicking and typing.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG under `tests/snapshots/`.

mod chart;
mod chips;
mod grid;
mod line;
mod pictures;
mod questions;
mod registers;
mod tile;
mod wires;

use egui::Vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_actors::{Actors, Settings as Grants};
use sw_api::sw_api_types::{RoleOwned, SessionTime};
use sw_capture::Tick;
use sw_commands::{Commands, Limits};
use sw_device_panels::PanelApi;
use sw_devices::FakeHub;
use sw_fake_device::FakePortwright;
use sw_i2c::ChipAddress;
use sw_i2c_ui::BusTile;
use sw_panel_testkit::until;
use sw_session_host::{Clock, SystemClock, Threads};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use wire_weaver::CallContext;
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// The role the fake hub names the first device by.
const ROLE: &str = "portwright0";

/// The bus of the tile.
const BUS: &str = "i2c[0]";

/// The chip on [BUS]: register `0x75` holds `0x71`, as an MPU-6050's WHO_AM_I does.
const CHIP: u8 = 0x68;

/// The battery monitor on [BUS]: a BQ769x2, at its factory address.
const MONITOR: u8 = 0x08;

/// A clock whose session time stands still at five seconds, so that a picture shows the same times each run.
struct Still;

impl Clock for Still {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(5_000_000_000))
    }

    fn wall_zero(&self) -> Tick {
        SystemClock::new().wall_zero()
    }

    fn sleep_until(&self, _at: SessionTime) -> BoxFuture<'static, ()> {
        Box::pin(std::future::pending())
    }
}

/// A session of the person with one fake Portwright connected under [ROLE], its library in a scratch folder.
struct Bench {
    api: sw_api::Caller,
    commands: Commands,
    device: Arc<FakePortwright>,
    root: tempfile::TempDir,
}

impl Bench {
    fn new() -> Self {
        Self::of(SystemClock::new())
    }

    /// [Self::new], its session on `clock`.
    fn of(clock: impl Clock + 'static) -> Self {
        Self::with(clock, FakePortwright::new())
    }

    /// [Self::new] on `clock`, of `device`.
    fn with(clock: impl Clock + 'static, device: FakePortwright) -> Self {
        let clock = Arc::new(clock);
        let actors = Actors::new("roman", Grants::default(), clock.now()).expect("the person joins");
        let root = tempfile::tempdir().expect("a scratch folder");
        let folders = sw_paths::Folders::under(root.path().to_owned());
        let commands = Commands::on_files(Arc::new(actors), clock, Arc::new(Threads), folders, [1; 16], Limits::default())
            .expect("an untitled project");
        let hub = FakeHub::new();
        let device = Arc::new(device);
        let mut registers = [0u8; 0x80];
        registers[0x75] = 0x71;
        device.i2cs()[0].add_chip(CHIP, &registers);
        let mut registers = [0u8; 0x80];
        // Cell 1 Voltage: 3700 mV; Alarm Enable: SSBC, SSA, PF, MSK_SFALERT and MSK_PFALERT
        registers[0x14..0x16].copy_from_slice(&3700u16.to_le_bytes());
        registers[0x66..0x68].copy_from_slice(&0xf800u16.to_le_bytes());
        device.i2cs()[0].add_chip(MONITOR, &registers);
        hub.plug("portwright", "0A1B", device.clone());
        commands.use_hub(Arc::new(hub));
        let api = commands.caller();
        let role = RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short"));
        block_on(api.hub().connect(&CallContext::local(), role)).expect("found");
        Self { api, commands, device, root }
    }
}

impl Bench {
    /// The callers of a tile that ask, their calls on `runtime`.
    fn asking(&self, runtime: &Runtime) -> (PanelApi, PanelApi) {
        asking(&self.commands, runtime)
    }
}

/// The callers that ask of a tile over `commands`: the pins' and the bus's.
fn asking(commands: &Commands, runtime: &Runtime) -> (PanelApi, PanelApi) {
    (PanelApi::on(commands, runtime.clone()), PanelApi::asking_all_on(commands, runtime.clone()))
}

/// The 7-bit address `number`.
fn at(number: u8) -> ChipAddress {
    ChipAddress::seven(number).expect("7-bit")
}

/// The tile of [BUS] in a window of `size`, its bus and its file read.
fn open(bench: &Bench, size: Vec2) -> Harness<'static, BusTile> {
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let asking = bench.asking(&runtime);
    let tile = BusTile::new(bench.api.clone().promises(runtime), asking, ROLE, BUS).expect("a bus");
    let mut h = sw_ui_testkit::settled(size, manual, BusTile::ui, tile);
    until(&mut h, "the bus and its file", |h| h.state().bus().file().is_some());
    h
}

/// Clicks the one control named `label`.
fn click(h: &mut Harness<'_, BusTile>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(2);
}

/// Clicks the one control named `label`, which can stand below the edge of a list.
fn scroll_and_click(h: &mut Harness<'_, BusTile>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    h.run_steps(4);
    click(h, label);
}

/// Picks the register `name` in the list, whose `group` is folded until something of it was read or picked.
fn pick_register(h: &mut Harness<'_, BusTile>, group: &str, name: &str) {
    if h.query_by_label(name).is_none() {
        scroll_and_click(h, group);
    }
    scroll_and_click(h, name);
}

/// Types `text` in place of what the field `label` holds.
fn type_in(h: &mut Harness<'_, BusTile>, label: &str, text: &str) {
    h.get_by_label(label).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.get_by_label(label).type_text(text);
    h.run_steps(2);
}

/// What the control named `label` shows.
fn shown(h: &Harness<'_, BusTile>, label: &str) -> String {
    h.get_by_label(label).accesskit_node().value().unwrap_or_default()
}

/// Whether the control named `label` is off.
fn disabled(h: &Harness<'_, BusTile>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

/// Whether something is labelled `label`.
fn is_there(h: &Harness<'_, BusTile>, label: &str) -> bool {
    h.query_by_label(label).is_some()
}

/// Draws until something is labelled `label`.
fn until_there(h: &mut Harness<'_, BusTile>, label: &str) {
    until(h, label, |h| is_there(h, label));
}
