# sw_traffic_source

Live traffic of this PC as the source of a module: the packets of network cards, of loopback and SocketCAN, and of USB buses.

Layer `domain`. The program is `sw_capture_module`, which runs `module()`.

The app knows nothing of network cards. This program says what can be set, turns a filter from text into the program the
kernel runs, and reads the capture into items. The items are those of a capture file, so the Packets panel, the decoders
and the filters work on them without a change.

It opens nothing itself. It names an opener, `tech.vhrd.scopewright.traffic`, and the app opens the sources after the person
agreed. The program gets only the bytes of the capture, and no rights.

| Setting | What it does |
|---|---|
| Sources | The network cards by name (`eth0`), and USB buses (`usb:1`). `usb:0` is all buses. `reach:all` takes packets for other PCs too. The app sets this field to what the person agreed to |
| Bytes kept | How much of each packet is kept |
| Buffer | The memory in which the kernel holds packets, for each source, in MiB |
| Filter | Which packets are taken. The kernel leaves the others out |
| Times of the card | Takes the times from the card, where the system has turned them on |

## The filter

A filter is made of conditions, joined by `and`, `or` and `not`, with parentheses:

- `tcp`, `udp`, `icmp`, `icmp6`, `arp`, `ip`, `ip6`, `proto 47`
- `host 10.0.0.1`, `net 10.0.0.0/8`, `port 443`, `portrange 6000-6010`
- `src` or `dst` before one of these four, and `tcp` or `udp` before `port`: `tcp dst port 443`

Names of hosts are not looked up. For USB buses the filter has no meaning, so a capture of them refuses one.

## Times and losses

- The times are those of the kernel, in UTC. The comment of an interface says where they are from the card.
- If the clock of the PC is set back, packets that would lie before others already shown are left out and counted.
- Packets of several sources wait 100 ms, so that they come in the order of their times.
- Packets that the kernel lost are a gap on the track, with their count.
