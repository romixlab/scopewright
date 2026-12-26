# Charts open in the app

A chart in a tile stays: the person zooms it, reads it and changes it, and it goes on as its data grow. A chart for a
report is a file instead: topic `charts`, which also tells how a kind is described.

1. `charts.open` with a `chart` and a `place` or null opens it. A chart that its data lack is refused with why.
2. `charts.tiles` with the answer's `number` reads it: `read` has the values, `null` while it is computed. Without a
   number it lists all.
3. `charts.set` with that `number` and a whole `chart` changes it.

## Of recorded tracks

These stand beside the timeline: `message_ladder`, `answer_times` and `bus_load` of an I2C, CAN, UART or USB PD
lane. A click on a mark selects its item there.

`from` has the run and the track as `session.tapes.list` names them, `span` is in nanoseconds of the session.
`"linked":false` keeps the chart from following the person's selection.

```text
{"chart":1,"kind":"message_ladder","tracks":{"from":[{"run":{"record":"0707...","nonce":1},"track":1}],"span":[0,2000000000]}}
```

- Items of a type the app does not know: add `sender`, `receiver`, `name` to the entry of `from`, each the path of a field.
- `edge_timing`, `bathtub` and `eye` read a lane of samples; the first two also items that are instants. `input` has `bit`
  (`period` in `edge_timing`), about the seconds of one bit. A second entry of `from` is the clock line of an eye.
- `waterfall`, `spectral_mask`, `constellation` read samples, the last I and Q. `mask`: `[[Hz, dB], ...]`.
- `s_parameters` and `smith` have no `tracks` but a file, or a table as below: `"input":{"touchstone":{"file":"amp.s2p"}}`.
- One chart reads one clock. Bus load counts a stretch that was not recorded as free: say so in your answer.

## Of a table of the project

Every kind with columns opens above the rows of its table, where the person has it at Chart. A table to try it on:

```json
{"tool":"batch","arguments":{"calls":[{"path":"data.create","args":{"new":{"path":"data/bench/iv","shape":{"Table":{"columns":[{"name":"I","unit":"mA","kind":"Number","role":"Independent"},{"name":"U","unit":"V","kind":"Number","role":"Measured"}]}},"conditions":[],"note":"","replace":false}}},{"path":"data.append","args":{"path":"data/bench/iv","at":null,"cells":{"Rows":[{"cells":[{"Number":1},{"Number":0.5}]},{"cells":[{"Number":2},{"Number":1.1}]},{"cells":[{"Number":3},{"Number":1.4}]}]}}},{"path":"data.finish","args":{"path":"data/bench/iv"}}]}}
```

```json
{"tool":"execute","arguments":{"path":"charts.open","args":{"chart":{"chart":1,"kind":"fit","data":{"table":"data/bench/iv"},"input":{"x":"I","y":"U"}},"place":null}}}
```

```json
{"tool":"query","arguments":{"path":"charts.tiles","args":{"number":null}}}
```

- The fields of `input` name columns; `data.describe` tells those of a table. A column of another table names it,
  `{"column":"U","table":"data/bench/cold"}`, so one chart compares runs.
- `s_parameters` takes `frequency` and `curves`, `smith` takes `traces`: `{"name":"S21","decibels":"S21","degrees":"S21 phase"}`,
  or `real` with `imaginary`, or `magnitude` with `degrees`.
- `charts.set` keeps the table of `data`: open another chart for another table. No CSV files here.
- The person may change the inputs: `charts.tiles` tells `chart` as it is now. `chart` is null once they went back to the plot.
