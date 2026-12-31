# sw_traffic_tests

The end-to-end tests of live traffic (NET-8): the module program, a made helper, the gate and the panel together.

Layer `tests`. The helper is a shell script that writes a made capture and ends with its input, so no test opens a network
card or needs rights. `sw_test_traffic` is the module program, `sw_traffic_relay` stands for the app that confines it.
