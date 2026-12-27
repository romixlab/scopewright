//! One transaction as a person types it, held to what its bus can do before anything is sent, and in words.

use sw_api::sw_library_api::{I2C_WRITE_MAX, I2C_WRITE_READ_MAX, I2cTransactionKindOwned, I2cTransactionOwned};
use sw_i2c::READ_MAX;
use sw_i2c::text::{address_text, bytes_text, parse_address, parse_bytes, parse_len};
use sw_regmap::addresses::{ADDRESS_MAX, ADDRESS_MIN};
use ww_api::prelude::MaxLen;
use ww_i2c::{I2cAddress, I2cCapabilitiesOwned};
use ww_si::Bytes;

/// Most bytes a text of a transaction spells out; its tooltip has them all.
const SPELLED_MAX: usize = 16;

/// What a transaction does on the bus.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Writes the register's address, then reads.
    #[default]
    Register,
    Read,
    Write,
}

impl Kind {
    /// Whether it writes bytes first.
    pub(crate) const fn writes(self) -> bool {
        matches!(self, Self::Register | Self::Write)
    }

    /// Whether it reads.
    pub(crate) const fn reads(self) -> bool {
        matches!(self, Self::Register | Self::Read)
    }
}

/// What a transaction of one bus may hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Limits {
    /// Most bytes of a write.
    write: usize,
    /// Most bytes written before a read.
    register: usize,
    /// Most bytes of a read.
    pub(crate) read: Bytes<u16>,
    has_ten_bit: bool,
    has_empty_write: bool,
}

impl Limits {
    /// The limits of a bus with `capabilities`; of any bus while they are not known.
    pub(crate) fn of(capabilities: Option<&I2cCapabilitiesOwned>) -> Self {
        let Some(can) = capabilities else {
            return Self {
                write: I2C_WRITE_MAX,
                register: I2C_WRITE_READ_MAX,
                read: READ_MAX,
                has_ten_bit: true,
                has_empty_write: true,
            };
        };
        Self {
            write: usize::from(can.max_write_len.get()).min(I2C_WRITE_MAX),
            register: usize::from(can.max_write_read_len.get()).min(I2C_WRITE_READ_MAX),
            read: Bytes::new(can.max_read_len.get()),
            has_ten_bit: can.ten_bit_addresses,
            has_empty_write: can.zero_length_write,
        }
    }
}

/// A transaction as the person types it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Draft {
    pub(crate) address: String,
    pub(crate) kind: Kind,
    /// The bytes written, in hex: a write's data, a register's address.
    pub(crate) bytes: String,
    /// How many bytes are read, in decimal.
    pub(crate) len: String,
}

impl Default for Draft {
    /// A read of one byte of a register: what most transactions are.
    fn default() -> Self {
        Self {
            address: String::new(),
            kind: Kind::default(),
            bytes: String::new(),
            len: "1".to_owned(),
        }
    }
}

impl Draft {
    /// `transaction` as text. The length of one that reads nothing is that of a new draft.
    pub(crate) fn of(transaction: &I2cTransactionOwned) -> Self {
        let empty = Self { address: address_text(transaction.addr), ..Self::default() };
        match &transaction.kind {
            I2cTransactionKindOwned::Write { data } => Self { kind: Kind::Write, bytes: bytes_text(data), ..empty },
            I2cTransactionKindOwned::Read { len } => Self { kind: Kind::Read, len: len.get().to_string(), ..empty },
            I2cTransactionKindOwned::WriteRead { write, len } => Self {
                kind: Kind::Register,
                bytes: bytes_text(write),
                len: len.get().to_string(),
                ..empty
            },
            I2cTransactionKindOwned::Unknown(_) => empty,
        }
    }

