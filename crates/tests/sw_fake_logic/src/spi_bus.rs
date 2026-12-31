//! An SPI bus of the fake: a test sets what the chip answers and reads what was sent.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use sw_fake_device::counted::{Fed, counted, feed, resumed};
use tokio::sync::watch;
use wire_weaver::by_path::{PathAnswer, PathOp, decode, encode, not_done};
use wire_weaver::call::Error;
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Fixed, Hertz, Second};
use ww_spi::{SPI_MAX, SpiCapabilitiesOwned, SpiError, SpiFrameOwned, SpiOpOwned};

/// The bytes of one call.
type Data = MaxLen<Vec<u8>, { SPI_MAX.get() as usize }>;

/// One bus.
#[derive(Debug, Default)]
pub struct FakeSpi {
    /// What the chip answers, byte by byte of a transfer; 0xFF past its end, as an idle line reads.
    answer: Mutex<Vec<u8>>,
    /// The bytes sent, one entry for each call.
    sent: Mutex<Vec<Vec<u8>>>,
    /// How often a host asked it to change how it runs.
    changes: AtomicUsize,
    seen: watch::Sender<Vec<Fed>>,
}

impl FakeSpi {
    /// The chip answers each transfer with `answer` from its first byte on, then with 0xFF.
    pub fn answer(&self, answer: &[u8]) {
        *self.answer.lock().unwrap_or_else(PoisonError::into_inner) = answer.to_vec();
    }

    /// The bytes sent, one entry for each call, oldest first.
    pub fn sent(&self) -> Vec<Vec<u8>> {
        self.sent.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// How often a host asked it to change its configuration; the fake refuses each.
    pub fn changes_asked(&self) -> usize {
        self.changes.load(Ordering::Relaxed)
    }

    /// Its monitor sees `frame`, chip select asserted at the device's time `at`.
    ///
    /// # Panics
    ///
    /// When the frame does not encode.
    pub fn see(&self, at: Second, frame: &SpiFrameOwned) {
        feed(&self.seen, Fed::Item(at, encode(frame).expect("a frame encodes")));
    }

    /// Its monitor loses `count` frames.
    pub fn lose(&self, count: Count<Item, u64>) {
        feed(&self.seen, Fed::Lost(count));
    }

    /// Clocks `out` through the chip: what it answers.
    fn clock(&self, out: &[u8]) -> Vec<u8> {
        let answer = self.answer.lock().unwrap_or_else(PoisonError::into_inner);
        (0..out.len()).map(|at| answer.get(at).copied().unwrap_or(0xFF)).collect()
    }

    fn keep(&self, out: &[u8]) {
        let mut sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
        sw_fake_device::room(&mut sent);
        sent.push(out.to_vec());
    }

    /// Does `op` on the item `name` of the bus, which lies at `path`.
    pub(crate) fn serve(&self, name: &str, op: PathOp, path: &[u32]) -> Result<PathAnswer, Error> {
        match (name, op) {
            ("monitor", PathOp::Open(_)) => Ok(counted(&self.seen, 0)),
            ("monitor", PathOp::Resume(cursor)) => resumed(&self.seen, cursor),
            ("configure" | "set_cs", op) => {
                self.changes.fetch_add(1, Ordering::Relaxed);
                Err(not_done(&op, path))
            }
            (_, PathOp::Call(args)) => match self.call(name, &args) {
                Some(answer) => answer.map(PathAnswer::Bytes),
                None => Err(not_done(&PathOp::Call(args), path)),
            },
            (_, op) => Err(not_done(&op, path)),
        }
    }

    /// Does the method `name` with `args`; `None` when it does not have it.
    fn call(&self, name: &str, args: &[u8]) -> Option<Result<Vec<u8>, Error>> {
        Some(match name {
            "capabilities" => encode(&capabilities()),
            "transfer" => decode::<Data>(args).and_then(|out| {
                self.keep(&out);
                encode(&Ok::<_, SpiError>(
                    MaxLen::<_, { SPI_MAX.get() as usize }>::new(self.clock(&out)).expect("as long as sent"),
                ))
            }),
            "write" => decode::<Data>(args).and_then(|out| {
                self.keep(&out);
                encode(&Ok::<_, SpiError>(()))
            }),
            "transaction" => decode(args).and_then(|ops| encode(&self.transaction(ops))),
            _ => return None,
        })
    }

    fn transaction(&self, ops: MaxLen<Vec<SpiOpOwned>, { ww_spi::MAX_OPS }>) -> Result<Data, SpiError> {
        // every byte clocked, and whether the host keeps what comes back
        let (mut out, mut kept) = (Vec::new(), Vec::new());
        for op in ops.iter() {
            let (bytes, keeps) = match op {
                SpiOpOwned::Write(bytes) => (bytes.to_vec(), false),
                SpiOpOwned::Transfer(bytes) => (bytes.to_vec(), true),
                SpiOpOwned::Read(len) => (vec![0; usize::from(len.get())], true),
                _ => continue,
            };
            kept.extend(core::iter::repeat_n(keeps, bytes.len()));
            out.extend(bytes);
        }
        self.keep(&out);
        let read = self.clock(&out).into_iter().zip(kept).filter(|(_, keeps)| *keeps).map(|(byte, _)| byte);
        MaxLen::new(read.collect()).map_err(|_more| SpiError::BufferTooBig)
    }
}

fn capabilities() -> SpiCapabilitiesOwned {
    SpiCapabilitiesOwned {
        min_freq: Hertz::kilo(100_u32),
        max_freq: Hertz::mega(20_u32),
        min_word: Fixed::new(8),
        max_word: Fixed::new(8),
        master: true,
        io_levels: MaxLen::new(Vec::new()).expect("none"),
        io_level_min: None,
        io_level_max: None,
        max_len: Bytes::<u16, _>::bounded(SPI_MAX.get()),
    }
}
