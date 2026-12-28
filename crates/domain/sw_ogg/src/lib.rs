//! Sound in Ogg files, Opus and Vorbis, read in pure Rust (FILE-2).
//!
//! [OggFile] reads the headers of a file, then its samples block by block, a page each. It opens no file and starts no
//! thread: a caller gives it anything that reads and seeks.
//!
//! # Where samples stand
//!
//! A page says the position just after its last sample. The samples of a page end there, so a page lost before it leaves
//! a hole of the right length, which shows as a jump of the index [OggFile::next_block] answers. The last page may say
//! a position before the end of what decodes: the rest is padding of the encoder and is cut. An Opus file also says how
//! many samples to leave out at its start, its pre-skip.
//!
//! # Damage
//!
//! A page with a wrong checksum and a packet that does not decode are left out and counted in [Damage]. A file without
//! its last page is read as far as it goes. A file whose headers do not read is an [OggError].

mod comment;
mod damage;
mod decode;
mod error;
mod file;
mod head;
mod headers;
mod opus;
mod packets;
mod page;
mod place;
mod setup;
mod vorbis;

pub use damage::Damage;
pub use error::OggError;
pub use file::{Head, OggFile};
pub use head::Codec;
