# sw_audio_in_ui

What a sound card adds to the Record panel of Scopewright (crate `sw_record_ui`), and the toasts of its takes.

- **Set up**: the gain and mute of the device, and how each input is set on the hardware: knob, input kind, +48 V, pad
  and a note.
- **Technical details**: the block length, the clock fitted against the host, the counters, the formats tried, the
  effects, who holds the card, and the endpoint's driver, USB identity and id.
- **Trouble**: a line for each thing that scales, mutes, holds or limits the input, with a button to the system's
  settings page where one helps (native builds on Windows).

A window also holds its `TakeToasts`: a short notice for each gap, gain change or unasked stop in any input's take, shown
with the Record panel closed, with a link to the input there.

Everything shown is read over the API (crate `sw_audio_in`), so an agent sees and does the same as the panel.
