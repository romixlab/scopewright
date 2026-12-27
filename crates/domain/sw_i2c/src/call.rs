//! A transaction as the call of `ww_i2c::I2c` that does it: the method, the bytes of its arguments, what the answer
//! says. The arguments are laid out as wire_weaver lays out a method's: a struct of them in order.

use core::fmt;
use sw_library_api::{I2cTransactionKindOwned, I2cTransactionOwned};
use ww_api::prelude::*;
use ww_i2c::{
    I2cAddress, I2cError, I2cOpOwned, I2cReadEnvelopeOwned, I2cReadKindOwned, I2cTransactionResultOwned, I2cTransactionTimeRange,
    MAX_READ_LEN, MAX_WRITE_LEN, Second,
};
use ww_si::Bytes;

/// The crate of the trait whose calls are transactions.
pub const I2C_CRATE: &str = "ww_i2c";
/// The trait whose calls are transactions.
pub const I2C_TRAIT: &str = "I2c";

/// Most bytes one read reads.
pub const READ_MAX: Bytes<u16> = MAX_READ_LEN;

/// Most parts of one `i2c_transaction` call.
const OPS_MAX: usize = 16;
/// Most bytes one `i2c_write` sends.
const WRITE_MAX: usize = MAX_WRITE_LEN.get() as usize;

/// A method of `ww_i2c::I2c` that moves bytes on the bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    /// `i2c_write`: start, address, data, stop.
    Write,
    /// `i2c_read`: a plain read, or a write, a repeated start and a read.
    Read,
    /// `i2c_transaction`: writes and reads with a repeated start between two.
    Transaction,
}

impl Method {
    /// Its name in the trait.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Write => "i2c_write",
            Self::Read => "i2c_read",
            Self::Transaction => "i2c_transaction",
        }
    }

    /// The method named `name`; `None` for one that moves no bytes.
    pub fn named(name: &str) -> Option<Self> {
        [Self::Write, Self::Read, Self::Transaction].into_iter().find(|method| method.name() == name)
    }
}

/// The arguments of `i2c_write`.
#[derive_shrink_wrap(owned)]
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct WriteArgsOwned {
    pub(crate) addr: I2cAddress,
    pub(crate) data: MaxLen<Vec<u8>, WRITE_MAX>,
    pub(crate) delay_after: Option<Second>,
}

/// The arguments of `i2c_read`.
#[derive_shrink_wrap(owned)]
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ReadArgsOwned {
    pub(crate) addr: I2cAddress,
    pub(crate) kind: I2cReadKindOwned,
    pub(crate) len: Bytes<u16>,
    pub(crate) delay_after: Option<Second>,
}

/// The arguments of `i2c_transaction`.
#[derive_shrink_wrap(owned)]
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TransactionArgsOwned {
    pub(crate) addr: I2cAddress,
    pub(crate) ops: MaxLen<Vec<I2cOpOwned>, OPS_MAX>,
}

/// Why a call's bytes are no call or no answer of the method.
#[derive(Debug)]
pub struct WireError(ShrinkWrapError);

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the I2C call's bytes are garbled: {}", self.0)
    }
}

impl core::error::Error for WireError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        Some(&self.0)
    }
}

impl From<ShrinkWrapError> for WireError {
    fn from(error: ShrinkWrapError) -> Self {
        Self(error)
    }
}

/// The method that does `transaction`.
pub(crate) const fn method_of(transaction: &I2cTransactionOwned) -> Method {
    match &transaction.kind {
        I2cTransactionKindOwned::Write { .. } => Method::Write,
        I2cTransactionKindOwned::Read { .. } | I2cTransactionKindOwned::WriteRead { .. } | I2cTransactionKindOwned::Unknown(_) => {
            Method::Read
        }
    }
}

/// The call that does `transaction`: its method and the bytes of its arguments.
///
/// # Errors
///
/// [WireError] when the arguments don't serialize, which they always do.
pub fn call(transaction: &I2cTransactionOwned) -> Result<(Method, Vec<u8>), WireError> {
    let addr = transaction.addr;
    let (method, args) = match &transaction.kind {
        I2cTransactionKindOwned::Write { data } => {
            let args = WriteArgsOwned { addr, data: data.clone(), delay_after: None };
            (Method::Write, args.to_ww_bytes_owned()?)
        }
        I2cTransactionKindOwned::Read { len } => {
            let args = ReadArgsOwned {
                addr,
                kind: I2cReadKindOwned::Plain,
                len: *len,
                delay_after: None,
            };
            (Method::Read, args.to_ww_bytes_owned()?)
        }
        I2cTransactionKindOwned::WriteRead { write, len } => {
            let kind = I2cReadKindOwned::RepeatedStart { write: write.clone() };
            let args = ReadArgsOwned { addr, kind, len: *len, delay_after: None };
            (Method::Read, args.to_ww_bytes_owned()?)
        }
        I2cTransactionKindOwned::Unknown(_) => {
            return Err(ShrinkWrapError::EnumFutureVersionOrMalformedData.into());
        }
    };
    Ok((method, args))
}

