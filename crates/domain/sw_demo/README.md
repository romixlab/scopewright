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

Scene 3, sound (PLAT-58): a 48 kHz sound records for 6 s in a store of its own. Then its spectrogram paints the
wordmark in 2 s, computed by `sw_sound` as the app computes one. The sound is an inverse short-time Fourier transform
of the wordmark's outline, rasterized: one column per time step, one row per bin between 2 and 18 kHz.

Scene 4, PWM to XY (PLAT-59): two PWM outputs at a 10 kHz carrier, 200 kHz samples, record for 8 s. Each has its
output through a second-order 100 Hz low-pass under it, sampled at 20 kHz. Their duties follow the wordmark's outline
at constant speed, so the two outputs drawn against each other ([`Director::xy`]) trace the word. The pulse widths
round the duty with second-order error feedback. Then the view zooms into 8 carrier periods.

The robot demo (PLAT-87) is no scene of the loop. The module `arm` has a small robot arm written for it: a URDF file of
plain shapes, a pose set, and 8 s of its three joints, each a track with what its encoder measured and its setpoint.
At 5 s the encoder of the elbow loses a step, and what it measures stays 15 degrees off. The module `imu` adds the
orientation sensor on its hand: a tumbling quaternion at 25 samples a second, with no sample from 3.0 s to 3.4 s. The
recording and both files take less than 32 kB.

[`TOUR`] and [`scene_start`] give the loop's times as a plan for the demo project, over whose scenes scripts of the
app play the same tour (SCR-13).

Every run, frame and test writes the same samples: nothing depends on the host.