    /// The transaction, without a name, on a bus with `limits`; or why it is none, or one the bus does not do.
    pub(crate) fn transaction(&self, limits: &Limits) -> Result<I2cTransactionOwned, String> {
        let addr = address(&self.address, limits).map_err(|why| format!("address: {why}"))?;
        Ok(I2cTransactionOwned { name: MaxLen::default(), addr, kind: self.typed(limits)? })
    }

    /// What it does, on a bus with `limits`.
    fn typed(&self, limits: &Limits) -> Result<I2cTransactionKindOwned, String> {
        Ok(match self.kind {
            Kind::Read => I2cTransactionKindOwned::Read { len: self.typed_len(limits)? },
            Kind::Register => I2cTransactionKindOwned::WriteRead {
                write: bounded(some(self.typed_bytes(limits.register)?, "a register read writes the register's address first")?)?,
                len: self.typed_len(limits)?,
            },
            Kind::Write => I2cTransactionKindOwned::Write { data: bounded(self.typed_data(limits)?)? },
        })
    }

    /// The bytes of a write.
    fn typed_data(&self, limits: &Limits) -> Result<Vec<u8>, String> {
        let data = self.typed_bytes(limits.write)?;
        if limits.has_empty_write {
            Ok(data)
        } else {
            some(data, "this bus writes at least one byte")
        }
    }

    /// The bytes, at most `len_max` of them.
    fn typed_bytes(&self, len_max: usize) -> Result<Vec<u8>, String> {
        parse_bytes(&self.bytes, len_max).map_err(|e| format!("bytes: {e}"))
    }

    fn typed_len(&self, limits: &Limits) -> Result<Bytes<u16>, String> {
        parse_len(&self.len, limits.read).map_err(|e| format!("length: {e}"))
    }
}

/// `bytes`, or `why` there must be one.
fn some(bytes: Vec<u8>, why: &str) -> Result<Vec<u8>, String> {
    if bytes.is_empty() {
        Err(format!("bytes: {why}"))
    } else {
        Ok(bytes)
    }
}

/// The address of a chip that `text` names, on a bus with `limits`.
fn address(text: &str, limits: &Limits) -> Result<I2cAddress, String> {
    let addr = parse_address(text).map_err(|e| e.to_string())?;
    match addr {
        I2cAddress::Seven(seven) if !(ADDRESS_MIN..=ADDRESS_MAX).contains(&seven.value()) => {
            Err(format!("a chip's address is 0x{ADDRESS_MIN:02X} to 0x{ADDRESS_MAX:02X}"))
        }
        I2cAddress::Ten(_) if !limits.has_ten_bit => Err("this bus has no 10-bit addresses".to_owned()),
        I2cAddress::Seven(_) | I2cAddress::Ten(_) => Ok(addr),
    }
}

/// `bytes` within the limit `N`, which [parse_bytes] held them to.
pub(crate) fn bounded<const N: usize>(bytes: Vec<u8>) -> Result<MaxLen<Vec<u8>, N>, String> {
    MaxLen::new(bytes).map_err(|e| format!("bytes: {e}"))
}

/// `transaction` step by step: `start, 0x68 write 75, start again, 0x68 read 1 byte, stop`.
pub(crate) fn steps(transaction: &I2cTransactionOwned) -> String {
    let chip = address_text(transaction.addr);
    let moved = match &transaction.kind {
        I2cTransactionKindOwned::Write { data } if data.is_empty() => format!("{chip} write nothing"),
        I2cTransactionKindOwned::Write { data } => format!("{chip} write {}", spelled(data)),
        I2cTransactionKindOwned::Read { len } => format!("{chip} read {}", length(*len)),
        I2cTransactionKindOwned::WriteRead { write, len } => {
            format!("{chip} write {}, start again, {chip} read {}", spelled(write), length(*len))
        }
        I2cTransactionKindOwned::Unknown(_) => "a transaction of a later version".to_owned(),
    };
    format!("start, {moved}, stop")
}

