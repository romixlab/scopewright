# sw_capture_module

Live traffic of this PC as a module program: the packets of network cards, of loopback and SocketCAN, and of USB buses.

Layer `product`. It runs the source of `sw_traffic_source`, whose README says what can be set. The app starts it and hands it
the bytes of a capture. It opens nothing itself and has no rights.
