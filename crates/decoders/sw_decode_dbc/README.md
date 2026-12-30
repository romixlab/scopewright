# sw_decode_dbc

CAN signals decoded from frames with a DBC file.

- Every frame that a message of the file describes becomes one item with its signals, raw and scaled. A frame shorter
  than its message says so, and so does a message whose signals are longer than an item may be.
- A signal chosen as a lane has an output of its own, whose value holds until it changes. A signal of one page of a
  multiplexed message holds while other pages come.
- A lane is unknown until its next value when frames were lost, when a float is no number, and from three cycles after
  the last frame of a message whose cycle the file tells. A message without a cycle is held.
- A decoder has no clock: it finds the end of a wait at the next frame of any identifier, or at the end of the input.

`sw_dbc` reads the file. Layer `decoders`. `no_std` with `alloc`.
