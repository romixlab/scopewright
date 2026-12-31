# sw_lines

Logic lines as a decoder reads them (DEC-8).

Layer `foundation`, `no_std`. A decoder of lines is a `LinesDecoder` in an `OverLines`, which makes a decoder of the
contract of it: it unpacks the batches of the host, takes short pulses out, and writes the notes on how good the input was.

- `Level` and `Alphabet`: two, four or nine levels. A decoder sees each line as 0, 1 or unknown (`Levels`): L and H read as
  0 and 1, everything else is unknown and never guessed.
- `LineBatch`: what a host gives a decoder, changes as columns of ticks and values. No sample rate is assumed: `TimeBase`
  says what a tick is, down to 1 fs. It is never stored.
- `Stage`: the filter. A pulse shorter than a line's shortest is taken out with both its edges, and the other edges keep
  their times. By itself, the shortest is an eighth of the usual half period of the clock, or of a bit.
- `Recent`: the level of a line by majority over a window that ends just before an edge.

Limits: a clock that changes its rate without a pause and without a chip select is filtered by the slower one. Ringing that
is longer than an eighth of the half period is not taken out.
