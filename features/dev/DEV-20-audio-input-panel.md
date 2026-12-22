---
id: DEV-20
title: Audio input panel
status: done
summary: The audio input panel shows one sound card's phase, notices, probe, recording settings and levels, and records from it.
code:
  - crates/domain/sw_audio_in/src/phase.rs
  - crates/ui/sw_audio_in_ui/src/system.rs
  - crates/ui/sw_devices_ui/src/model.rs
  - crates/domain/sw_audio_in/src/take.rs
  - crates/ui/sw_audio_in_ui/src/take.rs
  - crates/domain/sw_audio_in/src/watch.rs
  - crates/ui/sw_audio_in_ui/src/toasts.rs
  - crates/product/scopewright/src/inputs.rs
tests:
  - crates/product/scopewright/tests/it/audio_input.rs
  - crates/domain/sw_audio_in/tests/it
  - crates/ui/sw_audio_in_ui/tests/it/main.rs
  - crates/ui/sw_audio_in_ui/tests/it/states.rs
  - crates/product/scopewright/tests/it/audio_panel.rs
  - crates/ui/sw_audio_in_ui/tests/it/no_backend.rs
  - crates/product/scopewright/tests/it/inputs.rs
---

The `audio-input` view, the dedicated view of `AudioInputApi`, draws one role's sound card as the design in
`prj/P2482-scopewright/design/audio-input-ui/` does: header with phase and notices, then folds for the input, the probe
(formats taken, rate notes, offers), the recording settings (format, period, tracks (TL-296), device gain and mute, the hardware
setup), the recording (Record and Stop, levels, clock fit, stream, continuity counters) and the notices, each with the system
settings page to open (native only, for a card the session's own process serves, from a named thread). Everything comes
from the card's API: the card reread every 2 s and on device changes, its readings every 250 ms while it records; the level bars
follow its live stream (TL-301).

- The model: `sw_audio_in` (`read.rs` card and readings, `act.rs` requests, `phase.rs`, `words.rs`).
- The panel: `sw_audio_in_ui` (`panel.rs` feeds, `view.rs` draw, a module per fold, `system.rs` settings pages).
- Connect on the Devices page opens the dedicated view of the root trait of the device's API, unless the layout has
  one on the role; a device's row offers the views of its API's crate beside Open API (`sw_devices_ui/src/model.rs`,
  `list.rs`). Test `scopewright/tests/it/audio_input.rs`: a fake card connected, its panel drawn, Record and Stop,
  the take's run on a track.
- Tests: `sw_audio_in/tests/it/`; `sw_audio_in_ui/tests/it/main.rs` clicks on the fake card, `states.rs`
  snapshots the design's seven states; on the card's PC, `scopewright/tests/it/audio_panel.rs` records the
  UMC202HD at 96 kHz through the panel's calls (ignored).
- The take: its size, number and strip of marks from the card's `take` (`sw_audio_in/src/take.rs`,
  `sw_audio_in_ui/src/take.rs`). The device's label and "Bind to another endpoint" go to the hub (`place.rs` in both).
- No sound card listed: the panel says why (`Place::unlisted`), and Record and the bind menu are off with it. Test
  `sw_audio_in_ui/tests/it/no_backend.rs` with the reasons of Linux and the web build, and their snapshots.
- Toasts: the main window follows every sound role's take (`sw_audio_in/src/watch.rs`,
  `sw_audio_in_ui/src/toasts.rs`), tells of gaps, gain changes and a recording that ended unasked, and leads to the
  panel (`scopewright/src/inputs.rs`, test `scopewright/tests/it/inputs.rs`).
