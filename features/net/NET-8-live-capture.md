---
id: NET-8
title: Live capture from the system
status: wip
summary: Network cards and USB buses of a Linux PC are recorded from the Live traffic view, by a module and a small helper with rights.
code:
  - crates/contracts/sw_traffic_api/src
  - crates/domain/sw_traffic/src
  - crates/domain/sw_traffic_source/src
  - crates/domain/sw_pipelines/src/live.rs
  - crates/domain/sw_recording/src/outside.rs
  - crates/ui/sw_traffic_ui/src
  - crates/product/sw_capture_module/src
  - crates/foundation/sw_os_traffic/src
  - crates/foundation/sw_packet_socket/src
  - crates/product/sw_capture_helper/src
tests:
  - crates/tests/sw_traffic_tests/tests/it
  - crates/foundation/sw_os_traffic/tests/it
  - crates/foundation/sw_packet_socket/tests/it
  - crates/product/sw_capture_helper/tests/it
related: [NET-1, NET-2, NET-9, NET-10]
agents:
  area: record
  can: Record the packets of this PC's network cards and USB buses, after the person says yes to each capture.
  reach: [traffic.sources, traffic.record, capture.stop]
  words: [network, wifi, ethernet, sniff, capture, usbmon, pcap, live, packets]
---

The Live traffic view lists the network cards and USB buses. Tick some and press Record: their packets come onto the tape as
those of a capture file do, so the Packets panel, the decoders and the filters work on them. `capture.stop` ends it.

The helper `scopewright-capture` opens the sources, gives up all rights, and writes the packets as pcapng to a pipe. A module
program makes items of it: it gets the bytes and opens nothing. The app and its modules never run with rights.

- Before the start the view says in the app's words what the capture sees and where the packets go. The reason that the module
  gives stands beside it, told as the module's.
- While it runs, the view and the bottom bar say what is captured. A capture never starts by itself.
- The permission to get live traffic is one of its own on the Modules page. No signature gives it, and the module can't
  widen a capture: the sources and packets for other PCs are what the person chose.
- An agent's `traffic.record` asks the person each time. No rule and no earlier yes covers it.
- A source that can't be captured is listed, disabled, with the reason and what to do.
- One capture runs in a project at a time.

- Sources: network cards, loopback, SocketCAN and the USB buses of `usbmon`, each with its state.
- Asked for: sources, bytes kept, the kernel's buffer, a filter such as `tcp port 443`, the clock, and promiscuous mode (off by default).
- Times come from the kernel, or from the card where the system has turned them on. The interface's comment says which.
- Lost packets are counted by the kernel and told where the gap is, and once more at the end.
- A VLAN tag that the card took off is put back in its place.
- Rights come one of two ways, chosen at installation: polkit asks for a password at each start, or a group may capture
  without a question. The README of the helper compares them.
- A full gigabit of the smallest packets is recorded without loss, through a ring shared with the kernel (NET-10).
- A card that is turned off and on again goes on. One that is removed ends its capture, also while it is off.
- Missing: the installation of the helper by the app's packages, and Bluetooth.
- macOS: a BPF device gives the packets of a card. Opening one needs root or a changed owner of `/dev/bpf*`.
- Windows: `pktmon` and the event tracing of the system give packets to an administrator. Npcap may not be shipped.
