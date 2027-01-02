//! The register editor, headless through `egui_kittest`, over a chip in memory: the person picks a register, reads
//! it, changes its bits by clicking and typing, and writes it.

use egui::{Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::sync::Arc;
use sw_regmap::{
    Access, AddressStep, AddressWidth, BQ769X2, ByteOrder, ChipField, ChipMap, ChipRegister, ChipScale, ChipValue, RegisterWidth,
};
use sw_regmap_ui::{Reach, RegisterEditor};

/// Room for the list beside the detail.
const WIDE: Vec2 = vec2(900.0, 700.0);
/// Room for one of them only.
const SLIM: Vec2 = vec2(420.0, 900.0);

/// The editor over a chip whose bytes are `memory`, each at the address of one byte.
struct Bench {
    editor: RegisterEditor,
    memory: Vec<u8>,
    /// What the panel drew in the detail: the names of the registers it was asked for.
    beside: Vec<String>,
    /// How many widgets a tile that still loads showed before the editor.
    before: usize,
}

impl Bench {
    /// A frame, after the requests the frame before asked for were answered.
    fn ui(&mut self, ui: &mut egui::Ui) {
        while let Some(request) = self.editor.take_request() {
            let (from, value) = request.write.split_first().expect("the register's address");
            let from = usize::from(*from);
            let answer = match request.read {
                Some(wide) => self.memory.get(from..from + wide).map(<[u8]>::to_vec),
                None => self.memory.get_mut(from..from + value.len()).map(|held| {
                    held.copy_from_slice(value);
                    Vec::new()
                }),
            };
            self.editor.answered(request.ticket, answer.ok_or_else(|| "NACK on byte 1".to_owned()));
        }
        ui.skip_ahead_auto_ids(self.before);
        let beside = &mut self.beside;
        self.editor.ui_with(ui, &mut |ui, register| {
            beside.push(register.name.to_string());
            ui.label("Read again");
        });
    }
}

/// The editor of `map` in `size`, over a chip that holds `memory`.
fn open(map: ChipMap, memory: Vec<u8>, size: Vec2) -> Harness<'static, Bench> {
    let bench = Bench {
        editor: RegisterEditor::new(Arc::new(map)),
        memory,
        beside: Vec::new(),
        before: 0,
    };
    let mut h = Harness::builder()
        .with_context_setup(ve_theme::setup)
        .with_size(size)
        .build_ui_state(|ui, bench: &mut Bench| bench.ui(ui), bench);
    h.run_steps(4);
    h
}

/// A chip with a flag register that only is read, one to write with a field of three bits, one whose bits are cleared
/// by a 1, and a number of four bytes, all high byte first.
fn sensor() -> ChipMap {
    let field = |name: &'static str, high, low, values: &[&'static str]| ChipField {
        name: name.into(),
        high,
        low,
        description: "What the test says".into(),
        values: values.iter().map(|&value| value.into()).collect(),
    };
    let register = |name: &'static str, address, access, value| ChipRegister {
        name: name.into(),
        address,
        width: RegisterWidth::One,
        order: ByteOrder::HighFirst,
        access,
        description: "A register for tests".into(),
        value,
    };
    let scale = ChipScale {
        signed: true,
        times: 1,
        divide: 1000,
        plus: 0,
        decimals: 0,
        unit: "Pa".into(),
    };
    let map = ChipMap {
        id: "sensor".into(),
        chip: "Sensor".into(),
        description: "A chip for tests".into(),
        address: None,
        register_address: AddressWidth::One,
        step: AddressStep::Byte,
        check: None,
        registers: vec![
            register("Status", 0, Access::Read, ChipValue::Bits(vec![field("BUSY", 7, 7, &[])])),
            register(
                "Control",
                1,
                Access::ReadWrite,
                ChipValue::Bits(vec![field("ON", 7, 7, &[]), field("RATE", 2, 0, &["1 Hz", "10 Hz"])]),
            ),
            register(
                "Events",
                2,
                Access::ClearBits,
                ChipValue::Bits(vec![field("HOT", 1, 1, &[]), field("COLD", 0, 0, &[])]),
            ),
            ChipRegister {
                width: RegisterWidth::Four,
                ..register("Pressure", 4, Access::ReadWrite, ChipValue::Number(scale))
            },
        ],
        groups: Vec::new(),
    };
    map.check_limits().expect("a map the app takes");
    map
}

