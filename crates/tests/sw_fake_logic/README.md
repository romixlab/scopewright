# sw_fake_logic

A fake probe in memory with a logic analyzer, two SPI buses and a clock, for tests without hardware.

Layer `tests`. `FakeProbe` serves `ww_logic_analyzer::LogicAnalyzer` as `logic`, two `ww_spi::Spi` as `spi[0]` and `spi[1]`,
and a `ww_timebase::Clock` as `clock`.

- `FakeAnalyzer` samples a signal the test sets: a word for each sample, bit `n` its pin `n`. It finds the trigger in it, waits
  while the test holds it, gives the samples raw or as transitions, and garbles its answers when told to (`Garble`).
- `FakeSpi` answers a transfer with bytes the test sets, keeps what was sent, counts the calls that would change its
  configuration, and streams the frames a test has its monitor see.
