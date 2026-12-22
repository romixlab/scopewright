# sw_decode

The decoder host: the registry of decoders, attaching one to tracks, running it in the app, in a worker process or
on another machine.

Layer `domain`. Crates submit their decoders as `Linked`; `decoders` lists them (DEC-1).
