# sw_fake_streams

The streams of the fake devices: each sends what a test feeds it, plain or with positions and losses.

Layer `tests`. `fed` is a stream of every item fed so far, then each new one. `counted` gives the same with a position for
each item and with gaps where a test says that items were lost, and goes on from a place a reader names.
