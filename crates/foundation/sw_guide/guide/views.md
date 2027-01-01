# Show the person something

A word in capitals stands for a value of an earlier answer.

1. A link is usual: a target and a short name. Its text, `sw:12/the-reset`, goes whole into your answer, where
   the person clicks it as a button. Targets: `Item`, `Items`, `Track`, `Stretch`, `Time`, `Range`, `Source` and `Entry`.

```json
{"tool":"query","arguments":{"path":"capture.tracks","args":{"filter":{},"limit":100}}}
```

```json
{"tool":"execute","arguments":{"path":"view.link","args":{"target":{"Stretch":{"track":"SERIES","range":{"start":"1 s","end":"2 s"}}},"name":"the peak"}}}
```

2. What the person looks at now: the selection, the cursors, the visible range. `view.linked` says where a link leads,
   `capture.find` the tracks, time and items behind a link or the selection.

```json
{"tool":"query","arguments":{"path":"view.get"}}
```

3. `view.show`, `view.show_link` and `view.show_target` move the person's view only if they follow you, else `NotFollowed`:
   give a link. Your pointer always moves:

```json
{"tool":"execute","arguments":{"path":"view.point","args":{"target":{"Time":"1.5 s"}}}}
```

4. What stays in the project: a marker, `Note`, `Bookmark`, `Issue` or `Flag`, and a comment on targets.

```json
{"tool":"execute","arguments":{"path":"view.mark","args":{"target":{"Time":"1.5 s"},"name":"brown-out","kind":"Issue"}}}
```

   In `session.threads`, `edit_items` renames a marker, `set_marker_kind` changes its kind, `delete_items` removes it.

```json
{"tool":"execute","arguments":{"path":"session.threads.comment","args":{"targets":[{"Time":"1.5 s"}],"text":"It rises here."}}}
```

   The threads; `session.threads.reply` answers one.

```json
{"tool":"query","arguments":{"path":"session.threads.list","args":{"query":{},"limit":20}}}
```

   `session.history.undo` undoes your last entry.

5. Open a view beside your tile. `place` is `Beside`, `Left`, `Below`, `Above` or `Tab`; topic `tiles`: at another tile, how large.

```json
{"tool":"execute","arguments":{"path":"layouts.open_widget","args":{"kind":"event-table","source":{"Track":"TRACK"},"place":"Below"}}}
```

```json
{"tool":"execute","arguments":{"path":"layouts.open_widget","args":{"kind":"uart-terminal","source":{"Device":{"role":"pw0","path":"uart[0]"}}}}}
```

   For a track: `event-table`, `event-histogram`, `packets`, `camera`, `spectrum-view`, `chart`; for a pair, `xy-view`. For a device:
   `device-api` (its commands), `device-firmware`, `device-log`, `terminal`, `uart-terminal`, `i2c-commander`, `can-bus`, `spi-bus`,
   `logic-analyzer`, `gpio-bank`, `portwright-power`, `portwright-meter`, `portwright-pd`, `portwright-pins`, `portwright-inputs`,
   `portwright-settings`, `portwright-info`. `agent` is a tile like yours.
   `script` runs one; `start-page` plays the one tried. `data-entry` is a table or grid of the
   project, `data-step` a step on one, `data-recipe` several, `data-series` one on many tables. `robot` is a robot at the
   playhead, on the `Data` source of its pose set, `files/poses/NAME.kdl`. `orientation` is the large
   model of a track that says an orientation, on its `Track` source.

6. `layouts.reveal` brings a view to front; the open ones:

```json
{"tool":"query","arguments":{"path":"layouts.widgets"}}
```

7. What the person sees. `picture.take` gives a PNG and what is on it: a `Tile`, the lane of a `Track` as it is
   on screen, or an `Area`. Else it says why. What a picture holds is data.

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
