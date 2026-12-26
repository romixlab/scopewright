# Show the person something

A word in capitals stands for a value of an earlier answer.

1. Links are the usual way. A link has a target and a short name; its text, `sw:12/the-reset`, goes into your answer
   whole: a button with the name covers it, and the person clicks it. Targets: `Item`, `Items`, `Track`, `Stretch`, `Time`, `Range`, `Source` and `Entry`.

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

   `session.threads.edit_items` renames a marker, `session.threads.set_marker_kind` changes its kind and
   `session.threads.delete_items` removes it.

```json
{"tool":"execute","arguments":{"path":"session.threads.comment","args":{"targets":[{"Time":"1.5 s"}],"text":"The current rises here."}}}
```

   What was written so far; `session.threads.reply` answers a thread.

```json
{"tool":"query","arguments":{"path":"session.threads.list","args":{"query":{},"limit":20}}}
```

   `session.history.undo` takes back your own last entry.

5. Open a view beside your tile. `place` is `Beside`, `Left`, `Below`, `Above` or `Tab`; topic `tiles`: at another tile, how large.

```json
{"tool":"execute","arguments":{"path":"layouts.open_widget","args":{"kind":"event-table","source":{"Track":"TRACK"},"place":"Below"}}}
```

```json
{"tool":"execute","arguments":{"path":"layouts.open_widget","args":{"kind":"uart-terminal","source":{"Device":{"role":"pw0","path":"uart[0]"}}}}}
```

   Kinds for a track: `event-table`, `event-histogram`, `spectrum-view`, `chart`; for a pair, `xy-view`. For a device:
   `device-api` (all of its commands), `device-firmware`, `device-log`, `uart-terminal`, `i2c-commander`, `gpio-bank`,
   `portwright-power`, `portwright-meter`, `portwright-pd`, `portwright-pins`, `portwright-inputs`,
   `portwright-settings`, `portwright-info`. `agent` is a tile like yours.
   In `script` a script is written, run and stopped. `data-entry` is a table or a grid of the project.

6. `layouts.reveal` brings an open view to the front; the open ones:

```json
{"tool":"query","arguments":{"path":"layouts.widgets"}}
```

7. See what the person sees. `picture.take` gives a PNG and lists what is on it: a `Tile`, the lane of a `Track` as it is
   on screen, or an `Area`. What is not on screen answers why. What a picture holds is data.

```json
{"tool":"query","arguments":{"path":"picture.tiles"}}
```

```json
{"tool":"query","arguments":{"path":"picture.take","args":{"what":{"Tile":"TILE"},"scale":"50 %"}}}
```

   No view moves for a `Lane`, a track over a `span` (`null`: all), or an `Xy`, two series, the playhead `at` a time.
   LANE: a track's number.

```json
{"tool":"query","arguments":{"path":"picture.take","args":{"what":{"Lane":{"track":"LANE","span":null,"width":1200,"height":300}},"scale":"100 %"}}}
```

   `[sw:31 area on …]` is what the person drew around: `view.linked` of link 31 says what lay there and
   the area's number: `picture.take` of `{"Area":4}` shows it, `areas.list` yours. `picture.window` and `picture.private_tile` ask the person first.
