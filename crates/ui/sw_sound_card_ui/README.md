# sw_sound_card_ui

The sound card view: an input's notices, the format it records and the setup of its inputs on the hardware.

Layer `ui`. The `sound-card` widget is the dedicated view of eventfull's `AudioInputApi`: the device view opens it on
a sound card mounted under a role. It reads the card every two seconds and shows each notice with its tone and
whether it keeps a recording from starting: a gain or mute the system applies, another program holding the input,
the privacy setting, the same device's output limiting its rates, gaps a recording told.

Its forms set the format a recording asks for, picked from what the device takes, and how each input is set on the
hardware (input kind, gain, +48 V, pad, a note), which each recording keeps with its source. Every request goes
through the session's commands, as an agent's would.
