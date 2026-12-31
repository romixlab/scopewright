//! Three options of a Linux packet socket that no safe crate sets (NET-8).
//!
//! It is the one crate of the workspace with unsafe code: two blocks, each a single system call on a structure this crate
//! made. [`setsockopt`](libc::setsockopt) turns on packets for other PCs ([`take_all`]) and the VLAN tag a card took off
//! ([`tell_vlan`]), [`getsockopt`](libc::getsockopt) reads the count of losses ([`lost`]). [`VlanTag::read`] is safe code.
//!
//! Only the capture helper uses it. It goes once `nix` or `rustix` has these options.

#[cfg(target_os = "linux")]
mod options;
mod vlan;

#[cfg(target_os = "linux")]
pub use options::{TOLD_LEN, is_vlan, lost, take_all, tell_vlan};
pub use vlan::VlanTag;
