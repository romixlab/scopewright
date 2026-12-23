//! Texas Instruments' BQ769x2 battery monitors, from the BQ76952 Technical Reference Manual (SLUUBY2B), chapter 12.

mod commands;
mod fields;

use crate::map::{Access, Field, Register, RegisterMap, Scale, Value, Width};
use commands::COMMANDS;

/// The direct commands and subcommands of the BQ76952, BQ76942 and BQ769142.
pub static BQ769X2: RegisterMap = RegisterMap {
    id: "bq769x2",
    chip: "TI BQ769x2",
    description: "Battery monitors and protectors for 3 to 16 cells: BQ76952, BQ76942 and BQ769142. \
                  The registers are the direct commands.",
    address: 0x08,
    registers: REGISTERS,
    commands: COMMANDS,
};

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

/// A register of two bytes whose bits are `fields`.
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

/// The voltage of a cell, in millivolts on the bus.
const fn cell(address: u8, name: &'static str) -> Register {
    let scale = Scale {
        signed: true,
        times: 1,
        plus: 0,
        decimals: 3,
        unit: "V",
    };
    measured(address, name, "Voltage of this cell.", scale)
}

/// A value in a unit the chip's settings choose.
const fn chosen(address: u8, name: &'static str, description: &'static str, unit: &'static str) -> Register {
    let scale = Scale {
        signed: true,
        times: 1,
        plus: 0,
        decimals: 0,
        unit,
    };
    measured(address, name, description, scale)
}

/// A temperature, in tenths of a kelvin on the bus.
const fn temperature(address: u8, name: &'static str, description: &'static str) -> Register {
    let scale = Scale {
        signed: true,
        times: 10,
        plus: -27_315,
        decimals: 2,
        unit: "°C",
    };
    measured(address, name, description, scale)
}

/// What a pin's temperature register says of itself.
const PIN: &str = "Temperature of the thermistor on this pin. \
                   Not a temperature when the pin is set up as an ADC input: it then counts millivolts.";
/// What a voltage in userV says of its unit.
const USER_VOLTAGE: &str = "In userV: the chip's DA Configuration setting says how much one is.";

/// The direct commands.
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
    word(0x12, "Battery Status", Access::Read, "Mode, security and faults of the chip.", fields::BATTERY_STATUS),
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
        "Current through the sense resistor, in userA: the chip's DA Configuration setting says how much one is.",
        "userA",
    ),
    word(
        0x62,
        "Alarm Status",
        Access::ClearBits,
        "What raised the ALERT pin; each bit stays until it is cleared.",
        fields::ALARM,
    ),
    word(0x64, "Alarm Raw Status", Access::Read, "The alarm sources as they are now, not latched.", fields::ALARM),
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
