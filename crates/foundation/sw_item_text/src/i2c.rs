//! An I2C transaction as text: one line and its facts, its chip and bytes in hex, the same wherever a person or an
//! agent reads them.

use crate::i2c::{I2cCallOwned, I2cOutcomeOwned, I2cPartOwned};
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

impl I2cOutcomeOwned {
    /// How the transaction ended, in a word or a few: `done`, `NACK on the address`.
    #[must_use]
    pub fn said(&self) -> String {
        match self {
            I2cOutcomeOwned::Done => "done".to_owned(),
            I2cOutcomeOwned::Nack { byte: Some(0), .. } => "NACK on the address".to_owned(),
            I2cOutcomeOwned::Nack { part, byte: Some(byte) } => format!("NACK on byte {byte} of part {}", u16::from(*part) + 1),
            I2cOutcomeOwned::Nack { byte: None, .. } => "NACK".to_owned(),
            I2cOutcomeOwned::Failed { .. } => "failed".to_owned(),
            I2cOutcomeOwned::Unknown(_) => "of a later version".to_owned(),
        }
    }
}

impl I2cPartOwned {
    /// The part as a bus monitor shows it: `W 10 AB`, `R 71`; a read that returned nothing names how many bytes it
    /// asked for: `R ×2`; a part of a later version is `?`.
    #[must_use]
    pub fn line(&self) -> String {
        match self {
            I2cPartOwned::Write { data } => format!("W {}", bytes_text(data)),
            I2cPartOwned::Read { len, data } if data.is_empty() => format!("R ×{}", len.get()),
            I2cPartOwned::Read { data, .. } => format!("R {}", bytes_text(data)),
            I2cPartOwned::Unknown(_) => "?".to_owned(),
        }
    }
}

impl I2cCallOwned {
    /// The chip and the parts, with the outcome when it was not done: `0x68 W 75 R 71`, `0x50 R ×1: NACK on the
    /// address`.
    #[must_use]
    pub fn line(&self) -> String {
        let mut line = address_text(self.addr);
        for part in self.parts.iter() {
            line.push(' ');
            line.push_str(&part.line());
        }
        match &self.outcome {
            I2cOutcomeOwned::Done => line,
            outcome => format!("{line}: {}", outcome.said()),
        }
    }

    /// What the transaction's details show below its line, by name: the chip, the outcome, each part.
    #[must_use]
    pub fn facts(&self) -> Vec<(&'static str, String)> {
        let mut facts = vec![("chip", address_text(self.addr)), ("outcome", self.outcome.said())];
        if let I2cOutcomeOwned::Failed { error } = &self.outcome {
            facts.push(("error", error.as_str().to_owned()));
        }
        for part in self.parts.iter() {
            facts.push(match part {
                I2cPartOwned::Write { data } => ("write", bytes_text(data)),
                I2cPartOwned::Read { len, data } if data.is_empty() => ("read", format!("none of {len}")),
                I2cPartOwned::Read { data, .. } => ("read", bytes_text(data)),
                I2cPartOwned::Unknown(_) => ("part", "of a later version".to_owned()),
            });
        }
        facts
    }
}

#[cfg(test)]
mod tests {
    use crate::i2c::{I2cCallOwned, I2cOutcomeOwned, I2cPartOwned};
    use ww_api::prelude::MaxLen;
    use ww_i2c::I2cAddress;
    use ww_si::{Bytes, Nanos};

    fn call(parts: Vec<I2cPartOwned>, outcome: I2cOutcomeOwned) -> I2cCallOwned {
        I2cCallOwned {
            start: Nanos::new(5),
            end: Nanos::new(9),
            addr: I2cAddress::seven(0x68).expect("7-bit"),
            parts: MaxLen::new(parts).expect("few parts"),
            outcome,
        }
    }

    fn write(data: &[u8]) -> I2cPartOwned {
        I2cPartOwned::Write { data: MaxLen::new(data.to_vec()).expect("short") }
    }

    fn read(len: u16, data: &[u8]) -> I2cPartOwned {
        I2cPartOwned::Read {
            len: Bytes::new(len),
            data: MaxLen::new(data.to_vec()).expect("short"),
        }
    }

    #[test]
    fn a_call_reads_as_a_bus_monitor_shows_it() {
        let done = call(vec![write(&[0x75]), read(1, &[0x71])], I2cOutcomeOwned::Done);
        assert_eq!(done.line(), "0x68 W 75 R 71");
        assert_eq!(
            done.facts(),
            [
                ("chip", "0x68".to_owned()),
                ("outcome", "done".to_owned()),
                ("write", "75".to_owned()),
                ("read", "71".to_owned())
            ]
        );
        let nack = call(vec![read(2, &[])], I2cOutcomeOwned::Nack { part: 0, byte: Some(0) });
        assert_eq!(nack.line(), "0x68 R ×2: NACK on the address");
        let late = I2cOutcomeOwned::Nack { part: 0, byte: Some(2) };
        assert_eq!(late.said(), "NACK on byte 2 of part 1");
    }

    #[test]
    fn a_failed_call_names_its_error() {
        let error = MaxLen::new("the bus is held low".to_owned()).expect("short");
        let failed = call(vec![write(&[0x01])], I2cOutcomeOwned::Failed { error });
        assert_eq!(failed.line(), "0x68 W 01: failed");
        assert!(failed.facts().contains(&("error", "the bus is held low".to_owned())));
    }
}
