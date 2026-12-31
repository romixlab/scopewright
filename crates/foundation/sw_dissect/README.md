# sw_dissect

Dissectors of network packets (NET-3), written from the standards alone: bytes in, the fields of each layer and what follows out.

Layer `foundation`, `no_std`. One run over a frame serves three readers, each a `Sink`: the decoder that writes the layer
tracks, the filter, and the detail tree.

## A new protocol

1. `src/layers/<name>.rs` with a `pub(crate) static DISSECTOR`: its name in filters, its fields, what claims it, and the
   function that reads it.
2. Its name in the list of `layers!` in `src/layers/mod.rs`.

It is then in the filter and in the detail tree. A protocol whose headers also get a track of their own has an item type in
`sw_net_items` (USB in `sw_usb_items`), a `pub(crate) const PORT`, and its name under `tracks` in the same list.

A frame is untrusted: a dissector reads through `Layer`, which checks every length. The fuzz target `dissect` runs over all
of them.
