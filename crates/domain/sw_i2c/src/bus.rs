//! Calls on a device's I2C buses as the session sees them: which bus a path names, and a call with its answer as the
//! item of the bus's I2C track (I2C-2).

use crate::call::{I2C_CRATE, I2C_TRAIT, Method, ReadArgsOwned, TransactionArgsOwned, WriteArgsOwned, answer};
use sw_items::i2c::{ERROR_TEXT_MAX, I2cCallOwned, I2cOutcomeOwned, I2cPartOwned};
use ww_api::prelude::*;
use ww_i2c::{I2cAddress, I2cError, I2cOpOwned, I2cReadKindOwned};
use ww_self::{ApiBundleOwned, ApiItemOwned, ApiLevelOwned};
use ww_si::{Bytes, Nanos};

/// A call of a method that moves bytes on an I2C bus of a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusCall {
    /// The bus's path in the device's API: "i2c\[0\]".
    pub bus: String,
    /// The method.
    pub method: Method,
}

/// Whether `level` is `ww_i2c::I2c`.
fn is_i2c(level: &ApiLevelOwned, model: &ApiBundleOwned) -> bool {
    level.trait_name == I2C_TRAIT && model.crate_name(level.crate_idx.0).is_ok_and(|krate| krate == I2C_CRATE)
}

/// The I2C call the item path `path` of `model` names; `None` for a path to anything else.
pub fn bus_call(model: &ApiBundleOwned, path: &[u32]) -> Option<BusCall> {
    let chain = model.item_chain(path)?;
    let ((method, None), bus) = chain.split_last()? else { return None };
    let (trait_item, _) = bus.last()?;
    if !is_i2c(trait_item.get_as_level(model).ok()?, model) {
        return None;
    }
    let method = Method::named(&method.ident)?;
    Some(BusCall { bus: named(bus), method })
}

/// The path of the items `chain` as text: "i2c\[0\]".
fn named(chain: &[(&ApiItemOwned, Option<u32>)]) -> String {
    let pieces: Vec<String> = chain
        .iter()
        .map(|(item, index)| match index {
            Some(index) => format!("{}[{index}]", item.ident),
            None => item.ident.clone(),
        })
        .collect();
    pieces.join(".")
}

/// The item path of the method `method` of the bus at the item path `bus`; `None` when `bus` is no I2C bus.
pub fn method_path(model: &ApiBundleOwned, bus: &[u32], method: Method) -> Option<Vec<u32>> {
    named_path(model, bus, method.name())
}

/// The path of the item `name` of `ww_i2c::I2c` at the bus `bus` of a device with the API `model`; `None` when there is
/// no I2C bus or it lacks the item.
pub fn named_path(model: &ApiBundleOwned, bus: &[u32], name: &str) -> Option<Vec<u32>> {
    let chain = model.item_chain(bus)?;
    let (trait_item, _) = chain.last()?;
    let level = trait_item.get_as_level(model).ok()?;
    if !is_i2c(level, model) {
        return None;
    }
    let item = level.items.iter().find(|item| item.ident == name)?;
    Some(bus.iter().copied().chain([item.id.0]).collect())
}

