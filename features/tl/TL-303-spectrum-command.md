---
id: TL-303
title: Spectrum command
status: dropped
superseded_by: AI-36
summary: An agent asks for the spectrum of a span of a sound track and gets its peaks, as the Spectrum view shows them.
related: [TL-291, AI-36]
---

The question `spectrum` of `capture.ask` answers this (AI-36): the strongest peaks of a span, its noise floor and its
level by band, one channel at a time, with an FFT of the size asked for and a Hann window.
