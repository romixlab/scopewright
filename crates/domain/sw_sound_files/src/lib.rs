//! Sound files opened from any source of bytes, whatever their format (FILE-2, FILE-22).
//!
//! [SoundFile] picks the reader by the first bytes: WAV and FLAC through `eventfull_symphonia`, Ogg through `sw_ogg`. It
//! opens no path, starts no thread and knows no track: `sw_sound` writes its samples onto one.

mod file;

pub use file::{OfFloat, SoundFile, SoundFileError};
