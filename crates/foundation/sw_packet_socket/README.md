# sw_packet_socket

Three options of a Linux packet socket, behind safe functions.

| Function | Option of the kernel | What it is for |
|---|---|---|
| `take_all` | `PACKET_ADD_MEMBERSHIP`, promiscuous | Packets on the wire that are for other computers |
| `tell_vlan` | `PACKET_AUXDATA` | The VLAN tag that a card takes off a packet. `VlanTag::read` reads it |
| `lost` | `PACKET_STATISTICS` | Packets lost for want of room, also those after the last packet that was read |

## Why it has unsafe code

This is the one crate of the workspace with unsafe code. The capture helper needs these options, and no safe crate has them: not `rustix` 1.1, `nix` 0.32, or `socket2` 0.6. Without them a capture has no promiscuous mode, loses VLAN tags, and can't count the losses at its end.

The unsafe code is two blocks in [`options.rs`](src/options.rs). Each is one system call, `setsockopt` or `getsockopt`, on a structure of plain numbers that the crate makes itself. Each has a `SAFETY` comment.

Everything else of the helper goes through safe crates. When `nix` or `rustix` gets these options, this crate goes.

## Place in the workspace

The crate is in the layer `foundation`. Only [`sw_capture_helper`](../../product/sw_capture_helper) uses it. The crate map marks it `unsafe = true`, and every other crate forbids unsafe code. Its tests need a network namespace of their own. Where a PC allows none, they say that they were skipped.
