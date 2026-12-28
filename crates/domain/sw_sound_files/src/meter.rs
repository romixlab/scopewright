//! A limit on what a reader of another crate takes from a file in one step.

use exact_units::Bytes;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use symphonia_core::io::MediaSource;

/// Most bytes one step of a WAV, FLAC or Ogg file reads: well over the largest picture in a FLAC file, 16 MiB.
pub(crate) const STEP_MAX: Bytes<u64> = Bytes::new(64 << 20);

/// What is left of a step.
#[derive(Clone)]
pub(crate) struct Meter(Arc<AtomicU64>);

impl Meter {
    /// Begins a step.
    pub(crate) fn begin(&self) {
        self.0.store(STEP_MAX.get(), Ordering::Relaxed);
    }

    /// Whether the step took all it may.
    pub(crate) fn is_spent(&self) -> bool {
        self.0.load(Ordering::Relaxed) == 0
    }
}

/// A source that gives at most [STEP_MAX] a step, then an error.
pub(crate) struct Metered {
    source: Box<dyn MediaSource>,
    meter: Meter,
}

impl Metered {
    /// `source` behind a meter whose first step has begun.
    pub(crate) fn new(source: Box<dyn MediaSource>) -> (Self, Meter) {
        let meter = Meter(Arc::new(AtomicU64::new(STEP_MAX.get())));
        (Self { source, meter: meter.clone() }, meter)
    }
}

impl Read for Metered {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let left = self.meter.0.load(Ordering::Relaxed);
        if left == 0 && !out.is_empty() {
            return Err(io::Error::other("no sound found in the longest stretch read at once"));
        }
        let len = usize::try_from(left).unwrap_or(usize::MAX).min(out.len());
        let read = self.source.read(out.get_mut(..len).unwrap_or_default())?;
        self.meter.0.store(left.saturating_sub(read as u64), Ordering::Relaxed);
        Ok(read)
    }
}

impl Seek for Metered {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.source.seek(to)
    }
}

impl MediaSource for Metered {
    fn is_seekable(&self) -> bool {
        self.source.is_seekable()
    }

    fn byte_len(&self) -> Option<u64> {
        self.source.byte_len()
    }
}
