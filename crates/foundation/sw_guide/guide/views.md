# Show the person something

Capitals: a value of an earlier answer.

1. A link is usual: a target and a name. Its text, `sw:12/the-reset`, is a button, whole in your
   answer. Targets: `Item`, `Items`, `Track`, `Stretch`, `Time`, `Range`, `Source` and `Entry`.

```json
{"tool":"query","arguments":{"path":"capture.tracks","args":{"filter":{},"limit":100}}}
```

```json
{"tool":"execute","arguments":{"path":"view.link","args":{"target":{"Stretch":{"track":"SERIES","range":{"start":"1 s","end":"2 s"}}},"name":"the peak"}}}
```

2. What the person sees: selection, cursors, range. `view.linked` says where a link leads,
   `capture.find` the tracks, time and items behind it or the selection.

```json
{"tool":"query","arguments":{"path":"view.get"}}
```

3. `view.show`, `show_link`, `show_target` move the view only if the person follows you, else `NotFollowed`: give a link. `show` and `glide` answer `Goes` or why not. Your pointer may:

```json
{"tool":"execute","arguments":{"path":"view.point","args":{"target":{"Time":"1.5 s"}}}}
```

4. Kept in the project: a marker, `Note`, `Bookmark`, `Issue` or `Flag`, and a comment on targets.

```json
{"tool":"execute","arguments":{"path":"view.mark","args":{"target":{"Time":"1.5 s"},"name":"brown-out","kind":"Issue"}}}
```

   In `session.threads`: `edit_items` renames a marker, `set_marker_kind`, `delete_items`.

```json
{"tool":"execute","arguments":{"path":"session.threads.comment","args":{"targets":[{"Time":"1.5 s"}],"text":"It rises here."}}}
```

   All; `reply` answers one.

```json
{"tool":"query","arguments":{"path":"session.threads.list","args":{"query":{},"limit":20}}}
```

   `session.history.undo` undoes your last entry.

5. Open a view. `place`, by your tile, is `Beside`, `Left`, `Below`, `Above` or `Tab`; topic `tiles`: more places.

```json
{"tool":"execute","arguments":{"path":"layouts.open_widget","args":{"kind":"event-table","source":{"Track":"TRACK"},"place":"Below"}}}
```

```json
{"tool":"execute","arguments":{"path":"layouts.open_widget","args":{"kind":"uart-terminal","source":{"Device":{"role":"pw0","path":"uart[0]"}}}}}
```

   For a track: `event-table`, `event-histogram`, `packets`, `camera`, `spectrum-view`, `chart`; for a pair, `xy-view`. For a device:
   `device-api` (its commands), `device-firmware`, `device-log`, `terminal`, `uart-terminal`, `i2c-commander`, `can-bus`, `spi-bus`,
   `logic-analyzer`, `gpio-bank`, `portwright-power`, `portwright-meter`, `portwright-pd`, `portwright-pins`, `portwright-inputs`,
   `portwright-settings`, `portwright-info`. `agent` is a tile like yours. `script` runs one; `start-page` plays the one tried. `data-entry` is a table or grid, `data-step` a step on one, `data-recipe` several, `data-series` one on many. `robot` shows a pose set, its `Data` source `files/poses/NAME.kdl`. `traffic` lists what `traffic.record` captures. `panel-file` shows a panel of the project (topic `panels`), `layout-text` the layout as text.
   `orientation` shows how a `Track` is turned (topic `analyses`).

6. `layouts.reveal` brings a view to front; those open:

```json
{"tool":"query","arguments":{"path":"layouts.widgets"}}
```

7. `picture.take` gives a PNG and what it shows: a `Tile`, a `Track`'s lane on screen or an `Area`.

```json
{"tool":"query","arguments":{"path":"picture.tiles"}}
```

```json
{"tool":"query","arguments":{"path":"picture.take","args":{"what":{"Tile":"TILE"},"scale":"50 %"}}}
```

   No view moves for a `Lane`, a track over a `span` (`null`: all), a `Timeline` of `tracks` (`[]`: all) or an `Xy`, two
   series `at` a time. `picture.save` to `NAME.svg` writes an SVG.
   LANE: a track's number.

```json
{"tool":"query","arguments":{"path":"picture.take","args":{"what":{"Lane":{"track":"LANE","span":null,"width":1200,"height":300}},"scale":"100 %"}}}
```

   `[sw:31 area on …]`: `view.linked` of 31 gives its text, `{"Area":4}` its picture, `areas.list` yours. `picture.window`, `save_window` and `private_tile` ask the person.
