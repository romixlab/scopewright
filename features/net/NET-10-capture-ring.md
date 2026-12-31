---
id: NET-10
title: Capture without loss at full rate
status: done
summary: A memory ring shared with the kernel lets the helper keep up with a gigabit of the smallest packets.
code:
  - crates/foundation/sw_packet_socket/src/ring.rs
  - crates/foundation/sw_packet_socket/src/memory.rs
  - crates/foundation/sw_packet_socket/src/block.rs
  - crates/product/sw_capture_helper/src/card.rs
tests:
  - crates/foundation/sw_packet_socket/tests/it
  - crates/product/sw_capture_helper/tests/it
  - fuzz/fuzz_targets/capture_ring.rs
related: [NET-8]
agents:
  inside: how the capture helper reads a card; live capture itself is NET-8
---

The kernel puts the packets of a card into memory that the helper maps (`TPACKET_V3`), and hands over whole blocks of them.

- Measured at 1.49 million packets of 64 bytes a second, a full gigabit, on a busy 24-core PC with Linux 7.3: with the plain
  socket 0.64 to 0.89 million a second were read and 40 to 57 % lost; with the ring all 1.49 million were read and none lost.
- The helper then takes 0.2 of a core, where the plain socket took 0.8 to 0.9 and was the limit.
- A block is copied out and given back before anything in it is used. Safe code then checks each length and offset in the copy.
- The unsafe code is in `sw_packet_socket` alone: the mapping has one owner, and is read as atomic words.
- The arguments and the output of the helper stay the same, and so does its list of allowed system calls.
- The plain socket stays for a buffer of less than four blocks, and where the kernel gives no ring. The interface's comment
  says which way the packets came.
- Lost packets are told at the first packet of the block that followed the gap.
- A packet can come up to 10 ms late, as a block that is not full is handed over then.
