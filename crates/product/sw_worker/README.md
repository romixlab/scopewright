# sw_worker

The decoder worker: a process here or on another machine that runs decoders, so a bad packet ends one worker, not
the session.

Layer `product`. The program `sw_worker` serves one decoder over its standard input and output, with the messages of
`sw_link`; it lists the decoders the app links (DEC-1). The app uses it when it sits beside the app's own program.
