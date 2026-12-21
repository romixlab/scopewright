---
id: TL-292
title: Spectrum command
status: planned
summary: An agent asks for the spectrum of a span of a sound track and gets its peaks, as the Spectrum view shows them.
related: [TL-291]
---

The Spectrum view (TL-291) computes in the UI, so an agent over MCP cannot read a spectrum (AI-1). A command of
`sw_api` takes the track, the span, the FFT's size and its window, and answers with the strongest peaks per channel: a
whole spectrum does not fit the capture API's limit on an answer.
