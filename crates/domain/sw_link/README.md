# sw_link

Connections between Scopewright processes over wire_weaver byte streams: decoder workers here or on another machine,
later a session served elsewhere.

Layer `domain`. `Request` and `Answer` are the messages between a decoder's host and a worker, `frame` puts them on a
byte stream. `serve` is the worker's side, `Worker` starts a worker process on this machine and asks it. `Engine` runs
one decoder, on either side (DEC-1). A worker that crashes, or gives no answer in the time its host allows, is stopped.

`script` holds the messages between the app and the process of one script (SCR-1). They are whole messages without a
transport, so a web worker can carry them too. The app trusts none of them: the fuzz target `script_message` feeds it
any bytes.
