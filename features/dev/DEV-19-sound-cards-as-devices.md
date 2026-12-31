---
id: DEV-19
title: Sound cards as devices
status: wip
summary: Each sound card capture endpoint is listed beside the hub's devices, so the generic view and agents read and set it like a device.
code:
  - crates/domain/sw_devices/src/sound.rs
  - crates/domain/sw_recording/src/sound_take.rs
  - crates/domain/sw_recording/src/takes.rs
  - crates/domain/sw_sound_take/src/lib.rs
  - crates/domain/sw_sound/src/card.rs
  - crates/product/scopewright/src/session.rs
  - crates/product/scopewright/src/cards.rs
  - crates/domain/sw_devices/src/none.rs
  - crates/ui/sw_devices_ui/src/sources.rs
  - crates/ui/sw_devices_ui/src/sound.rs
  - crates/domain/sw_tree/src/walk.rs
tests:
  - crates/domain/sw_devices/tests/it/sound.rs
  - crates/domain/sw_sound_take/tests/it/main.rs
  - crates/tests/sw_commands_tests/tests/it/sound_card.rs
  - crates/product/scopewright/tests/it/sound_card.rs
  - crates/ui/sw_devices_ui/tests/it/sound.rs
  - crates/product/scopewright/tests/it/devices.rs
related: [REC-1, REC-13]
agents:
  area: sound
  can: Connect the input of a sound card like a device, to read what it can do and record from it.
  reach: [hub.devices, hub.connect, capture.record]
  lacks: A sound card needs Windows or Linux.
  words: [microphone, audio interface, WASAPI, ALSA]
---

Each capture endpoint of a sound card is listed beside the hub's devices and opened as a mount of eventfull's
`AudioInputApi`, so the generic view and agents read its probe, state and notices and set its format, period and
hardware setup. `capture.record` takes its `samples` stream: the take runs on a thread through `eventfull_audio_record`
and joins the recording's tape as a run of its own, what it tells served with the endpoint's notices. On Windows the app
lists them through WASAPI exclusive, on Linux through ALSA `hw:` devices (eventfull AUD-10), taking the card from
PipeWire through the device reservation while a take runs. It records from the Record panel (REC-1).

- `SoundPort` wraps the hub's port: key `sound:<endpoint id>`, product the device's name, location the endpoint's;
  a recording reaches the open endpoint through `HubPort::sound` (`sw_devices/src/sound.rs`). A take opens through
  the server's metered open, so every client reads its levels, counters and clock fit; each open
  endpoint's server probes again as the system tells changes (eventfull AUD-8). Not on Linux: ALSA opens the card to
  probe it, so there it is probed on an exclusive Preview, Record, Show rates or "ask again" alone (REC-13).
- The take: `sw_recording/src/sound_take.rs`, `sw_sound_take/src/lib.rs`; its sound item `sw_sound/src/card.rs`.
- Tests: `sw_devices/tests/it/sound.rs`, `sw_sound_take/tests/it/main.rs`, `sw_commands_tests/tests/it/sound_card.rs` on
  eventfull's `FakeInput`; on the card's PC, `scopewright/tests/it/sound_card.rs` records the UMC202HD (ignored).
- The backend: `eventfull_audio_wasapi` on Windows, `eventfull_audio_alsa` on Linux, in `with_sound`
  (`scopewright/src/session.rs`). Elsewhere eventfull's `NoBackend` (AUD-9) lists none and says why: macOS has no
  backend yet, and a browser opens no sound card (`NoDevices` under it on wasm32, `sw_devices/src/none.rs`).
- The `sound` source on the Devices page: on with its backend, else off with the reason (`DeviceSources.sound`,
  `sw_devices_ui/src/sources.rs`). The cards of every backend sit in the *Sound cards* group, its notices above
  them; while none is listed, it says why and "Audio input…" opens the panel (`sw_devices_ui/src/sound.rs`). A
  Remote Desktop session says so too, above the cards: Windows gives it Remote Audio, not this PC's own (eventfull
  AUD-12). Tests: `sw_devices/tests/it/sound.rs`, `sw_commands_tests/tests/it/sound_card.rs`,
  `sw_devices_ui/tests/it/sound.rs`, `scopewright/tests/it/devices.rs`.
- `Session::with_sound_cards` gives a session other cards than this PC's: an app test with a device of its own takes
  none (`scopewright/tests/it/settled.rs`), so its pictures are the same on every PC.
- A known root trait opens as the whole device (`sw_tree/src/walk.rs`).
