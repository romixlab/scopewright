//! The thread that reads an open port: it alone waits for bytes, so nothing else does.

use crate::chunks::{Chunker, Timing};
use crate::marked::{Arrived, Marked};
use crate::marks;
use crate::queue::Received;
use serial2::SerialPort;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use ww_si::Micros;

/// How long a read waits on a line at rest before the thread looks whether it is to stop.
const REST: Duration = Duration::from_millis(100);

/// Most bytes of one read.
// spirit-level: allow(exact-units-plain-number) the length of an array
const READ_MAX: usize = 4_096;

/// The clock of a port: the time since its device was made.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PortClock(Instant);

impl PortClock {
    pub(crate) fn start() -> Self {
        Self(Instant::now())
    }

    pub(crate) fn now(self) -> Micros<u64> {
        Micros::new(u64::try_from(self.0.elapsed().as_micros()).unwrap_or(u64::MAX))
    }
}

/// What the reading thread shares with the one that takes the calls.
#[derive(Debug)]
pub(crate) struct Reading {
    pub(crate) stop: AtomicBool,
    pub(crate) timing: Mutex<Timing>,
}

/// Reads `port`, called `name`, into `received` until it is to stop or the port is gone; then calls `lost`.
pub(crate) fn read_on(
    (name, mut port): (&str, SerialPort),
    how: &Reading,
    (received, clock): (&Arc<Received>, PortClock),
    lost: impl FnOnce(),
) {
    let mut chunker = Chunker::new(timing(how));
    let mut marked = Marked::default();
    let mut read = [0; READ_MAX];
    let gone = loop {
        if how.stop.load(Ordering::Acquire) {
            break None;
        }
        let wait = chunker.waits().map_or(REST, |idle| Duration::from_micros(idle.get()));
        let got = port.set_read_timeout(wait).and_then(|()| port.read(&mut read));
        let now = clock.now();
        chunker.set(timing(how));
        match got {
            Ok(0) => break Some(io::Error::from(io::ErrorKind::UnexpectedEof)),
            Ok(len) => {
                let arrived = arrived(&read[..len], &mut marked);
                chunker.take(now, &arrived, |chunk| received.push(chunk));
            }
            Err(error) if is_quiet(&error) => chunker.rest(|chunk| received.push(chunk)),
            Err(error) => break Some(error),
        }
    };
    chunker.rest(|chunk| received.push(chunk));
    received.end();
    if let Some(error) = gone {
        marks::lost(name, &error);
        lost();
    }
}

fn timing(how: &Reading) -> Timing {
    *how.timing.lock().expect("a panic while the timing was held poisoned it")
}

/// Whether nothing came: the line rests.
fn is_quiet(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted)
}

/// What the bytes `read` say: only a Unix terminal marks line errors.
fn arrived(read: &[u8], marked: &mut Marked) -> Vec<Arrived> {
    if cfg!(unix) {
        read.iter().filter_map(|byte| marked.take(*byte)).collect()
    } else {
        read.iter().map(|byte| Arrived::Byte(*byte)).collect()
    }
}
