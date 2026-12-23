# Find something in a recording

A word in capitals stands for a value of an earlier answer. Only tracks this session recorded can be read; those of an
opened project, the demo, a decoder or an analysis answer `UnknownTape` or `UnknownTrack`.

1. The tracks, with their source, name and kind. `next` is null on the last page, else give it as `after`.

```json
{"tool":"query","arguments":{"path":"capture.tracks","args":{"filter":{},"limit":100}}}
```

2. What one holds: how many items, the first and last time; by type for events, `min`, `max` and `mean` for a series.
   TRACK is an events track, SERIES one of kind Series. Both are the whole `track` object.

```json
{"tool":"batch","arguments":{"calls":[{"path":"capture.summary","args":{"track":"TRACK"}},{"path":"capture.summary","args":{"track":"SERIES"}}]}}
```

3. Items by text. `types` is required, `[]` for every type. `text` matches the item's one-line text. `limit` is at most
   200. `in_range` says how many match in all, so `"limit":1` counts them.

```json
{"tool":"query","arguments":{"path":"capture.items","args":{"query":{"track":"TRACK","range":{"start":"0 s","end":"3600 s"},"filter":{"types":[],"text":"error"},"limit":2,"detail":"Fields"}}}}
```

   The next page: the same query with `after`, PLACE being the `next` of the answer.

```json
{"tool":"query","arguments":{"path":"capture.items","args":{"query":{"track":"TRACK","range":{"start":"0 s","end":"3600 s"},"filter":{"types":[],"text":"error"},"after":"PLACE","limit":2,"detail":"Line"}}}}
```

4. Items by a field's value, with `Eq`, `Ne`, `Lt`, `Gt` or `Contains`. A series has the one field `value`; an answer
   with `"detail":"Fields"` shows the fields of the others.

```json
{"tool":"query","arguments":{"path":"capture.items","args":{"query":{"track":"SERIES","range":{"start":"0 s","end":"3600 s"},"filter":{"types":[],"field":{"field":"value","op":"Gt","value":"200 mA"}},"limit":20,"detail":"Line"}}}}
```

5. One item with its payload in hex. AT is the `item` of an answer.

```json
{"tool":"query","arguments":{"path":"capture.item","args":{"item":"AT"}}}
```

6. The value at a time, and one number over a range: `Mean`, `Min`, `Max`, `Rms`, `Integral`, `Count`, `Duration` or
   `Rate`. A value holds until the next one.

```json
{"tool":"batch","arguments":{"calls":[{"path":"capture.value_at","args":{"track":"SERIES","at":"2 s"}},{"path":"capture.measure","args":{"track":"SERIES","range":{"start":"0 s","end":"3600 s"},"measure":"Max"}}]}}
```

An item has two references. `item` is its place, for `capture.item` and `after`. `lasting` is for links, markers and
comments. To compare two tracks, read both over the same range: they share the session's time.
