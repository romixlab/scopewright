# Streams

`follow` takes the items of a stream until `limit` of them came or `wait_ms` passed, at most 1000 items and 30 s. Its keys
are `path`, `args`, `from`, `limit` and `wait_ms`. `"ended":true` says the stream is over, `"more":true` that it goes on. An item too large
for a reply is an error that names the limit; in a counted stream it comes as `unreadable` and the next one follows.

1. A plain stream starts anew with each `follow`: what came between two calls is lost. Only `capture.samples` goes on:
   give the `last` of the last block as `after` in its `spec` (topic `sound`).

```json
{"tool":"follow","arguments":{"path":"devices.pw0.plug.current","limit":3,"wait_ms":2000}}
```

2. A counted or reliable stream answers `next`, and names its gaps. Give `next` as `from` and nothing is lost between two
   calls. NEXT is that of the answer before.

```json
{"tool":"follow","arguments":{"path":"devices.pw0.console[0].bytes","limit":100,"wait_ms":1000}}
```

```json
{"tool":"follow","arguments":{"path":"devices.pw0.console[0].bytes","from":"NEXT","limit":100,"wait_ms":1000}}
```

3. The app's own streams work alike: `session.history.changes` says what changed in the project, `capture.live` how
   tracks grow, `view.presence` where everyone is. With `"wait_ms":0` a call only takes the cursor to start from.

```json
{"tool":"follow","arguments":{"path":"session.history.changes","limit":10,"wait_ms":0}}
```

4. A sink takes up to 256 items per `send`, in order; the person is asked once for all of them. `describe` gives the
   item's type.

```json
{"tool":"send","arguments":{"path":"devices.pw0.uart[0].tx","items":["6c730a","70730a"]}}
```

To keep what a stream carries, record it (topic `record`). Never call `follow` in a loop to wait for one text in a
recording: read `capture.items` with a `text` filter every few seconds.
