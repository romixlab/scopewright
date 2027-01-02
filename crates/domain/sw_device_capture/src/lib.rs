//! The streams of devices as tracks: what a device stream is on a track, and the recorder that writes its items.
//!
//! [DeviceSource] is a stream or an observed property of a device. It tells the key and the layout of its track from the
//! device's API, how its items are stamped ([DeviceSource::stamp]), and which device it comes from ([DeviceOrigin]).
//! [Recorder] writes the items of the streams of a recording on their tracks. The run those tracks belong to is a
//! `Capture` of the crate `sw_capture`, which adds the track of a source.

mod batched;
mod device;
mod head;
mod origin;
mod record;
mod stamp;

pub use batched::TimedEntries;
pub use device::{DEVICE_DIMENSION, DeviceSource, DeviceTrackError, END_ESTIMATED, End, Extent, MODULE_DIMENSION, TrackShape, bundle_hash};
pub use origin::DeviceOrigin;
pub use record::{Input, Items, Now, OpenStream, Recorder, RecorderTask};
pub use stamp::is_timed;

/// `mutex` locked: the crate's one way to take a lock.
pub(crate) fn locked<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().expect("a panic while a writer was held poisoned it")
}
