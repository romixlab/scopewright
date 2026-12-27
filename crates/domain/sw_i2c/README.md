# sw_i2c

I2C buses: read, write and write-read transactions, saved command lists, transactions on a track.

- `call` and `reply` turn a transaction into the call of a bus and its answer; `transcribe` puts any such call on the
  bus's track (I2C-1, I2C-2).
- `control::BusRequest` is every call of a bus, also those that turn it on, scan it and free it (I2C-4).
- `ChipAddress` is an address of 7 or 10 bits that can be compared and kept (I2C-4).
- `bench::BusFile` is what a project keeps of a bus, as TOML with named limits (I2C-4). `Shelf` keeps the lists on this
  PC (I2C-1).
- `chip_map` makes a register map whole from the pages of `library.regmap` (I2C-5).

Layer `domain`.
