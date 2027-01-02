# sw_producers

The eventfull producers run over a track of the store, such as the bursts of a series and the rate of an events track,
each writing its result as a run of its own.

Layer `domain`, builds for wasm32, no session and no egui. `Bursts` finds the bursts of a series track (TL-15).
`Follow` runs a producer of `eventfull_follow` over an events track and shows its run over its track once it holds an
item: the rate (TL-17), the events whose field passes a filter (TL-263) and their counts per bin of a field as a grid
(TL-264), and the packets of a capture that pass a display filter (NET-7). `OperatorRead` takes one channel of a series as a series of its own, and `Computed` makes the
sum, difference, product or ratio of two tracks, or a scaled, absolute, derived or integrated one (TL-283). Each step reads what the input holds sealed, so a caller reports progress and stops between steps.

`sw_jobs` runs them as a session's jobs; `sw_demo` runs them in the demo's own store. A run's record names its input
and settings, so `of_run` finds a result again in a project opened later.
