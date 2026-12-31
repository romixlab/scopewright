//! A USB bus, read through the kernel's usbmon: one event for each call, 48 bytes that tell of it and then its data.

use crate::failure::Failure;
use crate::pcapng::{Packet, Packets};
use crate::tap::{About, TURN_MAX, Tap, Turn};
use rustix::fs::{Mode, OFlags};
use rustix::io::Errno;
use std::io;
use std::os::fd::{AsFd as _, BorrowedFd, OwnedFd};
use std::time::Duration;
use sw_os_traffic::Link;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Nanos};

/// Bytes that tell of an event.
const HEAD: usize = 48;
/// Most bytes of an event: the kernel's largest buffer, of which an event may take a part.
const EVENT_MAX: usize = HEAD + 1_228_800;

const NOTES: &str = "Times are the kernel's, in steps of 1 us.\nThe kernel does not say here whether events were lost.";

/// An open bus.
#[derive(Debug)]
pub(crate) struct Bus {
    fd: OwnedFd,
    number: u16,
    snap: Bytes<u32>,
    event: Vec<u8>,
}

impl Bus {
    /// Opens the bus `number`; 0 is every bus.
    pub(crate) fn open(number: u16, snap: Bytes<u32>) -> Result<Self, Failure> {
        let path = format!("/dev/usbmon{number}");
        let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let fd = rustix::fs::open(&path, flags, Mode::empty()).map_err(|error| Failure::of_system(path, error))?;
        Ok(Self {
            fd,
            number,
            // the bytes that tell of an event are never cut
            snap: snap.max(Bytes::new(HEAD as u32)),
            event: vec![0; EVENT_MAX],
        })
    }
}

impl Tap for Bus {
    fn fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }

    fn about(&self) -> About {
        About {
            name: format!("usbmon{}", self.number),
            link: Link::USB_LINUX,
            snap: self.snap,
            notes: NOTES.to_owned(),
        }
    }

    fn read(&mut self, packets: &mut Packets<'_>) -> io::Result<Turn> {
        for _ in 0..TURN_MAX {
            let len = match rustix::io::read(&self.fd, &mut self.event) {
                Ok(len) => len,
                Err(Errno::AGAIN | Errno::INTR) => return Ok(Turn::Empty),
                Err(error) => return Err(error.into()),
            };
            let event = self.event.get(..len).unwrap_or_default();
            let packet = packet(event, self.snap).ok_or_else(|| io::Error::other("usbmon gave less than an event"))?;
            packets.put(packet);
        }
        Ok(Turn::More)
    }

    fn lost_after(&self) -> Option<Count<Item, u64>> {
        None
    }
}

/// `event` as a packet of which `snap` bytes are kept; `None` for one shorter than its head, or before 1970.
fn packet(event: &[u8], snap: Bytes<u32>) -> Option<Packet<'_>> {
    let (head, _) = event.split_first_chunk::<HEAD>()?;
    let kept = event.get(..snap.get() as usize).unwrap_or(event);
    Some(Packet {
        at: time(head)?,
        length: Bytes::new(u32::try_from(event.len()).ok()?),
        data: [kept, &[], &[]],
        lost: None,
        comment: None,
    })
}

/// When the event of `head` happened: seconds since 1970 in 8 bytes, then microseconds in 4.
fn time(head: &[u8; HEAD]) -> Option<Nanos<u64>> {
    let whole = i64::from_ne_bytes(*head.get(16..)?.first_chunk()?);
    let part = i32::from_ne_bytes(*head.get(24..)?.first_chunk()?);
    let whole = Duration::from_secs(u64::try_from(whole).ok()?);
    let at = whole.checked_add(Duration::from_micros(u64::try_from(part).ok()?))?;
    u64::try_from(at.as_nanos()).ok().map(Nanos::new)
}

#[cfg(test)]
mod tests {
    use super::packet;
    use ww_si::{Bytes, Nanos};

    /// An event at 7.000005 s with `data`.
    fn event(data: &[u8]) -> Vec<u8> {
        let mut event = vec![0; 48];
        event.splice(16..24, 7_i64.to_ne_bytes());
        event.splice(24..28, 5_i32.to_ne_bytes());
        event.extend_from_slice(data);
        event
    }

    #[test]
    fn an_event_is_a_packet_at_its_own_time() {
        let event = event(&[1, 2, 3]);
        let packet = packet(&event, Bytes::new(50)).expect("a packet");
        assert_eq!((packet.at, packet.length), (Nanos::new(7_000_005_000), Bytes::new(51)));
        assert_eq!(packet.data.concat(), event.get(..50).expect("longer"));
    }

    #[test]
    fn what_is_no_event_is_none() {
        let mut early = event(&[]);
        assert!(packet(early.get(..47).expect("longer"), Bytes::new(99)).is_none(), "cut");
        early.splice(16..24, (-1_i64).to_ne_bytes());
        assert!(packet(&early, Bytes::new(99)).is_none(), "before 1970");
    }
}
