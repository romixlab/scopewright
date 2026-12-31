# sw_item_text

The items of tracks told as text, the same wherever a person or an agent reads them.

Layer `foundation`. `ItemText` gives the one line and the facts of an act of the Who track, an I2C transaction and a USB PD
message. `address_text`, `bytes_text` and `i2c_outcome_text` write a chip's address, bytes in hex and how a transaction ended.

The types are those of `sw_items`, which files store. No text of this crate is stored, so it can change without a new wire
line. An SPI transfer tells itself in `sw_items::spi`, where its words are made too.
