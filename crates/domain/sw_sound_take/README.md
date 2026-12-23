# sw_sound_take

A sound card's capture stream recorded onto a run of its own, on a thread of its own (DEV-19).

- `SoundTake`: one take, from the start of its run to its stop. The samples stay as the device delivered them; a
  missing block or an overrun is marked on the run.
- `TakeCalls`: what the caller hears meanwhile: where the run stands on the session's time, notices, the take so far,
  its end.

Layer `domain`. `sw_commands` begins and stops the takes of a recording; `sw_capture` writes the streams of the other
devices.
