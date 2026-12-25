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

3. Open a view where it has room, and get its number: at any tile of your project, over a share of its room.

```json
{"tool":"execute","arguments":{"path":"layouts.open_widget","args":{"kind":"uart-terminal","source":{"Device":{"role":"pw0","path":"uart[0]"}},"place":"Below","at":"TILE","share":"40 %"}}}
```

   `layouts.close_widget` takes the `widget` of the answer and closes its tile.

4. Take back your last changes, those close behind each other together:

```json
{"tool":"execute","arguments":{"path":"layouts.tiles.undo"}}
```

The person sees your name in a notice and can undo it too. They are asked first when you close, cover, shrink much or take
to another window a terminal that is not yours, and for the tiles of another project (`is_private`). `Dragging` and `Typing`
mean the person has the tiles in hand: try again later, not at once. `Nothing`: they changed the tiles since; leave them so.
