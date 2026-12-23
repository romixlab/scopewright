# Show the person something

A word in capitals stands for a value of an earlier answer.

1. Links are the usual way. A link has a target and a short name; its text, `sw:12`, goes into your answer as it is, and
   the person clicks it. Targets: `Item`, `Items`, `Track`, `Stretch`, `Time`, `Range`, `Source` and `Entry`.

```json
{"tool":"query","arguments":{"path":"capture.tracks","args":{"filter":{},"limit":100}}}
```

```json
{"tool":"execute","arguments":{"path":"view.link","args":{"target":{"Stretch":{"track":"SERIES","range":{"start":"1 s","end":"2 s"}}},"name":"the peak"}}}
```

```json
{"tool":"execute","arguments":{"path":"view.link","args":{"target":{"Time":"1.5 s"},"name":"the reset"}}}
```

2. What the person looks at now: the selection, the cursors, the visible range. `view.linked` says where a link leads,
   `capture.find` the tracks, time and items behind a link or the selection.

```json
{"tool":"query","arguments":{"path":"view.get"}}
```

3. `view.show` and `view.show_link` move the person's view, and answer `NotFollowed` unless the person follows you. Give a
   link instead. Your own pointer may always move:

```json
{"tool":"execute","arguments":{"path":"view.point","args":{"target":{"Time":"1.5 s"}}}}
```

4. What stays in the project: a marker, `Note`, `Bookmark`, `Issue` or `Flag`, and a comment on one or more targets.

```json
{"tool":"execute","arguments":{"path":"view.mark","args":{"target":{"Time":"1.5 s"},"name":"brown-out","kind":"Issue"}}}
```

```json
{"tool":"execute","arguments":{"path":"session.threads.comment","args":{"targets":[{"Time":"1.5 s"}],"text":"The current rises here."}}}
```

   What people and agents wrote so far; `session.threads.reply` answers a thread.

```json
{"tool":"query","arguments":{"path":"session.threads.list","args":{"query":{},"limit":20}}}
```

   `session.history.undo` takes back your own last entry.

5. Open a view beside your tile. `place` is `Beside`, `Below` or `Tab`.

```json
{"tool":"execute","arguments":{"path":"layouts.open_widget","args":{"kind":"event-table","source":{"Track":"TRACK"},"place":"Below"}}}
```

```json
{"tool":"execute","arguments":{"path":"layouts.open_widget","args":{"kind":"uart-terminal","source":{"Device":{"role":"pw0","path":"uart[0]"}}}}}
```

   Kinds for a track: `event-table`, `event-histogram`, `spectrum-view`; for a pair of series, `xy-view`. Kinds for a device:
   `device-api` (all of its commands), `device-firmware`, `device-log`, `uart-terminal`, `i2c-commander`, `gpio-bank`,
   `audio-input`, `portwright-power`, `portwright-meter`, `portwright-pd`, `portwright-pins`, `portwright-inputs`,
   `portwright-settings`, `portwright-info`. `agent` is a tile like yours.

6. A view that is open already comes to the front with `layouts.reveal`; the open ones:

```json
{"tool":"query","arguments":{"path":"layouts.widgets"}}
```
