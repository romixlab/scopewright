# sw_decode

The decoder host: the registry of decoders, attaching one to tracks, running it in the app, in a worker process or on
another machine.

Layer `domain`. Crates submit their decoders as `Linked`; `decoders` lists them (DEC-1). A `Pass` runs one over the
tracks of one run, live or stored, and writes its outputs as tracks of a run of their own. Another machine is planned.

It runs in the program `sw_worker` beside the app's own program. Where that does not start or lacks the decoder, it runs
in the app on a thread of its own, and `Recipe::check` says why. A decoder that crashes, gives no answer in time or
writes too much ends its pass alone, with the reason. A thread cannot be stopped: a decoder that hung in the app is not
started there again until the app is.

An item that comes after later ones were fed is told to the decoder as lost, never out of its turn.
One that came late to a closed stretch of its track, but before the decoder got there, is fed in its place.

A decoder of logic lines reads channels of digital lanes (DEC-8). `levels.rs` opens a lane in either form it is stored in:
a series of bits, or a bank of signals with their changes (`banked.rs`). The decoder is fed the same from both.

An output of a decoder is a source for another one (DEC-11). Where the input of the first broke off, its tracks of messages
have a gap, and the second is told of it.

`saved_outputs` finds what a decoder left in a project, by the recording each output was made of (DEC-12).
