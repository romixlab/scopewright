//! What a serial port of this PC serves once mounted.

use ww_api::prelude::*;

ww_codegen!(crate::SerialPortApi, bundle = "with_docs");

/// A serial port of this PC.
#[ww_api_root]
#[effect(read)]
pub trait SerialPortApi {
    /// The port: its line settings, what it receives and what is sent. It is opened by the first call that needs it and
    /// closed when the device is disconnected.
    ww_impl!(uart: ww_uart::Uart);
    /// The port's DTR and RTS lines, now and as the port opens.
    ww_impl!(lines: ControlLines);
    /// The clock the received chunks are timed on.
    ww_impl!(clock: ww_timebase::Clock);
}

/// The two control lines a serial port drives. Many boards wire them to reset and boot select, so a change may reset
/// what is connected.
#[ww_trait(local = "ControlLinesLocal")]
#[effect(read)]
pub trait ControlLines {
    /// Whether DTR is asserted (its pin low). Set while the port is closed, it is what the port opens with. Opening may
    /// reset the board: Linux and macOS assert DTR and RTS for a moment as a port opens, whatever is set here.
    #[effect(edit, actuate)]
    property!(rw dtr: bool);
    /// Whether RTS is asserted (its pin low). Set while the port is closed, it is what the port opens with; see `dtr` for
    /// what opening does. With RTS/CTS flow control the driver has the line, and setting it is refused.
    #[effect(edit, actuate)]
    property!(rw rts: bool);
}