/// What the chip of [sensor] holds: busy; on, at 1 Hz, with a reserved bit set; hot and cold; 101325 Pa.
fn held() -> Vec<u8> {
    let mut memory = vec![0x80, 0x90, 0x03, 0x00];
    memory.extend(101_325_000_i32.to_be_bytes());
    memory
}

/// Clicks the one control named `label` and lets what it asked for end.
fn click(h: &mut Harness<'_, Bench>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(6);
}

/// What the control named `label` shows.
fn shown(h: &Harness<'_, Bench>, label: &str) -> String {
    h.get_by_label(label).accesskit_node().value().unwrap_or_default()
}

/// Whether the control named `label` is off.
fn disabled(h: &Harness<'_, Bench>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

/// Whether the bit named `label` is a 1.
fn set(h: &Harness<'_, Bench>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
}

#[test]
fn it_opens_without_a_register_and_reads_nothing() {
    let h = open(sensor(), held(), WIDE);
    assert!(h.query_by_label_contains("Pick a register").is_some(), "the detail asks for one");
    assert!(h.query_by_label("Write").is_none(), "there is nothing to write");
    assert!(h.state().editor.picked().is_none());
    assert!(h.state().beside.is_empty(), "the panel has no register to add to");
    assert_eq!(shown(&h, "Control value"), "–");
}

#[test]
fn a_bit_clicked_is_written_only_by_write() {
    let mut h = open(sensor(), held(), WIDE);
    click(&mut h, "Control");
    assert!(disabled(&h, "ON"), "a change starts from a value read");
    click(&mut h, "Read");
    assert!(set(&h, "ON"));
    assert!(disabled(&h, "Write"), "nothing was changed");
    assert!(disabled(&h, "Take back"));

    click(&mut h, "ON");
    assert!(!set(&h, "ON"));
    assert_eq!((shown(&h, "Raw value"), shown(&h, "New value")), ("0x90".to_owned(), "0x00".to_owned()));
    assert_eq!(h.state().memory[1], 0x90, "nothing reached the chip");

    click(&mut h, "Take back");
    assert!(set(&h, "ON"));
    assert_eq!(shown(&h, "New value"), "0x80", "the reserved bit is not written");

    click(&mut h, "RATE bit 0");
    assert!(h.query_by_label("10 Hz instead of 1 Hz").is_some(), "the field as a whole");
    click(&mut h, "Write");
    assert_eq!(h.state().memory[1], 0x81);
    assert_eq!(shown(&h, "Raw value"), "0x81", "read back from the chip");
    assert!(disabled(&h, "Write"), "nothing is left to write");
}

#[test]
fn a_reserved_bit_and_a_register_to_read_take_no_click() {
    let mut h = open(sensor(), held(), WIDE);
    click(&mut h, "Control");
    click(&mut h, "Read");
    assert!(disabled(&h, "Reserved bit 4"));
    assert!(set(&h, "Reserved bit 4"), "its value shows all the same");
    click(&mut h, "Reserved bit 4");
    assert!(disabled(&h, "Write"), "nothing was changed");

    click(&mut h, "Status");
    click(&mut h, "Read");
    assert!(set(&h, "BUSY"));
    assert!(disabled(&h, "BUSY"));
    assert!(disabled(&h, "Write"));
    h.get_by_label("Write").hover();
    h.run_steps(60);
    assert!(h.query_by_label_contains("only lets this register be read").is_some(), "the reason in its card");
}

#[test]
fn a_bit_a_written_1_clears_shows_what_will_be_left() {
    let mut h = open(sensor(), held(), WIDE);
    click(&mut h, "Events");
    click(&mut h, "Read");
    assert!(set(&h, "HOT") && set(&h, "COLD"));
    click(&mut h, "HOT");
    assert_eq!(shown(&h, "New value"), "0x02");
    assert!(!set(&h, "HOT") && set(&h, "COLD"));
}

#[test]
fn a_number_of_four_bytes_is_read_typed_and_written() {
    let mut h = open(sensor(), held(), WIDE);
    click(&mut h, "Pressure");
    click(&mut h, "Read");
    assert_eq!(shown(&h, "Pressure value"), "101325 Pa");
    assert_eq!(shown(&h, "Value"), "101325 Pa");
    assert_eq!(shown(&h, "Raw value"), "0x060a18c8");
    h.get_by_label("New value").focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.get_by_label("New value").type_text("fffffc18");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert!(h.query_by_label("reads as -1 Pa").is_some());
    click(&mut h, "Write");
    assert_eq!(h.state().memory[4..8], [0xff, 0xff, 0xfc, 0x18]);
    assert_eq!(shown(&h, "Pressure value"), "-1 Pa");
}

#[test]
fn read_all_reads_every_register_of_the_map() {
    let mut h = open(sensor(), held(), WIDE);
    click(&mut h, "Read all");
    h.run_steps(6);
    let values = ["Status", "Control", "Events", "Pressure"].map(|name| shown(&h, &format!("{name} value")));
    assert_eq!(values, ["0x80", "0x90", "0x03", "101325 Pa"]);
    assert!(!disabled(&h, "Read all"), "all were read");
}

#[test]
fn the_panel_draws_its_own_part_of_the_register_picked() {
    let mut h = open(sensor(), held(), WIDE);
    click(&mut h, "Pressure");
    assert!(h.query_by_label("Read again").is_some());
    assert_eq!(h.state().beside.last().map(String::as_str), Some("Pressure"));
    assert_eq!(h.state().editor.picked().map(|register| register.address), Some(4));
}

#[test]
fn a_bus_that_cannot_be_used_turns_the_controls_off_with_its_reason() {
    let mut h = open(sensor(), held(), WIDE);
    click(&mut h, "Control");
    h.state_mut().editor.set_reach(Reach::NotNow("the bus is off".to_owned()));
    h.run_steps(4);
    assert!(disabled(&h, "Read all"));
    assert!(disabled(&h, "Read"));
    h.get_by_label("Read").hover();
    h.run_steps(60);
    assert!(h.query_by_label_contains("the bus is off").is_some());
}

#[test]
fn in_a_narrow_tile_the_list_stands_above_the_register() {
    let mut h = open(sensor(), held(), SLIM);
    click(&mut h, "Control");
    let (list, write) = (h.get_by_label("Pressure").rect(), h.get_by_label("Write").rect());
    assert!(write.top() > list.bottom(), "the detail is below the list");
    assert!(write.right() <= SLIM.x, "inside the tile");
}

#[test]
fn a_click_on_a_group_counts_while_the_tile_around_it_still_loads() {
    let mut h = open(ChipMap::from(&BQ769X2), vec![0; 0x100], vec2(900.0, 1500.0));
    let head = h.get_by_label("Cells").rect().center();
    h.hover_at(head);
    h.step();
    h.drag_at(head);
    h.step();
    // a line of the tile comes between the press and the release
    h.state_mut().before = 1;
    h.step();
    h.drop_at(head);
    h.run_steps(2);
    assert!(h.query_by_label("Cell 1 Voltage").is_some(), "the group is open");
}

#[test]
fn a_map_of_the_app_shows_its_groups() {
    let mut h = open(ChipMap::from(&BQ769X2), vec![0; 0x100], vec2(900.0, 1500.0));
    assert!(h.query_by_label("Cell 1 Voltage").is_none(), "nothing was read of the group, so it is folded");
    h.get_by_label("Cells").click();
    h.run_steps(2);
    let top = |label: &str| h.get_by_label(label).rect().top();
    assert!(top("Cells") < top("Cell 1 Voltage"), "a register stands under the name of its group");
    assert_eq!(shown(&h, "Cell 1 Voltage value"), "– V");
}
