//! An I2C transaction as text: its chip and bytes in hex, the same wherever a person or an agent reads them.

use ww_i2c::I2cAddress;

/// `addr` as `sw_i2c::text::parse_address` reads it back: `0x50`, `0x050`.
#[must_use]
pub fn address_text(addr: I2cAddress) -> String {
    match addr {
        I2cAddress::Seven(seven) => format!("0x{:02X}", seven.value()),
        I2cAddress::Ten(ten) => format!("0x{:03X}", ten.value()),
    }
}

/// `bytes` as `sw_i2c::text::parse_bytes` reads them back: `01 A0 FF`.
#[must_use]
pub fn bytes_text(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 3);
    for (at, byte) in bytes.iter().enumerate() {
        if at > 0 {
            text.push(' ');
        }
        text.push_str(&format!("{byte:02X}"));
    }
    text
}
