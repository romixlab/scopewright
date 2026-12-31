//! A network card, read by a packet socket.

use crate::failure::Failure;
use crate::pcapng::{Packet, Packets};
use crate::tap::{About, TURN_MAX, Tap, Turn};
use nix::errno::Errno;
use nix::sys::socket::sockopt::{RcvBuf, RcvBufForce, RxqOvfl, Timestamping};
use nix::sys::socket::{
    AddressFamily, ControlMessageOwned, LinkAddr, MsgFlags, MultiHeaders, RecvMsg, SockFlag, SockProtocol, SockType, SockaddrStorage,
    TimestampingFlag, Timestamps, bind, getsockname, getsockopt, recv, recvmmsg, setsockopt, socket,
};
use nix::sys::time::TimeSpec;
use std::io::{self, IoSliceMut};
use std::os::fd::{AsFd as _, AsRawFd as _, BorrowedFd, OwnedFd};
use std::time::Duration;
use sw_os_traffic::{CardName, FilterStep, Link, Reach, Refused, Request, Times, link_of};
use sw_packet_socket::{TOLD_LEN, VlanTag, is_vlan};
use ww_si::units::Item;
use ww_si::{Bytes, Count, Nanos};

/// Loopback, by the kernel's number for its kind (`ARPHRD_LOOPBACK`).
const LOOPBACK: u16 = 772;
/// The kind of a CAN FD frame (`ETH_P_CANFD`), and the mark such a frame carries in a capture, in its sixth byte.
const CAN_FD: u16 = 0x000d;
const CAN_FD_MARK: u8 = 4;
/// Bytes of the two addresses an Ethernet frame begins with, and of the VLAN tag that may stand behind them.
const ADDRESSES: usize = 12;
const VLAN: usize = 4;
/// An instruction that takes nothing (`BPF_RET`, 0 bytes).
const NOTHING: FilterStep = step(6, 0, 0, 0);
/// Steps in front of a filter that take nothing this PC sent: it loads the packet's direction (`SKF_AD_PKTTYPE`), and ends
/// where that is `PACKET_OUTGOING`. Loopback and CAN buses give what is sent once more as received.
const NOT_SENT: [FilterStep; 3] = [step(0x20, 0, 0, 0xffff_f004), step(0x15, 0, 1, 4), NOTHING];
/// An instruction that takes the whole packet.
const EVERYTHING: FilterStep = step(6, 0, 0, u32::MAX);

const FOR_OTHERS: &str = "Packets for other computers are taken too (promiscuous mode).";
const KERNEL_TIMES: &str = "Times are the kernel's.";
const CARD_TIMES: &str = "Times are those of the card's own clock. A packet without one has the kernel's and says so.";
const NOT_OF_THE_CARD: &str = "The time is the kernel's: the card gave none.";

/// The longest wait between two looks at a card that was turned off once: the kernel does not tell when one goes away that is
/// off.
const LOOK_AGAIN: Duration = Duration::from_millis(200);

/// The instruction `code` with its jumps and its `value`.
const fn step(code: u16, jump_true: u8, jump_false: u8, value: u32) -> FilterStep {
    FilterStep { code, jump_true, jump_false, value }
}

/// The number the kernel has for a card while it is there. One that comes back gets another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CardId(usize);

/// An open card.
#[derive(Debug)]
pub(crate) struct Card {
    socket: OwnedFd,
    name: CardName,
    id: CardId,
    link: Link,
    times: Times,
    snap: Bytes<u32>,
    notes: String,
    packets: Vec<Vec<u8>>,
    /// Packets lost so far, as the kernel counts them: it starts again at 0 after the greatest number.
    lost: u32,
    /// Whether the card was ever turned off. It may be on again: a packet does not tell, as it can be from before.
    was_off: bool,
}

impl Card {
    /// Opens the card `name` as `request` says.
    pub(crate) fn open(name: &CardName, request: &Request) -> Result<Self, Failure> {
        let address = address(name)?;
        let unknown = || Failure::new(Refused::NoSource, format!("{}: a card of a kind that is not known", name.as_str()));
        let link = link_of(address.hatype()).ok_or_else(unknown)?;
        let socket = listen(name, &address)?;
        let room = ask(&socket, name, &address, request)?;
        let is_twice = address.hatype() == LOOPBACK || link == Link::CAN_SOCKETCAN;
        let steps = if is_twice { NOT_SENT.as_slice() } else { &[] };
        let steps = [steps, request.filter.as_deref().unwrap_or(&[EVERYTHING])].concat();
        filter(&socket, &steps).map_err(failed(name, "the filter is not taken"))?;
        Ok(Self {
            id: CardId(address.ifindex()),
            link,
            times: request.times,
            snap: request.snap,
            notes: notes(request, room),
            packets: vec![vec![0; request.snap.get() as usize]; TURN_MAX],
            lost: 0,
            was_off: false,
            name: name.clone(),
            socket,
        })
    }
}

