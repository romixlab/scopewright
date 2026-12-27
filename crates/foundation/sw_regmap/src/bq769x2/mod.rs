//! Texas Instruments' BQ76952 battery monitor, of the BQ769x2 family, from its Technical Reference Manual SLUUBY2B
//! (revised May 2022). `tests/it/manual.rs` holds the map to the manual's tables.
//!
//! The BQ76942 and BQ769142 have manuals of their own, which the map was not checked against.

mod commands;
mod fields;

use crate::map::{Access, Check, Field, Group, Register, RegisterMap, Scale, Value, Width};
use commands::COMMANDS;

/// The direct commands and subcommands of the BQ76952; its address is from section 9.2, page 74.
pub static BQ769X2: RegisterMap = RegisterMap {
    id: "bq769x2",
    chip: "TI BQ76952",
    description: "Battery monitor and protector for 3 to 16 cells. The registers are its direct commands. \
                  The BQ76942 and BQ769142 are close relatives; the map was not checked for them.",
    address: 0x08,
    check: Some(DEVICE_NUMBER),
    registers: REGISTERS,
    groups: GROUPS,
    commands: COMMANDS,
};

/// The subcommand DEVICE_NUMBER, 0x0001: written to 0x3e, the lower byte first, it puts the number 0x7695 at 0x40.
const DEVICE_NUMBER: Check = Check { ask: &[0x3e, 0x01, 0x00], from: &[0x40], expect: &[0x95, 0x76] };

/// The direct commands by what they are about, in the order of the manual's chapter 12.2 and Table 12-1.
const GROUPS: &[Group] = &[
    group("Status", &[(0x00, 0x00), (0x12, 0x12)]),
    group("Safety", &[(0x02, 0x07)]),
    group("Permanent fail", &[(0x0a, 0x11)]),
    group("Cells", &[(0x14, 0x32)]),
    group("Voltages and current", &[(0x34, 0x3a)]),
    group("Alarm", &[(0x62, 0x66)]),
    group("Temperatures", &[(0x68, 0x7a)]),
    group("FETs", &[(0x7f, 0x7f)]),
];

/// The group `name` of the registers in `stretches`.
const fn group(name: &'static str, stretches: &'static [(u8, u8)]) -> Group {
    Group { name, stretches }
}

/// A register of one byte whose bits are `fields`, only read.
const fn flags(address: u8, name: &'static str, description: &'static str, fields: &'static [Field]) -> Register {
    Register {
        name,
        address,
        width: Width::Byte,
        access: Access::Read,
        description,
        value: Value::Bits(fields),
    }
}

/// A register of two bytes, the lower one first (section 3.3), whose bits are `fields`.
const fn word(address: u8, name: &'static str, access: Access, description: &'static str, fields: &'static [Field]) -> Register {
    Register {
        name,
        address,
        width: Width::Word,
        access,
        description,
        value: Value::Bits(fields),
    }
}

/// A measurement: a signed number of two bytes, only read.
const fn measured(address: u8, name: &'static str, description: &'static str, scale: Scale) -> Register {
    Register {
        name,
        address,
        width: Width::Word,
        access: Access::Read,
        description,
        value: Value::Number(scale),
    }
}

/// The voltage of a cell, in millivolts on the bus: Table 4-1, page 17.
const fn cell(address: u8, name: &'static str) -> Register {
    let scale = Scale { signed: true, times: 1, plus: 0, decimals: 3, unit: "V" };
    measured(
        address,
        name,
        "Voltage of this cell. Above about 6 V, out of its range, the chip may report -6.06 V.",
        scale,
    )
}

/// A value in a unit the chip's DA Configuration chooses: section 4.3, page 20, for userA; chapter 13 for userV.
const fn chosen(address: u8, name: &'static str, description: &'static str, unit: &'static str) -> Register {
    let scale = Scale { signed: true, times: 1, plus: 0, decimals: 0, unit };
    measured(address, name, description, scale)
}

/// A temperature, in tenths of a kelvin on the bus: Table 12-1, page 93.
const fn temperature(address: u8, name: &'static str, description: &'static str) -> Register {
    let scale = Scale { signed: true, times: 10, plus: -27_315, decimals: 2, unit: "°C" };
    measured(address, name, description, scale)
}

/// What a pin's temperature register says of itself.
const PIN: &str = "Temperature of the thermistor on this pin. \
                   Not a temperature when the pin is set up as an ADC input: it then counts millivolts.";
/// What a voltage in userV says of its unit.
const USER_VOLTAGE: &str = "In userV: 1 mV or 10 mV, as the chip's DA Configuration setting says.";

