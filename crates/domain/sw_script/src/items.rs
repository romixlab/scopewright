//! The items a decoder script reads, as values.

use crate::head::Reads;
use crate::value::Value;
use sw_decode_api::ItemType;
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_uart::RxChunkOwned;

/// The type of the items of `reads`; `None` for one no script reads yet.
#[must_use]
pub fn item_type(reads: Reads) -> Option<ItemType> {
    match reads {
        Reads::Uart => Some(ItemType::linked("ww_uart", "RxChunk")),
        // TODO(DEC-6): the transactions of an I2C bus
        Reads::I2c => None,
    }
}

/// The item `payload` of `reads` as a script sees it: a chunk has its bytes as `data`.
#[must_use]
pub fn read(reads: Reads, payload: &[u8]) -> Option<Value> {
    match reads {
        Reads::Uart => {
            let chunk = RxChunkOwned::from_ww_bytes_owned(payload).ok()?;
            Some(Value::Map(vec![("data".to_owned(), Value::Bytes(chunk.bytes.to_vec()))]))
        }
        Reads::I2c => None,
    }
}
