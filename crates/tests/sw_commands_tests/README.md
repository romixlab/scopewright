# sw_commands_tests

The integration tests of the command API: every area of `sw_commands` through its gate, against fakes.

Layer `tests`. No library: one test binary, `tests/it/main.rs`, whose `Bench` is a session with a person, an agent, a
fake Portwright and a hub in memory, on paused time. `sw_bad_export` is an export program that hangs, floods and ends
early, for the tests of the export modules. `sw_test_calls` and `sw_test_hostile_calls` are modules that menu entries call.

The tests stand apart from `sw_commands` because all of them share the bench, and a crate with both would build them
with its library.
