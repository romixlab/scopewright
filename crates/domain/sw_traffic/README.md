# sw_traffic

Live traffic of this PC in a recording: what can be captured and why not, the helper with rights as what a module's source
reads, and the capture that runs.

Layer `domain`. A capture takes three parties, and each knows little:

- The helper `scopewright-capture` (`sw_capture_helper`) has the right to capture. It takes a closed list of arguments and
  writes pcapng to a pipe.
- This crate starts the helper for what the person agreed to, says in the app's own words what that is and where it goes, and
  hands the bytes over. It does not look at them.
- A module program (`sw_capture_module`) makes packets of the bytes. It has no right to the network cards, and it can't widen
  what is captured.

The run goes to the project as a take of a source outside the devices (`sw_recording::outside`). `Pc` is what a test puts in
the place of this PC: no test captures from a real card. In the browser nothing is captured, and the list says so.
