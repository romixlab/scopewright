//! The capture from its first to its last byte.

use crate::card::Card;
use crate::failure::Failure;
use crate::pcapng::{self, Packets};
use crate::rights;
use crate::tap::{Counts, Tap, Turn};
use crate::usb::Bus;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{FileType, fstat};
use rustix::io::Errno;
use rustix::stdio::{stdin, stdout};
use std::ffi::OsString;
use std::io;
use std::time::SystemTime;
use sw_os_traffic::{Refused, Request, Source};
use ww_si::{Bytes, Nanos};

/// The room in the output's pipe that is asked for.
const PIPE: Bytes<u32> = Bytes::new(1 << 20);
/// Most turns that read what is left once the capture is stopped, for each source.
const LAST_TURNS_MAX: u32 = 4_096;

/// A source and what it gave.
struct Open {
    tap: Box<dyn Tap>,
    interface: u32,
    counts: Counts,
}

/// Captures what `args` ask for until it is stopped.
pub(crate) fn run(args: impl IntoIterator<Item = OsString>) -> Result<(), Failure> {
    rights::hide()?;
    let request = Request::from_args(args).map_err(|error| Failure::new(Refused::Arguments, error.to_string()))?;
    is_pipe()?;
    let caller = rights::caller()?;
    let mut open = Vec::new();
    for (interface, source) in (0..).zip(&request.sources) {
        let tap: Box<dyn Tap> = match source {
            Source::Card(name) => Box::new(Card::open(name, &request)?),
            Source::Usb(number) => Box::new(Bus::open(*number, request.snap)?),
        };
        open.push(Open { tap, interface, counts: Counts::default() });
    }
    // from here on nothing it reads can make it do more than read and write
    rights::give_up(caller)?;
    capture(open).map_err(|error| Failure::of_system("the capture ended", error))
}

/// The packets go one way, so the output is a pipe, and nothing else that this program could change.
fn is_pipe() -> Result<(), Failure> {
    let kind = fstat(stdout()).map(|stat| FileType::from_raw_mode(stat.st_mode));
    if kind != Ok(FileType::Fifo) {
        return Err(Failure::new(Refused::Arguments, "the output has to be a pipe"));
    }
    // a small one works too, with more turns
    rustix::pipe::fcntl_setpipe_size(stdout(), PIPE.get() as usize).ok();
    Ok(())
}

/// Writes what the sources `open` give until the capture is stopped or none of them is left.
fn capture(mut open: Vec<Open>) -> io::Result<()> {
    let mut out = Vec::new();
    pcapng::begin(&mut out, open.iter().map(|open| open.tap.about()));
    let mut is_empty = false;
    let mut last = Ok(());
    while !open.is_empty() && write(&mut out)? && !is_stopped(&open, is_empty)? {
        is_empty = true;
        open.retain_mut(|open| match open.turn(&mut out) {
            Ok(turn) => {
                is_empty &= turn == Turn::Empty;
                true
            }
            Err(error) => {
                open.end(&mut out, Some(&format!("The capture of this source ended: {error}.")));
                last = Err(error);
                false
            }
        });
    }
    if open.is_empty() {
        write(&mut out)?;
        return last;
    }
    for mut open in open {
        for _ in 0..LAST_TURNS_MAX {
            if !matches!(open.turn(&mut out), Ok(Turn::More)) || !write(&mut out)? {
                break;
            }
        }
        open.end(&mut out, None);
    }
    write(&mut out).map(|_| ())
}

impl Open {
    /// Adds the packets of one turn to `out`.
    fn turn(&mut self, out: &mut Vec<u8>) -> io::Result<Turn> {
        self.tap.read(&mut Packets { out, interface: self.interface, counts: &mut self.counts })
    }

    /// Adds the last word on this source to `out`: `why` it ended by itself.
    fn end(&mut self, out: &mut Vec<u8>, why: Option<&str>) {
        self.counts.lose(self.tap.lost_after());
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let now = Nanos::new(u64::try_from(now.as_nanos()).unwrap_or(u64::MAX));
        pcapng::end(out, (self.interface, now), self.counts, why);
    }
}

/// Waits for packets where the last turn `was_empty`, and says whether the capture is stopped: its input ended or
/// something came on it, or nobody reads its output any more.
fn is_stopped(open: &[Open], was_empty: bool) -> io::Result<bool> {
    let ends = [
        PollFd::from_borrowed_fd(stdin(), PollFlags::IN),
        PollFd::from_borrowed_fd(stdout(), PollFlags::empty()),
    ];
    let sources = open.iter().map(|open| PollFd::from_borrowed_fd(open.tap.fd(), PollFlags::IN));
    let mut waits: Vec<_> = ends.into_iter().chain(sources).collect();
    let at_once = Timespec { tv_sec: 0, tv_nsec: 0 };
    match poll(&mut waits, (!was_empty).then_some(&at_once)) {
        Ok(_) => Ok(waits.iter().take(2).any(|end| !end.revents().is_empty())),
        Err(Errno::INTR) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Writes `out` and empties it. False once nobody reads the output.
fn write(out: &mut Vec<u8>) -> io::Result<bool> {
    let mut left = out.as_slice();
    while !left.is_empty() {
        match rustix::io::write(stdout(), left) {
            Ok(written) => left = left.get(written..).unwrap_or_default(),
            Err(Errno::INTR) => {}
            Err(Errno::PIPE) => return Ok(false),
            Err(error) => return Err(error.into()),
        }
    }
    out.clear();
    Ok(true)
}
