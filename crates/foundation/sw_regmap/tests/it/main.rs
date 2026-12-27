//! What the register maps hold, and how their values read.

mod chip_map;
mod file;
mod fuzzed;
mod manual;

use sw_regmap::{Access, BQ769X2, MAPS, Register, RegisterMap, Value, Width};

/// The longest name `library.regmap` takes.
const NAME_MAX: usize = 64;
/// The longest description `library.regmap` takes.
const DESCRIPTION_MAX: usize = 256;

/// The BQ769x2's register at `address`.
fn register(address: u8) -> &'static Register {
    BQ769X2.register(address).expect("the map has it")
}

/// The text of the BQ769x2's register at `address` when it holds `raw`.
fn text(address: u8, raw: u16) -> String {
    register(address).text(raw)
}

#[test]
fn a_cell_voltage_reads_in_volts() {
    assert_eq!(text(0x14, 3700), "3.700 V");
    assert_eq!(text(0x32, 5), "0.005 V");
    // a cell connected the wrong way round
    assert_eq!(text(0x14, 0xfff6), "-0.010 V");
}

#[test]
fn a_temperature_reads_in_degrees() {
    // 298.1 K and 263.1 K
    assert_eq!(text(0x70, 2981), "24.95 °C");
    assert_eq!(text(0x70, 2631), "-10.05 °C");
}

#[test]
fn a_current_keeps_its_sign_and_the_unit_the_chip_chose() {
    assert_eq!(text(0x3a, 0xff9c), "-100 userA");
}

#[test]
fn bits_read_by_their_names() {
    assert_eq!(text(0x03, 0b1000_0100), "SCD, CUV");
    assert_eq!(text(0x03, 0), "no bit set");
}

#[test]
fn a_field_of_two_bits_names_its_value() {
    assert_eq!(text(0x12, 0x0301), "SEC SEALED, CFGUPDATE");
    assert_eq!(text(0x12, 0x0004), "SEC not initialized, SLEEP_EN");
}

#[test]
fn bytes_of_the_bus_become_the_value_and_back() {
    let cell = register(0x14);
    assert_eq!(cell.from_bus(&[0x74, 0x0e]), Some(3700));
    assert_eq!(cell.to_bus(3700), [0x74, 0x0e]);
    assert_eq!(cell.from_bus(&[0x74]), None, "half a register is no value");
    let status = register(0x03);
    assert_eq!(status.from_bus(&[0x84]), Some(0x84));
    assert_eq!(status.to_bus(0x84), [0x84]);
}

#[test]
fn only_the_alarm_registers_can_be_written() {
    let writable: Vec<_> = BQ769X2.registers.iter().filter(|r| r.access != Access::Read).map(|r| (r.name, r.access)).collect();
    assert_eq!(writable, [("Alarm Status", Access::ClearBits), ("Alarm Enable", Access::ReadWrite)]);
}

#[test]
fn a_command_is_found_by_its_number() {
    assert_eq!(BQ769X2.command(0x0075).map(|c| c.name), Some("DASTATUS5"));
    assert!(BQ769X2.command(0x9180).is_none(), "an address of the data memory is no command");
}

#[test]
fn every_map_is_in_order_and_fits_the_library() {
    for map in MAPS {
        assert_eq!(MAPS.iter().filter(|other| other.id == map.id).count(), 1, "{}", map.id);
        assert!(map.address < 0x80, "{}", map.id);
        fits(map.id, map.description);
        fits(map.chip, map.description);
        registers_are_in_order(map);
        commands_are_in_order(map);
    }
}

#[test]
fn every_register_is_in_one_group() {
    for map in MAPS {
        for register in map.registers {
            assert_eq!(map.groups.iter().filter(|group| group.holds(register)).count(), 1, "{}", register.name);
        }
        assert!(map.groups.iter().all(|group| map.registers_of(group).next().is_some()), "{}", map.id);
    }
    let names = |name| {
        let group = BQ769X2.groups.iter().find(|group| group.name == name).expect("a group");
        BQ769X2.registers_of(group).map(|register| register.name).collect::<Vec<_>>()
    };
    assert_eq!(names("Status"), ["Control Status", "Battery Status"]);
    assert_eq!(names("Cells").len(), 16);
}

/// Holds the registers to a rising order, unique names and fields that lie inside them.
fn registers_are_in_order(map: &RegisterMap) {
    let mut free = 0;
    for register in map.registers {
        let start = usize::from(register.address);
        assert!(start >= free, "{} overlaps the register before it", register.name);
        free = start + register.width.takes();
        assert_eq!(map.registers.iter().filter(|other| other.name == register.name).count(), 1, "{}", register.name);
        fits(register.name, register.description);
        fields_are_in_order(register);
    }
}

/// Holds the fields of `register` to a falling order inside its width.
fn fields_are_in_order(register: &Register) {
    let mut above = match register.width {
        Width::Byte => 8,
        Width::Word => 16,
    };
    for field in register.fields() {
        assert!(field.high < above && field.low <= field.high, "{} of {}", field.name, register.name);
        above = field.low;
        fits(field.name, field.description);
        let named = if field.is_one_bit() { 0 } else { 1 << (field.high - field.low + 1) };
        assert_eq!(field.values.len(), named, "{} of {}", field.name, register.name);
    }
    assert!(matches!(register.value, Value::Number(_)) || !register.fields().is_empty(), "{}", register.name);
}

/// Holds the commands to a rising order.
fn commands_are_in_order(map: &RegisterMap) {
    assert!(map.commands.is_sorted_by(|a, b| a.number < b.number), "{}", map.id);
    for command in map.commands {
        fits(command.name, command.description);
    }
}

/// Holds a name and a description to the limits of `library.regmap`.
fn fits(name: &str, description: &str) {
    assert!((1..=NAME_MAX).contains(&name.len()), "{name}");
    assert!((1..=DESCRIPTION_MAX).contains(&description.len()), "{name}");
}
