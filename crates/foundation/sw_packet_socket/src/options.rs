//! The options, each behind a safe function.

use std::io;
use std::mem::{size_of, size_of_val};
use std::os::fd::{AsRawFd as _, BorrowedFd};
use ww_si::Millis;

/// Bytes the kernel tells of each packet after [`tell_vlan`].
pub const TOLD_LEN: usize = size_of::<libc::tpacket_auxdata>();

/// Asks for the packets that are not for this PC too, on the card with the number `card`.
///
/// The kernel takes it back when `socket` is closed, however the program ends.
pub fn take_all(socket: BorrowedFd<'_>, card: i32) -> io::Result<()> {
    let kind = u16::try_from(libc::PACKET_MR_PROMISC).map_err(io::Error::other)?;
    let ask = libc::packet_mreq { mr_ifindex: card, mr_type: kind, mr_alen: 0, mr_address: [0; 8] };
    set(socket, libc::PACKET_ADD_MEMBERSHIP, &ask)
}

/// Asks the kernel to tell with each packet the VLAN tag the card took off, for [`VlanTag::read`](crate::VlanTag::read).
pub fn tell_vlan(socket: BorrowedFd<'_>) -> io::Result<()> {
    set(socket, libc::PACKET_AUXDATA, &1_i32)
}

/// Asks for the times of the card in a [`Ring`](crate::Ring), where the card gives any; a packet without one has the kernel's.
pub fn card_times(socket: BorrowedFd<'_>) -> io::Result<()> {
    let of_card = i32::try_from(libc::SOF_TIMESTAMPING_RAW_HARDWARE).map_err(io::Error::other)?;
    set(socket, libc::PACKET_TIMESTAMP, &of_card)
}

/// The packets of a ring have any length and stand one behind the other, but the kernel checks that a whole number of this
/// length fits.
const FRAME: u32 = 2_048;

/// Gives `socket` a ring of `blocks`, each of `block` bytes, which the kernel hands over after `hand_over` at the latest.
pub(crate) fn set_ring(socket: BorrowedFd<'_>, block: u32, blocks: u32, hand_over: Millis<u32>) -> io::Result<()> {
    set(socket, libc::PACKET_VERSION, &(libc::tpacket_versions::TPACKET_V3 as i32))?;
    let per_block = block / FRAME;
    let ask = libc::tpacket_req3 {
        tp_block_size: block,
        tp_block_nr: blocks,
        tp_frame_size: FRAME,
        tp_frame_nr: per_block.checked_mul(blocks).ok_or_else(|| io::Error::other("the ring is too large"))?,
        tp_retire_blk_tov: hand_over.get(),
        ..NO_RING
    };
    set(socket, libc::PACKET_RX_RING, &ask)
}

/// Takes the ring of `socket` away, so that its packets are read as before. It must not be mapped.
pub(crate) fn no_ring(socket: BorrowedFd<'_>) -> io::Result<()> {
    set(socket, libc::PACKET_RX_RING, &NO_RING)
}

const NO_RING: libc::tpacket_req3 = libc::tpacket_req3 {
    tp_block_size: 0,
    tp_block_nr: 0,
    tp_frame_size: 0,
    tp_frame_nr: 0,
    tp_retire_blk_tov: 0,
    tp_sizeof_priv: 0,
    tp_feature_req_word: 0,
};

/// Whether a control message of this `level` and `kind` is what [`tell_vlan`] asked for.
pub const fn is_vlan(level: i32, kind: i32) -> bool {
    level == libc::SOL_PACKET && kind == libc::PACKET_AUXDATA
}

/// The packets lost since the last call, as `socket` had no room for them. The kernel starts again at 0 with each call.
pub fn lost(socket: BorrowedFd<'_>) -> io::Result<u32> {
    let mut told = libc::tpacket_stats { tp_packets: 0, tp_drops: 0 };
    let mut len = len_of(&told)?;
    // SAFETY: `socket` is open as it is borrowed. The kernel writes at most `len` bytes to `told`, which is that long, and
    // any bytes are a valid `tpacket_stats`: two whole numbers. Both pointers are to locals that outlive the call.
    #[expect(unsafe_code, reason = "no safe crate reads this option")]
    let answer =
        unsafe { libc::getsockopt(socket.as_raw_fd(), libc::SOL_PACKET, libc::PACKET_STATISTICS, (&raw mut told).cast(), &raw mut len) };
    checked(answer)?;
    Ok(told.tp_drops)
}

/// A structure the kernel takes as an option of a packet socket: plain numbers without a pointer, a gap, or an invalid value.
trait Plain: Copy {}
impl Plain for libc::packet_mreq {}
impl Plain for libc::tpacket_req3 {}
impl Plain for i32 {}

/// Sets the option `name` of `socket` to `value`.
fn set<T: Plain>(socket: BorrowedFd<'_>, name: i32, value: &T) -> io::Result<()> {
    let len = len_of(value)?;
    // SAFETY: `socket` is open as it is borrowed. The kernel only reads, and reads `len` bytes from `value`, which is that
    // long, has no gaps and outlives the call. `T` holds no pointer that the kernel could follow.
    #[expect(unsafe_code, reason = "no safe crate sets these options")]
    let answer = unsafe { libc::setsockopt(socket.as_raw_fd(), libc::SOL_PACKET, name, std::ptr::from_ref(value).cast(), len) };
    checked(answer)
}

/// The length of `value` as the kernel takes it.
fn len_of<T>(value: &T) -> io::Result<libc::socklen_t> {
    size_of_val(value).try_into().map_err(io::Error::other)
}

/// The kernel's answer to a call.
fn checked(answer: i32) -> io::Result<()> {
    if answer == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}
