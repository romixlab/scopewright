# sw_decode_net

Network packets (NET-3, NET-4): the headers of each layer, the connections and what is wrong, decoded from captured frames.

Layer `decoders`, `no_std`. The input is a track of `sw_items::net::Frame`; there is an output for each layer that
`sw_dissect` keeps a track of, one of connections and one of troubles. The protocols themselves are in `sw_dissect`: a new
one needs no change here.
