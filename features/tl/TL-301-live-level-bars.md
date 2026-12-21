---
id: TL-301
title: Live level bars
status: done
summary: The audio input panel's level bars follow the signal at the screen's frame rate while the card records.
code:
  - crates/domain/sw_audio_in/src/live.rs
  - crates/domain/sw_audio_in/src/meter.rs
  - crates/ui/sw_audio_in_ui/src/meters.rs
tests:
  - crates/domain/sw_audio_in/tests/it/live.rs
  - crates/domain/sw_audio_in/tests/it/meter.rs
  - crates/ui/sw_audio_in_ui/tests/it/meters.rs
---

- The bars follow the card's `live` stream, 50 windows of 20 ms a second (eventfull AUD-8). The numbers beside them
  stay on the panel's 250 ms read, so a person can read them.
- A peak shows at once and falls at 24 dB/s, the rms glides, the held line stays as long as the card holds it.
- The stream runs only while the bars are on screen: it ends after 25 windows that no frame showed, and the next frame
  that shows the bars follows a new one.
- When the stream fails, the panel says why, the bars follow the 250 ms read, and the stream is tried again after 2 s.
