# sw_worker

The decoder worker: a process here or on another machine that runs decoders, so a bad packet ends one worker, not
the session.

Layer `product`. The program `sw_worker` serves one decoder over its standard input and output, with the messages of
`sw_link`; it lists the decoders the app links (DEC-1). The app starts it from the folder of the
app's own program; a package ships both, of one build.

`sw_worker script` is the process of one run of a script: a program, an analysis or a script decoder (SCR-1). It serves
`sw_script_process` with the language Rhai.

`sw_worker import` reads one pasted or typed text as a table for the app (DATA-6). `sw_worker readers` serves the readers of
files that come with the app as a module of eventfull, over its standard input and output (DATA-15). There the link opens
after the confinement: it uses the two pipes and threads, no socket and no epoll.

In every mode the process confines itself first, and limits its memory.
