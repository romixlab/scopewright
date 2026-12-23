# sw_decode

The decoder host: the registry of decoders, attaching one to tracks, running it in the app, in a worker process or on
another machine.

Layer `domain`. Crates submit their decoders as `Linked`; `decoders` lists them (DEC-1). A `Pass` runs one over the
tracks of one run, live or stored, and writes its outputs as tracks of a run of their own. It runs in the program
`sw_worker` where that sits beside the app's own program, else in the app; either way a crash ends the pass alone.
Another machine is planned.