/// The direct commands: Table 12-1, pages 91 to 93.
const REGISTERS: &[Register] = &[
    word(
        0x00,
        "Control Status",
        Access::Read,
        "State of the load detection and of deep sleep. The manual advises against writing it.",
        fields::CONTROL_STATUS,
    ),
    flags(0x02, "Safety Alert A", "Protections about to trip: voltage and current.", fields::SAFETY_A),
    flags(0x03, "Safety Status A", "Protections that tripped: voltage and current.", fields::SAFETY_A),
    flags(0x04, "Safety Alert B", "Protections about to trip: temperature.", fields::SAFETY_B),
    flags(0x05, "Safety Status B", "Protections that tripped: temperature.", fields::SAFETY_B),
    flags(
        0x06,
        "Safety Alert C",
        "Protections about to trip: latched ones and the precharge timeout.",
        fields::SAFETY_ALERT_C,
    ),
    flags(
        0x07,
        "Safety Status C",
        "Protections that tripped: latched ones, the precharge timeout and the watchdog.",
        fields::SAFETY_STATUS_C,
    ),
    flags(0x0a, "PF Alert A", "Permanent failures about to trip: cells and FETs.", fields::PF_A),
    flags(0x0b, "PF Status A", "Permanent failures that tripped: cells and FETs.", fields::PF_A),
    flags(
        0x0c,
        "PF Alert B",
        "Permanent failures about to trip: FETs, imbalance and the second protector.",
        fields::PF_B,
    ),
    flags(
        0x0d,
        "PF Status B",
        "Permanent failures that tripped: FETs, imbalance and the second protector.",
        fields::PF_B,
    ),
    flags(0x0e, "PF Alert C", "Permanent failures about to trip: inside the chip.", fields::PF_ALERT_C),
    flags(0x0f, "PF Status C", "Permanent failures that tripped: inside the chip.", fields::PF_STATUS_C),
    flags(0x10, "PF Alert D", "Permanent failure about to trip: the top of the stack.", fields::PF_D),
    flags(0x11, "PF Status D", "Permanent failure that tripped: the top of the stack.", fields::PF_D),
    word(
        0x12,
        "Battery Status",
        Access::Read,
        "Mode, security and faults of the chip.",
        fields::BATTERY_STATUS,
    ),
    cell(0x14, "Cell 1 Voltage"),
    cell(0x16, "Cell 2 Voltage"),
    cell(0x18, "Cell 3 Voltage"),
    cell(0x1a, "Cell 4 Voltage"),
    cell(0x1c, "Cell 5 Voltage"),
    cell(0x1e, "Cell 6 Voltage"),
    cell(0x20, "Cell 7 Voltage"),
    cell(0x22, "Cell 8 Voltage"),
    cell(0x24, "Cell 9 Voltage"),
    cell(0x26, "Cell 10 Voltage"),
    cell(0x28, "Cell 11 Voltage"),
    cell(0x2a, "Cell 12 Voltage"),
    cell(0x2c, "Cell 13 Voltage"),
    cell(0x2e, "Cell 14 Voltage"),
    cell(0x30, "Cell 15 Voltage"),
    cell(0x32, "Cell 16 Voltage"),
    chosen(0x34, "Stack Voltage", USER_VOLTAGE, "userV"),
    chosen(0x36, "PACK Pin Voltage", USER_VOLTAGE, "userV"),
    chosen(0x38, "LD Pin Voltage", USER_VOLTAGE, "userV"),
    chosen(
        0x3a,
        "CC2 Current",
        "Current through the sense resistor, in userA: 0.1, 1, 10 or 100 mA, as the chip's DA Configuration setting says.",
        "userA",
    ),
    word(
        0x62,
        "Alarm Status",
        Access::ClearBits,
        "What raised the ALERT pin; each bit stays until it is cleared.",
        fields::ALARM,
    ),
    word(
        0x64,
        "Alarm Raw Status",
        Access::Read,
        "The alarm sources as they are now, not latched.",
        fields::ALARM,
    ),
    word(
        0x66,
        "Alarm Enable",
        Access::ReadWrite,
        "Which alarm sources reach Alarm Status. After a reset the chip loads its default.",
        fields::ALARM,
    ),
    temperature(0x68, "Int Temperature", "Temperature of the chip itself."),
    temperature(0x6a, "CFETOFF Temperature", PIN),
    temperature(0x6c, "DFETOFF Temperature", PIN),
    temperature(0x6e, "ALERT Temperature", PIN),
    temperature(0x70, "TS1 Temperature", PIN),
    temperature(0x72, "TS2 Temperature", PIN),
    temperature(0x74, "TS3 Temperature", PIN),
    temperature(0x76, "HDQ Temperature", PIN),
    temperature(0x78, "DCHG Temperature", PIN),
    temperature(0x7a, "DDSG Temperature", PIN),
    flags(0x7f, "FET Status", "Which FETs and pins are driven.", fields::FET_STATUS),
];
