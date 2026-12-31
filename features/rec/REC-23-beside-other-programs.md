---
id: REC-23
title: Sound cards beside other programs
status: done
summary: Preview shares a sound card with other programs; a card's recordings are exclusive unless a person sets them to Shared.
code:
  - crates/domain/sw_devices/src/sound/sharing.rs
  - crates/domain/sw_devices/src/sound/listen/follower.rs
  - crates/ui/sw_record_ui/src/preview.rs
  - crates/ui/sw_record_ui/src/mode.rs
  - crates/ui/sw_record_ui/src/trouble/shared.rs
  - crates/domain/sw_sound/src/card.rs
tests:
  - crates/domain/sw_devices/tests/it/shared.rs
  - crates/ui/sw_record_ui/tests/it/asked.rs
  - crates/tests/sw_commands_tests/tests/it/sound_card.rs
  - crates/product/scopewright/src/sound.rs
related: [REC-9, REC-13, REC-22, DEV-19]
agents:
  area: record
  can: Record a sound card alone with exact samples, or shared with other programs.
  reach: [session.inputs.set_mode]
  words: [exclusive, shared]
---

- The system shares a card through PipeWire or PulseAudio on Linux and through WASAPI shared mode on Windows (eventfull AUD-17).
- Preview uses the shared way where it is offered, so no other program loses the card.
- A recording has the card alone by default and keeps every sample exactly. It ends the shared stream first and gives it back after.
- Set up offers Exclusive or Shared for a sound card. The choice stays with the card over restarts.
- Shared is fit for voice notes, not for measurements: the system may resample and change the samples. Set up says so at the choice, the row while it is set.
- A shared recording runs at the system's rate, so no rate or bits are offered for it. Its details say that it was shared.
- The system's gain and mute are read, never set. The row says so when they change what is heard.
- An input of the system without a card, as a network source, can only be shared.
- On Linux a card may tell its rates only when it is opened alone. "Show rates" in Set up asks it, never the panel by itself.
- Not seen: samples lost inside the sound server.