/// What the answer of a `method` call says: the bytes read (none for a write), or the bus's error.
///
/// # Errors
///
/// [WireError] for bytes that are no answer of `method`.
pub fn answer(method: Method, bytes: &[u8]) -> Result<Result<Vec<u8>, I2cError>, WireError> {
    Ok(match method {
        Method::Write => Result::<I2cTransactionTimeRange, I2cError>::from_ww_bytes_owned(bytes)?.map(|_| Vec::new()),
        Method::Read => Result::<I2cReadEnvelopeOwned, I2cError>::from_ww_bytes_owned(bytes)?.map(|read| read.data.into_inner()),
        Method::Transaction => {
            Result::<I2cTransactionResultOwned, I2cError>::from_ww_bytes_owned(bytes)?.map(|done| done.read.into_inner())
        }
    })
}

/// What the answer of a call tells a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// Done, with the bytes read: none for a write.
    Done(Vec<u8>),
    /// The chip did not acknowledge byte `byte` of part `part`, 0 its address; `byte` is `None` when the bus can't
    /// tell which.
    Nack {
        /// The part, from 0.
        part: u8,
        /// The byte, 0 the address.
        byte: Option<u16>,
    },
    /// The bus failed the call, with its error's text.
    Failed(String),
}

/// What the answer `bytes` of a `method` call tells a person.
///
/// # Errors
///
/// [WireError] for bytes that are no answer of `method`.
pub fn reply(method: Method, bytes: &[u8]) -> Result<Reply, WireError> {
    Ok(match answer(method, bytes)? {
        Ok(read) => Reply::Done(read),
        Err(I2cError::Nack { op, at }) => Reply::Nack { part: op.get(), byte: at.map(|at| at.get()) },
        Err(error) => Reply::Failed(error.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::{Method, ReadArgsOwned, Reply, WriteArgsOwned, answer, call, reply};
    use sw_library_api::{I2cTransactionKindOwned, I2cTransactionOwned};
    use ww_api::prelude::*;
    use ww_i2c::{I2cAddress, I2cError, I2cReadEnvelopeOwned, I2cReadKindOwned, I2cTransactionTimeRange, Index, Second};
    use ww_si::Bytes;

    fn chip() -> I2cAddress {
        I2cAddress::seven(0x50).expect("7-bit")
    }

    fn saved(kind: I2cTransactionKindOwned) -> I2cTransactionOwned {
        I2cTransactionOwned {
            name: MaxLen::new(String::from("t")).expect("short"),
            addr: chip(),
            kind,
        }
    }

    #[test]
    fn a_write_read_is_a_read_with_a_repeated_start() {
        let write = MaxLen::new(vec![0x0F]).expect("short");
        let (method, args) = call(&saved(I2cTransactionKindOwned::WriteRead { write: write.clone(), len: Bytes::new(2) })).expect("a call");
        assert_eq!(method, Method::Read);
        let read = ReadArgsOwned::from_ww_bytes_owned(&args).expect("the read's arguments");
        assert_eq!(read.kind, I2cReadKindOwned::RepeatedStart { write });
        assert_eq!((read.addr, read.len), (chip(), Bytes::new(2)));
    }

    #[test]
    fn a_write_sends_its_bytes_without_delay() {
        let data = MaxLen::new(vec![0x01, 0x02]).expect("short");
        let (method, args) = call(&saved(I2cTransactionKindOwned::Write { data: data.clone() })).expect("a call");
        assert_eq!(method, Method::Write);
        let write = WriteArgsOwned::from_ww_bytes_owned(&args).expect("the write's arguments");
        assert_eq!(write, WriteArgsOwned { addr: chip(), data, delay_after: None });
    }

    #[test]
    fn an_answer_gives_the_bytes_read_or_the_bus_error() {
        let range = I2cTransactionTimeRange { start: Second::micro(0u8), end: Second::micro(1u8) };
        let read = I2cReadEnvelopeOwned { duration: range, data: MaxLen::new(vec![0xAB]).expect("short") };
        let bytes = Ok::<_, I2cError>(read).to_ww_bytes_owned().expect("serializes");
        assert_eq!(answer(Method::Read, &bytes).expect("an answer"), Ok(vec![0xAB]));
        let nack = I2cError::Nack { op: Index::new(0), at: Some(Index::new(0)) };
        let bytes = Err::<I2cTransactionTimeRange, _>(nack.clone()).to_ww_bytes_owned().expect("serializes");
        assert_eq!(answer(Method::Write, &bytes).expect("an answer"), Err(nack));
        assert!(answer(Method::Write, &[0xFF; 3]).is_err(), "garbled bytes are no answer");
        assert_eq!(reply(Method::Write, &bytes).expect("an answer"), Reply::Nack { part: 0, byte: Some(0) });
        let bytes = Err::<I2cTransactionTimeRange, _>(I2cError::Bus).to_ww_bytes_owned().expect("serializes");
        assert!(matches!(reply(Method::Write, &bytes), Ok(Reply::Failed(_))), "another bus error is a failure");
    }

    #[test]
    fn a_method_is_known_by_its_name() {
        for method in [Method::Write, Method::Read, Method::Transaction] {
            assert_eq!(Method::named(method.name()), Some(method));
        }
        assert_eq!(Method::named("i2c_scan"), None);
    }
}