/// `transaction` as its bus's lane tells it: `0x68 W 75 R ×1`.
pub(crate) fn short(transaction: &I2cTransactionOwned) -> String {
    let chip = address_text(transaction.addr);
    match &transaction.kind {
        I2cTransactionKindOwned::Write { data } => format!("{chip} W {}", spelled(data)),
        I2cTransactionKindOwned::Read { len } => format!("{chip} R ×{}", len.get()),
        I2cTransactionKindOwned::WriteRead { write, len } => format!("{chip} W {} R ×{}", spelled(write), len.get()),
        I2cTransactionKindOwned::Unknown(_) => format!("{chip} ?"),
    }
}

fn length(len: Bytes<u16>) -> String {
    match len.get() {
        1 => "1 byte".to_owned(),
        many => format!("{many} bytes"),
    }
}

/// `bytes` in hex, the first [SPELLED_MAX] of a longer run with how many there are.
pub(crate) fn spelled(bytes: &[u8]) -> String {
    match bytes.get(..SPELLED_MAX) {
        Some(first) if bytes.len() > SPELLED_MAX => format!("{} … ({} bytes)", bytes_text(first), bytes.len()),
        _ => bytes_text(bytes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(address: &str, kind: Kind, bytes: &str, len: &str) -> Draft {
        Draft {
            address: address.to_owned(),
            kind,
            bytes: bytes.to_owned(),
            len: len.to_owned(),
        }
    }

    /// A bus that writes 8 bytes, 2 of them before a read, and reads 4.
    const SMALL: Limits = Limits {
        write: 8,
        register: 2,
        read: Bytes::new(4),
        has_ten_bit: false,
        has_empty_write: false,
    };

    #[test]
    fn a_transaction_reads_back_as_typed() {
        for kind in [Kind::Register, Kind::Read, Kind::Write] {
            let typed = draft("0x68", kind, "75", "2").transaction(&Limits::of(None)).expect("a transaction");
            assert_eq!(Draft::of(&typed).transaction(&Limits::of(None)), Ok(typed), "{kind:?}");
        }
    }

    #[test]
    fn what_the_bus_does_not_do_is_refused_with_the_field() {
        let refused = |draft: Draft| draft.transaction(&SMALL).expect_err("refused");
        assert_eq!(refused(draft("0x07", Kind::Read, "", "1")), "address: a chip's address is 0x08 to 0x77");
        assert_eq!(refused(draft("0x78", Kind::Read, "", "1")), "address: a chip's address is 0x08 to 0x77");
        assert_eq!(refused(draft("0x068", Kind::Read, "", "1")), "address: this bus has no 10-bit addresses");
        assert_eq!(refused(draft("0x68", Kind::Register, "01 02 03", "1")), "bytes: at most 2 bytes");
        assert!(refused(draft("0x68", Kind::Register, "", "1")).starts_with("bytes: a register read"));
        assert_eq!(refused(draft("0x68", Kind::Write, "", "")), "bytes: this bus writes at least one byte");
        assert!(refused(draft("0x68", Kind::Read, "", "5")).ends_with("from 1 to 4"));
        assert!(draft("0x68", Kind::Write, "01 02 03 04 05 06 07 08", "").transaction(&SMALL).is_ok());
    }

    #[test]
    fn a_transaction_is_told_step_by_step_and_in_short() {
        let register = draft("0x68", Kind::Register, "75", "1").transaction(&SMALL).expect("a transaction");
        assert_eq!(steps(&register), "start, 0x68 write 75, start again, 0x68 read 1 byte, stop");
        assert_eq!(short(&register), "0x68 W 75 R ×1");
        let read = draft("0x68", Kind::Read, "", "4").transaction(&SMALL).expect("a transaction");
        assert_eq!(steps(&read), "start, 0x68 read 4 bytes, stop");
        assert_eq!(spelled(&[0; 17]), format!("{} … (17 bytes)", ["00"; 16].join(" ")));
    }
}
