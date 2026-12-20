# sw_demo

The start page's demo loop: scenes whose signals draw the word SCOPEWRIGHT, written into a store of its own
(PLAT-56).

Layer `domain`, builds for wasm32, no egui. [`Director`] plays the loop. Each call of `advance` moves its clock on.
It writes what the scene shown records up to then into an in-memory `sw_capture::Captures`.

The timeline draws that store while the person's session holds no track. The person's session never sees it: a stop
drops the director and its store.

Scene 1, bits: one track of 8 bit lanes at 500 kHz records the word in an 8-row pixel font. It writes 76 columns in
6.1 s, then the view fits the whole word. One column of the O holds the word again at 1/76 of the length. One column
of that O holds it a third time, down to 7 samples a column.

Scene 2, deep zoom (PLAT-57): the view dives into that column of the O, where the word shows again at milliseconds.
It dives into the same column of that word, then down to a few columns of 7 samples, and glides back out in 8 s.
Each glide scales the span by the same factor in each moment around the one point both spans share.

Every run, frame and test writes the same samples: nothing depends on the host.
