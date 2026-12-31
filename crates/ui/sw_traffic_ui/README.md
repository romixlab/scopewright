# sw_traffic_ui

The Live traffic panel: the network cards and USB buses of this PC, what a capture of them sees and where it goes, and its
start.

Layer `ui`. The widget kind `traffic`. Everything it shows and does goes through the `traffic` area of the command API, and
its Stop is `capture.stop`. What a capture sees and where it goes is said in the app's own words before the start and while it
runs. The reason of the module that makes packets stands beside them, named as the module's. A source that can't be captured
is listed, disabled, with the reason and what to do.
