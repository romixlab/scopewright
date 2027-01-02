# sw_pcap

Captures of packets read from pcap and pcapng files (NET-2): `Reader` gives one packet after another with its link type,
interface, time, bytes and length on the wire, in memory bounded by the longest packet. `add` puts it into a module of file
readers, by which the app takes a capture in as a track of frames.

Layer `formats`. It knows no protocol: `sw_dissect` reads what is in a packet. A file is untrusted, so the fuzz target `pcap`
runs over the reader and its corpus replays in the tests.
