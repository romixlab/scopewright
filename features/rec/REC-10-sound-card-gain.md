---
id: REC-10
title: Gain and mute of a sound card
status: done
summary: The gain in the computer and the mute of a sound card are set in the panel, before a recording and while listening.
code:
  - crates/ui/sw_audio_in_ui/src/gain.rs
tests:
  - crates/ui/sw_audio_in_ui/tests/it/set_up.rs
related: [REC-3, REC-9]
agents:
  inside: commands of the sound card as a device, which DEV-19 tells
---

- Set to 0 dB stands beside the gain. A gain other than 0 dB on a card with a knob has a line with the same button.
- A muted card has a line with Unmute.
- The gain is off while the card records, because a change would alter the scale midway.
- Known cards bring whether they have a knob. Set up changes it, as the app cannot detect one.
