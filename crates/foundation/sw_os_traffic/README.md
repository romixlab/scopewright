# sw_os_traffic

Live traffic of this PC, taken from the system itself: which sources there are, and what a capture is asked for.

- `sources()` lists the network cards and the USB buses with a description, the link type, and the state. It reads what the system tells everybody, needs no rights, and opens no source.
- `why_none()` says why a system has no sources. The crate has sources on Linux only.
- `Request` is a capture as the helper `scopewright-capture` takes it: the sources, the bytes kept of a packet, the size of the buffer, a filter, and the clock of the times. `to_args` writes it as arguments. `from_args` takes only those, each within its limit.
- `Refused` is the reason of a helper that did not start, as its exit code.
- `way()` says how the helper gets its rights on this PC, or why it can't: the system asks at each start, or a group may start it. `Way::about` tells a person what that lets other programs do, and `Way::command` is the program to start.
- `Ask` is what a person agrees to have opened: the sources, and whether packets for other PCs are taken. `Options` is what a module may ask of a capture beside it; nothing in it widens what is seen.
- `filter()` turns a filter such as `tcp port 443` into the program that the kernel runs, or says what is wrong and where.

The helper ([`sw_capture_helper`](../../product/sw_capture_helper)) and the side that starts it use this crate, so both have one list.

## Place in the workspace

The crate is in the layer `foundation` and builds for wasm. The fuzz target `capture_request` feeds `Request::from_args`, and `capture_filter` feeds `filter()`.
