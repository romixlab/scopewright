---
id: TL-14
title: A spectrogram past the session's memory loses its first steps
status: bug
summary: The session's store in memory (`sw_capture::STORE_MAX`, 256 MiB) drops its oldest pieces past its bound, as eventfull documents.
---

The spectrogram of cube_18_water22.wav (45 s at 192 kHz) reaches it at close and then reads from step 253: the lane is
blank for its first 1.4 s. In a store on file it reads from step 0. Fixed by spilling to disk instead of dropping.
