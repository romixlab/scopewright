---
id: NET-8
title: Live capture from the system
status: wip
summary: Network cards and USB buses of a Linux PC are captured by a small helper; the app offers no live source yet.
code:
  - crates/foundation/sw_os_traffic/src
  - crates/foundation/sw_packet_socket/src
  - crates/product/sw_capture_helper/src
tests:
  - crates/foundation/sw_os_traffic/tests/it
  - crates/foundation/sw_packet_socket/tests/it
  - crates/product/sw_capture_helper/tests/it
related: [NET-1, NET-2, NET-9, NET-10]
agents:
  inside: a capture helper for Linux that the app does not start or install
---

The helper `scopewright-capture` opens the sources, gives up all rights, and writes the packets as pcapng to a pipe. The app
and its modules never run with rights.

- Sources: network cards, loopback, SocketCAN and the USB buses of `usbmon`, each with its state.
- Asked for: sources, bytes kept, the kernel's buffer, a filter as numbers, the clock, and promiscuous mode (off by default).
- Times come from the kernel, or from the card where the system has turned them on. The interface's comment says which.
- Lost packets are counted by the kernel and told where the gap is, and once more at the end.
- A VLAN tag that the card took off is put back in its place.
- Rights come one of two ways, chosen at installation: polkit asks for a password at each start, or a group may capture
  without a question. The README of the helper compares them.
- A full gigabit of the smallest packets is recorded without loss, through a ring shared with the kernel (NET-10).
- A card that is turned off and on again goes on. One that is removed ends its capture, also while it is off.
- Missing: the live source in a module and in the app, the filter as text, the installation, and Bluetooth.
- macOS: a BPF device gives the packets of a card. Opening one needs root or a changed owner of `/dev/bpf*`.
- Windows: `pktmon` and the event tracing of the system give packets to an administrator. Npcap may not be shipped.
