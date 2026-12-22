# sw_audio_in_ui

The audio input panel of Scopewright: one sound card's input, bound to a role, as the view of eventfull's
`AudioInputApi`.

- **Header**: the role, the person's label of its device, the phase, the endpoint, the notices.
- **Input**: the endpoint, its USB identity, driver, role and id; "Bind to another endpoint…" moves the role.
- **Probe**: the formats the device took, its periods, channels, gain stage, mute, effects, clock and the endpoints
  sharing it; "Probe again".
- **Recording settings**: the format, the period, the device's gain and mute, and how each input is set on the
  hardware.
- **Recording**: Record and Stop, the take's size and number, levels, the clock fitted against the host, the stream
  and its continuity counters, and the strip of the take's marks.
- **Notices**: what scales, mutes, holds or limits the input, with a button to the system's settings page where one
  helps (native builds on Windows).

A window also holds its `TakeToasts`: a short notice for each gap, gain change or unasked stop in any input's take, shown
with the panel's tab hidden or closed, with a link to the panel.

Everything shown is read over the API (crate `sw_audio_in`), so an agent sees and does the same as the panel.
