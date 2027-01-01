# sw_client

Connects a program outside the app to its command API: finds the running app's window, says who the program is, shows the token of its tile.

```rust
let app = connect(&Options::new("bench test").project("motor bench")).await?;
let tracks = app.capture().tracks(&app.cx(), filter, None, 10).await?;
```

`connect` answers with the command API as the app's own panels call it (`sw_api::Caller`), over one connection that stays
open. `examples/follow_track.rs` follows a track as it grows.

## Which window

1. The one of `Options::window`.
2. The one whose tile the program runs in, from `SCOPEWRIGHT_WINDOW` and `SCOPEWRIGHT_TILE`.
3. The one that had the focus last, of those where `Options::project` is open and whose version fits.

The token of a tile goes to that tile's window only.

`seen` lists the windows that run with their process ids, for a program that lets a person choose.

## Who the program is

In a tile it is the tile's agent, with that agent's grants. Elsewhere it is an actor of its own under its name: it asks the
person as an agent does and never counts as one.

## When it does not connect

`ConnectError` says why. `ConnectError::Versions` names the versions of both sides when the program and the app speak
different lines of the command API. After the window closed, calls and streams fail as unavailable and
`Client::disconnected` returns; the program connects again when it wants to.

Layer `foundation`. The window's side of the socket is in `sw_serve`; the lines both say before the messages of the API are
in `hello`.
