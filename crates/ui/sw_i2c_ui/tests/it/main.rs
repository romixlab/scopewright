//! The I2C commander, headless through `egui_kittest`, over the real command API behind its gate and the fake
//! Portwright in a hub in memory, with a chip on its first bus: the person adds, sends and saves transactions by
//! clicking and typing.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG under `tests/snapshots/`.

mod chart;
mod chips;
mod grid;
mod line;
mod tile;
mod wires;

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_actors::{Actors, Settings as Grants};
use sw_api::sw_api_types::RoleOwned;
use sw_commands::Commands;
use sw_devices::FakeHub;
use sw_fake_device::FakePortwright;
use sw_i2c_ui::CommanderPanel;
use sw_session_host::{Clock as _, SystemClock, Threads};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The role the fake hub names the first device by.
const ROLE: &str = "portwright0";

/// The bus the commander sends to.
const BUS: &str = "i2c[0]";

/// The chip on [BUS]: register `0x75` holds `0x71`, as an MPU-6050's WHO_AM_I does.
const CHIP: u8 = 0x68;

/// The battery monitor on [BUS]: a BQ769x2, at its factory address.
const MONITOR: u8 = 0x08;

/// A session of the person with one fake Portwright connected under [ROLE], its library in a scratch folder.
struct Bench {
    api: sw_api::Caller,
    commands: Commands,
    device: Arc<FakePortwright>,
    root: tempfile::TempDir,
}

impl Bench {
    fn new() -> Self {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Grants::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [1; 16]);
        let root = tempfile::tempdir().expect("a scratch folder");
        commands.use_folders(sw_paths::Folders::under(root.path().to_owned()));
        let hub = FakeHub::new();
        let device = Arc::new(FakePortwright::new());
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

    /// The commander of [BUS], settled; its calls run on a manual runtime, settled at the start of each frame.
    fn commander(&self) -> Harness<'static, CommanderPanel> {
        self.commander_of(vec2(760.0, 96.0))
    }

    /// The commander's register view, high enough for the whole list.
    fn registers(&self) -> Harness<'static, CommanderPanel> {
        let mut h = self.commander_of(vec2(760.0, 1500.0));
        click(&mut h, "Registers");
        choose_monitor(&mut h);
        h
    }

    fn commander_of(&self, size: egui::Vec2) -> Harness<'static, CommanderPanel> {
        let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let panel = CommanderPanel::new(self.api.clone().promises(runtime), ROLE.to_owned(), BUS.to_owned());
        let mut h = sw_ui_testkit::settled(size, manual, CommanderPanel::ui, panel);
        ve_theme::setup(&h.ctx);
        h.run_steps(6);
        h
    }
}

/// Clicks the one control named `label` and lets what it asked for end.
fn click(h: &mut Harness<'_, CommanderPanel>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(6);
}

/// Chooses the battery monitor as the chip whose registers show.
fn choose_monitor(h: &mut Harness<'_, CommanderPanel>) {
    h.get_by_label("Chip").click();
    h.run_steps(4);
    click(h, "TI BQ76952");
}

/// Types `text` in place of what the field `label` holds.
fn type_in(h: &mut Harness<'_, CommanderPanel>, label: &str, text: &str) {
    h.get_by_label(label).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.get_by_label(label).type_text(text);
    h.run_steps(2);
}

/// What the control named `label` shows.
fn shown(h: &Harness<'_, CommanderPanel>, label: &str) -> String {
    h.get_by_label(label).accesskit_node().value().unwrap_or_default()
}

