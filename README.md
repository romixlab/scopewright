# Scopewright

[![CI](https://github.com/romixlab/scopewright/actions/workflows/ci.yml/badge.svg)](https://github.com/romixlab/scopewright/actions/workflows/ci.yml)

[![spirit level](.github/spl-badge.svg)](https://spl.vhrd.tech/tiers/big/)

Scopewright is a protocol analyzer and device bench. It records I2C, UART, GPIO, power and USB PD traffic from
WireWeaver devices, shows it on one timeline, decodes it, and sends commands back.

The first device it supports is [Portwright](https://github.com/vhrdtech/portwright), a USB Type-C dongle with a
hub, UART, I2C, GPIO, ADC, a power switch and a power meter.

The project is at its start: the window opens and nothing else works yet. [FEATURES.md](FEATURES.md) lists what
works and what is planned, and [CHANGELOG.md](CHANGELOG.md) records each change.

## Run

```sh
cargo run
just install     # scopewright on PATH
just launcher    # desktop launcher entry and icon
```

## Crates

<!-- spirit-level:crates -->
| Crate | Layer | Description |
|---|---|---|
| [`scopewright`](crates/product/scopewright) | product | Scopewright: a protocol analyzer and device bench for I2C, UART, GPIO, power and USB PD traffic on a timeline |
<!-- /spirit-level:crates -->

## Development

[AGENTS.md](AGENTS.md) holds the rules for contributors and agents. `just lint` runs
[spirit_level](https://github.com/romixlab/spirit_level), and `just test` runs the unit tests and the headless
UI tests.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- the MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.
