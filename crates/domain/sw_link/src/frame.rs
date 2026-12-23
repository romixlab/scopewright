//! Messages on a byte stream: each is its length, four bytes with the lowest first, then its bytes.

use core::fmt;
use std::io::{self, Read, Write};

/// Longest message, in bytes: a full batch of the longest items fits.
pub const FRAME_MAX: usize = 32 * 1_024 * 1_024;

/// A frame could not be read or written.
#[derive(Debug)]
pub enum FrameError {
    /// The stream failed, or ended within a frame.
    Io(io::Error),
    /// The frame is longer than [FRAME_MAX].
    TooLong,
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "the connection failed: {error}"),
            Self::TooLong => write!(f, "a message is longer than {FRAME_MAX} bytes"),
        }
    }
}

impl core::error::Error for FrameError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::TooLong => None,
        }
    }
}

impl From<io::Error> for FrameError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Writes `message` as one frame and flushes.
///
/// # Errors
///
/// [FrameError] for a message longer than [FRAME_MAX], or when the stream fails.
pub fn write(to: &mut impl Write, message: &[u8]) -> Result<(), FrameError> {
    let len = u32::try_from(message.len())
        .ok()
        .filter(|_| message.len() <= FRAME_MAX)
        .ok_or(FrameError::TooLong)?;
    to.write_all(&len.to_le_bytes())?;
    to.write_all(message)?;
    to.flush()?;
    Ok(())
}

/// Reads one frame; `None` when the stream ended before it.
///
/// # Errors
///
/// [FrameError] for a frame longer than [FRAME_MAX], or when the stream fails or ends within the frame.
pub fn read(from: &mut impl Read) -> Result<Option<Vec<u8>>, FrameError> {
    let mut len = [0; 4];
    let first = loop {
        match from.read(&mut len[..1]) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            other => break other?,
        }
    };
    if first == 0 {
        return Ok(None);
    }
    from.read_exact(&mut len[1..])?;
    let len = u32::from_le_bytes(len);
    if usize::try_from(len).map_or(true, |len| len > FRAME_MAX) {
        return Err(FrameError::TooLong);
    }
    let mut message = Vec::new();
    // grows as the bytes come, so a length alone takes no memory
    let read = from.take(u64::from(len)).read_to_end(&mut message)?;
    if u32::try_from(read).ok() != Some(len) {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
    }
    Ok(Some(message))
}
