---
id: NET-2
title: Capture files
status: done
summary: A pcap or pcapng file opens with its packets at the times the file gives them.
code:
  - crates/formats/sw_pcap/src
  - crates/domain/sw_session/src/recorded_items.rs
  - crates/commands/sw_sound_commands/src/items_file.rs
tests:
  - crates/formats/sw_pcap/tests/it
  - crates/tests/sw_commands_tests/tests/it/packets.rs
  - crates/tests/sw_commands_tests/tests/it/capture_texts.rs
related: [FILE-3, NET-1]
agents:
  area: network
  can: Open a pcap or pcapng file as packets on the timeline at their own times.
  reach: [session.tapes.open_file]
  lacks: The app itself captures no live network traffic.
  words: [Wireshark, tcpdump, capture]
---

`session.tapes.open_file` reads `.pcap`, `.pcapng` and `.cap`; so do File, Import, pcap… and a drop on the window.

- Both byte orders, times in micro- and nanoseconds, and several interfaces and sections of a pcapng file.
- Memory stays bounded: a window of 65,536 packets or 16 MiB puts packets in order of time. A packet that comes later than
  that stands at the time of the one before it, and a note counts them.
- A packet without a time stands at the one before it and says so. Those at the start stand at the first time in the file.
- Sections of a pcapng version other than 1.0 and 1.2 are passed over; the notice of the import says that some is left out.
- The parser runs in the worker process. It is a reader module, so another one can read further formats.
- A packet keeps the name of its interface and its comments. A track `Interfaces` at the start of the recording has each
  interface with its name, description and comments.
- A name longer than 64 bytes, a comment or description longer than 1,024 bytes and a packet longer than 262,144 bytes are
  cut. The notice of the import says so.
- Packets that the capture lost are told: a packet's comment says how many are missing before it, and a note of the import
  counts them all. pcapng files of dumpcap and of the capture helper say it.
- A packet of the longest size reaches the decoder whole.
