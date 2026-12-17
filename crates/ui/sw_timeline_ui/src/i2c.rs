//! How the timeline writes an I2C transaction of a bus's track (I2C-2): its bytes as a bus monitor shows them, its
//! colour by outcome, its tooltip. Its cells are the facts its tooltip lists, for the event table (TL-18).

use eventfull_view::Texts;
use eventfull_view::card::Mark;
use eventfull_view::decode::{Cells, Decoder, Tooltip};
use sw_items::i2c::{I2cCallOwned, I2cOutcomeOwned, address_text};
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;

/// Colour category of a transaction every byte of which was acknowledged.
const CALL_DONE: u8 = 0;
/// Colour category of a transaction the chip did not acknowledge.
const CALL_NACK: u8 = 1;
/// Colour category of a transaction the bus or the device failed.
const CALL_FAILED: u8 = 2;

/// Reads a transaction's payload: an [I2cCallOwned] in shrink_wrap bytes, as a bus's I2C track stores it.
pub(crate) struct I2cCallDecoder;

fn call_of(payload: &[u8]) -> Option<I2cCallOwned> {
    I2cCallOwned::from_ww_bytes_owned(payload).ok()
}

fn category_of(outcome: &I2cOutcomeOwned) -> u8 {
    match outcome {
        I2cOutcomeOwned::Done => CALL_DONE,
        I2cOutcomeOwned::Nack { .. } => CALL_NACK,
        I2cOutcomeOwned::Failed { .. } | I2cOutcomeOwned::Unknown(_) => CALL_FAILED,
    }
}

impl Decoder for I2cCallDecoder {
    fn labels(&self, payload: &[u8], _flags: u32, _digits: u8, out: &mut Texts) {
        let Some(call) = call_of(payload) else { return };
        out.list_str(&call.line());
        out.list_str(&address_text(call.addr));
    }

    fn category(&self, payload: &[u8], _flags: u32) -> Option<u8> {
        call_of(payload).map(|call| category_of(&call.outcome))
    }

    fn tooltip(&self, payload: &[u8], _flags: u32, _digits: u8, out: &mut Tooltip) {
        let Some(call) = call_of(payload) else { return };
        let mark = Mark::Category(category_of(&call.outcome));
        out.title(format_args!("I2C {}", address_text(call.addr)), mark);
        for (name, text) in call.facts() {
            let row = out.row(name, format_args!("{text}"));
            if name == "outcome" {
                row.mark(mark);
            }
        }
    }

    fn cells(&self, payload: &[u8], _flags: u32, out: &mut Cells) -> bool {
        let Some(call) = call_of(payload) else { return false };
        for (name, text) in call.facts() {
            out.text(name, format_args!("{text}"));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_items::i2c::I2cPartOwned;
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

    fn labels(payload: &[u8]) -> Vec<String> {
        let mut texts = Texts::default();
        let start = texts.list_start();
        I2cCallDecoder.labels(payload, 0, 3, &mut texts);
        texts.list(texts.list_since(start)).map(str::to_owned).collect()
    }

    #[test]
    fn a_call_is_labelled_by_its_bytes_and_coloured_by_its_outcome() {
        let done = payload(I2cOutcomeOwned::Done);
        assert_eq!(labels(&done), ["0x68 R 71", "0x68"]);
        assert_eq!(I2cCallDecoder.category(&done, 0), Some(CALL_DONE));
        let nack = payload(I2cOutcomeOwned::Nack { part: 0, byte: Some(0) });
        assert_eq!(I2cCallDecoder.category(&nack, 0), Some(CALL_NACK));
        assert!(labels(&[0xff]).is_empty(), "a payload that is no call draws no label");
    }
}
