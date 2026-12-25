//! The items a decoder script reads, as values.

use crate::head::Reads;
use crate::value::Value;
use sw_decode_api::ItemType;
use sw_items::i2c::{I2C_CALL_PATH, I2cCallOwned, I2cOutcomeOwned, I2cPartOwned};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_i2c::I2cAddress;
use ww_uart::RxChunkOwned;

/// The type of the items of `reads`.
#[must_use]
pub fn item_type(reads: Reads) -> ItemType {
    match reads {
        Reads::Uart => ItemType::linked("ww_uart", "RxChunk"),
        Reads::I2c => ItemType::linked(sw_items::ITEMS_CRATE, I2C_CALL_PATH),
    }
}

/// The item `payload` of `reads` as a script sees it, one value for each call of its `feed`; `None` for bytes that are
/// no such item.
///
/// A UART's item is one chunk with its bytes as `data`. A transaction of an I2C bus is a chunk for each direction, in
/// bus order: `address`, `read` (a flag), `data`, `ack` (a flag) and `error`, a text that is empty when nothing failed.
#[must_use]
pub fn read(reads: Reads, payload: &[u8]) -> Option<Vec<Value>> {
    match reads {
        Reads::Uart => {
            let chunk = RxChunkOwned::from_ww_bytes_owned(payload).ok()?;
            Some(vec![Value::Map(vec![("data".to_owned(), Value::Bytes(chunk.bytes.to_vec()))])])
        }
        Reads::I2c => Some(transfers(&I2cCallOwned::from_ww_bytes_owned(payload).ok()?)),
    }
}

/// The transfers of `call` that were on the bus, one for each direction.
fn transfers(call: &I2cCallOwned) -> Vec<Value> {
    let address = match call.addr {
        I2cAddress::Seven(seven) => i64::from(seven.value()),
        I2cAddress::Ten(ten) => i64::from(ten.value()),
    };
    // nothing after the part that was not acknowledged was sent
    let nacked = match &call.outcome {
        I2cOutcomeOwned::Nack { part, .. } => Some(usize::from(*part)),
        _ => None,
    };
    let is_done = matches!(call.outcome, I2cOutcomeOwned::Done);
    let error = match &call.outcome {
        I2cOutcomeOwned::Done => String::new(),
        I2cOutcomeOwned::Failed { error } => error.to_string(),
        outcome => outcome.said(),
    };
    let transfer = |(is_read, data): (bool, &[u8]), ack: bool| {
        let error = if ack { String::new() } else { error.clone() };
        Value::Map(vec![
            ("address".to_owned(), Value::Integer(address)),
            ("read".to_owned(), Value::Flag(is_read)),
            ("data".to_owned(), Value::Bytes(data.to_vec())),
            ("ack".to_owned(), Value::Flag(ack)),
            ("error".to_owned(), Value::Text(error)),
        ])
    };
    if call.parts.is_empty() {
        // the address alone, to see whether a chip answers
        return vec![transfer((false, &[]), is_done)];
    }
    let sent = nacked.map_or(usize::MAX, |part| part.saturating_add(1));
    let parts = call.parts.iter().enumerate().take(sent);
    let known = parts.filter_map(|(at, part)| {
        let part: (bool, &[u8]) = match part {
            I2cPartOwned::Write { data } => (false, data.as_slice()),
            I2cPartOwned::Read { data, .. } => (true, data.as_slice()),
            // of a newer app: nothing this one could read
            I2cPartOwned::Unknown(_) => return None,
        };
        Some(transfer(part, is_done || nacked.is_some_and(|nacked| at < nacked)))
    });
    known.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};
    use ww_si::{Bytes, Nanos};

    /// The chunks a script sees of a transaction at 0x68 that writes 75 and reads 71, with this `outcome`: direction,
    /// bytes, acknowledged, error.
    fn seen(outcome: I2cOutcomeOwned) -> Vec<(bool, Vec<u8>, bool, String)> {
        let bytes = |byte| MaxLen::new(vec![byte]).expect("one byte");
        let parts = vec![
            I2cPartOwned::Write { data: bytes(0x75) },
            I2cPartOwned::Read { len: Bytes::new(1), data: bytes(0x71) },
        ];
        let call = I2cCallOwned {
            start: Nanos::new(5),
            end: Nanos::new(9),
            addr: I2cAddress::seven(0x68).expect("7 bits"),
            parts: MaxLen::new(parts).expect("two parts"),
            outcome,
        };
        let payload = call.to_ww_bytes_owned().expect("it encodes");
        let chunks = read(Reads::I2c, &payload).expect("a transaction");
        let chunk = |chunk| match chunk {
            Value::Map(fields) => match <[(String, Value); 5]>::try_from(fields).expect("five fields") {
                [
                    (_, Value::Integer(0x68)),
                    (_, Value::Flag(is_read)),
                    (_, Value::Bytes(data)),
                    (_, Value::Flag(ack)),
                    (_, Value::Text(error)),
                ] => (is_read, data, ack, error),
                other => panic!("other fields: {other:?}"),
            },
            other => panic!("no map: {other:?}"),
        };
        chunks.into_iter().map(chunk).collect()
    }

    #[test]
    fn a_transaction_is_a_chunk_for_each_direction() {
        let done = seen(I2cOutcomeOwned::Done);
        assert_eq!(done, [(false, vec![0x75], true, String::new()), (true, vec![0x71], true, String::new())]);
    }

    #[test]
    fn what_was_not_acknowledged_says_so_and_nothing_follows_it() {
        let first = seen(I2cOutcomeOwned::Nack { part: 0, byte: Some(0) });
        assert_eq!(first, [(false, vec![0x75], false, "NACK on the address".to_owned())]);
        let second = seen(I2cOutcomeOwned::Nack { part: 1, byte: Some(0) });
        assert_eq!(second.iter().map(|chunk| chunk.2).collect::<Vec<_>>(), [true, false], "{second:?}");
        let error = MaxLen::new("bus held low".to_owned()).expect("short");
        let failed = seen(I2cOutcomeOwned::Failed { error });
        assert!(failed.iter().all(|chunk| !chunk.2 && chunk.3 == "bus held low"), "{failed:?}");
    }

    #[test]
    fn other_bytes_are_no_item() {
        assert_eq!(read(Reads::I2c, &[]), None);
    }
}
