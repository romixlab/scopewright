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
use std::time::{Duration, SystemTime};
use sw_os_traffic::{Refused, Request, Source};
use ww_si::{Bytes, Nanos};

/// The room in the output's pipe that is asked for.
const PIPE: Bytes<u32> = Bytes::new(1 << 20);
/// Most turns that read what is left once the capture is stopped, for each source.
const LAST_TURNS_MAX: u32 = 4_096;
/// The longest wait for packets that the kernel still holds once the capture is stopped. It gives them after 10 ms.
const LAST_WAIT: Timespec = Timespec { tv_sec: 2, tv_nsec: 0 };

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
    let mut turn = Turn::More;
    let mut last = Ok(());
    while !open.is_empty() && write(&mut out)? && !is_stopped(&open, turn)? {
        turn = round(&mut open, &mut out, &mut last);
    }
    if open.is_empty() {
        write(&mut out)?;
        return last;
    }
    finish(open, &mut out)
}

/// Adds one turn of each source to `out`. A source that fails goes from `open`, and `last` says why.
fn round(open: &mut Vec<Open>, out: &mut Vec<u8>, last: &mut io::Result<()>) -> Turn {
    let mut round = Turn::Empty;
    open.retain_mut(|open| match open.turn(out) {
        Ok(turn) => {
            if turn == Turn::More {
                round = Turn::More;
            }
            true
        }
        Err(error) => {
            open.end(out, Some(&format!("The capture of this source ended: {error}.")));
            *last = Err(error);
            false
        }
    });
    round
}

/// Writes what is left of the sources `open`, and the last word on each.
fn finish(mut open: Vec<Open>, out: &mut Vec<u8>) -> io::Result<()> {
    for open in &mut open {
        open.tap.stop();
    }
    for mut open in open {
        for _ in 0..LAST_TURNS_MAX {
            let has_more = matches!(open.turn(out), Ok(Turn::More)) || (open.tap.has_more() && open.wait()?);
            if !has_more || !write(out)? {
                break;
            }
        }
        let why = open
            .tap
            .has_more()
            .then_some("The last packets of this source are missing: the kernel did not give them.");
        open.end(out, why);
    }
    write(out).map(|_| ())
}

impl Open {
    /// Adds the packets of one turn to `out`.
    fn turn(&mut self, out: &mut Vec<u8>) -> io::Result<Turn> {
        self.tap.read(&mut Packets { out, interface: self.interface, counts: &mut self.counts })
    }

    /// Waits for the packets that the kernel still holds. False where they do not come.
    fn wait(&self) -> io::Result<bool> {
        match poll(&mut [PollFd::from_borrowed_fd(self.tap.fd(), PollFlags::IN)], Some(&LAST_WAIT)) {
            Ok(told) => Ok(told > 0),
            Err(Errno::INTR) => Ok(true),
            Err(error) => Err(error.into()),
        }
    }

    /// Adds the last word on this source to `out`: `why` it ended by itself.
    fn end(&mut self, out: &mut Vec<u8>, why: Option<&str>) {
        self.counts.lose(self.tap.lost_after());
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let now = Nanos::new(u64::try_from(now.as_nanos()).unwrap_or(u64::MAX));
        pcapng::end(out, (self.interface, now), self.counts, why);
    }
}

/// Waits for packets where the `last` turn was empty, and says whether the capture is stopped: its input ended or
/// something came on it, or nobody reads its output any more.
fn is_stopped(open: &[Open], last: Turn) -> io::Result<bool> {
    let ends = [
        PollFd::from_borrowed_fd(stdin(), PollFlags::IN),
        PollFd::from_borrowed_fd(stdout(), PollFlags::empty()),
    ];
    let sources = open.iter().map(|open| PollFd::from_borrowed_fd(open.tap.fd(), PollFlags::IN));
    let mut waits: Vec<_> = ends.into_iter().chain(sources).collect();
    let wait = if last == Turn::More {
        Some(Duration::ZERO)
    } else {
        open.iter().filter_map(|open| open.tap.wait_max()).min()
    };
    let wait = wait.map(Timespec::try_from).transpose().map_err(io::Error::other)?;
    match poll(&mut waits, wait.as_ref()) {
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
