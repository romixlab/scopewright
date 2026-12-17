//! Sound files (WAV, FLAC) read in pure Rust onto a series track of a tape, and such a track read back as sound to
//! play (FILE-2).
//!
//! [write] reads a [SoundFile] through `eventfull_symphonia` and writes its samples on a series track of a
//! [Capture](sw_capture::Capture), as the file stores them: 8 and 16-bit integers as `i16`, 24 and 32-bit as `i32`,
//! floats as `f32`, the track's scale making each full scale 1. The session's store then holds the sound: producers
//! such as a spectrogram run on the track, and a saved project keeps it without the file.
//!
//! [TrackSound] reads such a track back as a [SoundRead](eventfull_sound::SoundRead) at its own rate and channels;
//! the player takes it through [Reshape](eventfull_symphonia::Reshape), at the sound device's shape.

mod error;
mod track;
mod write;

pub use error::SoundError;
pub use eventfull_sound::{AudioInfo, SoundRead, SoundShape, SoundStream};
pub use eventfull_symphonia::{Encoding, Reshape, SoundFile};
pub use track::{TrackSound, TrackStream};
pub use write::{LABEL, Opened, SAMPLES_MAX, write};

// The edges of the crate map; each `as _` goes once code names the crate.
use eventfull_spectrogram as _;
