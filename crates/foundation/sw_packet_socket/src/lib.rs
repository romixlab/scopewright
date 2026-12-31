//! What a capture needs of a Linux packet socket and no safe crate has: three options (NET-8), and the ring of packets that
//! the kernel shares with the program (NET-10).
//!
//! It is the one crate of the workspace with unsafe code: five blocks, each a single call.
//!
//! - [`setsockopt`](libc::setsockopt) turns on packets for other PCs ([`take_all`]), the VLAN tag a card took off
//!   ([`tell_vlan`]) and the ring. [`getsockopt`](libc::getsockopt) reads the count of losses ([`lost`]). Each passes a
//!   structure this crate made.
//! - [`mmap`](libc::mmap) and [`munmap`](libc::munmap) belong to one type that owns the memory of a [`Ring`], and gives it out
//!   as a slice of atomic words.
//!
//! The rest is safe code. That includes everything that reads what the kernel wrote: [`Frames`] and [`VlanTag::read`].
//!
//! Only the capture helper uses it.

mod block;
#[cfg(target_os = "linux")]
mod memory;
#[cfg(target_os = "linux")]
mod options;
#[cfg(target_os = "linux")]
mod ring;
mod vlan;

pub use block::{Broken, Frame, Frames};
#[cfg(target_os = "linux")]
pub use options::{TOLD_LEN, card_times, is_vlan, lost, take_all, tell_vlan};
#[cfg(target_os = "linux")]
pub use ring::{Ring, Taken};
pub use vlan::VlanTag;
