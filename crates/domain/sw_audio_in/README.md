# sw_audio_in

A sound card's input as the audio input panel sees it: its card and readings over the API, what the panel asks of
it, its phase.

Layer `domain`, no UI (DEV-20). Every value comes from the card's `AudioInputApi` through the session's commands and
so through the gate, as an agent's calls do:

- `read`: the card of a role (probe, when it was taken, state, notices, format, period, setup) and its readings
  (levels, counters, the clock fit with its history, the take it writes).
- `place`: the PC's endpoints in the hub's list, the one the role is bound to and its label, which others it takes.
- `act`: format, period, setup, device gain and mute, a new probe; Record and Stop through `capture.record` and
  `capture.stop`, as the Sources tool sends them; the role's binding and the device's label through the hub.
- `Phase`: which of the panel's seven states holds (no card, idle, probing, recording, stopped, blocked).
- `words`: grouped digits, true minus signs, a take's length, a USB location path cut to its tail, what the card's
  output says of each rate.
- `take`: a take's size, its marks, the spans the device scaled, what a toast says of a mark.
- `watch`: the takes of every sound role, and what is new in each since the last read, told once.

`sw_audio_in_ui` draws it.
