//! Films of the app and of recorded time (PLAT-82, PLAT-83), without a window.
//!
//! The session's commands begin a clip in [Clips], and the app makes the film: it writes frames to a [Film] and tells
//! through its [ClipTeller] how the clip stands. [DiskWatch] says when the disk runs short, [heard] gives the sound of
//! what the playhead passed, [Voice] a microphone's. [ClipReader] reads single frames and sheets.

mod disk;
#[cfg(feature = "test-support")]
mod fake;
mod film;
mod frames;
mod limits;
mod names;
mod read;
mod sheet;
mod sound;
mod store;
mod voice;

#[cfg(not(target_arch = "wasm32"))]
pub use disk::SystemDisk;
pub use disk::{Disk, DiskWatch, Room};
#[cfg(feature = "test-support")]
pub use fake::{FakeDisk, FakeReader, FakeVoices};
pub use film::{Film, FilmError, discard, mend, recover};
pub use limits::{FRAMES_QUEUED_MAX, FREE_MIN, VOICE_QUEUED_MAX};
pub use names::free_name;
pub use read::{ClipRead, ClipReader, FileReader};
pub use sound::{Heard, LaneSounds, SoundLost, Sounds, heard};
pub use store::{Began, ClipTeller, Clips, Looks, NewClip, Progress, RoomSaid};
pub use voice::{Voice, VoiceLost};
