//! An I2C transaction of a bus's track as a person and an agent read it (I2C-2, AI-20): its bytes as a bus monitor
//! shows them, its class by outcome, its facts as rows and fields.

use sw_describe::{Describe, Description, FieldDef, Holds, ItemKind, Tone};
use sw_item_text::{ItemText, address_text};
use sw_items::ITEMS_CRATE;
use sw_items::i2c::{I2C_CALL_PATH, I2cCallOwned, I2cOutcomeOwned, I2cPartOwned};
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;

/// Class of a transaction every byte of which was acknowledged.
pub const CALL_DONE: u8 = 0;
/// Class of a transaction the chip did not acknowledge.
pub const CALL_NACK: u8 = 1;
/// Class of a transaction the bus or the device failed.
pub const CALL_FAILED: u8 = 2;

/// The fields of a transaction: those of [ItemText::facts], a read and a write once.
const FIELDS: &[FieldDef] = &[
    FieldDef::text("chip"),
    FieldDef::text("outcome"),
    FieldDef::text("error"),
    FieldDef::bytes("write"),
    FieldDef::bytes("read"),
    FieldDef::text("part"),
];

/// Tells an [I2cCallOwned] in shrink_wrap bytes, as a bus's I2C track stores it.
#[derive(Clone, Copy, Debug, Default)]
pub struct CallDescriber;

fn class_of(outcome: &I2cOutcomeOwned) -> u8 {
    match outcome {
        I2cOutcomeOwned::Done => CALL_DONE,
        I2cOutcomeOwned::Nack { .. } => CALL_NACK,
        I2cOutcomeOwned::Failed { .. } | I2cOutcomeOwned::Unknown(_) => CALL_FAILED,
    }
}

/// The chip and what was done with it, each kind of part once: `0x68 write, read`.
fn title(call: &I2cCallOwned) -> String {
    let mut done: Vec<&str> = Vec::new();
    for part in call.parts.iter() {
        let word = match part {
            I2cPartOwned::Write { .. } => "write",
            I2cPartOwned::Read { .. } => "read",
            I2cPartOwned::Unknown(_) => "part of a later version",
        };
        if !done.contains(&word) {
            done.push(word);
        }
    }
    format!("{} {}", address_text(call.addr), done.join(", ")).trim_end().to_owned()
}

impl Describe for CallDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: ITEMS_CRATE, path: I2C_CALL_PATH }
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        Some(FIELDS)
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "I2C transactions",
            hover: "Each transaction this app made on the bus, from the request to its answer.",
        })
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let call = I2cCallOwned::from_ww_bytes_owned(payload).ok()?;
        let class = class_of(&call.outcome);
        let told = Description::new(call.line(), address_text(call.addr), class);
        let mut told = told.titled(title(&call)).like("transaction".to_owned());
        let tone = if class == CALL_DONE { Tone::Plain } else { Tone::Error };
        for (name, text) in call.facts() {
            let row = told.row(name, text.clone());
            match name {
                "chip" => row.in_title(),
                "outcome" => row.mark().outcome(tone),
                _ => row.main(),
            };
            told.text(name, text);
        }
        Some(told)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_describe::Place;
    use ww_api::prelude::MaxLen;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
    use ww_i2c::I2cAddress;
    use ww_si::{Bytes, Nanos};

    fn payload(outcome: I2cOutcomeOwned) -> Vec<u8> {
        let call = I2cCallOwned {
            start: Nanos::new(5),
            end: Nanos::new(9),
            addr: I2cAddress::seven(0x68).expect("7-bit"),
            parts: MaxLen::new(vec![I2cPartOwned::Read {
                len: Bytes::new(1),
                data: MaxLen::new(vec![0x71]).expect("short"),
            }])
            .expect("one part"),
            outcome,
        };
        call.to_ww_bytes_owned().expect("the call encodes")
    }

    #[test]
    fn a_call_is_told_by_its_bytes_and_classed_by_its_outcome() {
        let done = CallDescriber.describe(&payload(I2cOutcomeOwned::Done), 0, 3).expect("a call");
        assert_eq!((done.line.as_str(), done.short.as_str(), done.class), ("0x68 R 71", "0x68", CALL_DONE));
        assert_eq!(done.title.as_deref(), Some("0x68 read"));
        let rows: Vec<_> = done.rows().iter().map(|row| (&*row.name, row.text.as_str(), row.place)).collect();
        let done_well = Place::Key(Tone::Plain);
        assert_eq!(
            rows,
            [
                ("chip", "0x68", Place::Title),
                ("outcome", "done", done_well),
                ("read", "71", Place::Main)
            ]
        );
        let fields: Vec<_> = done.fields().iter().map(|field| (&*field.name, field.value.to_string())).collect();
        assert_eq!(
            fields,
            [
                ("chip", "0x68".to_owned()),
                ("outcome", "done".to_owned()),
                ("read", "71".to_owned())
            ]
        );
        let nack = CallDescriber
            .describe(&payload(I2cOutcomeOwned::Nack { part: 0, byte: Some(0) }), 0, 3)
            .expect("a call");
        assert_eq!(nack.class, CALL_NACK);
        let trouble = nack.rows().iter().find(|row| row.place == Place::Key(Tone::Error)).expect("an outcome in red");
        assert_eq!(trouble.text, "NACK on the address");
        assert!(CallDescriber.describe(&[0xff], 0, 3).is_none(), "a payload that is no call is told as none");
    }

    #[test]
    fn it_declares_every_field_it_tells() {
        let told = CallDescriber.describe(&payload(I2cOutcomeOwned::Done), 0, 3).expect("a call");
        assert!(told.fields().iter().all(|field| FIELDS.iter().any(|def| def.takes(field))), "{told:?}");
    }
}
