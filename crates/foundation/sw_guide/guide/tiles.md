# Arrange the tiles

A word in capitals stands for a value of an earlier answer.

1. Read where the tiles are. The list goes from the outside in: a `Window` holds a `Row`, a `Column` or `Tabs`, these hold
   more of them or a `Tile`. `within` is the place in the list, from 0, of what a node is in; `share` its part of that
   split; `size` is in points. `widget` says what a tile shows, as `layouts.widgets` does.

```json
{"tool":"query","arguments":{"path":"layouts.tiles.get"}}
```

2. Say the whole change in one call: the screen changes once, or not at all. Here one tile goes below another, and the
   other gets 70 % of the height they share.

```json
{"tool":"execute","arguments":{"path":"layouts.tiles.arrange","args":{"steps":[{"Move":{"tile":"OTHER","place":"Below","at":"TILE"}},{"Shares":{"shares":[{"tile":"TILE","share":"70 %"}]}}]}}}
```

   Places: `Beside` (right), `Left`, `Above`, `Below`, `Tab`. `Shares` with one tile sets the split nearest to it; to set an
   outer one, name a tile in each of its parts. More steps: `{"Front":TILE}`, `{"Enlarge":TILE}` and then `"PutBack"`,
   `{"PopOut":TILE}` for a window of its own; a `Move` brings it back.

3. Open a view where it has room, and get its number: at any tile of the call's project, over a share of its room.

```json
{"tool":"execute","arguments":{"path":"layouts.open_widget","args":{"kind":"uart-terminal","source":{"Device":{"role":"pw0","path":"uart[0]"}},"place":"Below","at":"TILE","share":"40 %"}}}
```

   `layouts.close_widget` takes the `widget` of the answer and closes its tile.

4. Take back your last changes, those close behind each other together:

```json
{"tool":"execute","arguments":{"path":"layouts.tiles.undo"}}
```

5. A small lane in a panel draws a device's value over the last seconds. The list gives the `tile` and `name` of each lane
   of the call's project, its device and property, its unit, how it stands, its newest value, and the lowest and highest shown:

```json
{"tool":"query","arguments":{"path":"layouts.panel_lanes"}}
```

   Change one by its tile and name. `span` is at most 120 s, `scale` is `FromZero` or `Fitted`. The panel keeps it:

```json
{"tool":"execute","arguments":{"path":"layouts.set_panel_lane","args":{"tile":"TILE","lane":"Current","look":{"span":"30 s","scale":"Fitted"}}}}
```

6. Show a stretch of a track on the timeline, or a moment: `start` and `end` the same. A lane's values are live, not
   recorded: `NotRecorded` means the track holds nothing then. `NotFollowed`: the person does not follow you, so give a
   link. A device's track, once it is recorded, is in:

```json
{"tool":"query","arguments":{"path":"capture.tracks","args":{"filter":{},"limit":100}}}
```

```json
{"tool":"execute","arguments":{"path":"view.show_target","args":{"target":{"Stretch":{"track":"TRACK","range":{"start":"1 s","end":"2 s"}}}}}}
```

7. The whole layout is one text, for a file or a larger edit: `row`, `column`, `tabs` and `tile` in KDL. Read it, and write
   `row` for `column` in it:

```json
{"tool":"query","arguments":{"path":"layouts.text.get"}}
```

```json
{"tool":"execute","arguments":{"path":"layouts.text.set","args":{"text":"TEXT"}}}
```

   A wrong text changes nothing: `Wrong` says the line. `layouts.text.undo` takes the last text back, `layouts.text.back`
   all of them.

After a change of the tiles the person sees your name in a notice and can undo it too. They are asked first when you close,
cover, shrink much or take to another window a terminal that is not yours (`is_private`). `Dragging` and `Typing` mean the
person has the tiles in hand: try again later, not at once. `Nothing`: they changed the tiles since; leave them so.