impl Tap for Card {
    fn fd(&self) -> BorrowedFd<'_> {
        self.socket.as_fd()
    }

    fn about(&self) -> About {
        About {
            name: self.name.as_str().to_owned(),
            link: self.link,
            snap: self.snap,
            notes: self.notes.clone(),
        }
    }

    fn read(&mut self, packets: &mut Packets<'_>) -> io::Result<Turn> {
        let mut slices: Vec<_> = self.packets.iter_mut().map(|packet| [IoSliceMut::new(packet)]).collect();
        // made anew: the kernel writes into them how much room it used, and gets no more the next time
        let mut heads = MultiHeaders::<LinkAddr>::preallocate(TURN_MAX, Some(nix::cmsg_space!(Timestamps, u32, [u8; TOLD_LEN])));
        // MSG_TRUNC: the length on the wire, also of a packet that is cut
        let read = recvmmsg(self.socket.as_raw_fd(), &mut heads, slices.iter_mut(), MsgFlags::MSG_TRUNC, None);
        let read = match read {
            Ok(read) => read,
            Err(Errno::EAGAIN | Errno::EINTR) if !self.was_off || is_there(&self.socket, self.id) => return Ok(Turn::Empty),
            // it was turned off, and may be turned on again
            Err(Errno::ENETDOWN) if is_there(&self.socket, self.id) => {
                self.was_off = true;
                return Ok(Turn::More);
            }
            Err(Errno::EAGAIN | Errno::EINTR | Errno::ENETDOWN) => {
                return Err(io::Error::new(io::ErrorKind::NotFound, "the card is gone"));
            }
            Err(error) => return Err(error.into()),
        };
        let mut turn = Turn::Empty;
        for message in read {
            turn = Turn::More;
            let is_own = message.address.is_some_and(|address| CardId(address.ifindex()) == self.id);
            if is_own {
                put(packets, &message, (self.link, self.times), &mut self.lost)?;
            }
        }
        Ok(turn)
    }

    fn wait_max(&self) -> Option<Duration> {
        self.was_off.then_some(LOOK_AGAIN)
    }

    fn lost_after(&self) -> Option<Count<Item, u64>> {
        // it counts what the packets counted, and what came after them
        let lost = sw_packet_socket::lost(self.socket.as_fd()).ok()?;
        Some(Count::new(lost.wrapping_sub(self.lost).into()))
    }
}

/// Whether the card `id` of `socket` is still there: the kernel says of one that is gone what it says of one that was
/// turned off, but forgets its number.
fn is_there(socket: &OwnedFd, id: CardId) -> bool {
    // the kernel's answer is as long as the card's address needs, which `LinkAddr` alone does not take
    let address = getsockname::<SockaddrStorage>(socket.as_raw_fd()).ok();
    address.and_then(|address| address.as_link_addr().map(|address| CardId(address.ifindex()))) == Some(id)
}

/// Adds the packet `message` of a card to `packets`. The kernel counted `lost` packets before it.
fn put(packets: &mut Packets<'_>, message: &RecvMsg<'_, '_, LinkAddr>, (link, times): (Link, Times), lost: &mut u32) -> io::Result<()> {
    let Told { stamps, lost: dropped, tag } = told(message)?;
    let of_card = stamps.map(|stamps| stamps.hw_raw).and_then(nanos).filter(|_| times == Times::Card);
    let of_kernel = stamps.map(|stamps| stamps.system).and_then(nanos);
    let at = of_card.or(of_kernel).ok_or_else(|| io::Error::other("the kernel gave no time"))?;
    let data = message.iovs().next().unwrap_or_default();
    let head;
    let data = match (data.split_first_chunk::<8>(), data.split_at_checked(ADDRESSES), &tag) {
        (Some((first, rest)), ..) if link == Link::CAN_SOCKETCAN => {
            head = can(*first, message.address.map(|address| address.protocol()));
            [head.as_slice(), rest, &[]]
        }
        (_, Some((addresses, rest)), Some(VlanTag(tag))) if link == Link::ETHERNET => [addresses, tag, rest],
        _ => [data, &[], &[]],
    };
    // with the tag back it is as long as it was on the wire
    let kept: usize = data.iter().map(|part| part.len()).sum();
    let length = message.bytes + if data[2].is_empty() { 0 } else { VLAN };
    packets.put(Packet {
        at,
        length: Bytes::new(u32::try_from(length.max(kept)).map_err(io::Error::other)?),
        data,
        lost: Some(since(lost, dropped)),
        comment: (times == Times::Card && of_card.is_none()).then_some(NOT_OF_THE_CARD),
    });
    Ok(())
}

