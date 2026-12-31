# sw_net

Network traffic: the packets of a capture page by page, display filters over their fields, one packet as a tree, and how its items are told.

Layer `domain`. `packets` and `packet` read the frames track of a capture and dissect its frames again with `sw_dissect`: the
tree is never stored. The headers, the connections and what is wrong are tracks of their own, which `sw_decode_net` writes.

The dissector of one frame does not know the number of its connection, which `tcp.stream` asks for: `Streams` reads it from the
header tracks of the decoder that read the capture.

A type of item that a track holds is told as text by a module of `src/describe`, which registers itself.
