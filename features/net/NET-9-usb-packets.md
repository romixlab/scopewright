---
id: NET-9
title: USB packets
status: done
summary: USB captured on Linux or Windows opens as packets with device, transfer, request and how it ended.
code:
  - crates/contracts/sw_usb_items
  - crates/foundation/sw_dissect/src/layers/usb.rs
  - crates/domain/sw_net/src/describe/usb.rs
tests:
  - crates/foundation/sw_dissect/tests/it/usb.rs
  - crates/domain/sw_net/tests/it/filter.rs
  - crates/tests/sw_commands_tests/tests/it/packets.rs
related: [NET-1, NET-2, NET-3]
agents:
  area: network
  can: Open a USB capture of usbmon or USBPcap and read each transfer with its request and result.
  reach: [session.tapes.open_file, net.packets]
  lacks: Descriptors and the protocols of device classes show as bytes.
  words: [URB, endpoint, USB sniffer]
---

A USB packet is a frame like any other, with a link type of USB. So the Packets panel lists it, its fields are filtered, and
the track `usb` holds the header of each.

- Read: usbmon of Linux with its header of 48 bytes (link type 189) and of 64 bytes (220), and USBPcap of Windows (249).
- A transfer is two packets: `submit` as a program hands it over, `complete` as it is over. `usb.urb_id` is the same in both.
- The request of a control transfer is told by name where every device knows it, as `GET_DESCRIPTOR device`.
- How a transfer ended is told in words, as `stalled (EPIPE)`. `usb.urb_status == -32` finds the same on Linux.
- usbmon writes its numbers in the byte order of the PC that captured. The number of the bus tells which one it is.
- Both ends are texts: `usb.dst == "1.5.0"` is bus 1, device 5, endpoint 0; `host` is the PC.
- Not read: descriptors and the protocols of device classes. Their bytes show as data.