/// The packets lost since the last call, of which there are `now` since the socket was opened; none where the kernel says
/// nothing.
fn since(before: &mut u32, now: Option<u32>) -> Count<Item, u64> {
    let now = now.unwrap_or(*before);
    Count::new(u64::from(now.wrapping_sub(core::mem::replace(before, now))))
}

/// What the kernel says of a packet beside its bytes.
#[derive(Default)]
struct Told {
    stamps: Option<Timestamps>,
    /// Packets lost before it, since the socket was opened.
    lost: Option<u32>,
    /// The VLAN tag the card took off.
    tag: Option<VlanTag>,
}

/// What the kernel says of the packet `message`.
fn told(message: &RecvMsg<'_, '_, LinkAddr>) -> io::Result<Told> {
    let mut told = Told::default();
    for part in message.cmsgs()? {
        match part {
            ControlMessageOwned::ScmTimestampsns(stamps) => told.stamps = Some(stamps),
            ControlMessageOwned::RxqOvfl(lost) => told.lost = Some(lost),
            ControlMessageOwned::Unknown(part) if is_vlan(part.cmsg_header.cmsg_level, part.cmsg_header.cmsg_type) => {
                told.tag = VlanTag::read(&part.data_bytes);
            }
            _ => {}
        }
    }
    Ok(told)
}

/// The first bytes of a CAN frame as a capture has them: the id most significant byte first, and the mark of CAN FD.
fn can([id0, id1, id2, id3, len, flags, rest @ ..]: [u8; 8], protocol: Option<u16>) -> [u8; 8] {
    let id = u32::from_ne_bytes([id0, id1, id2, id3]).to_be_bytes();
    let is_fd = protocol == Some(CAN_FD.to_be());
    let flags = if is_fd { flags | CAN_FD_MARK } else { flags };
    let mut head = [0; 8];
    for (place, byte) in head.iter_mut().zip(id.into_iter().chain([len, flags]).chain(rest)) {
        *place = byte;
    }
    head
}

/// A time of the kernel's; `None` for 0, which it writes where it has none.
fn nanos(time: TimeSpec) -> Option<Nanos<u64>> {
    let whole = Duration::from_secs(u64::try_from(time.tv_sec()).ok()?);
    let at = whole.checked_add(Duration::from_nanos(u64::try_from(time.tv_nsec()).ok()?))?;
    u64::try_from(at.as_nanos()).ok().filter(|at| *at > 0).map(Nanos::new)
}

/// The system refused `what` of the card `name`.
fn failed<E: Into<io::Error>>(name: &CardName, what: &str) -> impl FnOnce(E) -> Failure {
    let what = format!("{}: {what}", name.as_str());
    move |error| Failure::of_system(what, error)
}

/// A socket that hears the card `name` at `address` alone, and takes nothing before it has another filter.
fn listen(name: &CardName, address: &LinkAddr) -> Result<OwnedFd, Failure> {
    let flags = SockFlag::SOCK_CLOEXEC | SockFlag::SOCK_NONBLOCK;
    let socket = socket(AddressFamily::Packet, SockType::Raw, flags, SockProtocol::EthAll).map_err(failed(name, "no socket"))?;
    // until it is bound it hears every card, so first it takes nothing, and what came before that goes
    filter(&socket, &[NOTHING]).map_err(|error| Failure::of_system("no filter", error))?;
    while recv(socket.as_raw_fd(), &mut [0], MsgFlags::empty()).is_ok() {}
    bind(socket.as_raw_fd(), address).map_err(failed(name, "not bound"))?;
    Ok(socket)
}

