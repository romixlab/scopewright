# Scripts on the timeline

An entry ties a script to a place: play, a bench run or a recording starts it there. Topic `scripts` has how to write
one. A word in capitals stands for a value of an earlier answer.

1. Make a program and put it at a `Moment`, or over a `Stretch`, a range: that one is stopped as play leaves it.

```json
{"tool":"execute","arguments":{"path":"scripts.create","args":{"script":{"name":"VBUS here","used_as":"Program","text":"// scopewright 47\n// Prints whether VBUS is on.\nprint(pw0.plug.vbus);\n"}}}}
```

```json
{"tool":"execute","arguments":{"path":"scripts.entries.put","args":{"entry":{"place":{"Moment":"1 s"},"script":"SCRIPT","when":{"runs":"InPlay","ways":"Forwards","passes":"Each"},"settings":""}}}}
```

2. The entries by time, each with its `state`, how `late` it was and its `version`, here VERSION.

```json
{"tool":"query","arguments":{"path":"scripts.entries.list"}}
```

3. Change one: `Move`, `Script`, `When`, `Switch` or `Settings`. The answer is the new VERSION. `Changed` means that
   another edit came first: list again. `scripts.entries.remove` takes entries out.

```json
{"tool":"execute","arguments":{"path":"scripts.entries.change","args":{"entry":"ENTRY","base":"VERSION","change":{"Move":{"Moment":"1.5 s"}}}}}
```

4. What all entries would do; run one now. `view.play` plays over them, with `from`, `to` and `speed`, but only for a
   person who follows you, else `NotFollowed`: ask them to press play.

```json
{"tool":"batch","arguments":{"calls":[{"path":"scripts.entries.check"},{"path":"scripts.entries.run","args":{"entry":"ENTRY"}}]}}
```

   `scripts.entries.here` tells a script its own entry, and the `playhead`, `is_playing` and `speed` of now.

5. A bench run makes a new recording and runs the entries of `span` at their times. A step over `late_max` fails it.
   Read the report again until its `state` is not `Running`. `scripts.entries.stop_all` stops the run.

```json
{"tool":"batch","arguments":{"calls":[{"path":"scripts.entries.bench","args":{"span":{"start":"0 s","end":"2 s"},"late_max":"20 ms"}},{"path":"scripts.entries.bench_report"}]}}
```

6. A trigger starts with each recording. Its script waits in a loop, and asks `scripts.entries.fire` before it marks,
   notifies or stops: false past the `{"per_minute":10}` of its settings.

```json
{"tool":"execute","arguments":{"path":"scripts.entries.change","args":{"entry":"ENTRY","base":"VERSION","change":{"When":{"runs":"WhileRecording","ways":"Forwards","passes":"Each"}}}}}
```

7. A check is an analysis on a stretch of a track. What it marks with `ok: false` is `Bad`; no data is `Nothing`.

```json
{"tool":"query","arguments":{"path":"capture.tracks","args":{"filter":{},"limit":100}}}
```

```json
{"tool":"execute","arguments":{"path":"scripts.create","args":{"script":{"name":"below","used_as":"Analysis","text":"// scopewright 47\n// Fails above the limit.\nfn settings() { #{ limit: \"500 mA\" } }\nfn analyse(input, settings) {\n    let marks = track(\"above\");\n    if input.start == () { return; }\n    let top = q(`${input.max(input.start, input.end)} ${input.unit}`);\n    if top > q(settings.limit) {\n        marks.item(input.start, input.end, \"above\", #{ ok: false, value: `${top}`, limit: settings.limit });\n    }\n}\n"}}}}
```

```json
{"tool":"batch","arguments":{"calls":[{"path":"scripts.entries.put","args":{"entry":{"place":{"OnTrack":{"track":"SERIES","range":{"start":"0 s","end":"2 s"}}},"script":"SCRIPT","when":{"runs":"AsCheck","ways":"Forwards","passes":"Each"},"settings":"{\"limit\":\"200 mA\"}"}}},{"path":"scripts.entries.verify"},{"path":"scripts.entries.checks"}]}}
```

`scripts.entries.agree` and `scripts.entries.switch` are the person's, never yours. A play or a bench run of yours runs
with your own permissions: each command in it is allowed, asks or is refused as if you called it.
