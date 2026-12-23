# sw_decode_usb_pd

USB Power Delivery: messages and their data objects decoded from raw frames.

Layer `decoders`. `DECODER` is what the app and the worker link (DEC-5).

- In: `portwright_api::PdRecord`, the PD log of a device.
- Out: `sw_items::pd::PdMessage`, one item per message, reset or broken frame.

A `GoodCRC` is no item of its own: it is the receipt of the message it answers. A request is read with the last offers
of its connector. The parts of a long message are an item each, and the last one holds the whole.

The fuzz target is `usb_pd` in the `fuzz` folder of the repository; `tests/it/corpus.rs` replays its corpus.