/// Asks the kernel for what `request` wants of the card `name` beside its packets, and says how large the buffer is.
fn ask(socket: &OwnedFd, name: &CardName, address: &LinkAddr, request: &Request) -> Result<Bytes<u32>, Failure> {
    let room = room(socket, request.buffer).map_err(failed(name, "no buffer"))?;
    setsockopt(socket, RxqOvfl, &1).map_err(failed(name, "no count of losses"))?;
    sw_packet_socket::tell_vlan(socket.as_fd()).map_err(failed(name, "no VLAN tags"))?;
    if request.reach == Reach::All {
        let index = i32::try_from(address.ifindex()).map_err(io::Error::other);
        let taken = index.and_then(|index| sw_packet_socket::take_all(socket.as_fd(), index));
        taken.map_err(failed(name, "no packets for others"))?;
    }
    setsockopt(socket, Timestamping, &stamps(request.times)).map_err(failed(name, "no times"))?;
    Ok(room)
}

/// The address of the card `name`.
fn address(name: &CardName) -> Result<LinkAddr, Failure> {
    let cards = nix::ifaddrs::getifaddrs().map_err(|error| Failure::of_system("the cards can't be listed", error))?;
    let mut named = cards.filter(|card| card.interface_name == name.as_str());
    let address = named.find_map(|card| card.address?.as_link_addr().copied());
    address.ok_or_else(|| Failure::new(Refused::NoSource, format!("{}: there is no such card", name.as_str())))
}

/// Gives `socket` a buffer of `wanted`, or the largest it may have, and says how large it is. The kernel takes twice what
/// it is asked for, to have room for what it notes of each packet.
fn room(socket: &OwnedFd, wanted: Bytes<u32>) -> nix::Result<Bytes<u32>> {
    let half = wanted.get() as usize / 2;
    setsockopt(socket, RcvBufForce, &half).or_else(|_| setsockopt(socket, RcvBuf, &half))?;
    Ok(Bytes::new(u32::try_from(getsockopt(socket, RcvBuf)?).unwrap_or(u32::MAX)))
}

/// The times that are asked for.
fn stamps(times: Times) -> TimestampingFlag {
    let kernel = TimestampingFlag::SOF_TIMESTAMPING_RX_SOFTWARE | TimestampingFlag::SOF_TIMESTAMPING_SOFTWARE;
    let card = TimestampingFlag::SOF_TIMESTAMPING_RX_HARDWARE | TimestampingFlag::SOF_TIMESTAMPING_RAW_HARDWARE;
    if times == Times::Card { kernel | card } else { kernel }
}

/// Lets through what `steps` take, and nothing else.
fn filter(socket: &OwnedFd, steps: &[FilterStep]) -> io::Result<()> {
    let steps: Vec<_> = steps
        .iter()
        .map(|step| socket2::SockFilter::new(step.code, step.jump_true, step.jump_false, step.value))
        .collect();
    socket2::SockRef::from(socket).attach_filter(&steps)
}

/// What the capture says of a card read as `request` says, with a buffer of `room`.
fn notes(request: &Request, room: Bytes<u32>) -> String {
    let times = if request.times == Times::Card { CARD_TIMES } else { KERNEL_TIMES };
    let mut notes = times.to_owned();
    if request.reach == Reach::All {
        notes.push('\n');
        notes.push_str(FOR_OTHERS);
    }
    // the kernel rounds up, so a little more is no news
    if room < request.buffer {
        let (room, wanted) = (room.get() >> 10, request.buffer.get() >> 10);
        let less = format!("\nThe buffer has {room} KiB of the {wanted} KiB asked for: this PC allows no more.");
        notes.push_str(&less);
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::{CAN_FD, can, since};
    use ww_si::Count;

    #[test]
    fn losses_are_counted_on_past_the_greatest_number() {
        let mut before = u32::MAX - 1;
        assert_eq!(since(&mut before, None), Count::new(0), "the kernel says nothing");
        assert_eq!(since(&mut before, Some(3)), Count::new(5));
        assert_eq!(since(&mut before, Some(3)), Count::new(0));
    }

    #[test]
    fn a_can_frame_has_its_id_first_byte_first() {
        let [a, b, c, d] = 0x8000_0123_u32.to_ne_bytes();
        let head = [a, b, c, d, 8, 1, 0, 0];
        assert_eq!(can(head, Some(0x000c_u16.to_be())), [0x80, 0, 1, 0x23, 8, 1, 0, 0]);
        assert_eq!(can(head, Some(CAN_FD.to_be())), [0x80, 0, 1, 0x23, 8, 5, 0, 0]);
    }
}
