//! What the session asks of an input, whatever its kind: what it is, its levels without a recording, its rate and bits.
//!
//! A sound card's endpoint and a stream of a device each implement [InputReadings]; `sw_commands` serves them as
//! `session.inputs` and adds what only the session knows: the recording, and what happens when the device comes back.

mod stream;

pub use self::stream::{ReadingClock, Sent, StreamItem, StreamReadings, StreamTap, Told};

use core::fmt;
use sw_api::sw_session_api::{InputFormat, InputInfoOwned, InputMode, SourceReadingOwned};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use ww_si::Millis;

/// An input of an open device.
pub trait InputReadings: Send + Sync {
    /// What the input is now. Its recording is `None` and its state never `Recording` or `Waiting`: the session tells
    /// those.
    fn info(&self) -> BoxFuture<'_, Result<InputInfoOwned, ReadingsError>>;

    /// Its levels, one reading every `every`, until the stream is dropped or the device ends its own: whether the device
    /// left by that is for the caller to find out. The first follower opens the input and the
    /// last one closes it; while it records, the readings come from the stream the recording opened. An input another
    /// program uses gives a reading that says so, or is taken from it with `take_over`.
    fn follow(&self, every: Millis<u32>, take_over: bool) -> BoxFuture<'_, Result<ItemStream<SourceReadingOwned>, ReadingsError>>;

    /// Sets what its next recordings record at, one of the choices [Self::info] tells.
    fn set_format(&self, format: InputFormat) -> BoxFuture<'_, Result<(), ReadingsError>>;

    /// Sets how its next recordings use it, where it offers that.
    fn set_mode(&self, _mode: InputMode) -> BoxFuture<'_, Result<(), ReadingsError>> {
        Box::pin(core::future::ready(Err(ReadingsError::NotOffered)))
    }

    /// Asks it for its rates and bits, where [Self::info] says that it tells them only then.
    fn ask_rates(&self) -> BoxFuture<'_, Result<(), ReadingsError>> {
        Box::pin(core::future::ready(Ok(())))
    }
}

/// Why an input is not read or set.
#[derive(Debug)]
pub enum ReadingsError {
    /// The source is no input, or offers no choice of rate and bits.
    NotOffered,
    /// The input offers no such rate and bits.
    NoSuchFormat,
    /// Another program uses the input.
    InUse,
    /// The device refused or did not answer.
    Device(Error),
}

impl fmt::Display for ReadingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotOffered => "the source is no input that offers this",
            Self::NoSuchFormat => "the input offers no such rate and bits",
            Self::InUse => "another program uses the input",
            Self::Device(_) => "the device did not answer the request for its input",
        })
    }
}

impl std::error::Error for ReadingsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Device(error) => Some(error),
            Self::NotOffered | Self::NoSuchFormat | Self::InUse => None,
        }
    }
}
