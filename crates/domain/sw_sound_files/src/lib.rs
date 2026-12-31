//! Sound files opened from any source of bytes, whatever their format (FILE-2, FILE-22).
//!
//! [SoundFile] tells the format by the first bytes and gives one [Head] and one kind of block for all of them:
//!
//! | Format | Sound |
//! |---|---|
//! | WAV, RF64, BW64, Wave64 | integers, floats, A-law, µ-law |
//! | AIFF, AIFF-C | the same |
//! | FLAC | |
//! | Ogg | Opus, Vorbis |
//! | MP3 | |
//! | MP4, M4A | AAC-LC, Apple Lossless |
//! | CAF | integers, floats, A-law, µ-law, AAC-LC, Apple Lossless |
//! | raw samples | as the caller lays them out: [RawLayout] |
//!
//! The reader is pulled: it starts no thread, opens no path, prints nothing, and every step, opening included, reads and
//! decodes a limited amount. The silence an encoder added is left out where the file says how much it is; [Ends] says where
//! it does not. What is damaged is left out and counted in [Damage], and the sound after it keeps its place.
//!
//! [source] gives what a file says of itself as the item a run keeps (FILE-6), and [written] reads the times it writes in
//! words.
//!
//! [told()] says of which format a file looks by its first bytes alone, stricter than opening does, for a caller that offers
//! readers.
//!
//! Ogg is read by `sw_ogg`. The other containers are read here, because those of symphonia do not limit what they read at
//! once, wait for bytes inside a read, fail on a file cut short and do not cut an encoder's silence; its decoders are used.
//!
//! The bytes may arrive in pieces, as those of a file in a browser do. A source answers a read it has no bytes for with an
//! error of kind [WouldBlock](std::io::ErrorKind::WouldBlock). [Opening::step] and [SoundFile::next_block] then fail with
//! [SoundFileError::Wanted], which names the bytes, and go on when they are called again. The source need not keep what it
//! gave: one that keeps the last four blocks of 256 KiB asked for is enough.
//!
//! ```
//! use core::num::{NonZeroU16, NonZeroU32};
//! use eventfull_sound::SoundShape;
//! use sw_sound_files::{ByteOrder, Number, RawLayout, SoundFile};
//!
//! let shape = SoundShape { rate: NonZeroU32::MIN, channels: NonZeroU16::MIN };
//! let layout = RawLayout { shape, number: Number::I16, order: ByteOrder::Big };
//! let mut file = SoundFile::open_raw(Box::new(std::io::Cursor::new([0, 1, 0, 2])), layout)?;
//! let mut block: Vec<i16> = Vec::new();
//! while let Some(_first) = file.next_block(&mut block)? {
//!     assert_eq!(block, [1, 2]);
//! }
//! # Ok::<(), sw_sound_files::SoundFileError>(())
//! ```

mod aiff;
mod caf;
mod coded;
mod config;
mod error;
mod file;
mod flac;
mod format;
mod head;
mod id3;
mod input;
mod meter;
mod mp4;
mod mpeg;
mod opened;
mod packet;
mod pcm;
mod said;
mod sample;
pub mod source;
mod table;
mod tags;
mod told;
mod wave;
pub mod written;

pub use error::SoundFileError;
pub use file::{EXTENSIONS, Opening, SoundFile};
pub use head::{Damage, Encoding, Ends, Head};
pub use pcm::{ByteOrder, Number, RawLayout};
pub use said::{FewWords, in_few_words, in_words_of};
pub use sample::SampleValue;
pub use told::{Sign, Told, told};
