# sw_packet_socket

What a capture needs of a Linux packet socket and no safe crate has, behind safe functions: three options, and the ring of packets that the kernel shares with the program.

| Item | Of the kernel | What it is for |
|---|---|---|
| `Ring` | `PACKET_RX_RING` with `TPACKET_V3`, `mmap` | Packets come in blocks of shared memory, without a system call for each |
| `Frames` | the layout of such a block | Reads the packets of a block that was copied out |
| `take_all` | `PACKET_ADD_MEMBERSHIP`, promiscuous | Packets on the wire that are for other computers |
| `tell_vlan` | `PACKET_AUXDATA` | The VLAN tag that a card takes off a packet. `VlanTag::read` reads it. A ring tells it without this |
| `card_times` | `PACKET_TIMESTAMP` | The times of the card in a ring |
| `lost` | `PACKET_STATISTICS` | Packets lost for want of room, also those after the last packet that was read |

## Why it has unsafe code

This is the one crate of the workspace with unsafe code. The capture helper needs these calls, and no safe crate has them: not `rustix` 1.1, `nix` 0.32, or `socket2` 0.6. Without the options a capture has no promiscuous mode, loses VLAN tags, and can't count the losses at its end. Without the ring it loses about half of the packets at a full gigabit of the smallest ones.

The unsafe code is five blocks, each with a `SAFETY` comment:

- Two are in [`options.rs`](src/options.rs). Each is one system call, `setsockopt` or `getsockopt`, on a structure of plain numbers that the crate makes itself.
- Three are in [`memory.rs`](src/memory.rs): `mmap`, `munmap`, and the slice over the mapped memory. One type owns the mapping and gives it back when it is dropped.

Everything else of the helper goes through safe crates.

## How the shared memory is read

The kernel can write to the ring at any time, so nothing in it is trusted.

1. The memory is given out as a slice of atomic words. A write of the kernel during a read is then not undefined behaviour.
2. A block is read only while its status says that it belongs to the program. The length in use is read once and checked against the block.
3. The used part is copied into memory of the program, and the block goes back to the kernel at once.
4. `Frames` checks each length and offset in the copy, against the block and against the packet's own place. It is safe code over a slice, and nothing can change what it checked.

A block that breaks these rules gives the error `Broken`. The fuzz target `capture_ring` feeds any bytes to `Frames`.

The kernel does not say which packets were lost where. It loses packets only while every block is full. The ring therefore reads the count each time it gives a block back, and tells the losses with the block that is put there next.

## Place in the workspace

The crate is in the layer `foundation`. Only [`sw_capture_helper`](../../product/sw_capture_helper) uses it. The crate map marks it `unsafe = true`, and every other crate forbids unsafe code. The tests of the sockets need a network namespace of their own. Where a PC allows none, they say that they were skipped.
