# sw_mock_portwright

Portwright's own mock (`portwright_mock`) in the test's process, mounted as a device.

Layer `tests`, over `sw_demo_dongle::Mount`. `MockPortwright::start` runs the mock and a connection to it on a thread
of their own, so a test needs no tokio runtime. `MockPortwright::api` is what `FakeHub::plug` and `Commands::mount`
take: the real API of `portwright_api` over a real link, with its effects, its typed refusals and its observed
properties.

`with` changes the mock's state, `start_scene` puts one of the mock's scenes on the plug. The mock's clock moves by
1 ms with each request and each `with`, and by `advance`: a test sees the same values on any machine. A change by a
request or by `with` goes out at once to whoever observes it with 1 ms between changes; meter samples, log lines and PD
records come with `advance`. `next` takes the next item of a stream and fails the test when none comes within 5 s.

## What the mock does not serve

These answer `Unimplemented`. A test feeds the streams with `feed` and `lose`, and sets the values with `answer`:

| Item | What it is |
|---|---|
| `device.log.frames` | the device's own log |
| `device.counters.read`, `reset`, `watch` | its counters |
| `clock.*` but `clock.now` | info, time map, sync, time of day, steering, sources |
| `gpio[].pin[].event`, writes of `speed` | edges, the slew rate |
| `uart[1].send_break`, `uart[1].tx_pending` | the header UART's break and queue |

`pd_log` opens and sends nothing outside the scene with a phone. Feeding a stream takes the place of the mock's own.
`inputs.events` comes from the state: `with(|state| state.click_button(100))`.
