//! The firmware files a vendor released: who knows them, and one that can be fetched.
//!
//! Nothing here reaches the network by itself. [Vendor::offer] only asks the device; [Released::fetch] is the one
//! step that goes out, and the caller decides about it.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use sw_tree::typed::Device;
use wire_weaver::call::{BoxFuture, Source};
use ww_si::Bytes;

/// What knows the released firmware files of some devices.
pub trait Vendor: Send + Sync {
    /// The released file of the firmware that `device` says it runs. It asks the device and nobody else.
    ///
    /// # Errors
    ///
    /// Why there is none, in words for the person.
    fn offer(&self, device: Device) -> BoxFuture<'static, Result<Arc<dyn Released>, String>>;
}

/// A released firmware file that can be fetched.
pub trait Released: Send + Sync + fmt::Debug {
    /// The file's name.
    fn name(&self) -> &str;

    /// Where it is fetched from, as the person is told: `github.com/vendor/product`.
    fn site(&self) -> &str;

    /// The most bytes that are fetched. How large the file is, the site says once it is asked.
    fn size_max(&self) -> Bytes<u64>;

    /// Fetches the file and checks that the vendor released it. It blocks: call it on a thread of its own.
    ///
    /// # Errors
    ///
    /// Why it cannot be fetched or trusted.
    fn fetch(&self, progress: &Progress) -> Result<Vec<u8>, Source>;
}

/// How far a fetch is. The thread that fetches tells it, and the one that draws reads it.
#[derive(Debug, Default)]
pub struct Progress {
    done: AtomicU64,
    /// Zero until the site says how large the file is.
    total: AtomicU64,
}

impl Progress {
    /// So many bytes of `total` are here; a `total` of zero is not known.
    pub fn tell(&self, done: Bytes<u64>, total: Bytes<u64>) {
        self.total.store(total.get(), Ordering::Relaxed);
        self.done.store(done.get(), Ordering::Relaxed);
    }

    /// How many bytes are here, and of how many when the site said it.
    pub fn now(&self) -> (Bytes<u64>, Option<Bytes<u64>>) {
        let total = Some(self.total.load(Ordering::Relaxed)).filter(|total| *total > 0);
        (Bytes::new(self.done.load(Ordering::Relaxed)), total.map(Bytes::new))
    }
}
