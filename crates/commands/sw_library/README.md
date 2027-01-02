# sw_library

The `library` area of the command API: the decoders the app links and those a session has as scripts, the register maps
of the app, of a project and of this PC, the pictures of boards, and the I2C transaction lists saved per bus.

`sw_decode`, `sw_regmap`, `sw_pcb` and `sw_i2c` own what is listed; this crate finds it for a caller and answers it page
by page.

Layer `commands`, builds for wasm32, where no I2C list is saved. It reaches the app through `LibraryHost` and a session
through `LibrarySession`. `sw_commands` implements both.
