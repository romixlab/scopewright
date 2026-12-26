# sw_chart_tracks

Charts of recorded tracks: a ladder of messages, answer times, the load of a bus, edge timing, eye and bathtub, constellation,
spectral mask and waterfall; and S-parameters and Smith chart of a Touchstone file (TL-375).

Layer `domain`, builds for wasm32, no egui.

- `Spec` is what a chart tile shows, as a JSON document: `chart` (the version, 1), `kind`, `title` and `input` as
  the documents of `ve_chart_doc` have them, and `tracks` and `linked`, which say what is read. A tile saves it and an
  agent writes it.
- `Preset` knows the fields of the app's own items: I2C, CAN, UART and USB PD. Another track names its fields.
- `Job` reads the tracks a step at a time and computes a `Figure`. It stops between two steps when it is asked to, and
  goes on where it was when the run has grown.
- `Figure` is the chart, the items each of its marks leads to, and the values read, as JSON. A source of marks that is
  no kind of this crate makes a `Figure` too.
- `offers_of` says which charts a track has, and why it lacks the others.

Charts of timing read the samples of a lane as numbers and find the edges in them, or take the start of each item that is
an instant as an edge. An eye may name a second track, the clock line. Samples are no items: their marks lead to a stretch
of time, `Figure::moments`.

Charts of radio signals read complex samples, two channels as I and Q, or one real channel. A spectrum is the mean of
windowed frames that share half their samples; its levels are the power within the bandwidth set.

Charts of a network read a Touchstone file: `chart_of_file` makes them, without a `Job`. They have no time and lead to no
item. `Figure::sweep` knows which layers are curves over the same frequencies, so one is marked in all panes.

What a chart cannot know it says in its notes: messages past a limit, items without a sender, and that stretches
without a recording count as free time of the bus.