/// What a call did, as its answer told.
#[derive(Debug)]
pub enum Answered<'a> {
    /// The device answered with these bytes.
    Bytes(&'a [u8]),
    /// The call failed before the device answered, with this error's text.
    Failed(&'a str),
}

/// A call of `method` with the argument bytes `args`, answered as `answered` over `start..end`, as the item of its
/// bus's track; `None` for bytes that are no call of `method`.
pub fn transcribe(method: Method, args: &[u8], answered: &Answered<'_>, start: Nanos<i64>, end: Nanos<i64>) -> Option<I2cCallOwned> {
    let (addr, mut parts) = parts(method, args)?;
    let outcome = match answered {
        Answered::Failed(error) => failed(error),
        Answered::Bytes(bytes) => match answer(method, bytes) {
            Ok(Ok(read)) => {
                fill_reads(&mut parts, &read);
                I2cOutcomeOwned::Done
            }
            Ok(Err(I2cError::Nack { op, at })) => I2cOutcomeOwned::Nack { part: op.get(), byte: at.map(|at| at.get()) },
            Ok(Err(error)) => failed(&error.to_string()),
            Err(garbled) => failed(&garbled.to_string()),
        },
    };
    let parts = MaxLen::new(parts).ok()?;
    Some(I2cCallOwned { start, end, addr, parts, outcome })
}

/// A part that reads `len` bytes, none read yet.
fn read_part(len: Bytes<u16>) -> I2cPartOwned {
    I2cPartOwned::Read { len, data: MaxLen::default() }
}

/// A part that writes `data`; `None` past [PART_BYTES_MAX](sw_items::i2c::PART_BYTES_MAX).
fn write_part(data: &[u8]) -> Option<I2cPartOwned> {
    Some(I2cPartOwned::Write { data: MaxLen::new(data.to_vec()).ok()? })
}

/// The chip and the parts, without the bytes read, of a call of `method` with the argument bytes `args`.
fn parts(method: Method, args: &[u8]) -> Option<(I2cAddress, Vec<I2cPartOwned>)> {
    match method {
        Method::Write => {
            let args = WriteArgsOwned::from_ww_bytes_owned(args).ok()?;
            Some((args.addr, vec![write_part(&args.data)?]))
        }
        Method::Read => {
            let args = ReadArgsOwned::from_ww_bytes_owned(args).ok()?;
            let parts = match &args.kind {
                I2cReadKindOwned::Plain => vec![read_part(args.len)],
                I2cReadKindOwned::RepeatedStart { write } => vec![write_part(write)?, read_part(args.len)],
                I2cReadKindOwned::Unknown(_) => return None,
            };
            Some((args.addr, parts))
        }
        Method::Transaction => {
            let args = TransactionArgsOwned::from_ww_bytes_owned(args).ok()?;
            Some((args.addr, args.ops.iter().map(op_part).collect::<Option<_>>()?))
        }
    }
}

/// The part `op` of a transaction; `None` for an op of a later version.
fn op_part(op: &I2cOpOwned) -> Option<I2cPartOwned> {
    match op {
        I2cOpOwned::Write(data) => write_part(data),
        I2cOpOwned::Read(len) => Some(read_part(len.clone())),
        I2cOpOwned::Unknown(_) => None,
    }
}

/// Puts the bytes `read` into the read parts in order, each as many as it asked for.
fn fill_reads(parts: &mut [I2cPartOwned], read: &[u8]) {
    let mut rest = read;
    for part in parts {
        let I2cPartOwned::Read { len, data } = part else { continue };
        let (taken, after) = rest.split_at(usize::from(len.get()).min(rest.len()));
        *data = MaxLen::new(taken.to_vec()).unwrap_or_default();
        rest = after;
    }
}

/// The outcome of a call that failed with the error text `error`, cut to [ERROR_TEXT_MAX].
fn failed(error: &str) -> I2cOutcomeOwned {
    let mut end = error.len().min(ERROR_TEXT_MAX);
    while !error.is_char_boundary(end) {
        end -= 1;
    }
    I2cOutcomeOwned::Failed { error: MaxLen::new(error[..end].to_owned()).unwrap_or_default() }
}

#[cfg(test)]
mod tests {
    use super::{Answered, fill_reads, transcribe};
    use crate::call::{Method, ReadArgsOwned, TransactionArgsOwned};
    use sw_items::i2c::{I2cOutcomeOwned, I2cPartOwned};
    use ww_api::prelude::*;
    use ww_i2c::{I2cAddress, I2cError, I2cOpOwned, I2cReadEnvelopeOwned, I2cReadKindOwned, I2cTransactionTimeRange, Index, Second};
    use ww_si::{Bytes, Nanos};

    fn chip() -> I2cAddress {
        I2cAddress::seven(0x68).expect("7-bit")
    }

    fn register_read() -> Vec<u8> {
        let kind = I2cReadKindOwned::RepeatedStart { write: MaxLen::new(vec![0x75]).expect("short") };
        let args = ReadArgsOwned { addr: chip(), kind, len: Bytes::new(1), delay_after: None };
        args.to_ww_bytes_owned().expect("serializes")
    }

    #[test]
    fn a_register_read_is_a_write_part_and_a_read_part_with_the_bytes_read() {
        let range = I2cTransactionTimeRange { start: Second::micro(0u8), end: Second::micro(1u8) };
        let read = I2cReadEnvelopeOwned { duration: range, data: MaxLen::new(vec![0x71]).expect("short") };
        let bytes = Ok::<_, I2cError>(read).to_ww_bytes_owned().expect("serializes");
        let call = transcribe(Method::Read, &register_read(), &Answered::Bytes(&bytes), Nanos::new(10), Nanos::new(20)).expect("a call");
        let parts = [
            I2cPartOwned::Write { data: MaxLen::new(vec![0x75]).expect("short") },
            I2cPartOwned::Read {
                len: Bytes::new(1),
                data: MaxLen::new(vec![0x71]).expect("short"),
            },
        ];
        assert_eq!(call.parts.as_slice(), parts);
        assert_eq!(
            (call.addr, call.outcome, call.start, call.end),
            (chip(), I2cOutcomeOwned::Done, Nanos::new(10), Nanos::new(20))
        );
    }

    #[test]
    fn a_nack_names_the_part_and_byte_and_a_failure_its_error() {
        let nack = I2cError::Nack { op: Index::new(0), at: Some(Index::new(0)) };
        let bytes = Err::<I2cReadEnvelopeOwned, _>(nack).to_ww_bytes_owned().expect("serializes");
        let call = transcribe(Method::Read, &register_read(), &Answered::Bytes(&bytes), Nanos::new(0), Nanos::new(1)).expect("a call");
        assert_eq!(call.outcome, I2cOutcomeOwned::Nack { part: 0, byte: Some(0) });
        let call =
            transcribe(Method::Read, &register_read(), &Answered::Failed(&"é".repeat(100)), Nanos::new(0), Nanos::new(1)).expect("a call");
        let I2cOutcomeOwned::Failed { error } = call.outcome else {
            panic!("a failure")
        };
        assert_eq!(error.as_str(), "é".repeat(64), "cut at a character's boundary");
    }

    #[test]
    fn the_bytes_read_fill_each_read_part_in_turn() {
        let ops = vec![
            I2cOpOwned::Read(Bytes::new(2)),
            I2cOpOwned::Write(MaxLen::default()),
            I2cOpOwned::Read(Bytes::new(2)),
        ];
        let args = TransactionArgsOwned { addr: chip(), ops: MaxLen::new(ops).expect("short") };
        let call = transcribe(
            Method::Transaction,
            &args.to_ww_bytes_owned().expect("serializes"),
            &Answered::Failed("gone"),
            Nanos::new(0),
            Nanos::new(1),
        )
        .expect("a call");
        let mut parts = call.parts.into_inner();
        fill_reads(&mut parts, &[1, 2, 3]);
        let data: Vec<Vec<u8>> = parts
            .iter()
            .filter_map(|part| match part {
                I2cPartOwned::Read { data, .. } => Some(data.to_vec()),
                I2cPartOwned::Write { .. } | I2cPartOwned::Unknown(_) => None,
            })
            .collect();
        assert_eq!(data, [vec![1, 2], vec![3]]);
    }

    #[test]
    fn bytes_that_are_no_call_make_no_item() {
        assert!(transcribe(Method::Write, &[0xFF], &Answered::Failed("x"), Nanos::new(0), Nanos::new(1)).is_none());
    }
}
