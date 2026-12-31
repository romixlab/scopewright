//! A call of `ww_spi::Spi` that moves bytes: the method, the bytes of its arguments, what the answer says. The arguments
//! are laid out as wire_weaver lays out a method's: a struct of them in order.

use core::fmt;
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Bit;
use ww_spi::{MAX_OPS, SPI_MAX, SpiConfig, SpiError, SpiOpOwned};

/// Most bytes one call sends, or reads back.
pub const DATA_MAX: usize = SPI_MAX.get() as usize;
/// Most operations of one `transaction`.
pub const OPS_MAX: usize = MAX_OPS;

/// A method of `ww_spi::Spi` that moves bytes on the bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    /// `transfer`: sends bytes and keeps as many that come back.
    Transfer,
    /// `write`: sends bytes, what comes back is dropped.
    Write,
    /// `transaction`: several operations with chip select held.
    Transaction,
}

impl Method {
    /// Its name in the trait.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Transfer => "transfer",
            Self::Write => "write",
            Self::Transaction => "transaction",
        }
    }

    /// The method named `name`; `None` for one that moves no bytes.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        [Self::Transfer, Self::Write, Self::Transaction].into_iter().find(|method| method.name() == name)
    }
}

/// The arguments of `transfer` and of `write`.
#[derive_shrink_wrap(owned)]
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DataArgsOwned {
    pub(crate) data: MaxLen<Vec<u8>, DATA_MAX>,
}

/// The arguments of `transaction`.
#[derive_shrink_wrap(owned)]
#[derive(Debug, Clone)]
pub(crate) struct OpsArgsOwned {
    pub(crate) ops: MaxLen<Vec<SpiOpOwned>, OPS_MAX>,
}

/// Why a call's bytes are no call or no answer of the method.
#[derive(Debug)]
pub struct WireError(ShrinkWrapError);

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the SPI call's bytes are garbled: {}", self.0)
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

/// The arguments of a call that moves bytes.
#[derive(Debug, Clone)]
pub enum Args {
    /// What a `transfer` or a `write` sends.
    Data(MaxLen<Vec<u8>, DATA_MAX>),
    /// The operations of a `transaction`.
    Ops(MaxLen<Vec<SpiOpOwned>, OPS_MAX>),
}

impl Args {
    /// Their bytes in the call.
    ///
    /// # Errors
    ///
    /// [WireError] when they don't serialize, such as an operation of a later version.
    pub fn into_bytes(self) -> Result<Vec<u8>, WireError> {
        Ok(match self {
            Self::Data(data) => DataArgsOwned { data }.to_ww_bytes_owned()?,
            Self::Ops(ops) => OpsArgsOwned { ops }.to_ww_bytes_owned()?,
        })
    }
}

/// What the answer of a `method` call says: the bytes read back (none for a write), or the bus's error.
///
/// # Errors
///
/// [WireError] for bytes that are no answer of `method`.
pub fn answer(method: Method, bytes: &[u8]) -> Result<Result<Vec<u8>, SpiError>, WireError> {
    Ok(match method {
        Method::Write => Result::<(), SpiError>::from_ww_bytes_owned(bytes)?.map(|()| Vec::new()),
        Method::Transfer | Method::Transaction => {
            Result::<MaxLen<Vec<u8>, DATA_MAX>, SpiError>::from_ww_bytes_owned(bytes)?.map(MaxLen::into_inner)
        }
    })
}

/// The size of a word the bus runs with, by the answer `bytes` of its `configure`; `None` when it was not configured.
#[must_use]
pub fn word_of(bytes: &[u8]) -> Option<Count<Bit, u8>> {
    let set = Result::<SpiConfig, SpiError>::from_ww_bytes_owned(bytes).ok()?.ok()?;
    Some(Count::new(set.word.get()))
}

#[cfg(test)]
mod tests {
    use super::{Args, DataArgsOwned, Method, OpsArgsOwned, answer, word_of};
    use ww_api::prelude::*;
    use ww_si::{Bytes, Count};
    use ww_spi::{BitOrder, CsMode, Fixed, Hertz, SpiConfig, SpiError, SpiMode, SpiOpOwned, SpiRole};

    fn data(bytes: &[u8]) -> MaxLen<Vec<u8>, { super::DATA_MAX }> {
        MaxLen::new(bytes.to_vec()).expect("short")
    }

    #[test]
    fn the_arguments_read_back_as_they_were_given() {
        let args = Args::Data(data(&[0x9F, 0])).into_bytes().expect("serializes");
        assert_eq!(DataArgsOwned::from_ww_bytes_owned(&args).expect("reads").data.as_slice(), [0x9F, 0]);
        let ops = MaxLen::new(vec![SpiOpOwned::Write(data(&[3])), SpiOpOwned::Read(Bytes::new(2))]).expect("short");
        let args = OpsArgsOwned::from_ww_bytes_owned(&Args::Ops(ops).into_bytes().expect("serializes")).expect("reads");
        let [SpiOpOwned::Write(out), SpiOpOwned::Read(len)] = args.ops.as_slice() else {
            panic!("a write and a read: {:?}", args.ops)
        };
        assert_eq!((out.as_slice(), len.get()), (&[3][..], 2));
    }

    #[test]
    fn an_answer_gives_the_bytes_read_or_the_bus_error() {
        let bytes = Ok::<_, SpiError>(data(&[0xEF])).to_ww_bytes_owned().expect("serializes");
        assert_eq!(answer(Method::Transfer, &bytes).expect("an answer"), Ok(vec![0xEF]));
        let bytes = Err::<(), _>(SpiError::BufferTooBig).to_ww_bytes_owned().expect("serializes");
        assert_eq!(answer(Method::Write, &bytes).expect("an answer"), Err(SpiError::BufferTooBig));
        assert!(answer(Method::Transfer, &[]).is_err(), "no bytes are no answer");
    }

    #[test]
    fn the_word_is_that_of_the_configuration_set() {
        let set = SpiConfig {
            role: SpiRole::Master,
            freq: Hertz::mega(1_u32),
            mode: SpiMode::Mode0,
            bit_order: BitOrder::MsbFirst,
            word: Fixed::new(16),
            cs: CsMode::Auto,
            io_level: None,
        };
        let bytes = Ok::<_, SpiError>(set).to_ww_bytes_owned().expect("serializes");
        assert_eq!(word_of(&bytes), Some(Count::new(16)));
        let refused = Err::<SpiConfig, _>(SpiError::BufferTooBig).to_ww_bytes_owned().expect("serializes");
        assert_eq!(word_of(&refused), None);
    }

    #[test]
    fn a_method_is_known_by_its_name() {
        for method in [Method::Transfer, Method::Write, Method::Transaction] {
            assert_eq!(Method::named(method.name()), Some(method));
        }
        assert_eq!((Method::named("configure"), Method::named("set_cs")), (None, None));
    }
}
