---
id: NET-2
title: Capture files
status: wip
summary: A pcap or pcapng file opens with its packets at the times the file gives them.
code:
  - crates/domain/sw_pcap/src
  - crates/domain/sw_session/src/recorded_items.rs
  - crates/domain/sw_sound_commands/src/items_file.rs
tests:
  - crates/domain/sw_pcap/tests/it
  - crates/tests/sw_commands_tests/tests/it/packets.rs
related: [FILE-3, NET-1]
---

`session.tapes.open_file` reads `.pcap`, `.pcapng` and `.cap`; so do File, Import, pcap… and a drop on the window.

- Both byte orders, times in micro- and nanoseconds, and several interfaces and sections of a pcapng file.
- Memory stays bounded: a window of 65,536 packets or 16 MiB puts packets in order of time. A packet that comes later than
  that stands at the time of the one before it, and a note counts them.
- A packet without a time stands at the one before it and says so. Those at the start stand at the first time in the file.
- Sections of a pcapng version other than 1.0 and 1.2 are passed over; the import says how many.
- The parser runs in the worker process. It is a reader module, so another one can read further formats.
- Open: names and comments of pcapng interfaces and packets are not shown.