/// Whether the control named `label` is off.
fn disabled(h: &Harness<'_, CommanderPanel>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

/// Adds a row and fills it as a write-read of `register` of the chip at `addr`.
fn add_register_read(h: &mut Harness<'_, CommanderPanel>, at: u32, addr: &str, register: &str) {
    click(h, "Add");
    type_in(h, &format!("Name of row {at}"), "WHO_AM_I");
    type_in(h, &format!("Address of row {at}"), addr);
    type_in(h, &format!("Bytes of row {at}"), register);
}

#[test]
fn a_write_read_reads_the_register_and_the_list_is_saved_for_the_bus() {
    let bench = Bench::new();
    let mut h = bench.commander();
    add_register_read(&mut h, 1, "0x68", "75");
    click(&mut h, "Send row 1");
    h.run_steps(6);
    assert!(h.query_by_label("71").is_some(), "the chip's answer shows");
    assert!(h.state().unsaved(), "a new row is not saved yet");
    h.snapshot_options("i2c_commander", &sw_ui_testkit::snapshot_options());

    click(&mut h, "Save");
    h.run_steps(6);
    assert!(!h.state().unsaved(), "saved");
    let mut again = bench.commander();
    again.run_steps(6);
    assert_eq!(again.state().rows(), 1, "a new commander of the bus reads the list saved");
    assert_eq!(shown(&again, "Address of row 1"), "0x68");
}

#[test]
fn a_chip_that_is_not_there_answers_a_nack_on_its_address() {
    let bench = Bench::new();
    let mut h = bench.commander();
    add_register_read(&mut h, 1, "0x50", "00");
    click(&mut h, "Send row 1");
    h.run_steps(6);
    assert!(h.query_by_label("NACK on the address").is_some(), "no chip at 0x50");
    assert_eq!(bench.device.i2cs()[0].registers(0x50), None);
}

#[test]
fn a_write_changes_the_chip_and_a_row_that_names_nothing_cannot_be_sent() {
    let bench = Bench::new();
    let mut h = bench.commander();
    add_register_read(&mut h, 1, "0x68", "");
    assert!(disabled(&h, "Send row 1"), "a write-read writes its register first");
    assert!(disabled(&h, "Save"), "nor can the rows be saved");

    type_in(&mut h, "Bytes of row 1", "10 AB");
    h.get_by_label("Kind of row 1").click();
    h.run_steps(2);
    h.get_by_label("write").click();
    h.run_steps(4);
    assert!(disabled(&h, "Length of row 1"), "a write reads nothing");
    click(&mut h, "Send row 1");
    h.run_steps(6);
    assert!(h.query_by_label("done").is_some(), "written");
    let registers = bench.device.i2cs()[0].registers(CHIP).expect("the chip");
    assert_eq!(registers[0x10], 0xAB, "the pointer from the first byte, the rest from there");

    assert!(disabled(&h, "Undo remove"), "no row was removed");
    click(&mut h, "Remove row 1");
    assert_eq!(h.state().rows(), 0);
    click(&mut h, "Undo remove");
    assert_eq!(h.state().rows(), 1, "the row is back");
    assert_eq!(shown(&h, "Bytes of row 1"), "10 AB", "as it was");
}

#[test]
fn a_new_tile_has_no_chip_no_register_and_no_address() {
    let bench = Bench::new();
    let mut h = bench.commander_of(vec2(760.0, 400.0));
    click(&mut h, "Registers");
    assert_eq!(shown(&h, "Address of the chip"), "", "no address is assumed");
    assert!(h.query_by_label("Read all").is_none(), "there is no register to read");
    assert!(h.query_by_label("Cell 1 Voltage").is_none());
    assert!(h.query_by_label_contains("No chip chosen").is_some(), "the tab asks for a chip");

    choose_monitor(&mut h);
    assert_eq!(shown(&h, "Address of the chip"), "0x08", "the factory address of the chip chosen");
    assert!(h.query_by_label("Read all").is_some());
}

#[test]
fn an_address_typed_before_the_chip_was_chosen_stays() {
    let bench = Bench::new();
    let mut h = bench.commander_of(vec2(760.0, 400.0));
    click(&mut h, "Registers");
    type_in(&mut h, "Address of the chip", "0x18");
    choose_monitor(&mut h);
    assert_eq!(shown(&h, "Address of the chip"), "0x18");
}

#[test]
fn a_register_shows_its_value_once_it_was_read() {
    let bench = Bench::new();
    let mut h = bench.registers();
    click(&mut h, "Cell 1 Voltage");
    assert_eq!(shown(&h, "Cell 1 Voltage value"), "– V", "nothing was read yet");
    click(&mut h, "Read");
    h.run_steps(6);
    assert_eq!(shown(&h, "Cell 1 Voltage value"), "3.700 V");
    assert_eq!(shown(&h, "Raw value"), "0x0e74");
    assert!(disabled(&h, "Write"), "the chip only lets a cell's voltage be read");
}

#[test]
fn a_bit_is_written_to_the_chip_and_read_back() {
    let bench = Bench::new();
    let mut h = bench.registers();
    click(&mut h, "Alarm Enable");
    assert!(disabled(&h, "CB"), "a change starts from a value read");
    click(&mut h, "Read");
    h.run_steps(6);
    click(&mut h, "CB");
    assert_eq!(shown(&h, "New value"), "0xf804");
    assert_eq!(shown(&h, "Raw value"), "0xf800", "not written yet");
    h.snapshot_options("i2c_registers", &sw_ui_testkit::snapshot_options());
    click(&mut h, "Write");
    h.run_steps(12);
    let registers = bench.device.i2cs()[0].registers(MONITOR).expect("the chip");
    assert_eq!(registers[0x66..0x68], [0x04, 0xf8]);
    assert_eq!(shown(&h, "Raw value"), "0xf804", "read back from the chip");
    assert!(disabled(&h, "Write"), "nothing is left to write");
}

#[test]
fn a_chip_that_is_not_there_refuses_with_the_reason_of_the_bus() {
    let bench = Bench::new();
    let mut h = bench.registers();
    type_in(&mut h, "Address of the chip", "0x50");
    click(&mut h, "Cell 1 Voltage");
    click(&mut h, "Read");
    h.run_steps(6);
    assert!(h.query_by_label("Refused: not read: NACK on the address").is_some(), "no chip at 0x50");
    type_in(&mut h, "Address of the chip", "0x");
    assert!(disabled(&h, "Read all"), "no address, no chip");
}

#[test]
fn read_all_reads_every_register() {
    let bench = Bench::new();
    let mut h = bench.registers();
    click(&mut h, "Read all");
    h.run_steps(400);
    assert_eq!(shown(&h, "Cell 1 Voltage value"), "3.700 V");
    assert_eq!(shown(&h, "Alarm Enable value"), "0xf800");
    assert!(!disabled(&h, "Read all"), "all were read");
}

#[test]
fn a_register_is_as_wide_as_the_list_under_its_group() {
    let bench = Bench::new();
    let h = bench.registers();
    let row = |label: &str| h.get_by_label(label).rect();
    let (cell, flags, value) = (row("Cell 1 Voltage"), row("Safety Alert A"), row("Cell 1 Voltage value"));
    assert_eq!((cell.left(), cell.right()), (flags.left(), flags.right()), "the rows share their edges");
    assert!(cell.left() > 0.0, "inside the panel");
    assert!(cell.contains_rect(value), "the value is on its row");
    assert!(row("Cells").bottom() <= cell.top(), "under the name of its group");
    assert!(row("Alarm").top() > row("Stack Voltage").bottom());
}

#[test]
fn a_button_that_is_off_says_why_in_its_card() {
    let bench = Bench::new();
    let mut h = bench.commander();
    assert!(disabled(&h, "Undo remove"), "no row was removed");
    h.get_by_label("Undo remove").hover();
    h.run_steps(60);
    assert!(h.query_by_label("Off: No row was removed").is_some(), "the reason, in place of what it does");
}
